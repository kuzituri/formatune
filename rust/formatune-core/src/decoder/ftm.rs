use std::ffi::{c_char, c_void, CStr};
use std::ptr;

use formatune_ftm_sys as sys;

use crate::decoder::AudioDecoder;
use crate::metadata::TrackMetadata;

/// FamiTracker (.ftm) module decoder powered by open-source `famitracker-cx` (GPL-2.0).
/// Supports NES 2A03 + VRC6, VRC7, FDS, MMC5, and N106 expansion chips, multi-track songs,
/// and per-channel Mute/Solo.
pub struct FtmDecoder {
    handle: *mut c_void,
    file_name: String,
    sample_rate: u32,
    track_count: usize,
    current_track: usize,
    song_name: String,
    artist: String,
    copyright: String,
    track_titles: Vec<String>,
    voice_names: Vec<String>,
    tempo: f64,
    mute_mask: u32,
    resample_buf: Vec<[f32; 2]>,
    resample_phase: f64,
    raw_scratch: Vec<i16>,
}

unsafe impl Send for FtmDecoder {}

impl Drop for FtmDecoder {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                sys::ftm_close(self.handle);
            }
            self.handle = ptr::null_mut();
        }
    }
}

fn buf_to_string(buf: &[c_char]) -> String {
    unsafe { CStr::from_ptr(buf.as_ptr()).to_string_lossy().trim().to_string() }
}

/// Normalizes FamiTracker variant headers (0CC-FamiTracker, Dn-FamiTracker `.dnm`, etc.)
/// to the classic "FamiTracker Module" header understood by famitracker-cx.
/// Returns the byte slice starting at the "FamiTracker Module" marker, if found.
fn normalize_ftm_header(data: &[u8]) -> Option<&[u8]> {
    const MARKER: &[u8] = b"FamiTracker Module";
    let scan = data.len().min(48);
    data[..scan]
        .windows(MARKER.len())
        .position(|w| w.eq_ignore_ascii_case(MARKER))
        .map(|pos| &data[pos..])
}

pub fn looks_like_ftm(data: &[u8]) -> bool {
    normalize_ftm_header(data).is_some()
}

impl FtmDecoder {
    pub fn open_bytes(data: &[u8], sample_rate: u32, file_name: &str) -> Result<Self, String> {
        let normalized = normalize_ftm_header(data).ok_or_else(|| {
            format!("'{}' is not a valid FamiTracker (.ftm / .0cc / .dnm) file", file_name)
        })?;
        // Force canonical casing of the header marker for the C parser
        let mut owned = normalized.to_vec();
        owned[..18].copy_from_slice(b"FamiTracker Module");
        let data: &[u8] = &owned;

        let sr = sample_rate.clamp(22_050, 96_000);
        let handle = unsafe { sys::ftm_open(data.as_ptr(), data.len() as u32, sr) };
        if handle.is_null() {
            return Err(format!("famitracker-cx failed to open '{}'", file_name));
        }

        let track_count = unsafe { sys::ftm_track_count(handle).max(1) as usize };

        let mut name_buf = [0 as c_char; 128];
        let mut artist_buf = [0 as c_char; 128];
        let mut copy_buf = [0 as c_char; 128];
        unsafe {
            sys::ftm_get_info(
                handle,
                name_buf.as_mut_ptr(),
                name_buf.len(),
                artist_buf.as_mut_ptr(),
                artist_buf.len(),
                copy_buf.as_mut_ptr(),
                copy_buf.len(),
            );
        }

        let mut track_titles = Vec::with_capacity(track_count);
        for i in 0..track_count {
            let mut tbuf = [0 as c_char; 128];
            unsafe {
                sys::ftm_get_track_title(handle, i as i32, tbuf.as_mut_ptr(), tbuf.len());
            }
            track_titles.push(buf_to_string(&tbuf));
        }

        let ch_count = unsafe { sys::ftm_channel_count(handle).clamp(0, 32) as usize };
        let mut voice_names = Vec::with_capacity(ch_count);
        for i in 0..ch_count {
            let mut cbuf = [0 as c_char; 64];
            unsafe {
                sys::ftm_channel_name(handle, i as i32, cbuf.as_mut_ptr(), cbuf.len());
            }
            let cname = buf_to_string(&cbuf);
            voice_names.push(if cname.is_empty() {
                format!("Channel {}", i + 1)
            } else {
                cname
            });
        }

        Ok(Self {
            handle,
            file_name: file_name.to_string(),
            sample_rate: sr,
            track_count,
            current_track: 0,
            song_name: buf_to_string(&name_buf),
            artist: buf_to_string(&artist_buf),
            copyright: buf_to_string(&copy_buf),
            track_titles,
            voice_names,
            tempo: 1.0,
            mute_mask: 0,
            resample_buf: Vec::with_capacity(2048),
            resample_phase: 0.0,
            raw_scratch: Vec::with_capacity(2048),
        })
    }

