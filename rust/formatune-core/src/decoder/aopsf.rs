use std::ffi::{c_char, c_int, c_void, CStr};
use std::ptr;

use formatune_aopsf_sys as sys;

use crate::decoder::{AudioDecoder, CHANNEL_WAVE_SAMPLES};
use crate::metadata::{DecoderSettings, TrackMetadata};
use crate::psf_common::{resolve_psf_chain, Psf2Vfs, PsfContainer};

unsafe extern "C" fn aopsf_vfs_read_cb(
    context: *mut c_void,
    path: *const c_char,
    offset: c_int,
    buffer: *mut c_char,
    length: c_int,
) -> c_int {
    if context.is_null() || path.is_null() {
        return -1;
    }
    let vfs = &*(context as *const Psf2Vfs);
    let path_str = CStr::from_ptr(path).to_string_lossy();
    if buffer.is_null() || length <= 0 {
        return vfs.read_file(&path_str, offset, &mut []);
    }
    let slice = std::slice::from_raw_parts_mut(buffer as *mut u8, length as usize);
    vfs.read_file(&path_str, offset, slice)
}

fn buf_to_string(buf: &[c_char]) -> String {
    unsafe { CStr::from_ptr(buf.as_ptr()).to_string_lossy().trim().to_string() }
}

/// PlayStation 2 PSF2 decoder backed by `aopsf` (BSD-3-Clause HLE IOP/BIOS + SPU2).
/// Works out-of-the-box without requiring any external PlayStation 2 BIOS image.
pub struct AoPsf2Decoder {
    handle: *mut c_void,
    _vfs: Box<Psf2Vfs>,
    main_container: PsfContainer,
    file_name: String,
    output_sample_rate: u32,
    tempo: f64,
    reverb_enabled: bool,
    resample_buf: Vec<[f32; 2]>,
    resample_phase: f64,
    raw_scratch: Vec<i16>,
    channel_waves: Vec<f32>,
}

// Safety: AoPsf2Decoder owns its PSX_STATE and boxed VFS exclusively, guarded by Engine Mutex.
unsafe impl Send for AoPsf2Decoder {}

impl Drop for AoPsf2Decoder {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                sys::fm_aopsf_close(self.handle);
            }
            self.handle = ptr::null_mut();
        }
    }
}

impl AoPsf2Decoder {
    const NATIVE_SAMPLE_RATE: u32 = 48_000;

    pub fn open_bytes<F>(
        data: &[u8],
        output_sample_rate: u32,
        file_name: &str,
        fetch_lib: F,
    ) -> Result<Self, String>
    where
        F: FnMut(&str) -> Option<Vec<u8>>,
    {
        let (main_container, chain) = resolve_psf_chain(file_name, data, Some(0x02), fetch_lib)?;
        if main_container.version != 0x02 {
            return Err(format!(
                "Unsupported PSF version 0x{:02X} (aopsf handles PSF2=0x02)",
                main_container.version
            ));
        }

        let mut vfs = Box::new(Psf2Vfs::new());
        for container in &chain {
            vfs.add_reserved_section(&container.reserved)?;
        }
        let vfs_ptr = (&mut *vfs) as *mut Psf2Vfs as *mut c_void;
        let refresh_hz = main_container.refresh_hz().unwrap_or(60);

        let mut err_buf = [0 as c_char; 256];
        let handle = unsafe {
            sys::fm_aopsf_open(
                Some(aopsf_vfs_read_cb),
                vfs_ptr,
                refresh_hz,
                err_buf.as_mut_ptr(),
                err_buf.len(),
            )
        };
        if handle.is_null() {
            let reason = buf_to_string(&err_buf);
            if reason.is_empty() {
                return Err(format!("aopsf failed to open PSF2 '{}'", file_name));
            }
            return Err(format!("aopsf failed to open PSF2 '{}': {}", file_name, reason));
        }

        Ok(Self {
            handle,
            _vfs: vfs,
            main_container,
            file_name: file_name.to_string(),
            output_sample_rate: output_sample_rate.max(8_000),
            tempo: 1.0,
            reverb_enabled: true,
            resample_buf: Vec::with_capacity(4096),
            resample_phase: 0.0,
            raw_scratch: Vec::with_capacity(4096 * 2),
            channel_waves: vec![0.0; 48 * CHANNEL_WAVE_SAMPLES],
        })
    }

