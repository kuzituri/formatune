use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;

use formatune_openmpt_sys as sys;

use crate::decoder::{AudioDecoder, CHANNEL_WAVE_SAMPLES, MAX_SCOPE_CHANNELS};
use crate::metadata::{DecoderSettings, TrackMetadata};

/// OpenMPT decoder powered by `libopenmpt` (BSD-3-Clause), adding native `.mptm`
/// playback (OpenMPT extensions, Ogg/MP3/FLAC/compressed samples, subsongs, interactive mute/tempo)
/// and fallback support for modern `.it`/`.xm`/`.s3m`/`.mod` modules.
pub struct OpenMptDecoder {
    handle: *mut c_void,
    file_name: String,
    sample_rate: u32,
    format_badge: String,
    track_count: usize,
    current_track: usize,
    channels: usize,
    title: String,
    artist: String,
    type_long: String,
    tracker: String,
    voice_names: Vec<String>,
    duration_ms: Option<u64>,
    mute_mask: u32,
    channel_vu_scratch: Vec<f32>,
    channel_phases: Vec<f32>,
    channel_waves: Vec<f32>,
    channel_note_scratch: Vec<f32>,
    channel_notes_cache: Vec<f32>,
}

unsafe impl Send for OpenMptDecoder {}

impl Drop for OpenMptDecoder {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                sys::fm_openmpt_close(self.handle);
            }
            self.handle = ptr::null_mut();
        }
    }
}

fn cchar_buf_to_string(buf: &[c_char]) -> String {
    unsafe { CStr::from_ptr(buf.as_ptr()).to_string_lossy().trim().to_string() }
}

fn query_metadata(handle: *mut c_void, key: &str) -> String {
    let Ok(c_key) = CString::new(key) else {
        return String::new();
    };
    let mut buf = [0 as c_char; 256];
    unsafe {
        sys::fm_openmpt_metadata(handle, c_key.as_ptr(), buf.as_mut_ptr(), buf.len());
    }
    cchar_buf_to_string(&buf)
}

impl OpenMptDecoder {
    pub fn open_bytes(data: &[u8], sample_rate: u32, file_name: &str) -> Result<Self, String> {
        if data.len() < 16 {
            return Err("File too small to be an OpenMPT module".to_string());
        }

        let mut err_buf = [0 as c_char; 256];
        let handle = unsafe {
            sys::fm_openmpt_open(
                data.as_ptr(),
                data.len(),
                err_buf.as_mut_ptr(),
                err_buf.len(),
            )
        };
        if handle.is_null() {
            let reason = cchar_buf_to_string(&err_buf);
            if reason.is_empty() {
                return Err(format!("libopenmpt failed to open '{}'", file_name));
            }
            return Err(format!("libopenmpt failed to open '{}': {}", file_name, reason));
        }

        let sr = sample_rate.clamp(8_000, 192_000);
        let track_count = unsafe { sys::fm_openmpt_num_subsongs(handle).max(1) as usize };
        if track_count > 1 {
            unsafe {
                sys::fm_openmpt_select_subsong(handle, 0);
            }
        }

        let channels = unsafe { sys::fm_openmpt_num_channels(handle).clamp(1, 32) as usize };
        let mut voice_names = Vec::with_capacity(channels);
        let mut name_buf = [0 as c_char; 128];
        for ch in 0..channels {
            name_buf.fill(0);
            unsafe {
                sys::fm_openmpt_channel_name(handle, ch as i32, name_buf.as_mut_ptr(), name_buf.len());
            }
            let ch_name = cchar_buf_to_string(&name_buf);
            if ch_name.is_empty() {
                voice_names.push(format!("Track {}", ch + 1));
            } else {
                voice_names.push(format!("{} (Ch {})", ch_name, ch + 1));
            }
        }

        let dur = unsafe { sys::fm_openmpt_duration_ms(handle) };
        let duration_ms = if dur > 0 { Some(dur) } else { None };

        let title = query_metadata(handle, "title");
        let artist = query_metadata(handle, "artist");
        let type_long = query_metadata(handle, "type_long");
        let tracker = query_metadata(handle, "tracker");

        let ext_badge = file_name
            .rsplit('.')
            .next()
            .unwrap_or("MPTM")
            .to_ascii_uppercase();
        let format_badge = if ext_badge.is_empty() || ext_badge.len() > 8 {
            "MPTM".to_string()
        } else {
            ext_badge
        };

        let scope_ch = channels.min(MAX_SCOPE_CHANNELS);
        Ok(Self {
            handle,
            file_name: file_name.to_string(),
            sample_rate: sr,
            format_badge,
            track_count,
            current_track: 0,
            channels,
            title,
            artist,
            type_long,
            tracker,
            voice_names,
            duration_ms,
            mute_mask: 0,
            channel_vu_scratch: vec![0.0; scope_ch],
            channel_phases: vec![0.0; scope_ch],
            channel_waves: vec![0.0; scope_ch * CHANNEL_WAVE_SAMPLES],
            channel_note_scratch: vec![0.0; scope_ch * 3],
            channel_notes_cache: vec![-1.0; scope_ch * 3],
        })
    }
}

