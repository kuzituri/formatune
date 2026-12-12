use std::ffi::{c_char, c_void, CStr};
use std::ptr;
use std::sync::Mutex;

use formatune_ftm_sys as sys;

static FTM_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, Default)]
struct FtmTrackTiming {
    intro_ms: u64,
    loop_ms: u64,
    total_ms: u64,
    is_looping: bool,
}

use crate::decoder::{AudioDecoder, CHANNEL_WAVE_SAMPLES, MAX_SCOPE_CHANNELS};
use crate::dsp::sequence::{NoteEvent, SequenceTimeline};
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
    track_timings: Vec<FtmTrackTiming>,
    voice_names: Vec<String>,
    tempo: f64,
    mute_mask: u32,
    resample_buf: Vec<[f32; 2]>,
    resample_phase: f64,
    raw_scratch: Vec<i16>,
    channel_waves: Vec<f32>,
    channel_note_scratch: Vec<f32>,
    channel_notes_cache: Vec<f32>,
    sequence: Option<SequenceTimeline>,
}

unsafe impl Send for FtmDecoder {}

impl Drop for FtmDecoder {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            let _guard = FTM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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

fn extract_ftm_timeline(handle: *mut c_void, track_index: usize, channel_count: usize) -> Option<SequenceTimeline> {
    if handle.is_null() || channel_count == 0 {
        return None;
    }
    const MAX_EV: usize = 32_768;
    let mut raw = vec![0.0f32; MAX_EV * 5];
    let mut loop_start_ms: u64 = 0;
    let mut total_ms: u64 = 0;
    let count = unsafe {
        sys::ftm_extract_notes(
            handle,
            track_index as i32,
            raw.as_mut_ptr(),
            MAX_EV as i32,
            &mut loop_start_ms,
            &mut total_ms,
        )
    }
    .max(0) as usize;
    if count == 0 || total_ms == 0 {
        return None;
    }
    let mut events = Vec::with_capacity(count);
    for i in 0..count {
        let ch = raw[i * 5].round().clamp(0.0, 31.0) as u8;
        let midi = raw[i * 5 + 1].round().clamp(12.0, 115.0) as u8;
        let vel = raw[i * 5 + 2].clamp(0.15, 1.0);
        let start_ms = raw[i * 5 + 3].max(0.0).round() as u64;
        let end_ms = raw[i * 5 + 4].max(start_ms as f32 + 15.0).round() as u64;
        events.push(NoteEvent {
            channel: ch,
            midi_note: midi,
            velocity: vel,
            start_ms,
            end_ms,
        });
    }
    Some(SequenceTimeline {
        channel_count: channel_count.clamp(1, 32),
        events,
        loop_start_ms: Some(loop_start_ms.min(total_ms.saturating_sub(1))),
        total_ms,
    })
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
        let mut err_buf = [0 as c_char; 256];
        let _guard = FTM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let handle = unsafe {
            sys::ftm_open(
                data.as_ptr(),
                data.len() as u32,
                sr,
                err_buf.as_mut_ptr(),
                err_buf.len(),
            )
        };
        drop(_guard);
        if handle.is_null() {
            let reason = buf_to_string(&err_buf);
            if reason.is_empty() {
                return Err(format!("famitracker-cx failed to open '{}'", file_name));
            }
            return Err(format!("famitracker-cx failed to open '{}': {}", file_name, reason));
        }

        let _guard = FTM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let track_count = unsafe { sys::ftm_track_count(handle).max(1) as usize };

        let mut track_timings = Vec::with_capacity(track_count);
        for i in 0..track_count {
            let mut intro_ms: u64 = 0;
            let mut loop_ms: u64 = 0;
            let mut total_ms: u64 = 0;
            let mut is_looping: std::os::raw::c_int = 0;
            let rc = unsafe {
                sys::ftm_estimate_timing(
                    handle,
                    i as std::os::raw::c_int,
                    &mut intro_ms,
                    &mut loop_ms,
                    &mut total_ms,
                    &mut is_looping,
                )
            };
            if rc == 0 {
                track_timings.push(FtmTrackTiming {
                    intro_ms,
                    loop_ms,
                    total_ms,
                    is_looping: is_looping != 0,
                });
            } else {
                track_timings.push(FtmTrackTiming::default());
            }
        }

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
        let sequence = extract_ftm_timeline(handle, 0, ch_count);
        drop(_guard);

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
            track_timings,
            voice_names,
            tempo: 1.0,
            mute_mask: 0,
            resample_buf: Vec::with_capacity(2048),
            resample_phase: 0.0,
            raw_scratch: Vec::with_capacity(2048),
            channel_waves: vec![0.0; ch_count.min(MAX_SCOPE_CHANNELS) * CHANNEL_WAVE_SAMPLES],
            channel_note_scratch: vec![0.0; ch_count.min(MAX_SCOPE_CHANNELS) * 2],
            channel_notes_cache: vec![-1.0; ch_count.min(MAX_SCOPE_CHANNELS) * 3],
            sequence,
        })
    }

    fn refresh_channel_waves(&mut self) {
        let max_ch = self.voice_names.len().min(MAX_SCOPE_CHANNELS);
        if max_ch == 0 || self.handle.is_null() {
            return;
        }
        let needed = max_ch * CHANNEL_WAVE_SAMPLES;
        if self.channel_waves.len() != needed {
            self.channel_waves.resize(needed, 0.0);
        }
        if self.channel_note_scratch.len() != max_ch * 2 {
            self.channel_note_scratch.resize(max_ch * 2, 0.0);
        }
        if self.channel_notes_cache.len() != max_ch * 3 {
            self.channel_notes_cache.resize(max_ch * 3, -1.0);
        }
        let note_n = unsafe {
            sys::ftm_get_channel_notes(self.handle, self.channel_notes_cache.as_mut_ptr(), max_ch as i32)
        }.max(0) as usize;
        for ch in note_n..max_ch {
            self.channel_notes_cache[ch * 3] = -1.0;
            self.channel_notes_cache[ch * 3 + 1] = 0.0;
            self.channel_notes_cache[ch * 3 + 2] = 0.0;
        }
        unsafe {
            sys::ftm_get_channel_waveforms(
                self.handle,
                self.channel_waves.as_mut_ptr(),
                max_ch as i32,
                CHANNEL_WAVE_SAMPLES as i32,
            );
        }
    }

    fn pull_native(&mut self, frames: usize) {
        let samples = frames * 2;
        if self.raw_scratch.len() < samples {
            self.raw_scratch.resize(samples, 0);
        }
        let _guard = FTM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            sys::ftm_render_stereo(self.handle, self.raw_scratch.as_mut_ptr(), frames as u32);
        }
        drop(_guard);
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
        let _guard = FTM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            sys::ftm_select_track(self.handle, idx as i32);
            sys::ftm_set_mute_mask(self.handle, self.mute_mask);
        }
        self.sequence = extract_ftm_timeline(self.handle, idx, self.voice_names.len());
        drop(_guard);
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

        let timing = self.track_timings.get(idx).copied().unwrap_or_default();
        let (length_ms, intro_length_ms, loop_length_ms, play_length_ms, fade_length_ms) =
            if timing.is_looping && timing.loop_ms > 0 {
                let default_play = timing.intro_ms.saturating_add(timing.loop_ms.saturating_mul(2));
                (None, Some(timing.intro_ms), Some(timing.loop_ms), default_play, Some(8_000))
            } else if timing.total_ms > 0 {
                (Some(timing.total_ms), None, None, timing.total_ms, Some(0))
            } else {
                (None, None, None, 150_000, Some(8_000))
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
            length_ms,
            intro_length_ms,
            loop_length_ms,
            play_length_ms,
            fade_length_ms,
        }
    }

    fn voice_names(&self) -> Vec<String> {
        self.voice_names.clone()
    }

    fn channel_waveforms(&self, out: &mut Vec<f32>) -> usize {
        let ch = self.voice_names.len().min(MAX_SCOPE_CHANNELS);
        if ch == 0 || self.channel_waves.len() < ch * CHANNEL_WAVE_SAMPLES {
            return 0;
        }
        out.clear();
        out.extend_from_slice(&self.channel_waves[..ch * CHANNEL_WAVE_SAMPLES]);
        ch
    }

    fn has_direct_sequence(&self) -> bool { true }

    fn channel_notes(&self, out: &mut Vec<f32>) -> usize {
        let ch = self.voice_names.len().min(MAX_SCOPE_CHANNELS);
        if ch == 0 || self.channel_notes_cache.len() < ch * 3 {
            return 0;
        }
        out.clear();
        out.extend_from_slice(&self.channel_notes_cache[..ch * 3]);
        ch
    }

    fn supports_falling_notes(&self) -> bool { self.sequence.is_some() }

    fn falling_notes_at(&self, pos_ms: u64, lookahead_ms: u64, out: &mut Vec<f32>) -> usize {
        if let Some(seq) = &self.sequence {
            seq.collect_window_notes(pos_ms, lookahead_ms, self.mute_mask, out, 384)
        } else {
            0
        }
    }

    fn set_mute_mask(&mut self, mask: u32) {
        self.mute_mask = mask;
        if !self.handle.is_null() {
            let _guard = FTM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
        let mut discard = vec![0i16; 512 * 2];
        let _guard = FTM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        while remaining > 0 {
            let chunk = remaining.min(512);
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
            {
                let _guard = FTM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                unsafe {
                    sys::ftm_render_stereo(self.handle, out.as_mut_ptr(), out_frames as u32);
                }
                self.refresh_channel_waves();
            }
            return Ok(());
        }

        for frame_idx in 0..out_frames {
            let needed = (self.resample_phase.floor() as usize) + 2;
            while self.resample_buf.len() < needed {
                self.pull_native(512);
                let _guard = FTM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                self.refresh_channel_waves();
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

    fn push_block(dst: &mut Vec<u8>, id: &str, ver: u32, payload: &[u8]) {
        let mut id_buf = [0u8; 16];
        let bytes = id.as_bytes();
        let copy_len = bytes.len().min(16);
        id_buf[..copy_len].copy_from_slice(&bytes[..copy_len]);
        dst.extend_from_slice(&id_buf);
        dst.extend_from_slice(&ver.to_le_bytes());
        dst.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        dst.extend_from_slice(payload);
    }

    #[test]
    fn ftm_loads_and_renders_v0440_inst_v6() {
        let mut ftm = Vec::new();
        ftm.extend_from_slice(b"FamiTracker Module");
        ftm.extend_from_slice(&0x0440u32.to_le_bytes()); // FT 0.4.6 / 0CC

        // INFO (v1): 3 x 32-byte strings
        let mut info = vec![0u8; 96];
        info[..8].copy_from_slice(b"Test FTM");
        info[32..42].copy_from_slice(b"TestAuthor");
        info[64..68].copy_from_slice(b"2026");
        push_block(&mut ftm, "INFO", 1, &info);

        // PARAMS (v6)
        let mut params = Vec::new();
        params.push(0u8); // exp chip = none
        params.extend_from_slice(&5i32.to_le_bytes()); // 5 channels
        params.extend_from_slice(&0i32.to_le_bytes()); // NTSC
        params.extend_from_slice(&0i32.to_le_bytes()); // engine speed
        params.extend_from_slice(&1i32.to_le_bytes()); // vibrato style
        params.extend_from_slice(&4i32.to_le_bytes()); // highlight 1
        params.extend_from_slice(&16i32.to_le_bytes()); // highlight 2
        params.extend_from_slice(&32i32.to_le_bytes()); // speed split point
        push_block(&mut ftm, "PARAMS", 6, &params);

        // HEADER (v3)
        let mut header = Vec::new();
        header.push(0u8); // m_iTracks = 0 (1 track)
        header.extend_from_slice(b"Main\0");
        for ch in 0..5u8 {
            header.push(ch);
            header.push(0u8); // 1 effect column (stored as count - 1)
        }
        push_block(&mut ftm, "HEADER", 3, &header);

        // INSTRUMENTS (v6): 1 2A03 instrument with 3-byte DPCM table slots
        let mut insts = Vec::new();
        insts.extend_from_slice(&1i32.to_le_bytes()); // count = 1
        insts.extend_from_slice(&0i32.to_le_bytes()); // index = 0
        insts.push(1u8); // INST_2A03
        insts.extend_from_slice(&5i32.to_le_bytes()); // SeqCnt = 5
        insts.extend_from_slice(&[0u8; 10]); // 5 x (enable, index)
        insts.extend_from_slice(&[0u8; 8 * 12 * 3]); // 96 x (sample, pitch, initial delta)
        insts.extend_from_slice(&4u32.to_le_bytes()); // name len
        insts.extend_from_slice(b"Lead");
        push_block(&mut ftm, "INSTRUMENTS", 6, &insts);

        // SEQUENCES (v6)
        push_block(&mut ftm, "SEQUENCES", 6, &0i32.to_le_bytes());

        // FRAMES (v3)
        let mut frames = Vec::new();
        frames.extend_from_slice(&1i32.to_le_bytes()); // frameCount = 1
        frames.extend_from_slice(&6i32.to_le_bytes()); // speed = 6
        frames.extend_from_slice(&150i32.to_le_bytes()); // tempo = 150
        frames.extend_from_slice(&64i32.to_le_bytes()); // patternLength = 64
        frames.extend_from_slice(&[0u8; 5]); // 5 channel pattern indices
        push_block(&mut ftm, "FRAMES", 3, &frames);

        // PATTERNS (v5)
        push_block(&mut ftm, "PATTERNS", 5, &[]);

        // DPCM SAMPLES (v1)
        push_block(&mut ftm, "DPCM SAMPLES", 1, &0i32.to_le_bytes());

        // Unknown extension block (e.g. GROOVES from 0CC/Dn) to verify skipping
        push_block(&mut ftm, "GROOVES", 1, &[1, 2, 3, 4]);

        // END marker
        let mut end_id = [0u8; 16];
        end_id[..3].copy_from_slice(b"END");
        ftm.extend_from_slice(&end_id);

        let mut dec = FtmDecoder::open_bytes(&ftm, 44_100, "test_v0440.ftm")
            .expect("FtmDecoder should load FT 0.4.6 / 0CC v6 instrument FTM cleanly");
        let meta = dec.track_metadata(0);
        assert_eq!(meta.song, "Test FTM");
        assert_eq!(meta.game, "Test FTM");
        assert_eq!(meta.author, "TestAuthor");

        let mut out = vec![0i16; 512 * 2];
        dec.render_i16(&mut out)
            .expect("FtmDecoder should render stereo frames cleanly");
    }

    #[test]
    fn ftm_loads_and_renders_0cc_groove_and_n163_s5b() {
        let mut occ = Vec::new();
        occ.extend_from_slice(b"FamiTracker Module");
        occ.extend_from_slice(&0x0440u32.to_le_bytes());

        // INFO (v1): 3 x 32-byte strings
        let mut info = vec![0u8; 96];
        info[..8].copy_from_slice(b"Test 0CC");
        info[32..39].copy_from_slice(b"0CCUser");
        info[64..68].copy_from_slice(b"2026");
        push_block(&mut occ, "INFO", 1, &info);

        // PARAMS (v6): chip = N163 (0x10) | S5B (0x20), channels = 12 (5 + 4 N163 + 3 S5B)
        let channels: usize = 12;
        let mut params = Vec::new();
        params.push(0x10 | 0x20); // exp chip = N163 + S5B
        params.extend_from_slice(&(channels as i32).to_le_bytes());
        params.extend_from_slice(&0i32.to_le_bytes()); // NTSC
        params.extend_from_slice(&0i32.to_le_bytes()); // engine speed
        params.extend_from_slice(&1i32.to_le_bytes()); // vibrato style
        params.extend_from_slice(&4i32.to_le_bytes()); // highlight 1
        params.extend_from_slice(&16i32.to_le_bytes()); // highlight 2
        params.extend_from_slice(&4i32.to_le_bytes()); // N163 channel count (block_ver >= 5 && chip & 0x10)
        params.extend_from_slice(&32i32.to_le_bytes()); // speed split point
        push_block(&mut occ, "PARAMS", 6, &params);

        // HEADER (v4)
        let mut header = Vec::new();
        header.push(0u8); // m_iTracks = 0 (1 track)
        header.extend_from_slice(b"0ccMain\0");
        for ch in 0..channels {
            header.push(ch as u8);
            header.push(0u8); // 1 effect column (stored as count - 1)
        }
        // HEADER v4 trailing per-track highlight rows
        header.extend_from_slice(&4i32.to_le_bytes());
        header.extend_from_slice(&16i32.to_le_bytes());
        push_block(&mut occ, "HEADER", 4, &header);

        // INSTRUMENTS (v6): 2A03 + N163 (type 5) + S5B (type 6)
        let mut insts = Vec::new();
        insts.extend_from_slice(&3i32.to_le_bytes()); // count = 3

        // Instr 0: 2A03 (type 1)
        insts.extend_from_slice(&0i32.to_le_bytes());
        insts.push(1u8);
        insts.extend_from_slice(&5i32.to_le_bytes()); // seqCnt = 5
        insts.extend_from_slice(&[0u8; 10]);
        insts.extend_from_slice(&[0u8; 8 * 12 * 3]); // DPCM v6 table
        insts.extend_from_slice(&5u32.to_le_bytes());
        insts.extend_from_slice(b"Pulse");

        // Instr 1: N163 (type 5)
        insts.extend_from_slice(&1i32.to_le_bytes());
        insts.push(5u8);
        insts.extend_from_slice(&5i32.to_le_bytes()); // seqCnt = 5
        insts.extend_from_slice(&[0u8; 10]);
        insts.extend_from_slice(&32i32.to_le_bytes()); // waveSize = 32
        insts.extend_from_slice(&0i32.to_le_bytes()); // wavePos = 0
        insts.extend_from_slice(&2i32.to_le_bytes()); // waveCount = 2
        insts.extend_from_slice(&[7u8; 32 * 2]); // 2 waves of 32 samples
        insts.extend_from_slice(&4u32.to_le_bytes());
        insts.extend_from_slice(b"N163");

        // Instr 2: S5B (type 6)
        insts.extend_from_slice(&2i32.to_le_bytes());
        insts.push(6u8);
        insts.extend_from_slice(&5i32.to_le_bytes()); // seqCnt = 5
        insts.extend_from_slice(&[0u8; 10]);
        insts.extend_from_slice(&3u32.to_le_bytes());
        insts.extend_from_slice(b"S5B");

        push_block(&mut occ, "INSTRUMENTS", 6, &insts);

        // SEQUENCES (v6)
        push_block(&mut occ, "SEQUENCES", 6, &0i32.to_le_bytes());

        // FRAMES (v3): speed = 0 (Groove #0) and pattern >= 128
        let mut frames = Vec::new();
        frames.extend_from_slice(&1i32.to_le_bytes()); // frameCount = 1
        frames.extend_from_slice(&0i32.to_le_bytes()); // speed = 0 (Groove #0)
        frames.extend_from_slice(&150i32.to_le_bytes()); // tempo = 150
        frames.extend_from_slice(&64i32.to_le_bytes()); // patternLength = 64
        frames.push(130u8); // pattern index >= MAX_PATTERN (128) on channel 0
        frames.extend(std::iter::repeat_n(0u8, channels - 1));
        push_block(&mut occ, "FRAMES", 3, &frames);

        // PATTERNS (v5): pattern 0 (with 0CC HOLD_INSTRUMENT 0x41, ECHO note 15, EF_SKIP out-of-range) and pattern 130 (>= 128)
        let mut patterns = Vec::new();
        // pattern 0: 3 items (rows 0, 1, 2)
        patterns.extend_from_slice(&0i32.to_le_bytes()); // track
        patterns.extend_from_slice(&0i32.to_le_bytes()); // channel
        patterns.extend_from_slice(&0i32.to_le_bytes()); // pattern
        patterns.extend_from_slice(&3i32.to_le_bytes()); // items = 3
        // row 0: C-3 inst 0
        patterns.extend_from_slice(&0i32.to_le_bytes());
        patterns.extend_from_slice(&[1u8, 3u8, 0u8, 15u8, 0u8, 0u8]);
        // row 1: HOLD_INSTRUMENT (0x41) + ECHO note (15)
        patterns.extend_from_slice(&1i32.to_le_bytes());
        patterns.extend_from_slice(&[15u8, 3u8, 0x41u8, 15u8, 0u8, 0u8]);
        // row 2: EF_SKIP (3) with param 99 (> patternLength 64)
        patterns.extend_from_slice(&2i32.to_le_bytes());
        patterns.extend_from_slice(&[0u8, 0u8, 64u8, 16u8, 3u8, 99u8]);

        // pattern 130 (>= 128): 1 item
        patterns.extend_from_slice(&0i32.to_le_bytes()); // track
        patterns.extend_from_slice(&0i32.to_le_bytes()); // channel
        patterns.extend_from_slice(&130i32.to_le_bytes()); // pattern
        patterns.extend_from_slice(&1i32.to_le_bytes()); // items = 1
        patterns.extend_from_slice(&0i32.to_le_bytes()); // row = 0
        patterns.extend_from_slice(&[1u8, 3u8, 0u8, 15u8, 0u8, 0u8]);
        push_block(&mut occ, "PATTERNS", 5, &patterns);

        // DPCM SAMPLES (v1)
        push_block(&mut occ, "DPCM SAMPLES", 1, &0i32.to_le_bytes());

        // 0CC-specific extension blocks
        push_block(&mut occ, "GROOVES", 1, &[1, 0, 2, 6, 4, 1]);
        push_block(&mut occ, "PARAMS_EXTRA", 2, &[1, 0, 0, 0, 0, 0]);

        // END marker
        let mut end_id = [0u8; 16];
        end_id[..3].copy_from_slice(b"END");
        occ.extend_from_slice(&end_id);

        let mut dec = FtmDecoder::open_bytes(&occ, 44_100, "test_0cc.0cc")
            .expect("FtmDecoder should load .0cc with N163/S5B, Groove #0, and pattern >= 128");
        let meta = dec.track_metadata(0);
        assert_eq!(meta.song, "Test 0CC");

        let mut out = vec![0i16; 4096 * 2];
        dec.render_i16(&mut out)
            .expect("FtmDecoder should render .0cc stereo frames across rows without crash");
    }

    #[test]
    fn ftm_fds_release_without_instrument_does_not_crash() {
        let mut fds = Vec::new();
        fds.extend_from_slice(b"FamiTracker Module");
        fds.extend_from_slice(&0x0440u32.to_le_bytes());

        let mut info = vec![0u8; 96];
        info[..8].copy_from_slice(b"Test FDS");
        push_block(&mut fds, "INFO", 1, &info);

        // PARAMS (v6): chip = FDS (0x04), channels = 6 (5x 2A03 + 1x FDS)
        let channels: usize = 6;
        let mut params = Vec::new();
        params.push(0x04);
        params.extend_from_slice(&(channels as i32).to_le_bytes());
        params.extend_from_slice(&0i32.to_le_bytes());
        params.extend_from_slice(&0i32.to_le_bytes());
        params.extend_from_slice(&1i32.to_le_bytes());
        params.extend_from_slice(&4i32.to_le_bytes());
        params.extend_from_slice(&16i32.to_le_bytes());
        params.extend_from_slice(&32i32.to_le_bytes());
        push_block(&mut fds, "PARAMS", 6, &params);

        // HEADER (v3)
        let mut header = Vec::new();
        header.push(0u8);
        header.extend_from_slice(b"FdsMain\0");
        for ch in 0..channels {
            header.push(ch as u8);
            header.push(0u8);
        }
        push_block(&mut fds, "HEADER", 3, &header);

        push_block(&mut fds, "INSTRUMENTS", 6, &0i32.to_le_bytes());
        push_block(&mut fds, "SEQUENCES", 6, &0i32.to_le_bytes());

        let mut frames = Vec::new();
        frames.extend_from_slice(&1i32.to_le_bytes());
        frames.extend_from_slice(&6i32.to_le_bytes());
        frames.extend_from_slice(&150i32.to_le_bytes());
        frames.extend_from_slice(&64i32.to_le_bytes());
        frames.extend(std::iter::repeat_n(0u8, channels));
        push_block(&mut fds, "FRAMES", 3, &frames);

        // PATTERNS (v5): row 0 on FDS channel 5 emits RELEASE (14) with no instrument
        let mut patterns = Vec::new();
        patterns.extend_from_slice(&0i32.to_le_bytes()); // track
        patterns.extend_from_slice(&5i32.to_le_bytes()); // channel 5 (FDS)
        patterns.extend_from_slice(&0i32.to_le_bytes()); // pattern 0
        patterns.extend_from_slice(&1i32.to_le_bytes()); // items = 1
        patterns.extend_from_slice(&0i32.to_le_bytes()); // row = 0
        patterns.extend_from_slice(&[14u8, 0u8, 64u8, 16u8, 0u8, 0u8]); // RELEASE note
        push_block(&mut fds, "PATTERNS", 5, &patterns);

        push_block(&mut fds, "DPCM SAMPLES", 1, &0i32.to_le_bytes());

        let mut end_id = [0u8; 16];
        end_id[..3].copy_from_slice(b"END");
        fds.extend_from_slice(&end_id);

        let mut dec = FtmDecoder::open_bytes(&fds, 44_100, "test_fds_release.0cc")
            .expect("FtmDecoder should load FDS .0cc");
        let mut out = vec![0i16; 4096 * 2];
        dec.render_i16(&mut out)
            .expect("FtmDecoder should render FDS RELEASE without instrument safely");
    }

    #[test]
    fn ftm_0cc_loop_timing_bxx_dxx_and_pattern_ge_128() {
        let mut occ = Vec::new();
        occ.extend_from_slice(b"FamiTracker Module");
        occ.extend_from_slice(&0x0440u32.to_le_bytes());

        let mut info = vec![0u8; 96];
        info[..9].copy_from_slice(b"Loop Test");
        push_block(&mut occ, "INFO", 1, &info);

        // PARAMS (v6): 5x 2A03 channels
        let channels: usize = 5;
        let mut params = Vec::new();
        params.push(0);
        params.extend_from_slice(&(channels as i32).to_le_bytes());
        params.extend_from_slice(&0i32.to_le_bytes()); // NTSC (60 Hz)
        params.extend_from_slice(&0i32.to_le_bytes()); // default engine speed
        params.extend_from_slice(&1i32.to_le_bytes());
        params.extend_from_slice(&4i32.to_le_bytes());
        params.extend_from_slice(&16i32.to_le_bytes());
        params.extend_from_slice(&32i32.to_le_bytes()); // split point
        push_block(&mut occ, "PARAMS", 6, &params);

        let mut header = Vec::new();
        header.push(0u8);
        header.extend_from_slice(b"Main\0");
        for ch in 0..channels {
            header.push(ch as u8);
            header.push(1u8); // 2 effect columns (count - 1 = 1)
        }
        header.extend_from_slice(&4i32.to_le_bytes());
        header.extend_from_slice(&16i32.to_le_bytes());
        push_block(&mut occ, "HEADER", 4, &header);

        let mut insts = Vec::new();
        insts.extend_from_slice(&1i32.to_le_bytes());
        insts.extend_from_slice(&0i32.to_le_bytes());
        insts.push(1u8);
        insts.extend_from_slice(&5i32.to_le_bytes());
        insts.extend_from_slice(&[0u8; 10]);
        insts.extend_from_slice(&[0u8; 8 * 12 * 3]);
        insts.extend_from_slice(&5u32.to_le_bytes());
        insts.extend_from_slice(b"Pulse");
        push_block(&mut occ, "INSTRUMENTS", 6, &insts);

        push_block(&mut occ, "SEQUENCES", 6, &0i32.to_le_bytes());

        // FRAMES (v4): 3 frames, 16 rows/frame, pattern 150 (>= 128) on frame 2
        let mut frames = Vec::new();
        frames.extend_from_slice(&3i32.to_le_bytes()); // frameCount = 3
        frames.extend_from_slice(&6i32.to_le_bytes()); // speed = 6
        frames.extend_from_slice(&150i32.to_le_bytes()); // tempo = 150 -> 6 ticks/row = 100ms/row
        frames.extend_from_slice(&16i32.to_le_bytes()); // patternLength = 16
        frames.extend_from_slice(&[0u8; 5]); // frame 0
        frames.extend_from_slice(&[1u8, 0, 0, 0, 0]); // frame 1
        frames.extend_from_slice(&[150u8, 0, 0, 0, 0]); // frame 2 uses pattern 150
        push_block(&mut occ, "FRAMES", 4, &frames);

        // PATTERNS (v5): frame 2 pattern 150 row 15 has B01 + D08 (jumps to frame 1, row 8)
        let mut patterns = Vec::new();
        patterns.extend_from_slice(&0i32.to_le_bytes()); // track
        patterns.extend_from_slice(&0i32.to_le_bytes()); // channel 0
        patterns.extend_from_slice(&150i32.to_le_bytes()); // pattern 150
        patterns.extend_from_slice(&1i32.to_le_bytes()); // items = 1
        patterns.extend_from_slice(&15i32.to_le_bytes()); // row = 15
        patterns.extend_from_slice(&[1u8, 3u8, 0u8, 15u8, 2u8, 1u8, 3u8, 8u8]); // C-3 + B01 + D08
        push_block(&mut occ, "PATTERNS", 5, &patterns);

        push_block(&mut occ, "DPCM SAMPLES", 1, &0i32.to_le_bytes());

        let mut end_id = [0u8; 16];
        end_id[..3].copy_from_slice(b"END");
        occ.extend_from_slice(&end_id);

        let mut dec = FtmDecoder::open_bytes(&occ, 44_100, "loop_bxx_dxx.0cc")
            .expect("FtmDecoder should open 0cc with pattern >= 128 and Bxx+Dxx");
        let meta = dec.track_metadata(0);
        // Intro = frame 0 (16 rows) + frame 1 rows 0..7 (8 rows) = 24 rows * 100ms = 2400ms
        // Loop  = frame 1 rows 8..15 (8 rows) + frame 2 (16 rows) = 24 rows * 100ms = 2400ms
        assert_eq!(meta.length_ms, None);
        assert_eq!(meta.intro_length_ms, Some(2400));
        assert_eq!(meta.loop_length_ms, Some(2400));

        let mut out = vec![0i16; 8192 * 2];
        for _ in 0..8 {
            dec.render_i16(&mut out)
                .expect("render across Bxx+Dxx loop cleanly");
        }
    }

    #[test]
    fn ftm_0cc_groove_and_tempo_zero_playback() {
        let mut occ = Vec::new();
        occ.extend_from_slice(b"FamiTracker Module");
        occ.extend_from_slice(&0x0440u32.to_le_bytes());

        let mut info = vec![0u8; 96];
        info[..11].copy_from_slice(b"Groove Test");
        push_block(&mut occ, "INFO", 1, &info);

        let channels: usize = 5;
        let mut params = Vec::new();
        params.push(0);
        params.extend_from_slice(&(channels as i32).to_le_bytes());
        params.extend_from_slice(&0i32.to_le_bytes());
        params.extend_from_slice(&0i32.to_le_bytes());
        params.extend_from_slice(&1i32.to_le_bytes());
        params.extend_from_slice(&4i32.to_le_bytes());
        params.extend_from_slice(&16i32.to_le_bytes());
        params.extend_from_slice(&32i32.to_le_bytes());
        push_block(&mut occ, "PARAMS", 6, &params);

        let mut header = Vec::new();
        header.push(0u8);
        header.extend_from_slice(b"Groove\0");
        for ch in 0..channels {
            header.push(ch as u8);
            header.push(0u8);
        }
        push_block(&mut occ, "HEADER", 3, &header);

        let mut insts = Vec::new();
        insts.extend_from_slice(&1i32.to_le_bytes());
        insts.extend_from_slice(&0i32.to_le_bytes());
        insts.push(1u8);
        insts.extend_from_slice(&5i32.to_le_bytes());
        insts.extend_from_slice(&[0u8; 10]);
        insts.extend_from_slice(&[0u8; 8 * 12 * 3]);
        insts.extend_from_slice(&5u32.to_le_bytes());
        insts.extend_from_slice(b"Pulse");
        push_block(&mut occ, "INSTRUMENTS", 6, &insts);

        push_block(&mut occ, "SEQUENCES", 6, &0i32.to_le_bytes());

        // FRAMES (v3): speed = 0 (Groove #0), tempo = 0 (pure groove/speed timing), 8 rows/frame
        let mut frames = Vec::new();
        frames.extend_from_slice(&1i32.to_le_bytes()); // 1 frame
        frames.extend_from_slice(&0i32.to_le_bytes()); // speed = 0 -> Groove #0
        frames.extend_from_slice(&0i32.to_le_bytes()); // tempo = 0 -> 1:1 ticks per speed step
        frames.extend_from_slice(&8i32.to_le_bytes()); // 8 rows
        frames.extend_from_slice(&[0u8; 5]);
        push_block(&mut occ, "FRAMES", 3, &frames);

        let mut patterns = Vec::new();
        patterns.extend_from_slice(&0i32.to_le_bytes());
        patterns.extend_from_slice(&0i32.to_le_bytes());
        patterns.extend_from_slice(&0i32.to_le_bytes());
        patterns.extend_from_slice(&2i32.to_le_bytes()); // 2 rows
        patterns.extend_from_slice(&0i32.to_le_bytes()); // row 0: C-4 inst 0
        patterns.extend_from_slice(&[1u8, 4u8, 0u8, 15u8, 0u8, 0u8]);
        patterns.extend_from_slice(&4i32.to_le_bytes()); // row 4: E-4 inst 0 + B00 jump
        patterns.extend_from_slice(&[5u8, 4u8, 0u8, 15u8, 2u8, 0u8]);
        push_block(&mut occ, "PATTERNS", 5, &patterns);

        push_block(&mut occ, "DPCM SAMPLES", 1, &0i32.to_le_bytes());

        // GROOVES block: 1 groove (idx 0, size 2, [5, 7]), 1 track with flag=1 (default groove)
        push_block(&mut occ, "GROOVES", 1, &[1, 0, 2, 5, 7, 1, 1]);

        let mut end_id = [0u8; 16];
        end_id[..3].copy_from_slice(b"END");
        occ.extend_from_slice(&end_id);

        let mut dec = FtmDecoder::open_bytes(&occ, 44_100, "groove_tempo0.0cc")
            .expect("FtmDecoder should open groove + tempo=0 module");
        let meta = dec.track_metadata(0);
        // Rows 0..4 (5 rows: groove steps [5, 7, 5, 7, 5] = 29 ticks at 60Hz = 483ms)
        assert_eq!(meta.intro_length_ms, Some(0));
        let lms = meta.loop_length_ms.expect("should detect loop length for B00 groove track");
        assert!(lms >= 450 && lms <= 520, "expected ~483ms loop, got {}", lms);

        let mut out = vec![0i16; 4096 * 2];
        dec.render_i16(&mut out)
            .expect("should render tempo=0 + groove audio cleanly");
        let peak = out.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak > 0, "expected non-silent audio for groove + tempo=0 song");
    }

    #[test]
    fn ftm_0cc_cxx_halt_and_invalid_dpcm_vrc7_safety() {
        let mut occ = Vec::new();
        occ.extend_from_slice(b"FamiTracker Module");
        occ.extend_from_slice(&0x0440u32.to_le_bytes());

        let mut info = vec![0u8; 96];
        info[..9].copy_from_slice(b"Halt Test");
        push_block(&mut occ, "INFO", 1, &info);

        // VRC7 (0x08) expansion -> 11 channels (0..4 = 2A03 incl DPCM ch4, 5..10 = VRC7)
        let channels: usize = 11;
        let mut params = Vec::new();
        params.push(0x08);
        params.extend_from_slice(&(channels as i32).to_le_bytes());
        params.extend_from_slice(&0i32.to_le_bytes());
        params.extend_from_slice(&0i32.to_le_bytes());
        params.extend_from_slice(&1i32.to_le_bytes());
        params.extend_from_slice(&4i32.to_le_bytes());
        params.extend_from_slice(&16i32.to_le_bytes());
        params.extend_from_slice(&32i32.to_le_bytes());
        push_block(&mut occ, "PARAMS", 6, &params);

        let mut header = Vec::new();
        header.push(0u8);
        header.extend_from_slice(b"Halt\0");
        for ch in 0..channels {
            header.push(ch as u8);
            header.push(0u8);
        }
        push_block(&mut occ, "HEADER", 3, &header);

        // 2A03 instrument 0 pointing to invalid DPCM sample 64 on C-3
        let mut insts = Vec::new();
        insts.extend_from_slice(&1i32.to_le_bytes());
        insts.extend_from_slice(&0i32.to_le_bytes());
        insts.push(1u8);
        insts.extend_from_slice(&5i32.to_le_bytes());
        insts.extend_from_slice(&[0u8; 10]);
        let mut dpcm = [0u8; 8 * 12 * 3];
        dpcm[36 * 3] = 64; // out-of-range sample index 64 (valid max is 63 after -1)
        insts.extend_from_slice(&dpcm);
        insts.extend_from_slice(&5u32.to_le_bytes());
        insts.extend_from_slice(b"DPCM0");
        push_block(&mut occ, "INSTRUMENTS", 6, &insts);

        push_block(&mut occ, "SEQUENCES", 6, &0i32.to_le_bytes());

        let mut frames = Vec::new();
        frames.extend_from_slice(&1i32.to_le_bytes());
        frames.extend_from_slice(&6i32.to_le_bytes());
        frames.extend_from_slice(&150i32.to_le_bytes());
        frames.extend_from_slice(&16i32.to_le_bytes());
        frames.extend(std::iter::repeat_n(0u8, channels));
        push_block(&mut occ, "FRAMES", 3, &frames);

        let mut patterns = Vec::new();
        // channel 4 (DPCM): C-3 with inst 0 (invalid sample 64)
        patterns.extend_from_slice(&0i32.to_le_bytes());
        patterns.extend_from_slice(&4i32.to_le_bytes());
        patterns.extend_from_slice(&0i32.to_le_bytes());
        patterns.extend_from_slice(&1i32.to_le_bytes());
        patterns.extend_from_slice(&0i32.to_le_bytes());
        patterns.extend_from_slice(&[1u8, 3u8, 0u8, 15u8, 0u8, 0u8]);
        // channel 5 (VRC7): C-3 with 2A03 inst 0 + EF_SLIDE_DOWN (21) with large param -> negative note clamp
        patterns.extend_from_slice(&0i32.to_le_bytes());
        patterns.extend_from_slice(&5i32.to_le_bytes());
        patterns.extend_from_slice(&0i32.to_le_bytes());
        patterns.extend_from_slice(&2i32.to_le_bytes());
        patterns.extend_from_slice(&0i32.to_le_bytes());
        patterns.extend_from_slice(&[1u8, 0u8, 0u8, 15u8, 21u8, 0x1Fu8]);
        // row 5: C00 halt (EF_HALT = 4)
        patterns.extend_from_slice(&5i32.to_le_bytes());
        patterns.extend_from_slice(&[0u8, 0u8, 64u8, 16u8, 4u8, 0u8]);
        push_block(&mut occ, "PATTERNS", 5, &patterns);

        push_block(&mut occ, "DPCM SAMPLES", 1, &0i32.to_le_bytes());

        let mut end_id = [0u8; 16];
        end_id[..3].copy_from_slice(b"END");
        occ.extend_from_slice(&end_id);

        let mut dec = FtmDecoder::open_bytes(&occ, 44_100, "cxx_halt_safety.0cc")
            .expect("FtmDecoder should handle Cxx halt + DPCM/VRC7 edge cases");
        let meta = dec.track_metadata(0);
        assert_eq!(meta.loop_length_ms, None);
        assert_eq!(meta.length_ms, Some(600)); // 6 rows (0..5) * 100ms = 600ms

        dec.set_mute_mask(0b1);
        let mut out = vec![0i16; 4096 * 2];
        dec.render_i16(&mut out)
            .expect("should render safely across DPCM/VRC7 edge cases and C00 halt");
    }

    fn build_minimal_2a03_ext_song(exp_chip: u8, channels: usize, pat_len: i32, patterns_payload: &[u8]) -> Vec<u8> {
        let mut occ = Vec::new();
        occ.extend_from_slice(b"FamiTracker Module");
        occ.extend_from_slice(&0x0440u32.to_le_bytes());

        let mut info = vec![0u8; 96];
        info[..8].copy_from_slice(b"LoopFix!");
        push_block(&mut occ, "INFO", 1, &info);

        let mut params = Vec::new();
        params.push(exp_chip);
        params.extend_from_slice(&(channels as i32).to_le_bytes());
        params.extend_from_slice(&0i32.to_le_bytes());
        params.extend_from_slice(&0i32.to_le_bytes());
        params.extend_from_slice(&1i32.to_le_bytes());
        params.extend_from_slice(&4i32.to_le_bytes());
        params.extend_from_slice(&16i32.to_le_bytes());
        params.extend_from_slice(&32i32.to_le_bytes());
        push_block(&mut occ, "PARAMS", 6, &params);

        let mut header = Vec::new();
        header.push(0u8);
        header.extend_from_slice(b"Main\0");
        for ch in 0..channels {
            header.push(ch as u8);
            header.push(0u8);
        }
        push_block(&mut occ, "HEADER", 3, &header);

        let mut insts = Vec::new();
        insts.extend_from_slice(&1i32.to_le_bytes());
        insts.extend_from_slice(&0i32.to_le_bytes());
        insts.push(1u8);
        insts.extend_from_slice(&5i32.to_le_bytes());
        insts.extend_from_slice(&[0u8; 10]);
        insts.extend_from_slice(&[0u8; 8 * 12 * 3]);
        insts.extend_from_slice(&5u32.to_le_bytes());
        insts.extend_from_slice(b"Pulse");
        push_block(&mut occ, "INSTRUMENTS", 6, &insts);

        push_block(&mut occ, "SEQUENCES", 6, &0i32.to_le_bytes());

        let mut frames = Vec::new();
        frames.extend_from_slice(&1i32.to_le_bytes());
        frames.extend_from_slice(&6i32.to_le_bytes());
        frames.extend_from_slice(&150i32.to_le_bytes()); // 100ms/row
        frames.extend_from_slice(&pat_len.to_le_bytes());
        frames.extend(std::iter::repeat_n(0u8, channels));
        push_block(&mut occ, "FRAMES", 3, &frames);

        push_block(&mut occ, "PATTERNS", 5, patterns_payload);
        push_block(&mut occ, "DPCM SAMPLES", 1, &0i32.to_le_bytes());

        let mut end_id = [0u8; 16];
        end_id[..3].copy_from_slice(b"END");
        occ.extend_from_slice(&end_id);
        occ
    }

    #[test]
    fn ftm_concurrent_open_close_with_expansion_chips_does_not_uaf() {
        let mut pats = Vec::new();
        pats.extend_from_slice(&0i32.to_le_bytes());
        pats.extend_from_slice(&0i32.to_le_bytes());
        pats.extend_from_slice(&0i32.to_le_bytes());
        pats.extend_from_slice(&1i32.to_le_bytes());
        pats.extend_from_slice(&0i32.to_le_bytes());
        pats.extend_from_slice(&[1u8, 4u8, 0u8, 15u8, 0u8, 0u8]);
        // VRC6 (0x01) + FDS (0x04) -> 9 channels (5 + 3 + 1)
        let bytes = build_minimal_2a03_ext_song(0x01 | 0x04, 9, 16, &pats);

        let mut dec1 = FtmDecoder::open_bytes(&bytes, 44_100, "uaf1.0cc").expect("open dec1");
        let mut out1 = vec![0i16; 2048 * 2];
        dec1.render_i16(&mut out1).expect("render dec1 before dec2");

        {
            let mut dec2 = FtmDecoder::open_bytes(&bytes, 44_100, "uaf2.0cc").expect("open dec2");
            let mut out2 = vec![0i16; 2048 * 2];
            dec2.render_i16(&mut out2).expect("render dec2");
        } // dec2 drops here; dec1's CAPU must still not reference dec2's freed CExternal pointers

        out1.fill(0);
        dec1.render_i16(&mut out1).expect("render dec1 after dec2 drop");
        let peak = out1.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak > 0, "expected dec1 audio after dec2 drop without UAF");
    }

    #[test]
    fn ftm_cxx_halt_restarts_cleanly_instead_of_going_silent() {
        // 4 rows = 400ms before C00 halt on row 3
        let mut pats = Vec::new();
        pats.extend_from_slice(&0i32.to_le_bytes());
        pats.extend_from_slice(&0i32.to_le_bytes());
        pats.extend_from_slice(&0i32.to_le_bytes());
        pats.extend_from_slice(&2i32.to_le_bytes());
        pats.extend_from_slice(&0i32.to_le_bytes()); // row 0: C-4
        pats.extend_from_slice(&[1u8, 4u8, 0u8, 15u8, 0u8, 0u8]);
        pats.extend_from_slice(&3i32.to_le_bytes()); // row 3: C00 halt (EF_HALT = 4)
        pats.extend_from_slice(&[0u8, 0u8, 64u8, 16u8, 4u8, 0u8]);
        let bytes = build_minimal_2a03_ext_song(0, 5, 8, &pats);

        let mut dec = FtmDecoder::open_bytes(&bytes, 44_100, "cxx_restart.0cc").expect("open cxx_restart");
        assert_eq!(dec.track_metadata(0).fade_length_ms, Some(0));

        // Render 1.5s (~66,150 frames): first half covers 0..750ms (past 400ms halt), second half covers restart
        let mut first = vec![0i16; 33_075 * 2];
        let mut second = vec![0i16; 33_075 * 2];
        dec.render_i16(&mut first).expect("render first half");
        dec.render_i16(&mut second).expect("render second half past halt");
        let peak_second = second.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak_second > 0, "expected restarted audio after C00 halt instead of silence");
    }

    #[test]
    fn ftm_no_loop_point_wrap_resets_volume_slide_and_keeps_audio() {
        // 4 rows = 400ms, no Bxx/Cxx; row 0 plays C-4 with Vol=0x10 (no vol col),
        // row 1..3 runs A0F (EF_VOLUME_SLIDE = 22) sliding channel volume to 0.
        let mut pats = Vec::new();
        pats.extend_from_slice(&0i32.to_le_bytes());
        pats.extend_from_slice(&0i32.to_le_bytes());
        pats.extend_from_slice(&0i32.to_le_bytes());
        pats.extend_from_slice(&2i32.to_le_bytes());
        pats.extend_from_slice(&0i32.to_le_bytes()); // row 0: C-4 inst 0, Vol=0x10 (absent!)
        pats.extend_from_slice(&[1u8, 4u8, 0u8, 0x10u8, 0u8, 0u8]);
        pats.extend_from_slice(&1i32.to_le_bytes()); // row 1: A0F volume slide down to 0
        pats.extend_from_slice(&[0u8, 0u8, 64u8, 0x10u8, 22u8, 0x0Fu8]);
        let bytes = build_minimal_2a03_ext_song(0, 5, 4, &pats);

        let mut dec = FtmDecoder::open_bytes(&bytes, 44_100, "wrap_reset.0cc").expect("open wrap_reset");
        // Skip first loop (400ms = 17,640 frames), then render Frame 0 Row 0 of loop 2
        let mut loop1 = vec![0i16; 17_640 * 2];
        let mut loop2 = vec![0i16; 4_410 * 2]; // first 100ms of loop 2 (Frame 0 Row 0)
        dec.render_i16(&mut loop1).expect("render loop 1");
        dec.render_i16(&mut loop2).expect("render loop 2 start");
        let peak2 = loop2.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak2 > 0, "expected audible note on loop 2 after volume slide to 0 in loop 1");
    }

    #[test]
    fn ftm_playrow_hook_reports_direct_notes() {
        let mut ftm = Vec::new();
        ftm.extend_from_slice(b"FamiTracker Module");
        ftm.extend_from_slice(&0x0440u32.to_le_bytes());

        let mut info = vec![0u8; 96];
        info[..8].copy_from_slice(b"NoteTest");
        push_block(&mut ftm, "INFO", 1, &info);

        let mut params = Vec::new();
        params.push(0u8); // expansion chip: 2A03 only
        params.extend_from_slice(&5u32.to_le_bytes()); // 5 channels
        params.extend_from_slice(&0u32.to_le_bytes()); // NTSC
        params.extend_from_slice(&0u32.to_le_bytes()); // default engine speed
        params.extend_from_slice(&1u32.to_le_bytes()); // new vibrato
        params.extend_from_slice(&4u32.to_le_bytes()); // highlight 1
        params.extend_from_slice(&16u32.to_le_bytes()); // highlight 2
        push_block(&mut ftm, "PARAMS", 6, &params);

        let mut hdr = Vec::new();
        hdr.push(0u8); // 1 track
        hdr.extend_from_slice(b"Track 1\0");
        for _ in 0..5 {
            hdr.push(0u8); // ch id
            hdr.push(0u8); // 1 eff col
        }
        push_block(&mut ftm, "HEADER", 3, &hdr);

        let mut inst = Vec::new();
        inst.extend_from_slice(&1u32.to_le_bytes()); // 1 instrument
        inst.extend_from_slice(&0u32.to_le_bytes()); // index 0
        inst.push(1u8); // INST_2A03
        inst.extend_from_slice(&5u32.to_le_bytes()); // 5 seqs
        for _ in 0..5 {
            inst.push(0u8); // disabled
            inst.push(0u8); // index 0
        }
        for _ in 0..(8 * 12) {
            inst.push(0u8); // sample index
            inst.push(0u8); // pitch
            inst.push(0xFFu8); // delta counter (v6)
        }
        let iname = b"Lead";
        inst.extend_from_slice(&(iname.len() as u32).to_le_bytes());
        inst.extend_from_slice(iname);
        push_block(&mut ftm, "INSTRUMENTS", 6, &inst);

        let mut frames = Vec::new();
        frames.extend_from_slice(&1u32.to_le_bytes()); // 1 frame
        frames.extend_from_slice(&6u32.to_le_bytes()); // speed 6
        frames.extend_from_slice(&150u32.to_le_bytes()); // tempo 150
        frames.extend_from_slice(&16u32.to_le_bytes()); // 16 rows
        for _ in 0..5 {
            frames.push(0u8);
        }
        push_block(&mut ftm, "FRAMES", 3, &frames);

        // PATTERNS (v5): Put C-4 (Note=1, Octave=4, Inst=0, Vol=15) on ch 0 row 0
        let mut pats = Vec::new();
        pats.extend_from_slice(&0u32.to_le_bytes()); // track 0
        pats.extend_from_slice(&0u32.to_le_bytes()); // ch 0
        pats.extend_from_slice(&0u32.to_le_bytes()); // pat 0
        pats.extend_from_slice(&1u32.to_le_bytes()); // 1 item
        pats.extend_from_slice(&0u32.to_le_bytes()); // row 0
        pats.push(1u8); // C
        pats.push(4u8); // octave 4 -> MIDI (4+1)*12 + 0 = 60
        pats.push(0u8); // inst 0
        pats.push(15u8); // vol 15
        pats.push(0u8); // eff 0
        pats.push(0u8); // param 0
        push_block(&mut ftm, "PATTERNS", 5, &pats);

        ftm.extend_from_slice(b"END");

        let mut dec = FtmDecoder::open_bytes(&ftm, 44_100, "note_test.ftm").unwrap();
        let mut pcm = vec![0i16; 2048 * 2];
        dec.render_i16(&mut pcm).unwrap();

        let mut notes = Vec::new();
        let nch = dec.channel_notes(&mut notes);
        assert!(nch >= 1, "expected >= 1 channel");
        assert_eq!(notes[0], 60.0, "expected C-4 (MIDI 60) on ch0 from playRow hook, got {notes:?}");
        assert!(notes[1] > 0.8, "expected velocity > 0.8, got {}", notes[1]);
    }
}