    fn render_native_frames(&mut self, frames: usize) -> Result<(), String> {
        if self.handle.is_null() {
            return Err("aopsf state not initialized".to_string());
        }
        let needed = frames * 2;
        if self.raw_scratch.len() < needed {
            self.raw_scratch.resize(needed, 0);
        }
        self.raw_scratch[..needed].fill(0);

        // psf2_gen renders SPU2 frames in chunks cleanly
        let mut produced = 0usize;
        while produced < frames {
            let chunk = (frames - produced).min(1024);
            let rc = unsafe {
                sys::fm_aopsf_render(
                    self.handle,
                    self.raw_scratch.as_mut_ptr().add(produced * 2),
                    chunk as u32,
                )
            };
            if rc != 0 {
                // On clean song stop, pad remaining frames with silence instead of aborting
                break;
            }
            produced += chunk;
        }

        for i in 0..frames {
            let l = self.raw_scratch[i * 2] as f32;
            let r = self.raw_scratch[i * 2 + 1] as f32;
            self.resample_buf.push([l, r]);
        }
        if produced > 0 {
            unsafe {
                sys::fm_aopsf_get_channel_waveforms(
                    self.handle,
                    self.channel_waves.as_mut_ptr(),
                    48,
                    CHANNEL_WAVE_SAMPLES as c_int,
                );
            }
        }
        Ok(())
    }
}

impl AudioDecoder for AoPsf2Decoder {
    fn format_name(&self) -> String {
        "PSF2".to_string()
    }

    fn track_count(&self) -> usize {
        1
    }

    fn current_track(&self) -> usize {
        0
    }

    fn start_track(&mut self, _index: usize) -> Result<(), String> {
        if !self.handle.is_null() {
            unsafe {
                sys::fm_aopsf_restart(self.handle);
                sys::fm_aopsf_set_reverb(self.handle, if self.reverb_enabled { 1 } else { 0 });
            }
        }
        self.resample_buf.clear();
        self.resample_phase = 0.0;
        Ok(())
    }

    fn track_metadata(&self, _index: usize) -> TrackMetadata {
        let base_name = self
            .file_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&self.file_name)
            .split('.')
            .next()
            .unwrap_or("PSF2 Track")
            .to_string();

