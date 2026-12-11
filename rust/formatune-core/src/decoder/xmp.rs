use std::ffi::{c_char, c_int, c_long, c_void};
use std::mem::MaybeUninit;
use std::ptr;

use formatune_xmp_sys as sys;

use crate::decoder::{AudioDecoder, CHANNEL_WAVE_SAMPLES, MAX_SCOPE_CHANNELS};
use crate::metadata::{DecoderSettings, TrackMetadata};

/// Tracker module decoder powered by open-source `libxmp` (MOD, XM, S3M, IT, MED, STM, MTM, ULT, 669, FAR, etc.).
pub struct XmpDecoder {
    ctx: sys::xmp_context,
    sample_rate: u32,
    file_name: String,
    format_badge: String,
    channels: usize,
    track_count: usize,
    current_track: usize,
    module_name: String,
    module_type: String,
    bpm: i32,
    patterns: i32,
    mute_mask: u32,
    channel_waves: Vec<f32>,
    channel_notes_cache: Vec<f32>,
}

// Safety: xmp_context is exclusively owned and only mutated via &mut self under Engine Mutex.
unsafe impl Send for XmpDecoder {}

impl Drop for XmpDecoder {
    fn drop(&mut self) {
        if !self.ctx.is_null() {
            unsafe {
                sys::xmp_end_player(self.ctx);
                sys::xmp_release_module(self.ctx);
                sys::xmp_free_context(self.ctx);
            }
            self.ctx = ptr::null_mut();
        }
    }
}

