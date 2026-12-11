use std::ffi::{c_char, c_void, CStr};
use std::ptr;
use std::sync::Once;

use formatune_he_sys as sys;

use crate::decoder::{AudioDecoder, CHANNEL_WAVE_SAMPLES};
use crate::metadata::{DecoderSettings, TrackMetadata};
use crate::psf_common::{resolve_psf_chain, Psf2Vfs, PsfContainer};

static HE_INIT: Once = Once::new();

pub fn ensure_he_initialized() {
    HE_INIT.call_once(|| unsafe {
        sys::he_init();
    });
}

pub fn set_psf_bios(bytes: &[u8]) -> Result<(), String> {
    ensure_he_initialized();
    let rc = unsafe { sys::he_set_bios(bytes.as_ptr(), bytes.len() as u32) };
    if rc == 0 {
        Ok(())
    } else {
        Err(format!("Failed to load PSF BIOS image (code {rc})"))
    }
}

pub fn has_psf_bios() -> bool {
    ensure_he_initialized();
    unsafe { sys::he_has_bios() != 0 }
}

unsafe extern "C" fn psf2_vfs_read_cb(
    context: *mut c_void,
    path: *const c_char,
    offset: i32,
    buffer: *mut c_char,
    length: i32,
) -> i32 {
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

pub struct PsfDecoder {
    version: u8,
    state: *mut c_void,
    trampoline: *mut c_void,
    _vfs: Option<Box<Psf2Vfs>>,
    chain: Vec<PsfContainer>,
    main_container: PsfContainer,
    file_name: String,
    output_sample_rate: u32,
    native_sample_rate: u32,
    tempo: f64,
    mute_mask: u32,
    reverb_enabled: bool,
    /// Resample buffer for PSF2 (48kHz -> 44.1kHz)
    resample_buf: Vec<[f32; 2]>,
    resample_phase: f64,
    raw_scratch: Vec<i16>,
    channel_waves: Vec<f32>,
    channel_notes_cache: Vec<f32>,
}

// Safety: PsfDecoder owns its HE state and VFS exclusively, guarded by Engine Mutex.
unsafe impl Send for PsfDecoder {}

impl Drop for PsfDecoder {
    fn drop(&mut self) {
        if !self.state.is_null() {
            unsafe {
                if !self.trampoline.is_null() {
                    sys::he_set_readfile(self.state, None, ptr::null_mut());
                    sys::he_free_readfile_trampoline(self.trampoline);
                    self.trampoline = ptr::null_mut();
                }
                sys::he_destroy(self.state);
            }
            self.state = ptr::null_mut();
        }
    }
}

impl PsfDecoder {
    pub fn open_bytes<F>(
        data: &[u8],
        output_sample_rate: u32,
        file_name: &str,
        fetch_lib: F,
    ) -> Result<Self, String>
    where
        F: FnMut(&str) -> Option<Vec<u8>>,
    {
        ensure_he_initialized();

        if !has_psf_bios() {
            return Err(
                "PSF2 playback requires a custom BIOS (hebios.bin) — open Engine Settings (gear icon) to load it"
                    .to_string(),
            );
        }

        let (main_container, chain) = resolve_psf_chain(file_name, data, None, fetch_lib)?;
        let version = main_container.version;
        if version != 0x01 && version != 0x02 {
            return Err(format!(
                "Unsupported PSF version 0x{version:02X} (Highly Experimental supports PSF1=0x01 and PSF2=0x02)"
            ));
        }

        let native_sample_rate = if version == 0x02 { 48_000 } else { 44_100 };
        let scope_ch = if version == 0x02 { 48 } else { 24 };

        let mut dec = Self {
            version,
            state: ptr::null_mut(),
            trampoline: ptr::null_mut(),
            _vfs: None,
            chain,
            main_container,
            file_name: file_name.to_string(),
            output_sample_rate,
            native_sample_rate,
            tempo: 1.0,
            mute_mask: 0,
            reverb_enabled: true,
            resample_buf: Vec::with_capacity(2048),
            resample_phase: 0.0,
            raw_scratch: Vec::new(),
            channel_waves: vec![0.0; scope_ch * CHANNEL_WAVE_SAMPLES],
            channel_notes_cache: vec![-1.0; scope_ch * 3],
        };

        dec.init_emulator_state()?;
        Ok(dec)
    }

    fn init_emulator_state(&mut self) -> Result<(), String> {
        // Tear down existing state if restarting / seeking backwards
        if !self.state.is_null() {
            unsafe {
                if !self.trampoline.is_null() {
                    sys::he_set_readfile(self.state, None, ptr::null_mut());
                    sys::he_free_readfile_trampoline(self.trampoline);
                    self.trampoline = ptr::null_mut();
                }
                sys::he_destroy(self.state);
            }
            self.state = ptr::null_mut();
        }
        self._vfs = None;

        let state = unsafe { sys::he_create(self.version) };
        if state.is_null() {
            return Err("Failed to allocate Highly Experimental PSX state".to_string());
        }

        if self.version == 0x01 {
            for container in &self.chain {
                if !container.program.is_empty() {
                    let rc = unsafe {
                        sys::he_upload_psxexe(
                            state,
                            container.program.as_ptr(),
                            container.program.len() as u32,
                        )
                    };
                    if rc != 0 {
                        unsafe { sys::he_destroy(state) };
                        return Err(format!("PSF1 psx_upload_psxexe failed (code {rc})"));
                    }
                }
            }
        } else {
            let mut vfs = Box::new(Psf2Vfs::new());
            for container in &self.chain {
                vfs.add_reserved_section(&container.reserved)?;
            }
            let vfs_ptr = (&mut *vfs) as *mut Psf2Vfs as *mut c_void;
            let tr = unsafe { sys::he_set_readfile(state, Some(psf2_vfs_read_cb), vfs_ptr) };
            self.trampoline = tr;
            self._vfs = Some(vfs);
        }

        if let Some(hz) = self.main_container.refresh_hz() {
            unsafe { sys::he_set_refresh(state, hz) };
        }

        self.state = state;
        self.apply_he_settings();
        self.resample_buf.clear();
        self.resample_phase = 0.0;
        Ok(())
    }

    fn apply_he_settings(&mut self) {
        if self.state.is_null() {
            return;
        }
        let cps = (768.0 * self.tempo.clamp(0.25, 4.0)).round() as u32;
        unsafe {
            sys::he_set_cycles_per_sample(self.state, cps.max(192));
            sys::he_set_reverb(self.state, if self.reverb_enabled { 1 } else { 0 });
            for ch in 0..24u8 {
                let muted = ((self.mute_mask >> ch) & 1) != 0;
                sys::he_set_voice_mute(self.state, ch, if muted { 1 } else { 0 });
            }
        }
    }

    fn render_native_frames(&mut self, frames: usize) -> Result<(), String> {
        if self.state.is_null() {
            return Err("PSF emulator state not initialized".to_string());
        }
        let needed_samples = frames * 2;
        if self.raw_scratch.len() < needed_samples {
            self.raw_scratch.resize(needed_samples, 0);
        }
        self.raw_scratch[..needed_samples].fill(0);

        let mut remaining = frames as u32;
        let mut produced = 0usize;
        let mut safety_iters = 0usize;

        while remaining > 0 && safety_iters < 64 {
            safety_iters += 1;
            let mut req = remaining;
            let rc = unsafe {
                sys::he_execute(
                    self.state,
                    0x7FFF_FFFF,
                    self.raw_scratch.as_mut_ptr().add(produced * 2),
                    &mut req,
                )
            };
            if rc <= -2 {
                return Err(format!("Highly Experimental execution error ({rc})"));
            }
            produced += req as usize;
            remaining = remaining.saturating_sub(req);
            if rc == -1 || req == 0 {
                break;
            }
        }

        for i in 0..frames {
            let l = self.raw_scratch[i * 2] as f32;
            let r = self.raw_scratch[i * 2 + 1] as f32;
            self.resample_buf.push([l, r]);
        }
        let scope_ch = if self.version == 0x02 { 48 } else { 24 };
        if self.channel_waves.len() < scope_ch * CHANNEL_WAVE_SAMPLES {
            self.channel_waves.resize(scope_ch * CHANNEL_WAVE_SAMPLES, 0.0);
        }
        let note_ch = scope_ch.min(32);
        if self.channel_notes_cache.len() < note_ch * 3 {
            self.channel_notes_cache.resize(note_ch * 3, -1.0);
        }
        unsafe {
            sys::he_get_channel_notes(
                self.state,
                self.channel_notes_cache.as_mut_ptr(),
                note_ch as i32,
                self.native_sample_rate as f32,
                self.mute_mask,
            );
            sys::he_get_channel_waveforms(
                self.state,
                self.channel_waves.as_mut_ptr(),
                scope_ch as i32,
                CHANNEL_WAVE_SAMPLES as i32,
            );
        }
        Ok(())
    }

    pub fn set_reverb(&mut self, enabled: bool) {
        self.reverb_enabled = enabled;
        if !self.state.is_null() {
            unsafe {
                sys::he_set_reverb(self.state, if enabled { 1 } else { 0 });
            }
        }
    }
}

impl AudioDecoder for PsfDecoder {
    fn format_name(&self) -> String {
        if self.version == 0x02 {
            "PSF2".to_string()
        } else {
            "PSF".to_string()
        }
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
            system: if self.version == 0x02 {
                "PlayStation 2 (SPU2 / HE)".to_string()
            } else {
                "PlayStation (SPU / HE)".to_string()
            },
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
        if self.version == 0x02 {
            let mut names = Vec::with_capacity(48);
            for core in 0..2 {
                for ch in 1..=24 {
                    names.push(format!("Core {core} Ch {ch}"));
                }
            }
            names
        } else {
            (1..=24).map(|i| format!("SPU Voice {i}")).collect()
        }
    }

    fn channel_waveforms(&self, out: &mut Vec<f32>) -> usize {
        let scope_ch = if self.version == 0x02 { 48 } else { 24 };
        if self.channel_waves.len() < scope_ch * CHANNEL_WAVE_SAMPLES {
            return 0;
        }
        out.clear();
        out.extend_from_slice(&self.channel_waves[..scope_ch * CHANNEL_WAVE_SAMPLES]);
        scope_ch
    }

    fn has_direct_sequence(&self) -> bool { true }

    fn channel_notes(&self, out: &mut Vec<f32>) -> usize {
        let note_ch = if self.version == 0x02 { 32 } else { 24 };
        if self.channel_notes_cache.len() < note_ch * 3 {
            return 0;
        }
        out.clear();
        out.extend_from_slice(&self.channel_notes_cache[..note_ch * 3]);
        note_ch
    }

    fn set_mute_mask(&mut self, mask: u32) {
        self.mute_mask = mask;
        if !self.state.is_null() {
            unsafe {
                for ch in 0..24u8 {
                    let muted = ((mask >> ch) & 1) != 0;
                    sys::he_set_voice_mute(self.state, ch, if muted { 1 } else { 0 });
                }
            }
        }
    }

    fn supports_independent_tempo(&self) -> bool { true }

    fn set_tempo(&mut self, tempo: f64) {
        self.tempo = tempo.clamp(0.25, 4.0);
        if !self.state.is_null() {
            let cps = (768.0 * self.tempo).round() as u32;
            unsafe {
                sys::he_set_cycles_per_sample(self.state, cps.max(192));
            }
        }
    }

    fn set_stereo_depth(&mut self, _depth: f64) {}

    fn set_echo_enabled(&mut self, enabled: bool) {
        self.set_reverb(enabled);
    }

    fn apply_decoder_settings(&mut self, settings: &DecoderSettings) {
        self.set_reverb(settings.psf_reverb_enabled);
    }

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        self.init_emulator_state()?;
        if ms == 0 {
            return Ok(());
        }
        // Fast-forward silently in chunks (capped to 5 min to prevent UI freeze)
        let target_frames = ((ms.min(300_000) as f64) * (self.native_sample_rate as f64) / 1000.0) as usize;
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

        let rate_ratio = self.native_sample_rate as f64 / self.output_sample_rate as f64;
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

        // PSF2 48kHz -> 44.1kHz linear resampler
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
