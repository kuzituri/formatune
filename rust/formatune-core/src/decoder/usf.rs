use std::alloc::{alloc_zeroed, dealloc, Layout};
use std::ffi::{c_void, CStr};
use std::ptr;

use formatune_usf_sys as sys;

use crate::decoder::{capture_triggered_wave, AudioDecoder, CHANNEL_WAVE_SAMPLES};
use crate::metadata::{DecoderSettings, TrackMetadata};
use crate::psf_common::{resolve_psf_chain, PsfContainer};

/// Nintendo 64 (USF / MINIUSF + .usflib) decoder powered by open-source `lazyusf2` (GPL-2.0).
pub struct UsfDecoder {
    state: *mut c_void,
    layout: Layout,
    main_container: PsfContainer,
    file_name: String,
    output_sample_rate: u32,
    hle_audio: bool,
    tempo: f64,
    mute_mask: u32,
    resample_buf: Vec<[f32; 2]>,
    resample_phase: f64,
    raw_scratch: Vec<i16>,
    scope_ring: [[f32; 256]; 2],
    scope_pos: usize,
    channel_waves: [[f32; CHANNEL_WAVE_SAMPLES]; 2],
}

unsafe impl Send for UsfDecoder {}

impl Drop for UsfDecoder {
    fn drop(&mut self) {
        if !self.state.is_null() {
            unsafe {
                sys::usf_shutdown(self.state);
                dealloc(self.state as *mut u8, self.layout);
            }
            self.state = ptr::null_mut();
        }
    }
}

impl UsfDecoder {
    pub fn open_bytes<F>(
        data: &[u8],
        output_sample_rate: u32,
        file_name: &str,
        fetch_lib: F,
    ) -> Result<Self, String>
    where
        F: FnMut(&str) -> Option<Vec<u8>>,
    {
        let (main_container, chain) = resolve_psf_chain(file_name, data, Some(0x21), fetch_lib)?;

        let state_size = unsafe { sys::usf_get_state_size() };
        let layout = Layout::from_size_align(state_size.max(64), 16)
            .map_err(|e| format!("USF state layout error: {e}"))?;
        let state = unsafe { alloc_zeroed(layout) as *mut c_void };
        if state.is_null() {
            return Err("Failed to allocate lazyusf2 state".to_string());
        }

        unsafe {
            sys::usf_clear(state);
        }

        // Check _enablecompare / _enablefifofull across the resolved chain
        let mut enable_compare = false;
        let mut enable_fifo_full = false;
        for c in &chain {
            if c.tag("_enablecompare").is_some() {
                enable_compare = true;
            }
            if c.tag("_enablefifofull").is_some() {
                enable_fifo_full = true;
            }
            if !c.reserved.is_empty() {
                let rc = unsafe {
                    sys::usf_upload_section(state, c.reserved.as_ptr(), c.reserved.len())
                };
                if rc < 0 {
                    unsafe {
                        sys::usf_shutdown(state);
                        dealloc(state as *mut u8, layout);
                    }
                    return Err(format!("lazyusf2 failed to upload USF section for '{file_name}'"));
                }
            }
        }

        unsafe {
            sys::usf_set_compare(state, if enable_compare { 1 } else { 0 });
            sys::usf_set_fifo_full(state, if enable_fifo_full { 1 } else { 0 });
            sys::usf_set_hle_audio(state, 1); // Fast HLE RSP audio by default on mobile
        }

        Ok(Self {
            state,
            layout,
            main_container,
            file_name: file_name.to_string(),
            output_sample_rate: output_sample_rate.clamp(22_050, 96_000),
            hle_audio: true,
            tempo: 1.0,
            mute_mask: 0,
            resample_buf: Vec::with_capacity(4096),
            resample_phase: 0.0,
            raw_scratch: Vec::with_capacity(4096),
            scope_ring: [[0.0; 256]; 2],
            scope_pos: 0,
            channel_waves: [[0.0; CHANNEL_WAVE_SAMPLES]; 2],
        })
    }

    fn record_stereo_samples(&mut self, samples: &[i16], frames: usize) {
        let mute_l = (self.mute_mask & 1) != 0;
        let mute_r = (self.mute_mask & 2) != 0;
        let step = (frames / 256).max(1);
        for i in (0..frames).step_by(step) {
            let idx = self.scope_pos & 255;
            self.scope_ring[0][idx] = if mute_l {
                0.0
            } else {
                samples[i * 2] as f32 * (1.0 / 32768.0)
            };
            self.scope_ring[1][idx] = if mute_r {
                0.0
            } else {
                samples[i * 2 + 1] as f32 * (1.0 / 32768.0)
            };
            self.scope_pos = self.scope_pos.wrapping_add(1);
        }
        let mut linear = [0.0f32; 256];
        for ch in 0..2 {
            if (self.mute_mask & (1u32 << ch)) != 0 {
                self.channel_waves[ch].fill(0.0);
                continue;
            }
            let start = self.scope_pos & 255;
            for j in 0..256 {
                linear[j] = self.scope_ring[ch][(start + j) & 255];
            }
            capture_triggered_wave(&linear, &mut self.channel_waves[ch]);
        }
    }