impl XmpDecoder {
    pub fn open_bytes(data: &[u8], sample_rate: u32, file_name: &str) -> Result<Self, String> {
        if data.len() < 32 {
            return Err("File too small to be a tracker module".to_string());
        }
        let ctx = unsafe { sys::xmp_create_context() };
        if ctx.is_null() {
            return Err("xmp_create_context failed".to_string());
        }

        let rc = unsafe {
            sys::xmp_load_module_from_memory(
                ctx,
                data.as_ptr() as *const c_void,
                data.len() as c_long,
            )
        };
        if rc != 0 {
            unsafe { sys::xmp_free_context(ctx) };
            return Err(format!("libxmp could not load '{}' (code {rc})", file_name));
        }

        let start_rc = unsafe { sys::xmp_start_player(ctx, sample_rate as c_int, 0) };
        if start_rc != 0 {
            unsafe {
                sys::xmp_release_module(ctx);
                sys::xmp_free_context(ctx);
            }
            return Err(format!("xmp_start_player failed (code {start_rc})"));
        }

        unsafe {
            sys::xmp_set_player(ctx, sys::XMP_PLAYER_INTERP, sys::XMP_INTERP_SPLINE);
            sys::xmp_set_player(ctx, sys::XMP_PLAYER_DSP, sys::XMP_DSP_LOWPASS);
            sys::xmp_set_player(ctx, sys::XMP_PLAYER_MIX, 70);
        }

        let mut summary = MaybeUninit::<sys::xmp_summary_t>::zeroed();
        let sum_rc = unsafe { sys::xmp_bridge_get_summary(ctx, 0, summary.as_mut_ptr()) };
        if sum_rc != 0 {
            unsafe {
                sys::xmp_end_player(ctx);
                sys::xmp_release_module(ctx);
                sys::xmp_free_context(ctx);
            }
            return Err("xmp_bridge_get_summary failed".to_string());
        }
        let s = unsafe { summary.assume_init() };

        let module_name = cchar_array_to_string(&s.name);
        let module_type = cchar_array_to_string(&s.kind);
        let format_badge = file_name
            .rsplit('.')
            .next()
            .unwrap_or("MOD")
            .to_ascii_uppercase();

        let channels = s.channels.clamp(1, MAX_SCOPE_CHANNELS as i32) as usize;
        Ok(Self {
            ctx,
            sample_rate,
            file_name: file_name.to_string(),
            format_badge,
            channels,
            track_count: s.num_sequences.max(1) as usize,
            current_track: 0,
            module_name,
            module_type,
            bpm: s.bpm,
            patterns: s.patterns,
            mute_mask: 0,
            channel_waves: vec![0.0; channels * CHANNEL_WAVE_SAMPLES],
            channel_notes_cache: vec![-1.0; channels * 3],
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
}

impl AudioDecoder for XmpDecoder {
    fn format_name(&self) -> String {
        self.format_badge.clone()
    }

    fn track_count(&self) -> usize {
        self.track_count
    }

    fn current_track(&self) -> usize {
        self.current_track
    }

    fn start_track(&mut self, index: usize) -> Result<(), String> {
        let idx = index.min(self.track_count.saturating_sub(1));
        let entry = unsafe { sys::xmp_bridge_get_seq_entry(self.ctx, idx as c_int) };
        unsafe {
            sys::xmp_restart_module(self.ctx);
            if entry > 0 {
                sys::xmp_set_position(self.ctx, entry);
            }
        }
        self.current_track = idx;
        Ok(())
    }

    fn track_metadata(&self, index: usize) -> TrackMetadata {
        let idx = index.min(self.track_count.saturating_sub(1));
        let mut summary = MaybeUninit::<sys::xmp_summary_t>::zeroed();
        let dur_ms = if unsafe { sys::xmp_bridge_get_summary(self.ctx, idx as c_int, summary.as_mut_ptr()) } == 0 {
            let s = unsafe { summary.assume_init() };
            if s.total_time_ms > 0 {
                Some(s.total_time_ms as u64)
            } else {
                None
            }
        } else {
            None
        };

        let base_name = self
            .file_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&self.file_name)
            .split('.')
            .next()
            .unwrap_or("Module")
            .to_string();

        let song = if !self.module_name.is_empty() {
            if self.track_count > 1 {
                format!("{} — Seq {}", self.module_name, idx + 1)
            } else {
                self.module_name.clone()
            }
        } else if self.track_count > 1 {
            format!("{base_name} — Seq {}", idx + 1)
        } else {
            base_name.clone()
        };

        TrackMetadata {
            track_index: idx,
            track_count: self.track_count,
            format: self.format_badge.clone(),
            system: if self.module_type.is_empty() {
                "Tracker Module (libxmp)".to_string()
            } else {
                self.module_type.clone()
            },
            game: base_name,
            song,
            author: String::new(),
            copyright: String::new(),
            comment: format!(
                "{} ch • {} patterns • {} BPM",
                self.channels, self.patterns, self.bpm
            ),
            length_ms: dur_ms,
            intro_length_ms: None,
            loop_length_ms: None,
            play_length_ms: dur_ms.unwrap_or(150_000),
            fade_length_ms: Some(6_000),
        }
    }

    fn voice_names(&self) -> Vec<String> {
        (1..=self.channels).map(|i| format!("Track {i}")).collect()
    }

    fn channel_waveforms(&self, out: &mut Vec<f32>) -> usize {
        let ch = self.channels.min(MAX_SCOPE_CHANNELS);
        if ch == 0 || self.channel_waves.len() < ch * CHANNEL_WAVE_SAMPLES {
            return 0;
        }
        out.clear();
        out.extend_from_slice(&self.channel_waves[..ch * CHANNEL_WAVE_SAMPLES]);
        ch
    }

    fn has_direct_sequence(&self) -> bool { true }

    fn channel_notes(&self, out: &mut Vec<f32>) -> usize {
        let ch = self.channels.min(MAX_SCOPE_CHANNELS);
        if ch == 0 || self.channel_notes_cache.len() < ch * 3 {
            return 0;
        }
        out.clear();
        out.extend_from_slice(&self.channel_notes_cache[..ch * 3]);
        ch
    }

    fn set_mute_mask(&mut self, mask: u32) {
        self.mute_mask = mask;
        for ch in 0..self.channels.min(32) {
            let muted = ((mask >> ch) & 1) != 0;
            unsafe {
                sys::xmp_channel_mute(self.ctx, ch as c_int, if muted { 1 } else { 0 });
            }
        }
    }

    fn supports_independent_tempo(&self) -> bool { true }

    fn set_tempo(&mut self, tempo: f64) {
        // libxmp tempo_factor: 1.0 = normal, 0.5 = 2x faster, 2.0 = 0.5x slower
        let factor = (1.0 / tempo.clamp(0.25, 4.0)).clamp(0.25, 4.0);
        unsafe {
            sys::xmp_set_tempo_factor(self.ctx, factor);
        }
    }

    fn set_stereo_depth(&mut self, depth: f64) {
        let mix = (depth.clamp(0.0, 1.0) * 100.0).round() as c_int;
        unsafe {
            sys::xmp_set_player(self.ctx, sys::XMP_PLAYER_MIX, mix);
        }
    }

    fn apply_decoder_settings(&mut self, settings: &DecoderSettings) {
        let interp = match settings.xmp_interp {
            0 => sys::XMP_INTERP_NEAREST,
            1 => sys::XMP_INTERP_LINEAR,
            _ => sys::XMP_INTERP_SPLINE,
        };
        let dsp = if settings.xmp_dsp_lowpass {
            sys::XMP_DSP_LOWPASS
        } else {
            0
        };
        let mix = settings.xmp_stereo_mix.min(100) as c_int;
        unsafe {
            sys::xmp_set_player(self.ctx, sys::XMP_PLAYER_INTERP, interp);
            sys::xmp_set_player(self.ctx, sys::XMP_PLAYER_DSP, dsp);
            sys::xmp_set_player(self.ctx, sys::XMP_PLAYER_MIX, mix);
        }
    }

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        let clamped = ms.min(i32::MAX as u64) as c_int;
        let rc = unsafe { sys::xmp_seek_time(self.ctx, clamped) };
        if rc < 0 {
            Err(format!("xmp_seek_time failed (code {rc})"))
        } else {
            Ok(())
        }
    }

    fn render_i16(&mut self, out: &mut [i16]) -> Result<(), String> {
        let bytes = (out.len() * std::mem::size_of::<i16>()) as c_int;
        // loop_count = 0 => loop forever so LoopFadeController governs finite/infinite loops & fade
        let rc = unsafe {
            sys::xmp_play_buffer(self.ctx, out.as_mut_ptr() as *mut c_void, bytes, 0)
        };
        if rc < 0 {
            Err(format!("xmp_play_buffer error (code {rc})"))
        } else {
            let ch = self.channels.min(MAX_SCOPE_CHANNELS);
            if ch > 0 {
                let needed = ch * CHANNEL_WAVE_SAMPLES;
                if self.channel_waves.len() != needed {
                    self.channel_waves.resize(needed, 0.0);
                }
                let got = unsafe {
                    sys::xmp_bridge_get_channel_waveforms(
                        self.ctx,
                        self.channel_waves.as_mut_ptr(),
                        ch as c_int,
                        CHANNEL_WAVE_SAMPLES as c_int,
                    )
                }
                .max(0) as usize;
                if self.channel_notes_cache.len() != ch * 3 {
                    self.channel_notes_cache.resize(ch * 3, -1.0);
                }
                let note_got = unsafe {
                    sys::xmp_bridge_get_channel_notes(self.ctx, self.channel_notes_cache.as_mut_ptr(), ch as c_int)
                }.max(0) as usize;
                for c in 0..note_got.min(ch) {
                    if c < 32 && ((self.mute_mask >> c) & 1) != 0 {
                        self.channel_notes_cache[c * 3] = -1.0;
                        self.channel_notes_cache[c * 3 + 1] = 0.0;
                        self.channel_notes_cache[c * 3 + 2] = 0.0;
                    }
                }
                for c in 0..got.min(ch) {
                    if ((self.mute_mask >> c) & 1) != 0 {
                        let start = c * CHANNEL_WAVE_SAMPLES;
                        self.channel_waves[start..start + CHANNEL_WAVE_SAMPLES].fill(0.0);
                    }
                }
            }
            Ok(())
        }
    }
}

fn cchar_array_to_string(arr: &[c_char]) -> String {
    let bytes: Vec<u8> = arr
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Synthesizes a valid 4-channel ProTracker M.K. MOD file in memory
    /// to test libxmp loading, playback, and per-channel muting.
    fn build_minimal_protracker_mod() -> Vec<u8> {
        let mut mod_data = vec![0u8; 1084 + 1024 + 64];
        // Song title (20 bytes)
        let title = b"Formatune MOD Test";
        mod_data[0..title.len()].copy_from_slice(title);

        // Sample 1 header at offset 20 (30 bytes):
        // len = 32 words (64 bytes), finetune=0, vol=64, loop_start=0, loop_len=32 words
        let s1 = 20;
        mod_data[s1..s1 + 8].copy_from_slice(b"Square01");
        mod_data[s1 + 22..s1 + 24].copy_from_slice(&32u16.to_be_bytes());
        mod_data[s1 + 24] = 0;  // finetune
        mod_data[s1 + 25] = 64; // volume
        mod_data[s1 + 26..s1 + 28].copy_from_slice(&0u16.to_be_bytes());
        mod_data[s1 + 28..s1 + 30].copy_from_slice(&32u16.to_be_bytes());

        // Song length = 1 pattern, restart = 127, order[0] = 0
        mod_data[950] = 1;
        mod_data[951] = 127;
        mod_data[952] = 0;

        // "M.K." magic at offset 1080
        mod_data[1080..1084].copy_from_slice(b"M.K.");

        // Pattern 0 at offset 1084: 64 rows x 4 channels x 4 bytes
        // Row 0, Ch 0: note C-3 (period 214 = 0x0D6), sample 1
        let p0 = 1084;
        mod_data[p0] = 0x00;
        mod_data[p0 + 1] = 0xD6;
        mod_data[p0 + 2] = 0x10;
        mod_data[p0 + 3] = 0x00;

        // Sample 1 PCM (64 signed bytes) at offset 1084 + 1024 = 2108
        let smp_off = 2108;
        for i in 0..64 {
            mod_data[smp_off + i] = if i < 32 { 90u8 } else { (-90i8) as u8 };
        }
        mod_data
    }

    #[test]
    fn libxmp_decodes_mod_and_mutes_channels() {
        let data = build_minimal_protracker_mod();
        let mut dec = XmpDecoder::open_bytes(&data, 44_100, "test_track.mod").unwrap();
        assert_eq!(dec.voice_names().len(), 4);
        assert_eq!(dec.track_metadata(0).song, "Formatune MOD Test");

        let mut pcm = vec![0i16; 2048];
        dec.render_i16(&mut pcm).unwrap();
        assert!(pcm.iter().any(|&s| s.abs() > 500), "MOD should produce audible PCM");

        dec.set_mute_mask(0b1111);
        let mut settle = vec![0i16; 4096];
        dec.render_i16(&mut settle).unwrap();
        let mut silent = vec![0i16; 2048];
        dec.render_i16(&mut silent).unwrap();
        assert!(silent.iter().all(|&s| s == 0), "All muted MOD channels should be silent");
    }
}
