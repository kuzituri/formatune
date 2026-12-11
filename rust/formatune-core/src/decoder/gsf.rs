use std::ffi::c_void;
use std::ptr;

use formatune_gsf_sys as sys;

use crate::decoder::{capture_triggered_wave, AudioDecoder, CHANNEL_WAVE_SAMPLES};
use crate::dsp::pitch_detect::detect_midi_note_and_amp;
use crate::metadata::{DecoderSettings, TrackMetadata};
use crate::psf_common::{resolve_psf_chain, PsfContainer};

/// Game Boy Advance GSF / MINIGSF decoder (PSF version 0x22) powered by open-source `viogsf`.
pub struct GsfDecoder {
    handle: *mut c_void,
    rom_image: Vec<u8>,
    entry_point: u32,
    main_container: PsfContainer,
    file_name: String,
    sample_rate: u32,
    mute_mask: u32,
    interpolation: bool,
    declicking: bool,
    filtering: f32,
    tempo: f64,
    resample_buf: Vec<[f32; 2]>,
    resample_phase: f64,
    raw_scratch: Vec<i16>,
    channel_waves: [[f32; CHANNEL_WAVE_SAMPLES]; 6],
    channel_notes_cache: [f32; 45],
    channel_notes_count: usize,
    has_mp2k: bool,
    prev_vel: [f32; 6],
    note_gen: [u32; 6],
    scope_scratch: Vec<f32>,
}

// Safety: GsfDecoder exclusively owns its C++ GsfContext under Engine Mutex.
unsafe impl Send for GsfDecoder {}

impl Drop for GsfDecoder {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                sys::gsf_destroy(self.handle);
            }
            self.handle = ptr::null_mut();
        }
    }
}

impl GsfDecoder {
    pub fn open_bytes<F>(
        data: &[u8],
        sample_rate: u32,
        file_name: &str,
        fetch_lib: F,
    ) -> Result<Self, String>
    where
        F: FnMut(&str) -> Option<Vec<u8>>,
    {
        let (main_container, chain) = resolve_psf_chain(file_name, data, Some(0x22), fetch_lib)?;

        // Assemble GBA ROM image from GSF chain (each program starts with 12-byte GSF header:
        // entry_point: u32 LE, load_offset: u32 LE, load_size: u32 LE)
        let mut entry_point = 0x0800_0000u32;
        let mut max_end = 0usize;
        let mut chunks: Vec<(usize, &[u8])> = Vec::new();

        for container in &chain {
            let p = &container.program;
            if p.len() < 12 {
                continue;
            }
            let ep = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
            let raw_offset = u32::from_le_bytes([p[4], p[5], p[6], p[7]]);
            let load_size = u32::from_le_bytes([p[8], p[9], p[10], p[11]]) as usize;
            if ep != 0 {
                entry_point = ep;
            }
            let offset = (raw_offset & 0x01FF_FFFF) as usize;
            let avail = p.len() - 12;
            let len = load_size.min(avail);
            if len > 0 {
                let end = offset.saturating_add(len).min(32 * 1024 * 1024);
                if end > offset {
                    max_end = max_end.max(end);
                    chunks.push((offset, &p[12..12 + (end - offset)]));
                }
            }
        }

        if max_end == 0 {
            return Err("GSF file contains no valid GBA ROM program data".to_string());
        }

        // Pad to at least 256 bytes / power-of-two friendly size
        let rom_len = max_end.max(256);
        let mut rom_image = vec![0u8; rom_len];
        for (off, slice) in chunks {
            rom_image[off..off + slice.len()].copy_from_slice(slice);
        }

        let mut dec = Self {
            handle: ptr::null_mut(),
            rom_image,
            entry_point,
            main_container,
            file_name: file_name.to_string(),
            sample_rate,
            mute_mask: 0,
            interpolation: true,
            declicking: true,
            filtering: 0.5,
            tempo: 1.0,
            resample_buf: Vec::with_capacity(2048),
            resample_phase: 0.0,
            raw_scratch: Vec::new(),
            channel_waves: [[0.0; CHANNEL_WAVE_SAMPLES]; 6],
            channel_notes_cache: [-1.0; 45],
            channel_notes_count: 6,
            has_mp2k: false,
            prev_vel: [0.0; 6],
            note_gen: [0; 6],
            scope_scratch: vec![0.0; 6 * 256],
        };
        dec.reset_emulator()?;
        Ok(dec)
    }