impl AudioDecoder for OpenMptDecoder {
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
        unsafe {
            sys::fm_openmpt_select_subsong(self.handle, idx as i32);
            sys::fm_openmpt_set_mute_mask(self.handle, self.mute_mask);
        }
        let dur = unsafe { sys::fm_openmpt_duration_ms(self.handle) };
        self.duration_ms = if dur > 0 { Some(dur) } else { None };
        self.current_track = idx;
        Ok(())
    }

    fn track_metadata(&self, index: usize) -> TrackMetadata {
        let idx = index.min(self.track_count.saturating_sub(1));
        let base_name = self
            .file_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&self.file_name)
            .split('.')
            .next()
            .unwrap_or("Module")
            .to_string();

        let mut subsong_buf = [0 as c_char; 128];
        if self.track_count > 1 {
            unsafe {
                sys::fm_openmpt_subsong_name(
                    self.handle,
                    idx as i32,
                    subsong_buf.as_mut_ptr(),
                    subsong_buf.len(),
                );
            }
        }
        let subsong_name = cchar_buf_to_string(&subsong_buf);

        let song = if !subsong_name.is_empty() {
            subsong_name
        } else if !self.title.is_empty() {
            if self.track_count > 1 {
                format!("{} — Subsong {}", self.title, idx + 1)
            } else {
                self.title.clone()
            }
        } else if self.track_count > 1 {
            format!("{base_name} — Subsong {}", idx + 1)
        } else {
            base_name.clone()
        };

        let system = if !self.type_long.is_empty() {
            self.type_long.clone()
        } else {
            "OpenMPT Module (libopenmpt)".to_string()
        };

        let comment = if !self.tracker.is_empty() {
            format!("{} ch • {}", self.channels, self.tracker)
        } else {
            format!("{} ch • libopenmpt", self.channels)
        };

        TrackMetadata {
            track_index: idx,
            track_count: self.track_count,
            format: self.format_badge.clone(),
            system,
            game: base_name,
            song,
            author: self.artist.clone(),
            copyright: String::new(),
            comment,
            length_ms: self.duration_ms,
            intro_length_ms: None,
            loop_length_ms: None,
            play_length_ms: self.duration_ms.unwrap_or(150_000),
            fade_length_ms: Some(6_000),
        }
    }

    fn voice_names(&self) -> Vec<String> {
        self.voice_names.clone()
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
        unsafe {
            sys::fm_openmpt_set_mute_mask(self.handle, mask);
        }
    }

    fn supports_independent_tempo(&self) -> bool { true }

    fn set_tempo(&mut self, tempo: f64) {
        unsafe {
            sys::fm_openmpt_set_tempo(self.handle, tempo);
        }
    }

    fn set_stereo_depth(&mut self, depth: f64) {
        let percent = (depth.clamp(0.0, 2.0) * 100.0).round() as i32;
        unsafe {
            sys::fm_openmpt_set_stereo_separation(self.handle, percent);
        }
    }

    fn apply_decoder_settings(&mut self, settings: &DecoderSettings) {
        let taps = match settings.xmp_interp {
            0 => 1, // zero-order hold
            1 => 2, // linear
            _ => 8, // windowed sinc 8 taps
        };
        let percent = (settings.xmp_stereo_mix.min(200)) as i32;
        unsafe {
            sys::fm_openmpt_set_interp(self.handle, taps);
            sys::fm_openmpt_set_stereo_separation(self.handle, percent);
        }
    }

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        let rc = unsafe { sys::fm_openmpt_seek_ms(self.handle, ms) };
        if rc < 0 {
            Err(format!("fm_openmpt_seek_ms failed (code {rc})"))
        } else {
            Ok(())
        }
    }

    fn render_i16(&mut self, out: &mut [i16]) -> Result<(), String> {
        let frames = out.len() / 2;
        if frames == 0 {
            return Ok(());
        }
        out.fill(0);
        let sub_blocks = 4usize;
        let step_frames = (frames / sub_blocks).max(1);
        let scope_ch = self.channels.min(MAX_SCOPE_CHANNELS);
        if self.channel_vu_scratch.len() < scope_ch {
            self.channel_vu_scratch.resize(scope_ch, 0.0);
        }
        if self.channel_phases.len() < scope_ch {
            self.channel_phases.resize(scope_ch, 0.0);
        }
        let needed = scope_ch * CHANNEL_WAVE_SAMPLES;
        if self.channel_waves.len() != needed {
            self.channel_waves.resize(needed, 0.0);
        }

        let mut offset = 0usize;
        while offset < frames {
            let chunk = (frames - offset).min(step_frames);
            unsafe {
                sys::fm_openmpt_render_i16(
                    self.handle,
                    self.sample_rate as i32,
                    out[offset * 2..].as_mut_ptr(),
                    chunk,
                );
            }
            if scope_ch > 0 {
                if self.channel_note_scratch.len() != scope_ch * 3 {
                    self.channel_note_scratch.resize(scope_ch * 3, 0.0);
                }
                if self.channel_notes_cache.len() != scope_ch * 3 {
                    self.channel_notes_cache.resize(scope_ch * 3, -1.0);
                }
                let note_n = unsafe {
                    sys::fm_openmpt_get_channel_notes(self.handle, self.channel_note_scratch.as_mut_ptr(), scope_ch as i32)
                }.max(0) as usize;
                for ch in 0..note_n.min(scope_ch) {
                    if ch < 32 && ((self.mute_mask >> ch) & 1) != 0 {
                        self.channel_notes_cache[ch * 3] = -1.0;
                        self.channel_notes_cache[ch * 3 + 1] = 0.0;
                        self.channel_notes_cache[ch * 3 + 2] = 0.0;
                        continue;
                    }
                    let raw_m = self.channel_note_scratch[ch * 3];
                    let raw_v = self.channel_note_scratch[ch * 3 + 1];
                    let raw_id = self.channel_note_scratch[ch * 3 + 2];
                    if raw_m >= 12.0 {
                        self.channel_notes_cache[ch * 3] = raw_m;
                        self.channel_notes_cache[ch * 3 + 1] = raw_v;
                        self.channel_notes_cache[ch * 3 + 2] = raw_id;
                    } else if raw_m < -1.5 || raw_v < 0.03 {
                        self.channel_notes_cache[ch * 3] = -1.0;
                        self.channel_notes_cache[ch * 3 + 1] = 0.0;
                        self.channel_notes_cache[ch * 3 + 2] = 0.0;
                    } else if self.channel_notes_cache[ch * 3] >= 12.0 {
                        self.channel_notes_cache[ch * 3 + 1] = raw_v;
                    }
                }
                unsafe {
                    sys::fm_openmpt_get_channel_vu(
                        self.handle,
                        self.channel_vu_scratch.as_mut_ptr(),
                        scope_ch as i32,
                    );
                }
                for ch in 0..scope_ch {
                    let row = &mut self.channel_waves[ch * CHANNEL_WAVE_SAMPLES..(ch + 1) * CHANNEL_WAVE_SAMPLES];
                    let muted = ((self.mute_mask >> ch) & 1) != 0;
                    let vu = if muted {
                        0.0
                    } else {
                        self.channel_vu_scratch[ch].clamp(0.0, 1.5)
                    };
                    if vu < 0.005 {
                        row.fill(0.0);
                    } else {
                        let cycles = 2.0 + (ch % 4) as f32 * 0.45;
                        let phase = self.channel_phases[ch];
                        for (i, slot) in row.iter_mut().enumerate() {
                            let t = phase + (i as f32 / CHANNEL_WAVE_SAMPLES as f32) * std::f32::consts::TAU * cycles;
                            let w = 0.78 * t.sin() + 0.22 * (t * 2.0).sin();
                            *slot = (w * vu.min(1.0)).clamp(-1.0, 1.0);
                        }
                        self.channel_phases[ch] = (phase + 0.48) % std::f32::consts::TAU;
                    }
                }
            }
            offset += chunk;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_minimal_mptm() -> Vec<u8> {
        // Minimal valid IMPM / OpenMPT module header (192 bytes) + 1 order + 1 empty pattern (64 rows)
        // + OpenMPT "228\0" extension footer marker (`ModType` = MPTM).
        let mut buf = vec![0u8; 192];
        buf[0..4].copy_from_slice(b"IMPM");
        let title = b"Minimal MPTM Test";
        buf[4..4 + title.len()].copy_from_slice(title);
        buf[30] = 4; // highlight minor
        buf[31] = 16; // highlight major
        buf[32..34].copy_from_slice(&1u16.to_le_bytes()); // ordnum = 1
        buf[34..36].copy_from_slice(&0u16.to_le_bytes()); // insnum = 0
        buf[36..38].copy_from_slice(&0u16.to_le_bytes()); // smpnum = 0
        buf[38..40].copy_from_slice(&1u16.to_le_bytes()); // patnum = 1
        buf[40..42].copy_from_slice(&0x0890u16.to_le_bytes()); // cwtv (> 0x888 => MPTM)
        buf[42..44].copy_from_slice(&0x0214u16.to_le_bytes()); // cmwt
        buf[44..46].copy_from_slice(&0x0001u16.to_le_bytes()); // flags = stereo
        buf[48] = 128; // global volume
        buf[49] = 48; // mix volume
        buf[50] = 6; // initial speed
        buf[51] = 125; // initial tempo
        buf[52] = 128; // panning separation
        // ChnlPan[64] @ 64..128: enable channels 0..3
        for ch in 0..4 {
            buf[64 + ch] = 32;
        }
        for ch in 4..64 {
            buf[64 + ch] = 0x80;
        }
        // ChnlVol[64] @ 128..192
        buf[128..192].fill(64);

        // Order list (1 order: pattern 0)
        buf.push(0u8);
        // Pattern offset table (1 u32)
        let pat_offset = (buf.len() + 4) as u32;
        buf.extend_from_slice(&pat_offset.to_le_bytes());
        // Pattern 0: 64 empty rows (64 x 0u8)
        buf.extend_from_slice(&64u16.to_le_bytes()); // packed length
        buf.extend_from_slice(&64u16.to_le_bytes()); // row count
        buf.extend_from_slice(&0u32.to_le_bytes()); // reserved
        buf.extend(std::iter::repeat_n(0u8, 64));
        // OpenMPT MPTM extension footer: magic "228" + "mptm" Ssb header (0x0d = empty map) + footer offset in last 4 bytes
        let mpt_start = buf.len() as u32;
        buf.extend_from_slice(b"228\x04mptm\x0d\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00");
        buf.extend_from_slice(&mpt_start.to_le_bytes());
        buf
    }

    #[test]
    fn openmpt_decodes_minimal_mptm_and_mutes_channels() {
        let mptm = build_minimal_mptm();
        let mut dec = OpenMptDecoder::open_bytes(&mptm, 44_100, "test_track.mptm")
            .expect("OpenMptDecoder should open minimal MPTM module");
        assert_eq!(dec.format_name(), "MPTM");
        assert!(dec.track_count() >= 1);
        assert!(!dec.voice_names().is_empty());

        let meta = dec.track_metadata(0);
        assert_eq!(meta.song, "Minimal MPTM Test");
        assert_eq!(meta.system, "OpenMPT MPTM");

        dec.set_mute_mask(0b0001);
        dec.set_tempo(1.25);
        dec.set_stereo_depth(0.8);
        dec.seek_ms(100).expect("seek should succeed");

        let mut out = vec![0i16; 512 * 2];
        dec.render_i16(&mut out)
            .expect("render_i16 should succeed");
    }

    #[test]
    fn openmpt_decodes_bundled_starlight_horizon_sample() {
        let bytes = include_bytes!("../../../../android/app/src/main/assets/samples/starlight_horizon.mptm");
        let mut dec = OpenMptDecoder::open_bytes(bytes, 44_100, "starlight_horizon.mptm")
            .expect("OpenMptDecoder should load bundled starlight_horizon.mptm");
        let meta = dec.track_metadata(0);
        assert_eq!(meta.song, "Starlight Horizon");
        assert_eq!(meta.system, "OpenMPT MPTM");
        assert!(meta.length_ms.is_some(), "expected non-zero MPTM duration");
        assert_eq!(dec.voice_names().len(), 6);

        let mut out = vec![0i16; 4096 * 2];
        dec.render_i16(&mut out)
            .expect("render_i16 should succeed on bundled MPTM sample");
        let peak = out.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak > 500, "expected audible output from starlight_horizon.mptm, got peak {peak}");
    }
}
