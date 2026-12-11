use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use formatune_sexypsf_sys as sys;

use crate::decoder::{AudioDecoder, CHANNEL_WAVE_SAMPLES};
use crate::metadata::{DecoderSettings, TrackMetadata};
use crate::psf_common::{resolve_psf_chain, PsfContainer};

/// sexypsf uses process-global emulator state, so we serialize all FFI access
/// and track the active decoder instance ID to avoid stale Drop() closing a newer session.
static SEXYPSF_LOCK: Mutex<()> = Mutex::new(());
static ACTIVE_INSTANCE_ID: AtomicU64 = AtomicU64::new(0);
static NEXT_INSTANCE_ID: AtomicU64 = AtomicU64::new(1);

pub struct SexyPsfDecoder {
    instance_id: u64,
    chain: Vec<PsfContainer>,
    main_container: PsfContainer,
    file_name: String,
    output_sample_rate: u32,
    refresh_hz: u32,
    tempo: f64,
    reverb_enabled: bool,
    mute_mask: u32,
    resample_buf: Vec<[f32; 2]>,
    resample_phase: f64,
    raw_scratch: Vec<i16>,
    channel_waves: Vec<f32>,
    channel_notes_cache: Vec<f32>,
}

unsafe impl Send for SexyPsfDecoder {}

impl Drop for SexyPsfDecoder {
    fn drop(&mut self) {
        let _guard = SEXYPSF_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if ACTIVE_INSTANCE_ID.load(Ordering::SeqCst) == self.instance_id {
            unsafe {
                sys::spsf_close();
            }
            ACTIVE_INSTANCE_ID.store(0, Ordering::SeqCst);
        }
    }
}

impl SexyPsfDecoder {
    pub fn open_bytes<F>(
        data: &[u8],
        output_sample_rate: u32,
        file_name: &str,
        fetch_lib: F,
    ) -> Result<Self, String>
    where
        F: FnMut(&str) -> Option<Vec<u8>>,
    {
        let (main_container, chain) = resolve_psf_chain(file_name, data, Some(0x01), fetch_lib)?;

        let refresh_hz = main_container
            .tag("_refresh")
            .or_else(|| chain.iter().rev().find_map(|c| c.tag("_refresh")))
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|&hz| hz == 50 || hz == 60)
            .unwrap_or(60);

        let instance_id = NEXT_INSTANCE_ID.fetch_add(1, Ordering::SeqCst);

        let mut dec = Self {
            instance_id,
            chain,
            main_container,
            file_name: file_name.to_string(),
            output_sample_rate: output_sample_rate.max(8000),
            refresh_hz,
            tempo: 1.0,
            reverb_enabled: true,
            mute_mask: 0,
            resample_buf: Vec::with_capacity(4096),
            resample_phase: 0.0,
            raw_scratch: Vec::with_capacity(4096),
            channel_waves: vec![0.0; 24 * CHANNEL_WAVE_SAMPLES],
            channel_notes_cache: vec![-1.0; 24 * 3],
        };