    fn reset_emulator(&mut self) -> Result<(), String> {
        if !self.handle.is_null() {
            unsafe {
                sys::gsf_destroy(self.handle);
            }
            self.handle = ptr::null_mut();
        }
        let handle = unsafe {
            sys::gsf_create(
                self.rom_image.as_ptr(),
                self.rom_image.len() as u32,
                self.entry_point,
                self.sample_rate,
            )
        };
        if handle.is_null() {
            return Err("Failed to initialize GBA GSF emulator".to_string());
        }
        self.handle = handle;
        unsafe {
            sys::gsf_scope_reset(self.sample_rate);
            sys::gsf_set_mute_mask(self.handle, self.mute_mask);
            sys::gsf_set_options(
                self.handle,
                if self.interpolation { 1 } else { 0 },
                if self.declicking { 1 } else { 0 },
                self.filtering,
            );
        }
        self.channel_waves = [[0.0; CHANNEL_WAVE_SAMPLES]; 6];
        self.resample_buf.clear();
        self.resample_phase = 0.0;
        Ok(())
    }

    fn capture_channel_waves(&mut self) {
        unsafe {
            let mut has_mp2k_i: i32 = 0;
            let live_n = sys::gsf_get_live_notes(
                self.handle,
                self.channel_notes_cache.as_mut_ptr(),
                15,
                self.mute_mask,
                &mut has_mp2k_i,
            )
            .max(0) as usize;
            if has_mp2k_i != 0 && live_n >= 3 {
                self.has_mp2k = true;
                self.channel_notes_count = live_n.min(15);
            } else {
                // Non-MP2K driver: keep hardware PSG 0..2 from gsf_get_live_notes, fallback YIN for DirectSound A/B (slots 3..4)
                self.has_mp2k = false;
                self.channel_notes_count = 5;
                let mut ring_buf = [0.0f32; 1024];
                let sr_f = self.sample_rate as f32;
                for (slot, hw_ch) in [(3usize, 4usize), (4usize, 5usize)] {
                    if ((self.mute_mask >> hw_ch) & 1) != 0 {
                        self.channel_notes_cache[slot * 3] = -1.0;
                        self.channel_notes_cache[slot * 3 + 1] = 0.0;
                        self.channel_notes_cache[slot * 3 + 2] = 0.0;
                        self.prev_vel[hw_ch] = 0.0;
                        continue;
                    }
                    let got = sys::gsf_get_channel_ring(hw_ch as i32, ring_buf.as_mut_ptr(), 1024).max(0) as usize;
                    if got >= 64 {
                        let (midi, vel) = detect_midi_note_and_amp(&ring_buf[..got], sr_f);
                        if midi >= 12.0 && vel > 0.04 {
                            if self.prev_vel[hw_ch] < 0.04 || vel > self.prev_vel[hw_ch] * 1.45 {
                                self.note_gen[hw_ch] = (self.note_gen[hw_ch] + 1) & 0xFFFF;
                            }
                            self.channel_notes_cache[slot * 3] = midi;
                            self.channel_notes_cache[slot * 3 + 1] = vel;
                            self.channel_notes_cache[slot * 3 + 2] = (self.note_gen[hw_ch] + 1) as f32;
                        } else {
                            self.channel_notes_cache[slot * 3] = -1.0;
                            self.channel_notes_cache[slot * 3 + 1] = 0.0;
                            self.channel_notes_cache[slot * 3 + 2] = 0.0;
                        }
                        self.prev_vel[hw_ch] = vel;
                    }
                }
            }            sys::gsf_get_channel_waveforms(
                self.handle,
                self.scope_scratch.as_mut_ptr(),
                256,
            );
        }
        for ch in 0..6 {
            if (self.mute_mask & (1u32 << ch)) != 0 {
                self.channel_waves[ch].fill(0.0);
            } else {
                let slice = &self.scope_scratch[ch * 256..(ch + 1) * 256];
                capture_triggered_wave(slice, &mut self.channel_waves[ch]);
            }
        }
    }

    fn pull_native(&mut self, frames: usize) -> Result<(), String> {
        let samples = frames * 2;
        if self.raw_scratch.len() < samples {
            self.raw_scratch.resize(samples, 0);
        }
        let rc = unsafe {
            sys::gsf_render(
                self.handle,
                self.raw_scratch.as_mut_ptr(),
                samples as u32,
            )
        };
        if rc != 0 {
            return Err(format!("GSF render failed (code {rc})"));
        }
        self.capture_channel_waves();
        for i in 0..frames {
            self.resample_buf
                .push([self.raw_scratch[i * 2] as f32, self.raw_scratch[i * 2 + 1] as f32]);
        }
        Ok(())
    }
}