        let song = self
            .main_container
            .tag("title")
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| base_name.clone());

        let game = self
            .main_container
            .tag("game")
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or(base_name);

        let author = self
            .main_container
            .tag("artist")
            .or_else(|| self.main_container.tag("composer"))
            .unwrap_or("")
            .to_string();

        let copyright = self
            .main_container
            .tag("copyright")
            .or_else(|| self.main_container.tag("year"))
            .unwrap_or("")
            .to_string();

        let comment = self
            .main_container
            .tag("comment")
            .or_else(|| self.main_container.tag("psfby"))
            .unwrap_or("")
            .to_string();

        let length_ms = self.main_container.length_ms();
        let fade_ms = self.main_container.fade_ms();
        let play_length_ms = length_ms.unwrap_or(150_000);

        TrackMetadata {
            track_index: 0,
            track_count: 1,
            format: "PSF2".to_string(),
            system: "PlayStation 2 (aopsf HLE)".to_string(),
            game,
            song,
            author,
            copyright,
            comment,
            length_ms,
            intro_length_ms: None,
            loop_length_ms: None,
            play_length_ms,
            fade_length_ms: fade_ms,
        }
    }

    fn voice_names(&self) -> Vec<String> {
        let mut names = Vec::with_capacity(48);
        for core in 0..2 {
            for ch in 1..=24 {
                names.push(format!("Core {core} Ch {ch}"));
            }
        }
        names
    }

    fn channel_waveforms(&self, out: &mut Vec<f32>) -> usize {
        if self.channel_waves.len() < 48 * CHANNEL_WAVE_SAMPLES {
            return 0;
        }
        out.clear();
        out.extend_from_slice(&self.channel_waves[..48 * CHANNEL_WAVE_SAMPLES]);
        48
    }

    fn set_mute_mask(&mut self, _mask: u32) {}

    fn set_tempo(&mut self, tempo: f64) {
        self.tempo = tempo.clamp(0.25, 2.0);
    }

    fn set_stereo_depth(&mut self, _depth: f64) {}

    fn set_echo_enabled(&mut self, enabled: bool) {
        self.reverb_enabled = enabled;
        if !self.handle.is_null() {
            unsafe {
                sys::fm_aopsf_set_reverb(self.handle, if enabled { 1 } else { 0 });
            }
        }
    }

    fn apply_decoder_settings(&mut self, settings: &DecoderSettings) {
        self.set_echo_enabled(settings.psf_reverb_enabled);
    }

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        self.start_track(0)?;
        if ms == 0 {
            return Ok(());
        }
        let target_frames =
            ((ms.min(300_000) as f64) * (Self::NATIVE_SAMPLE_RATE as f64) / 1000.0) as usize;
        let mut skipped = 0usize;
        while skipped < target_frames {
            let chunk = (target_frames - skipped).min(2048);
            self.render_native_frames(chunk)?;
            self.resample_buf.clear();
            skipped += chunk;
        }
        Ok(())
    }

    fn render_i16(&mut self, out: &mut [i16]) -> Result<(), String> {
        let out_frames = out.len() / 2;
        if out_frames == 0 {
            return Ok(());
        }

        let rate_ratio =
            (Self::NATIVE_SAMPLE_RATE as f64 / self.output_sample_rate as f64) * self.tempo;
        if (rate_ratio - 1.0).abs() < 1e-4 {
            self.resample_buf.clear();
            self.resample_phase = 0.0;
            self.render_native_frames(out_frames)?;
            for i in 0..out_frames {
                let f = self.resample_buf[i];
                out[i * 2] = f[0].round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
                out[i * 2 + 1] = f[1].round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            }
            self.resample_buf.clear();
            return Ok(());
        }

        for i in 0..out_frames {
            let base = self.resample_phase.floor() as usize;
            let needed = base + 2;
            if self.resample_buf.len() < needed {
                let pull = needed - self.resample_buf.len();
                self.render_native_frames(pull)?;
            }
            let frac = (self.resample_phase - base as f64) as f32;
            let a = self.resample_buf[base];
            let b = self.resample_buf[base + 1];
            let l = a[0] + (b[0] - a[0]) * frac;
            let r = a[1] + (b[1] - a[1]) * frac;
            out[i * 2] = l.round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            out[i * 2 + 1] = r.round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            self.resample_phase += rate_ratio;
        }

        let consume = self.resample_phase.floor() as usize;
        if consume > 0 && consume <= self.resample_buf.len() {
            self.resample_buf.drain(0..consume);
            self.resample_phase -= consume as f64;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aopsf_rejects_psf2_without_irx_without_requiring_bios() {
        // Valid PSF2 header (version 0x02) with empty reserved (no psf2.irx inside VFS)
        let mut psf2 = vec![0u8; 16];
        psf2[0..3].copy_from_slice(b"PSF");
        psf2[3] = 0x02;
        let err = match AoPsf2Decoder::open_bytes(&psf2, 44_100, "empty.psf2", |_| None) {
            Ok(_) => panic!("Expected error when psf2.irx is missing"),
            Err(e) => e,
        };
        assert!(
            err.contains("Invalid psf2.irx") || err.contains("aopsf"),
            "Unexpected error message: {err}"
        );
    }
}