        dec.init_emulator_state()?;
        Ok(dec)
    }

    fn init_emulator_state(&mut self) -> Result<(), String> {
        let _guard = SEXYPSF_LOCK.lock().unwrap_or_else(|e| e.into_inner());

        let ptrs: Vec<*const u8> = self.chain.iter().map(|c| c.program.as_ptr()).collect();
        let sizes: Vec<u32> = self.chain.iter().map(|c| c.program.len() as u32).collect();

        let rc = unsafe {
            sys::spsf_open_chain(
                ptrs.as_ptr(),
                sizes.as_ptr(),
                ptrs.len() as u32,
                self.refresh_hz,
            )
        };
        if rc != 0 {
            return Err(format!("sexypsf failed to load PSF1 executable (code {rc})"));
        }

        ACTIVE_INSTANCE_ID.store(self.instance_id, Ordering::SeqCst);
        unsafe {
            sys::spsf_set_reverb(if self.reverb_enabled { 1 } else { 0 });
            sys::spsf_set_mute_mask(self.mute_mask);
        }
        self.channel_waves.fill(0.0);

        self.resample_buf.clear();
        self.resample_phase = 0.0;
        Ok(())
    }

    fn render_native_frames(&mut self, frames: usize) -> Result<(), String> {
        let _guard = SEXYPSF_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if ACTIVE_INSTANCE_ID.load(Ordering::SeqCst) != self.instance_id {
            return Err("sexypsf instance was superseded".to_string());
        }
        let samples = frames * 2;
        if self.raw_scratch.len() < samples {
            self.raw_scratch.resize(samples, 0);
        }
        unsafe {
            sys::spsf_render(self.raw_scratch.as_mut_ptr(), frames as u32);
            if self.channel_notes_cache.len() != 24 * 3 { self.channel_notes_cache.resize(24 * 3, -1.0); }
            sys::spsf_get_channel_notes(self.channel_notes_cache.as_mut_ptr(), 24);
            sys::spsf_get_channel_waveforms(
                self.channel_waves.as_mut_ptr(),
                24,
                CHANNEL_WAVE_SAMPLES as i32,
            );
        }
        for i in 0..frames {
            let l = self.raw_scratch[i * 2] as f32;
            let r = self.raw_scratch[i * 2 + 1] as f32;
            self.resample_buf.push([l, r]);
        }
        Ok(())
    }
}

impl AudioDecoder for SexyPsfDecoder {
    fn format_name(&self) -> String {
        "PSF".to_string()
    }

    fn track_count(&self) -> usize {
        1
    }

    fn current_track(&self) -> usize {
        0
    }

    fn start_track(&mut self, _index: usize) -> Result<(), String> {
        self.init_emulator_state()
    }