impl AudioDecoder for GsfDecoder {
    fn format_name(&self) -> String {
        "GSF".to_string()
    }

    fn track_count(&self) -> usize {
        1
    }

    fn current_track(&self) -> usize {
        0
    }

    fn start_track(&mut self, _index: usize) -> Result<(), String> {
        self.reset_emulator()
    }

    fn track_metadata(&self, _index: usize) -> TrackMetadata {
        let base_name = self
            .file_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&self.file_name)
            .split('.')
            .next()
            .unwrap_or("GSF Track")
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
            .or_else(|| self.main_container.tag("gsfby"))
            .unwrap_or("")
            .to_string();

        let length_ms = self.main_container.length_ms();
        let fade_ms = self.main_container.fade_ms();

        TrackMetadata {
            track_index: 0,
            track_count: 1,
            format: "GSF".to_string(),
            system: "Game Boy Advance (viogsf)".to_string(),
            game,
            song,
            author,
            copyright,
            comment,
            length_ms,
            intro_length_ms: None,
            loop_length_ms: None,
            play_length_ms: length_ms.unwrap_or(150_000),
            fade_length_ms: fade_ms,
        }
    }

    fn voice_names(&self) -> Vec<String> {
        vec![
            "Pulse 1".to_string(),
            "Pulse 2".to_string(),
            "Wave".to_string(),
            "Noise".to_string(),
            "DirectSound A".to_string(),
            "DirectSound B".to_string(),
        ]
    }

    fn channel_waveforms(&self, out: &mut Vec<f32>) -> usize {
        out.clear();
        for ch in 0..6 {
            out.extend_from_slice(&self.channel_waves[ch]);
        }
        6
    }

    fn has_direct_sequence(&self) -> bool { self.has_mp2k }

    fn channel_notes(&self, out: &mut Vec<f32>) -> usize {
        let n = self.channel_notes_count.clamp(1, 15);
        out.clear();
        out.extend_from_slice(&self.channel_notes_cache[..n * 3]);
        n
    }

    fn set_mute_mask(&mut self, mask: u32) {
        self.mute_mask = mask;
        if !self.handle.is_null() {
            unsafe {
                sys::gsf_set_mute_mask(self.handle, mask);
            }
        }
    }

    fn set_tempo(&mut self, tempo: f64) {
        self.tempo = tempo.clamp(0.25, 2.0);
    }

    fn set_stereo_depth(&mut self, _depth: f64) {}

    fn apply_decoder_settings(&mut self, settings: &DecoderSettings) {
        self.interpolation = settings.gsf_interpolation;
        self.declicking = settings.gsf_declicking;
        self.filtering = settings.gsf_filtering.clamp(0.0, 1.0);
        if !self.handle.is_null() {
            unsafe {
                sys::gsf_set_options(
                    self.handle,
                    if self.interpolation { 1 } else { 0 },
                    if self.declicking { 1 } else { 0 },
                    self.filtering,
                );
            }
        }
    }

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        self.reset_emulator()?;
        if ms == 0 {
            return Ok(());
        }
        let target_frames = ((ms.min(300_000) as f64) * (self.sample_rate as f64) / 1000.0) as usize;
        let mut skipped = 0usize;
        while skipped < target_frames {
            let chunk = (target_frames - skipped).min(2048);
            self.pull_native(chunk)?;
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
        if (self.tempo - 1.0).abs() < 1e-4 {
            self.resample_buf.clear();
            self.resample_phase = 0.0;
            let rc = unsafe {
                sys::gsf_render(self.handle, out.as_mut_ptr(), out.len() as u32)
            };
            if rc != 0 {
                return Err(format!("GSF render failed (code {rc})"));
            }
            self.capture_channel_waves();
            return Ok(());
        }

        for i in 0..out_frames {
            let base = self.resample_phase.floor() as usize;
            let needed = base + 2;
            if self.resample_buf.len() < needed {
                self.pull_native(needed - self.resample_buf.len())?;
            }
            let frac = (self.resample_phase - base as f64) as f32;
            let a = self.resample_buf[base];
            let b = self.resample_buf[base + 1];
            let l = a[0] + (b[0] - a[0]) * frac;
            let r = a[1] + (b[1] - a[1]) * frac;
            out[i * 2] = l.round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            out[i * 2 + 1] = r.round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            self.resample_phase += self.tempo;
        }

        let consume = self.resample_phase.floor() as usize;
        if consume > 0 && consume <= self.resample_buf.len() {
            self.resample_buf.drain(0..consume);
            self.resample_phase -= consume as f64;
        }
        Ok(())
    }
}