    fn pull_native(&mut self, frames: usize) -> Result<(), String> {
        let samples = frames * 2;
        if self.raw_scratch.len() < samples {
            self.raw_scratch.resize(samples, 0);
        }
        let err = unsafe {
            sys::usf_render_resampled(
                self.state,
                self.raw_scratch.as_mut_ptr(),
                frames,
                self.output_sample_rate as i32,
            )
        };
        if !err.is_null() {
            let msg = unsafe { CStr::from_ptr(err).to_string_lossy().into_owned() };
            return Err(format!("lazyusf2 render error: {msg}"));
        }
        for i in 0..frames {
            let mut l = self.raw_scratch[i * 2] as f32;
            let mut r = self.raw_scratch[i * 2 + 1] as f32;
            if (self.mute_mask & 1) != 0 {
                l = 0.0;
            }
            if (self.mute_mask & 2) != 0 {
                r = 0.0;
            }
            self.resample_buf.push([l, r]);
        }
        self.record_stereo_samples(&self.raw_scratch.clone(), frames);
        Ok(())
    }
}

impl AudioDecoder for UsfDecoder {
    fn format_name(&self) -> String {
        "USF".to_string()
    }

    fn track_count(&self) -> usize {
        1
    }

    fn current_track(&self) -> usize {
        0
    }

    fn start_track(&mut self, _index: usize) -> Result<(), String> {
        unsafe {
            sys::usf_restart(self.state);
        }
        self.resample_buf.clear();
        self.resample_phase = 0.0;
        self.scope_ring = [[0.0; 256]; 2];
        self.scope_pos = 0;
        self.channel_waves = [[0.0; CHANNEL_WAVE_SAMPLES]; 2];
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
            .unwrap_or("USF Track")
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
            .or_else(|| self.main_container.tag("usfby"))
            .unwrap_or("")
            .to_string();

        let length_ms = self.main_container.length_ms();
        let fade_ms = self.main_container.fade_ms();

        TrackMetadata {
            track_index: 0,
            track_count: 1,
            format: "USF".to_string(),
            system: "Nintendo 64 (lazyusf2)".to_string(),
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
        vec!["N64 Left".to_string(), "N64 Right".to_string()]
    }

    fn channel_waveforms(&self, out: &mut Vec<f32>) -> usize {
        out.clear();
        for ch in 0..2 {
            out.extend_from_slice(&self.channel_waves[ch]);
        }
        2
    }

    fn set_mute_mask(&mut self, mask: u32) {
        self.mute_mask = mask;
    }

    fn set_tempo(&mut self, tempo: f64) {
        self.tempo = tempo.clamp(0.25, 2.0);
    }

    fn set_stereo_depth(&mut self, _depth: f64) {}

    fn apply_decoder_settings(&mut self, settings: &DecoderSettings) {
        if self.hle_audio != settings.usf_hle_audio {
            self.hle_audio = settings.usf_hle_audio;
            unsafe {
                sys::usf_set_hle_audio(self.state, if self.hle_audio { 1 } else { 0 });
            }
        }
    }

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        unsafe {
            sys::usf_restart(self.state);
        }
        self.resample_buf.clear();
        self.resample_phase = 0.0;
        if ms == 0 {
            return Ok(());
        }
        let target_frames = ((ms.min(300_000) as f64) * (self.output_sample_rate as f64) / 1000.0) as usize;
        let mut remaining = target_frames;
        while remaining > 0 {
            let chunk = remaining.min(4096);
            let err = unsafe {
                sys::usf_render_resampled(
                    self.state,
                    ptr::null_mut(),
                    chunk,
                    self.output_sample_rate as i32,
                )
            };
            if !err.is_null() {
                break;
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
        let step = self.tempo;
        if (step - 1.0).abs() < 1e-6 && self.mute_mask == 0 && self.resample_buf.is_empty() {
            let err = unsafe {
                sys::usf_render_resampled(
                    self.state,
                    out.as_mut_ptr(),
                    out_frames,
                    self.output_sample_rate as i32,
                )
            };
            if !err.is_null() {
                let msg = unsafe { CStr::from_ptr(err).to_string_lossy().into_owned() };
                return Err(format!("lazyusf2 render error: {msg}"));
            }
            self.record_stereo_samples(out, out_frames);
            return Ok(());
        }

        for frame_idx in 0..out_frames {
            let needed = (self.resample_phase.floor() as usize) + 2;
            while self.resample_buf.len() < needed {
                self.pull_native(512)?;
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