    fn pull_native(&mut self, frames: usize) {
        let samples = frames * 2;
        if self.raw_scratch.len() < samples {
            self.raw_scratch.resize(samples, 0);
        }
        unsafe {
            sys::ftm_render_stereo(self.handle, self.raw_scratch.as_mut_ptr(), frames as u32);
        }
        for i in 0..frames {
            self.resample_buf.push([
                self.raw_scratch[i * 2] as f32,
                self.raw_scratch[i * 2 + 1] as f32,
            ]);
        }
    }
}

impl AudioDecoder for FtmDecoder {
    fn format_name(&self) -> String {
        "FTM".to_string()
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
            sys::ftm_select_track(self.handle, idx as i32);
            sys::ftm_set_mute_mask(self.handle, self.mute_mask);
        }
        self.current_track = idx;
        self.resample_buf.clear();
        self.resample_phase = 0.0;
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
            .unwrap_or("FamiTracker")
            .to_string();

        let track_title = self
            .track_titles
            .get(idx)
            .filter(|s| !s.is_empty())
            .cloned();

        let song = match (track_title, self.song_name.is_empty()) {
            (Some(t), _) if self.track_count > 1 => t,
            (Some(t), true) => t,
            (_, false) => self.song_name.clone(),
            _ => base_name.clone(),
        };

        let game = if !self.song_name.is_empty() {
            self.song_name.clone()
        } else {
            base_name
        };

        TrackMetadata {
            track_index: idx,
            track_count: self.track_count,
            format: "FTM".to_string(),
            system: "NES FamiTracker (2A03 + Expansion)".to_string(),
            game,
            song,
            author: self.artist.clone(),
            copyright: self.copyright.clone(),
            comment: String::new(),
            length_ms: None,
            intro_length_ms: None,
            loop_length_ms: None,
            play_length_ms: 150_000,
            fade_length_ms: Some(8_000),
        }
    }

    fn voice_names(&self) -> Vec<String> {
        self.voice_names.clone()
    }

    fn set_mute_mask(&mut self, mask: u32) {
        self.mute_mask = mask;
        if !self.handle.is_null() {
            unsafe {
                sys::ftm_set_mute_mask(self.handle, mask);
            }
        }
    }

    fn set_tempo(&mut self, tempo: f64) {
        self.tempo = tempo.clamp(0.25, 2.0);
    }

    fn set_stereo_depth(&mut self, _depth: f64) {}

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        self.start_track(self.current_track)?;
        if ms == 0 {
            return Ok(());
        }
        let target_frames = ((ms.min(300_000) as f64) * (self.sample_rate as f64) / 1000.0) as usize;
        let mut remaining = target_frames;
        let mut discard = vec![0i16; 2048 * 2];
        while remaining > 0 {
            let chunk = remaining.min(2048);
            unsafe {
                sys::ftm_render_stereo(self.handle, discard.as_mut_ptr(), chunk as u32);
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
        if (step - 1.0).abs() < 1e-6 && self.resample_buf.is_empty() {
            unsafe {
                sys::ftm_render_stereo(self.handle, out.as_mut_ptr(), out_frames as u32);
            }
            return Ok(());
        }

        for frame_idx in 0..out_frames {
            let needed = (self.resample_phase.floor() as usize) + 2;
            while self.resample_buf.len() < needed {
                self.pull_native(512);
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