    fn track_metadata(&self, _index: usize) -> TrackMetadata {
        let base_name = self
            .file_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&self.file_name)
            .split('.')
            .next()
            .unwrap_or("PSF Track")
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
            .unwrap_or_else(|| base_name);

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
            format: self.format_name(),
            system: "PlayStation (Built-in HLE BIOS)".to_string(),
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
        (1..=24).map(|i| format!("SPU Voice {i}")).collect()
    }

    fn channel_waveforms(&self, out: &mut Vec<f32>) -> usize {
        if self.channel_waves.len() < 24 * CHANNEL_WAVE_SAMPLES {
            return 0;
        }
        out.clear();
        out.extend_from_slice(&self.channel_waves[..24 * CHANNEL_WAVE_SAMPLES]);
        24
    }

    fn has_direct_sequence(&self) -> bool { true }

    fn channel_notes(&self, out: &mut Vec<f32>) -> usize {
        if self.channel_notes_cache.len() < 24 * 3 {
            return 0;
        }
        out.clear();
        out.extend_from_slice(&self.channel_notes_cache[..24 * 3]);
        24
    }

    fn set_mute_mask(&mut self, mask: u32) {
        self.mute_mask = mask;
        let _guard = SEXYPSF_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if ACTIVE_INSTANCE_ID.load(Ordering::SeqCst) == self.instance_id {
            unsafe {
                sys::spsf_set_mute_mask(mask);
            }
        }
    }

    fn set_tempo(&mut self, tempo: f64) {
        self.tempo = tempo.clamp(0.25, 4.0);
    }

    fn set_stereo_depth(&mut self, _depth: f64) {}

    fn set_echo_enabled(&mut self, enabled: bool) {
        self.reverb_enabled = enabled;
        let _guard = SEXYPSF_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if ACTIVE_INSTANCE_ID.load(Ordering::SeqCst) == self.instance_id {
            unsafe {
                sys::spsf_set_reverb(if enabled { 1 } else { 0 });
            }
        }
    }

    fn apply_decoder_settings(&mut self, settings: &DecoderSettings) {
        self.set_echo_enabled(settings.psf_reverb_enabled);
    }

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        self.init_emulator_state()?;
        if ms == 0 {
            return Ok(());
        }
        let target_frames = ((ms as f64 / 1000.0) * 44_100.0) as usize;
        let mut remaining = target_frames;
        let mut discard = vec![0i16; 2048 * 2];
        let _guard = SEXYPSF_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        while remaining > 0 {
            let chunk = remaining.min(2048);
            unsafe {
                sys::spsf_render(discard.as_mut_ptr(), chunk as u32);
            }
            remaining -= chunk;
        }
        Ok(())
    }

    fn render_i16(&mut self, out: &mut [i16]) -> Result<(), String> {
        let out_frames = out.len() / 2;
        if out_frames == 0 {
            return Ok(());
        }

        let native_sr = 44_100.0;
        let step = (native_sr / self.output_sample_rate as f64) * self.tempo;

        // Fast path when 1:1 rate & tempo
        if (step - 1.0).abs() < 1e-6 && self.resample_buf.is_empty() {
            let _guard = SEXYPSF_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            if ACTIVE_INSTANCE_ID.load(Ordering::SeqCst) != self.instance_id {
                out.fill(0);
                return Ok(());
            }
            unsafe {
                sys::spsf_render(out.as_mut_ptr(), out_frames as u32);
                if self.channel_notes_cache.len() != 24 * 3 { self.channel_notes_cache.resize(24 * 3, -1.0); }
            sys::spsf_get_channel_notes(self.channel_notes_cache.as_mut_ptr(), 24);
            sys::spsf_get_channel_waveforms(
                    self.channel_waves.as_mut_ptr(),
                    24,
                    CHANNEL_WAVE_SAMPLES as i32,
                );
            }
            return Ok(());
        }

        for frame_idx in 0..out_frames {
            let needed = (self.resample_phase.floor() as usize) + 2;
            while self.resample_buf.len() < needed {
                self.render_native_frames(512)?;
            }
            let idx = self.resample_phase.floor() as usize;
            let frac = (self.resample_phase - idx as f64) as f32;
            let s0 = self.resample_buf[idx];
            let s1 = self.resample_buf[idx + 1];
            let l = s0[0] + (s1[0] - s0[0]) * frac;
            let r = s0[1] + (s1[1] - s0[1]) * frac;
            out[frame_idx * 2] = l.clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            out[frame_idx * 2 + 1] = r.clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            self.resample_phase += step;
        }

        let consume = self.resample_phase.floor() as usize;
        if consume > 0 && consume <= self.resample_buf.len() {
            self.resample_buf.drain(..consume);
            self.resample_phase -= consume as f64;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use std::io::Write;

    fn pack_psf1(exe: &[u8], tags: &str) -> Vec<u8> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(exe).unwrap();
        let compressed = encoder.finish().unwrap();

        let mut psf = Vec::new();
        psf.extend_from_slice(b"PSF\x01");
        psf.extend_from_slice(&0u32.to_le_bytes()); // reserved_len
        psf.extend_from_slice(&(compressed.len() as u32).to_le_bytes()); // compressed_len
        psf.extend_from_slice(&0u32.to_le_bytes()); // crc
        psf.extend_from_slice(&compressed);
        if !tags.is_empty() {
            psf.extend_from_slice(b"[TAG]");
            psf.extend_from_slice(tags.as_bytes());
        }
        psf
    }

    #[test]
    fn sexypsf_opens_and_renders_minimal_psf1_without_external_bios() {
        // Build a minimal valid PS-X EXE: 0x800 header + 8-byte MIPS idle loop (beq $0,$0,-1; nop)
        let mut exe = vec![0u8; 0x800 + 8];
        exe[0..8].copy_from_slice(b"PS-X EXE");
        exe[0x10..0x14].copy_from_slice(&0x8001_0000u32.to_le_bytes()); // pc0
        exe[0x18..0x1C].copy_from_slice(&0x8001_0000u32.to_le_bytes()); // t_addr
        exe[0x1C..0x20].copy_from_slice(&8u32.to_le_bytes()); // t_size
        exe[0x30..0x34].copy_from_slice(&0x801F_FF00u32.to_le_bytes()); // S_addr
        // MIPS: beq $zero, $zero, -1 (0x1000FFFF), followed by nop (0x00000000)
        exe[0x800..0x804].copy_from_slice(&0x1000_FFFFu32.to_le_bytes());
        exe[0x804..0x808].copy_from_slice(&0x0000_0000u32.to_le_bytes());

        let psf = pack_psf1(&exe, "title=HLE Test\ngame=Formatune\n");

        let mut dec = SexyPsfDecoder::open_bytes(&psf, 44_100, "test.psf", |_| None)
            .expect("SexyPsfDecoder should open PSF1 without any external BIOS");
        let meta = dec.track_metadata(0);
        assert_eq!(meta.song, "HLE Test");
        assert_eq!(meta.game, "Formatune");
        assert_eq!(dec.voice_names().len(), 24);

        let mut out = vec![0i16; 512 * 2];
        dec.render_i16(&mut out)
            .expect("SexyPsfDecoder should render frames cleanly");

        let mut waves = Vec::new();
        let wave_ch = dec.channel_waveforms(&mut waves);
        assert_eq!(wave_ch, 24);
        assert_eq!(waves.len(), 24 * CHANNEL_WAVE_SAMPLES);
    }

    #[test]
    fn sexypsf_minipsf_preserves_base_lib_entry_registers() {
        // Base psflib: valid pc0/S_addr and idle loop
        let mut lib_exe = vec![0u8; 0x800 + 8];
        lib_exe[0..8].copy_from_slice(b"PS-X EXE");
        lib_exe[0x10..0x14].copy_from_slice(&0x8001_0000u32.to_le_bytes()); // pc0
        lib_exe[0x18..0x1C].copy_from_slice(&0x8001_0000u32.to_le_bytes()); // t_addr
        lib_exe[0x1C..0x20].copy_from_slice(&8u32.to_le_bytes()); // t_size
        lib_exe[0x30..0x34].copy_from_slice(&0x801F_FF00u32.to_le_bytes()); // S_addr
        lib_exe[0x800..0x804].copy_from_slice(&0x1000_FFFFu32.to_le_bytes());
        lib_exe[0x804..0x808].copy_from_slice(&0x0000_0000u32.to_le_bytes());
        let psflib = pack_psf1(&lib_exe, "_refresh=50\n");

        // Minipsf: pc0=0, gp0=0, S_addr=0, patches data at 0x8002_0000
        let mut mini_exe = vec![0u8; 0x800 + 4];
        mini_exe[0..8].copy_from_slice(b"PS-X EXE");
        mini_exe[0x18..0x1C].copy_from_slice(&0x8002_0000u32.to_le_bytes()); // t_addr
        mini_exe[0x1C..0x20].copy_from_slice(&4u32.to_le_bytes()); // t_size
        mini_exe[0x800..0x804].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        let minipsf = pack_psf1(&mini_exe, "_lib=base.psflib\ntitle=Mini Track\n");

        let mut dec = SexyPsfDecoder::open_bytes(&minipsf, 44_100, "track.minipsf", |name| {
            if name.eq_ignore_ascii_case("base.psflib") {
                Some(psflib.clone())
            } else {
                None
            }
        })
        .expect("SexyPsfDecoder should open minipsf with base _lib");
        assert_eq!(dec.refresh_hz, 50);
        assert_eq!(dec.track_metadata(0).song, "Mini Track");

        let mut out = vec![0i16; 512 * 2];
        dec.render_i16(&mut out)
            .expect("SexyPsfDecoder should render minipsf cleanly");
    }
}
