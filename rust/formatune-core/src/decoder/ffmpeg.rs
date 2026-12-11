use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;

use formatune_vgmstream_sys as sys;

use crate::decoder::{capture_triggered_wave, AudioDecoder, CHANNEL_WAVE_SAMPLES};
use crate::metadata::TrackMetadata;

/// Returns true if `data` starts with the native FLAC stream marker (`fLaC`).
pub fn looks_like_flac(data: &[u8]) -> bool {
    data.len() >= 4 && &data[0..4] == b"fLaC"
}

/// Returns true for standalone general-purpose audio extensions handled directly by FFmpeg.
/// Note: `.ogg`/`.wav` are intentionally left to `vgmstream` first (to preserve game loop tags),
/// with FFmpeg used as a fallback if `vgmstream` cannot open them.
pub fn is_ffmpeg_primary_extension(ext: &str) -> bool {
    matches!(
        ext,
        "mp3"
            | "mp2"
            | "mp1"
            | "flac"
            | "fla"
            | "m4a"
            | "m4b"
            | "mp4"
            | "aac"
            | "alac"
            | "opus"
            | "oga"
            | "spx"
            | "wma"
            | "aiff"
            | "aif"
            | "aifc"
            | "caf"
            | "ape"
            | "wv"
            | "tta"
            | "tak"
            | "mpc"
            | "mka"
            | "webm"
            | "ac3"
            | "eac3"
            | "dts"
    )
}

/// Standalone audio decoder backed by FFmpeg (`libavformat` + `libavcodec` + `libswresample`).
pub struct FfmpegDecoder {
    handle: *mut c_void,
    /// Backing memory kept alive for custom `AVIOContext`
    _data: Box<[u8]>,
    file_name: String,
    src_sample_rate: u32,
    output_sample_rate: u32,
    src_channels: usize,
    bits_per_sample: u32,
    duration_ms: u64,
    loop_start_sample: Option<u64>,
    loop_end_sample: Option<u64>,
    current_sample: u64,
    codec_name: String,
    container_name: String,
    tempo: f64,
    mute_mask: u32,
    resample_buf: Vec<[f32; 2]>,
    resample_phase: f64,
    raw_scratch: Vec<f32>,
    title: String,
    artist: String,
    album: String,
    copyright: String,
    comment: String,
    scope_ring: Vec<[f32; 256]>,
    scope_pos: usize,
    channel_waves: Vec<[f32; CHANNEL_WAVE_SAMPLES]>,
}

unsafe impl Send for FfmpegDecoder {}

impl Drop for FfmpegDecoder {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                sys::ffmpeg_bridge_close(self.handle);
            }
            self.handle = ptr::null_mut();
        }
    }
}

fn c_buf_to_string(buf: &[c_char]) -> String {
    unsafe { CStr::from_ptr(buf.as_ptr()) }
        .to_string_lossy()
        .trim()
        .to_string()
}

fn read_meta(handle: *mut c_void, keys: &[&str]) -> String {
    let mut buf = [0 as c_char; 512];
    for key in keys {
        if let Ok(ckey) = CString::new(*key) {
            let ok = unsafe {
                sys::ffmpeg_bridge_get_meta(handle, ckey.as_ptr(), buf.as_mut_ptr(), buf.len())
            };
            if ok != 0 {
                let s = c_buf_to_string(&buf);
                if !s.is_empty() {
                    return s;
                }
            }
        }
    }
    String::new()
}

/// Parses a loop tag value (sample count integer, fractional seconds, or HH:MM:SS.mmm / MM:SS.mmm)
/// into a sample index at `sample_rate`.
fn parse_loop_tag_samples(raw: &str, sample_rate: u32) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || sample_rate == 0 {
        return None;
    }
    if trimmed.contains(':') {
        let mut total_secs = 0.0f64;
        for part in trimmed.split(':') {
            let v: f64 = part.trim().parse().ok()?;
            if !v.is_finite() || v < 0.0 {
                return None;
            }
            total_secs = total_secs * 60.0 + v;
        }
        return Some((total_secs * (sample_rate as f64)).round().max(0.0) as u64);
    }
    if trimmed.contains('.') {
        let secs: f64 = trimmed.parse().ok()?;
        if !secs.is_finite() || secs < 0.0 {
            return None;
        }
        return Some((secs * (sample_rate as f64)).round().max(0.0) as u64);
    }
    let digits = trimmed.split_whitespace().next().unwrap_or(trimmed);
    digits.parse::<u64>().ok()
}

/// Detects and repairs MP4/M4A files whose `stco`/`co64` chunk offsets were shifted
/// before the `mdat` payload start by broken taggers/encoders (causing FFmpeg to read
/// padding/metadata bytes as AAC packets). Operates strictly in-memory on the copy.
fn repair_mp4_stco_if_needed(data: &mut [u8]) {
    if data.len() < 16 || &data[4..8] != b"ftyp" {
        return;
    }

    let mut mdat_data_start: Option<u64> = None;
    let mut mdat_end: u64 = 0;
    let mut moov_range: Option<(usize, usize)> = None;

    let mut pos: usize = 0;
    while pos + 8 <= data.len() {
        let size32 = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as u64;
        let fourcc = &data[pos + 4..pos + 8];
        let (size, hdr): (u64, usize) = if size32 == 1 && pos + 16 <= data.len() {
            let s64 = u64::from_be_bytes([
                data[pos + 8], data[pos + 9], data[pos + 10], data[pos + 11],
                data[pos + 12], data[pos + 13], data[pos + 14], data[pos + 15],
            ]);
            (s64, 16)
        } else if size32 == 0 {
            ((data.len() - pos) as u64, 8)
        } else {
            (size32, 8)
        };
        if size < hdr as u64 || (pos as u64).saturating_add(size) > data.len() as u64 {
            break;
        }
        let end = pos + size as usize;
        if fourcc == b"mdat" && mdat_data_start.is_none() {
            mdat_data_start = Some((pos + hdr) as u64);
            mdat_end = end as u64;
        } else if fourcc == b"moov" && moov_range.is_none() {
            moov_range = Some((pos + hdr, end));
        }
        pos = end;
    }

    let (Some(mdat_start), Some((moov_start, moov_end))) = (mdat_data_start, moov_range) else {
        return;
    };

    // Collect all stco (is_64=false) and co64 (is_64=true) tables inside moov
    let mut tables: Vec<(usize, usize, bool)> = Vec::new();
    fn collect_tables(buf: &[u8], start: usize, end: usize, out: &mut Vec<(usize, usize, bool)>) {
        let mut p = start;
        while p + 8 <= end {
            let size32 = u32::from_be_bytes([buf[p], buf[p + 1], buf[p + 2], buf[p + 3]]) as u64;
            let fourcc = &buf[p + 4..p + 8];
            let (size, hdr): (u64, usize) = if size32 == 1 && p + 16 <= end {
                let s64 = u64::from_be_bytes([
                    buf[p + 8], buf[p + 9], buf[p + 10], buf[p + 11],
                    buf[p + 12], buf[p + 13], buf[p + 14], buf[p + 15],
                ]);
                (s64, 16)
            } else if size32 == 0 {
                ((end - p) as u64, 8)
            } else {
                (size32, 8)
            };
            if size < hdr as u64 || (p as u64).saturating_add(size) > end as u64 {
                break;
            }
            let box_end = p + size as usize;
            if fourcc == b"stco" || fourcc == b"co64" {
                if p + hdr + 8 <= box_end {
                    let count = u32::from_be_bytes([
                        buf[p + hdr + 4], buf[p + hdr + 5], buf[p + hdr + 6], buf[p + hdr + 7],
                    ]) as usize;
                    let is_64 = fourcc == b"co64";
                    let entry_size = if is_64 { 8 } else { 4 };
                    let entries_start = p + hdr + 8;
                    if count > 0 && entries_start + count.saturating_mul(entry_size) <= box_end {
                        out.push((entries_start, count, is_64));
                    }
                }
            } else if matches!(fourcc, b"trak" | b"mdia" | b"minf" | b"stbl") {
                collect_tables(buf, p + hdr, box_end, out);
            }
            p = box_end;
        }
    }

    collect_tables(data, moov_start, moov_end, &mut tables);
    if tables.is_empty() {
        return;
    }

    let mut min_offset = u64::MAX;
    let mut max_offset = 0u64;
    for &(entries_start, count, is_64) in &tables {
        for i in 0..count {
            let off = if is_64 {
                let o = entries_start + i * 8;
                u64::from_be_bytes([
                    data[o], data[o + 1], data[o + 2], data[o + 3],
                    data[o + 4], data[o + 5], data[o + 6], data[o + 7],
                ])
            } else {
                let o = entries_start + i * 4;
                u32::from_be_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]) as u64
            };
            if off < min_offset {
                min_offset = off;
            }
            if off > max_offset {
                max_offset = off;
            }
        }
    }

    // Only repair when the minimum chunk offset falls strictly before mdat's payload
    // and shifting all offsets by (mdat_start - min_offset) stays within mdat bounds.
    if min_offset >= mdat_start {
        return;
    }
    let delta = mdat_start - min_offset;
    if max_offset.saturating_add(delta) >= mdat_end {
        return;
    }

    for &(entries_start, count, is_64) in &tables {
        for i in 0..count {
            if is_64 {
                let o = entries_start + i * 8;
                let old_off = u64::from_be_bytes([
                    data[o], data[o + 1], data[o + 2], data[o + 3],
                    data[o + 4], data[o + 5], data[o + 6], data[o + 7],
                ]);
                let new_off = old_off.saturating_add(delta);
                data[o..o + 8].copy_from_slice(&new_off.to_be_bytes());
            } else {
                let o = entries_start + i * 4;
                let old_off = u32::from_be_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]) as u64;
                let new_off = old_off.saturating_add(delta);
                if new_off <= u32::MAX as u64 {
                    data[o..o + 4].copy_from_slice(&(new_off as u32).to_be_bytes());
                }
            }
        }
    }
}

impl FfmpegDecoder {
    pub fn open_bytes(
        data: &[u8],
        output_sample_rate: u32,
        file_name: &str,
    ) -> Result<Self, String> {
        if data.len() < 4 {
            return Err("File too small for FFmpeg".to_string());
        }
        let mut owned: Box<[u8]> = data.to_vec().into_boxed_slice();
        repair_mp4_stco_if_needed(&mut owned);
        let c_name = CString::new(file_name).unwrap_or_else(|_| CString::new("memory").unwrap());
        let mut info = sys::FormatuneFfmpegInfo::default();
        let handle = unsafe {
            sys::ffmpeg_bridge_open(owned.as_ptr(), owned.len(), c_name.as_ptr(), &mut info)
        };
        if handle.is_null() || info.sample_rate == 0 || info.channels == 0 {
            return Err(format!("FFmpeg could not decode '{}'", file_name));
        }

        let title = read_meta(handle, &["title", "TITLE"]);
        let artist = read_meta(
            handle,
            &["artist", "ARTIST", "album_artist", "ALBUMARTIST", "composer", "COMPOSER"],
        );
        let album = read_meta(handle, &["album", "ALBUM"]);
        let copyright = read_meta(handle, &["copyright", "COPYRIGHT"]);
        let comment = read_meta(handle, &["comment", "COMMENT", "description", "DESCRIPTION"]);

        let loop_start_raw = read_meta(handle, &["LOOPSTART", "LOOP_START", "LOOP-START", "LoopStart"]);
        let loop_len_raw = read_meta(handle, &["LOOPLENGTH", "LOOP_LENGTH", "LOOP-LENGTH", "LoopLength"]);
        let loop_end_raw = read_meta(handle, &["LOOPEND", "LOOP_END", "LOOP-END", "LoopEnd"]);

        let parsed_start = parse_loop_tag_samples(&loop_start_raw, info.sample_rate);
        let parsed_len = parse_loop_tag_samples(&loop_len_raw, info.sample_rate);
        let parsed_end = parse_loop_tag_samples(&loop_end_raw, info.sample_rate);
        let total_samples = ((info.duration_ms as u128) * (info.sample_rate as u128) / 1000u128) as u64;

        let (loop_start_sample, loop_end_sample) = if let Some(start) = parsed_start {
            let end = if let Some(len) = parsed_len.filter(|&l| l > 0) {
                Some(start.saturating_add(len))
            } else if let Some(e) = parsed_end.filter(|&e| e > start) {
                Some(e)
            } else if total_samples > start {
                Some(total_samples)
            } else {
                None
            };
            match end {
                Some(e) if e > start => (Some(start), Some(e)),
                _ => (None, None),
            }
        } else {
            (None, None)
        };

        let codec_name = c_buf_to_string(&info.codec_name);
        let container_name = c_buf_to_string(&info.format_name);
        let scope_ch = (info.channels as usize).clamp(1, 8);

        Ok(Self {
            handle,
            _data: owned,
            file_name: file_name.to_string(),
            src_sample_rate: info.sample_rate,
            output_sample_rate: output_sample_rate.max(8000),
            src_channels: info.channels as usize,
            bits_per_sample: info.bits_per_sample,
            duration_ms: info.duration_ms,
            loop_start_sample,
            loop_end_sample,
            current_sample: 0,
            codec_name,
            container_name,
            tempo: 1.0,
            mute_mask: 0,
            resample_buf: Vec::with_capacity(2048),
            resample_phase: 0.0,
            raw_scratch: Vec::new(),
            title,
            artist,
            album,
            copyright,
            comment,
            scope_ring: vec![[0.0; 256]; scope_ch],
            scope_pos: 0,
            channel_waves: vec![[0.0; CHANNEL_WAVE_SAMPLES]; scope_ch],
        })
    }

    fn display_format_label(&self) -> String {
        let codec_upper = self.codec_name.to_ascii_uppercase();
        if codec_upper.starts_with("MP3") {
            "MP3".to_string()
        } else if codec_upper == "FLAC" {
            "FLAC".to_string()
        } else if codec_upper.starts_with("AAC") {
            "AAC".to_string()
        } else if codec_upper == "ALAC" {
            "ALAC".to_string()
        } else if codec_upper == "OPUS" {
            "OPUS".to_string()
        } else if codec_upper.starts_with("WMA") {
            "WMA".to_string()
        } else if codec_upper == "VORBIS" {
            "OGG".to_string()
        } else if codec_upper.starts_with("PCM_") {
            let ext = self
                .file_name
                .rsplit('.')
                .next()
                .unwrap_or("PCM")
                .to_ascii_uppercase();
            if ext.len() <= 6 { ext } else { "PCM".to_string() }
        } else if !codec_upper.is_empty() {
            codec_upper
        } else {
            "AUDIO".to_string()
        }
    }

    fn mix_frame_to_stereo(&self, frame_base: usize) -> (f32, f32) {
        let ch = self.src_channels.max(1);
        if ch == 1 {
            let s = if (self.mute_mask & 1) != 0 {
                0.0
            } else {
                self.raw_scratch[frame_base]
            };
            (s, s)
        } else if ch == 2 {
            let l = if (self.mute_mask & 1) != 0 {
                0.0
            } else {
                self.raw_scratch[frame_base]
            };
            let r = if (self.mute_mask & 2) != 0 {
                0.0
            } else {
                self.raw_scratch[frame_base + 1]
            };
            (l, r)
        } else {
            let mut l = 0.0f32;
            let mut r = 0.0f32;
            for c in 0..ch {
                if c < 32 && (self.mute_mask & (1u32 << c)) != 0 {
                    continue;
                }
                let s = self.raw_scratch[frame_base + c];
                match c {
                    0 => l += s,
                    1 => r += s,
                    2 => {
                        l += s * 0.7071;
                        r += s * 0.7071;
                    }
                    3 => {
                        l += s * 0.5;
                        r += s * 0.5;
                    }
                    _ if c % 2 == 0 => l += s * 0.7071,
                    _ => r += s * 0.7071,
                }
            }
            (l.clamp(-1.0, 1.0), r.clamp(-1.0, 1.0))
        }
    }

    fn pull_source_frames(&mut self, frames: usize) {
        let ch = self.src_channels.max(1);
        let mut req_frames = frames;
        if let (Some(loop_start), Some(loop_end)) = (self.loop_start_sample, self.loop_end_sample) {
            if self.current_sample >= loop_end {
                unsafe {
                    sys::ffmpeg_bridge_seek_sample(self.handle, loop_start);
                }
                self.current_sample = loop_start;
            }
            let until_loop = (loop_end - self.current_sample) as usize;
            if until_loop > 0 && req_frames > until_loop {
                req_frames = until_loop;
            }
        }

        let needed = req_frames * ch;
        if self.raw_scratch.len() < needed {
            self.raw_scratch.resize(needed, 0.0);
        }
        let got = unsafe {
            sys::ffmpeg_bridge_read_f32(self.handle, self.raw_scratch.as_mut_ptr(), req_frames as u64)
        } as usize;

        if got == 0 {
            if let Some(loop_start) = self.loop_start_sample {
                unsafe {
                    sys::ffmpeg_bridge_seek_sample(self.handle, loop_start);
                }
                self.current_sample = loop_start;
                let retry = unsafe {
                    sys::ffmpeg_bridge_read_f32(self.handle, self.raw_scratch.as_mut_ptr(), req_frames as u64)
                } as usize;
                if retry > 0 {
                    self.current_sample = self.current_sample.saturating_add(retry as u64);
                    self.push_decoded_frames(retry);
                    return;
                }
            } else {
                unsafe {
                    sys::ffmpeg_bridge_seek_ms(self.handle, 0);
                }
                self.current_sample = 0;
            }
            for _ in 0..frames {
                self.resample_buf.push([0.0, 0.0]);
            }
            return;
        }

        self.current_sample = self.current_sample.saturating_add(got as u64);
        self.push_decoded_frames(got);

        if let (Some(loop_start), Some(loop_end)) = (self.loop_start_sample, self.loop_end_sample) {
            if self.current_sample >= loop_end {
                unsafe {
                    sys::ffmpeg_bridge_seek_sample(self.handle, loop_start);
                }
                self.current_sample = loop_start;
            }
        }
    }

    fn push_decoded_frames(&mut self, got: usize) {
        let ch = self.src_channels.max(1);

        let scope_ch = self.scope_ring.len();
        let step = (got / 256).max(1);
        for i in (0..got).step_by(step) {
            let idx = self.scope_pos & 255;
            let base = i * ch;
            for c in 0..scope_ch {
                let s = if c < 32 && (self.mute_mask & (1u32 << c)) != 0 {
                    0.0
                } else {
                    self.raw_scratch[base + c]
                };
                self.scope_ring[c][idx] = s.clamp(-1.0, 1.0);
            }
            self.scope_pos = self.scope_pos.wrapping_add(1);
        }

        let mut linear = [0.0f32; 256];
        for c in 0..scope_ch {
            if c < 32 && (self.mute_mask & (1u32 << c)) != 0 {
                self.channel_waves[c].fill(0.0);
                continue;
            }
            let start = self.scope_pos & 255;
            for j in 0..256 {
                linear[j] = self.scope_ring[c][(start + j) & 255];
            }
            capture_triggered_wave(&linear, &mut self.channel_waves[c]);
        }

        for i in 0..got {
            let (l, r) = self.mix_frame_to_stereo(i * ch);
            self.resample_buf.push([l * 32767.0, r * 32767.0]);
        }
    }
}

impl AudioDecoder for FfmpegDecoder {
    fn format_name(&self) -> String {
        self.display_format_label()
    }

    fn track_count(&self) -> usize {
        1
    }

    fn current_track(&self) -> usize {
        0
    }

    fn start_track(&mut self, _index: usize) -> Result<(), String> {
        self.seek_ms(0)
    }

    fn track_metadata(&self, _index: usize) -> TrackMetadata {
        let base_name = self
            .file_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&self.file_name)
            .rsplit_once('.')
            .map(|(stem, _)| stem)
            .filter(|s| !s.is_empty())
            .unwrap_or("Audio Track")
            .to_string();

        let fmt_label = self.display_format_label();
        let duration_ms = if self.duration_ms > 0 {
            Some(self.duration_ms)
        } else {
            None
        };

        let codec_desc = if self.codec_name.is_empty() {
            if self.container_name.is_empty() {
                "FFmpeg".to_string()
            } else {
                self.container_name.clone()
            }
        } else {
            self.codec_name.to_ascii_uppercase()
        };

        let system = if self.bits_per_sample > 0 {
            format!(
                "FFmpeg {} ({} Hz, {}-bit, {}ch)",
                codec_desc, self.src_sample_rate, self.bits_per_sample, self.src_channels
            )
        } else {
            format!(
                "FFmpeg {} ({} Hz, {}ch)",
                codec_desc, self.src_sample_rate, self.src_channels
            )
        };

        TrackMetadata {
            track_index: 0,
            track_count: 1,
            format: fmt_label.clone(),
            system,
            game: if self.album.is_empty() {
                format!("{} Audio", fmt_label)
            } else {
                self.album.clone()
            },
            song: if self.title.is_empty() {
                base_name
            } else {
                self.title.clone()
            },
            author: self.artist.clone(),
            copyright: self.copyright.clone(),
            comment: self.comment.clone(),
            length_ms: duration_ms,
            intro_length_ms: self.loop_start_sample.map(|s| {
                ((s as u128) * 1000u128 / (self.src_sample_rate.max(1) as u128)) as u64
            }),
            loop_length_ms: match (self.loop_start_sample, self.loop_end_sample) {
                (Some(s), Some(e)) if e > s => Some(
                    (((e - s) as u128) * 1000u128 / (self.src_sample_rate.max(1) as u128)) as u64
                ),
                _ => None,
            },
            play_length_ms: match (self.loop_start_sample, self.loop_end_sample) {
                (Some(s), Some(e)) if e > s => {
                    let intro = ((s as u128) * 1000u128 / (self.src_sample_rate.max(1) as u128)) as u64;
                    let loop_len = (((e - s) as u128) * 1000u128 / (self.src_sample_rate.max(1) as u128)) as u64;
                    intro.saturating_add(loop_len.saturating_mul(2))
                }
                _ => duration_ms.unwrap_or(180_000),
            },
            fade_length_ms: if self.loop_start_sample.is_some() && self.loop_end_sample.is_some() {
                None
            } else {
                Some(0)
            },
        }
    }

    fn voice_names(&self) -> Vec<String> {
        match self.src_channels {
            1 => vec!["Mono".to_string()],
            2 => vec!["Left".to_string(), "Right".to_string()],
            n => (1..=n.min(8)).map(|i| format!("Ch {}", i)).collect(),
        }
    }

    fn channel_waveforms(&self, out: &mut Vec<f32>) -> usize {
        out.clear();
        let count = self.channel_waves.len();
        for c in 0..count {
            out.extend_from_slice(&self.channel_waves[c]);
        }
        count
    }

    fn set_mute_mask(&mut self, mask: u32) {
        self.mute_mask = mask;
    }

    fn set_tempo(&mut self, tempo: f64) {
        self.tempo = tempo.clamp(0.25, 4.0);
    }

    fn set_stereo_depth(&mut self, _depth: f64) {}

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        let mut target_sample = ((ms as u128) * (self.src_sample_rate as u128) / 1000u128) as u64;
        if let (Some(loop_start), Some(loop_end)) = (self.loop_start_sample, self.loop_end_sample) {
            if loop_end > loop_start && target_sample >= loop_end {
                let loop_len = loop_end - loop_start;
                target_sample = loop_start + ((target_sample - loop_start) % loop_len);
            }
        }
        unsafe {
            sys::ffmpeg_bridge_seek_sample(self.handle, target_sample);
        }
        self.current_sample = target_sample;
        self.resample_buf.clear();
        self.resample_phase = 0.0;
        for ring in &mut self.scope_ring {
            ring.fill(0.0);
        }
        self.scope_pos = 0;
        for wave in &mut self.channel_waves {
            wave.fill(0.0);
        }
        Ok(())
    }

    fn render_i16(&mut self, out: &mut [i16]) -> Result<(), String> {
        let out_frames = out.len() / 2;
        if out_frames == 0 {
            return Ok(());
        }
        let step = (self.src_sample_rate as f64 / self.output_sample_rate as f64) * self.tempo;

        for frame_idx in 0..out_frames {
            let needed = (self.resample_phase.floor() as usize) + 2;
            while self.resample_buf.len() < needed {
                self.pull_source_frames(512);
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

    fn crc8_flac(data: &[u8]) -> u8 {
        let mut crc: u8 = 0;
        for &b in data {
            crc ^= b;
            for _ in 0..8 {
                if (crc & 0x80) != 0 {
                    crc = (crc << 1) ^ 0x07;
                } else {
                    crc <<= 1;
                }
            }
        }
        crc
    }

    fn crc16_flac(data: &[u8]) -> u16 {
        let mut crc: u16 = 0;
        for &b in data {
            crc ^= (b as u16) << 8;
            for _ in 0..8 {
                if (crc & 0x8000) != 0 {
                    crc = (crc << 1) ^ 0x8005;
                } else {
                    crc <<= 1;
                }
            }
        }
        crc
    }

    fn build_test_flac() -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"fLaC");

        let mut si = [0u8; 34];
        let block_size: u16 = 192;
        si[0..2].copy_from_slice(&block_size.to_be_bytes());
        si[2..4].copy_from_slice(&block_size.to_be_bytes());
        let packed: u64 = (44_100u64 << 44) | (1u64 << 41) | (15u64 << 36) | 192u64;
        si[10..18].copy_from_slice(&packed.to_be_bytes());
        out.push(0x00);
        out.extend_from_slice(&[0x00, 0x00, 34]);
        out.extend_from_slice(&si);

        let mut vc = Vec::new();
        let vendor = b"formatune-test";
        vc.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
        vc.extend_from_slice(vendor);
        let comments = [
            "TITLE=Lossless Horizon",
            "ARTIST=Formatune Test",
            "ALBUM=Test OST",
            "COPYRIGHT=2026 Formatune",
            "COMMENT=Synthetic FLAC",
        ];
        vc.extend_from_slice(&(comments.len() as u32).to_le_bytes());
        for c in comments {
            vc.extend_from_slice(&(c.len() as u32).to_le_bytes());
            vc.extend_from_slice(c.as_bytes());
        }
        out.push(0x80 | 4);
        let vc_len = vc.len();
        out.push(((vc_len >> 16) & 0xFF) as u8);
        out.push(((vc_len >> 8) & 0xFF) as u8);
        out.push((vc_len & 0xFF) as u8);
        out.extend_from_slice(&vc);

        let mut frame = Vec::new();
        frame.push(0xFF);
        frame.push(0xF8);
        frame.push(0x19);
        frame.push(0x18);
        frame.push(0x00);
        frame.push(crc8_flac(&frame));
        frame.push(0x00);
        frame.extend_from_slice(&(10000i16).to_be_bytes());
        frame.push(0x00);
        frame.extend_from_slice(&(-8000i16).to_be_bytes());
        frame.extend_from_slice(&crc16_flac(&frame).to_be_bytes());
        out.extend_from_slice(&frame);
        out
    }

    #[test]
    fn ffmpeg_decodes_flac_metadata_audio_mute_and_seek() {
        let data = build_test_flac();
        assert!(looks_like_flac(&data));

        let mut dec = FfmpegDecoder::open_bytes(&data, 44_100, "test_track.flac")
            .expect("FfmpegDecoder should open valid FLAC");

        let meta = dec.track_metadata(0);
        assert_eq!(meta.format, "FLAC");
        assert_eq!(meta.song, "Lossless Horizon");
        assert_eq!(meta.author, "Formatune Test");
        assert_eq!(meta.game, "Test OST");
        assert_eq!(meta.copyright, "2026 Formatune");
        assert_eq!(meta.comment, "Synthetic FLAC");
        assert_eq!(dec.voice_names(), vec!["Left", "Right"]);

        let mut pcm = vec![0i16; 64 * 2];
        dec.render_i16(&mut pcm).expect("render should succeed");
        assert!(pcm[0] > 5000, "left sample expected positive, got {}", pcm[0]);
        assert!(pcm[1] < -4000, "right sample expected negative, got {}", pcm[1]);

        dec.set_mute_mask(1);
        dec.seek_ms(0).expect("seek should succeed");
        let mut muted_pcm = vec![0i16; 32 * 2];
        dec.render_i16(&mut muted_pcm).expect("render after mute should succeed");
        assert!(muted_pcm.chunks_exact(2).all(|lr| lr[0] == 0), "left channel should be muted");
        assert!(muted_pcm.chunks_exact(2).any(|lr| lr[1] < -4000), "right channel should remain active");
    }

    #[test]
    fn ffmpeg_parses_loop_tag_formats_and_flac_vorbis_loop_tags() {
        assert_eq!(parse_loop_tag_samples("44100", 44_100), Some(44_100));
        assert_eq!(parse_loop_tag_samples("1.5", 44_100), Some(66_150));
        assert_eq!(parse_loop_tag_samples("01:02.500", 44_100), Some(2_756_250));

        // Build a synthetic FLAC with LOOPSTART and LOOPLENGTH Vorbis Comments
        let mut out = Vec::new();
        out.extend_from_slice(b"fLaC");
        let mut si = [0u8; 34];
        let block_size: u16 = 192;
        si[0..2].copy_from_slice(&block_size.to_be_bytes());
        si[2..4].copy_from_slice(&block_size.to_be_bytes());
        let packed: u64 = (44_100u64 << 44) | (1u64 << 41) | (15u64 << 36) | 44_100u64;
        si[10..18].copy_from_slice(&packed.to_be_bytes());
        out.push(0x00);
        out.extend_from_slice(&[0x00, 0x00, 34]);
        out.extend_from_slice(&si);

        let mut vc = Vec::new();
        let vendor = b"formatune-test";
        vc.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
        vc.extend_from_slice(vendor);
        let comments = ["TITLE=Loop Test", "LOOPSTART=4410", "LOOPLENGTH=22050"];
        vc.extend_from_slice(&(comments.len() as u32).to_le_bytes());
        for c in comments {
            vc.extend_from_slice(&(c.len() as u32).to_le_bytes());
            vc.extend_from_slice(c.as_bytes());
        }
        out.push(0x80 | 4);
        let vc_len = vc.len();
        out.push(((vc_len >> 16) & 0xFF) as u8);
        out.push(((vc_len >> 8) & 0xFF) as u8);
        out.push((vc_len & 0xFF) as u8);
        out.extend_from_slice(&vc);

        let mut frame = Vec::new();
        frame.push(0xFF);
        frame.push(0xF8);
        frame.push(0x19);
        frame.push(0x18);
        frame.push(0x00);
        frame.push(crc8_flac(&frame));
        frame.push(0x00);
        frame.extend_from_slice(&(8000i16).to_be_bytes());
        frame.push(0x00);
        frame.extend_from_slice(&(8000i16).to_be_bytes());
        let crc16 = crc16_flac(&frame);
        frame.extend_from_slice(&crc16.to_be_bytes());
        out.extend_from_slice(&frame);

        let dec = FfmpegDecoder::open_bytes(&out, 44_100, "loop_test.flac").unwrap();
        assert_eq!(dec.loop_start_sample, Some(4410));
        assert_eq!(dec.loop_end_sample, Some(26460));
        let meta = dec.track_metadata(0);
        assert_eq!(meta.intro_length_ms, Some(100));
        assert_eq!(meta.loop_length_ms, Some(500));
        assert_eq!(meta.fade_length_ms, None);
    }

    #[test]
    fn mp4_stco_repair_shifts_underflowed_chunk_offsets_to_mdat_start() {
        let mut buf = Vec::new();
        // ftyp box (16 bytes)
        buf.extend_from_slice(&16u32.to_be_bytes());
        buf.extend_from_slice(b"ftyp");
        buf.extend_from_slice(b"M4A \0\0\0\0");

        // Build stco inside stbl -> minf -> mdia -> trak -> moov
        let mut stco = Vec::new();
        stco.extend_from_slice(&24u32.to_be_bytes());
        stco.extend_from_slice(b"stco");
        stco.extend_from_slice(&0u32.to_be_bytes()); // version/flags
        stco.extend_from_slice(&2u32.to_be_bytes()); // entry count = 2
        stco.extend_from_slice(&100u32.to_be_bytes()); // broken offset (before mdat)
        stco.extend_from_slice(&140u32.to_be_bytes()); // broken offset 2

        fn wrap(tag: &[u8; 4], inner: &[u8]) -> Vec<u8> {
            let mut v = Vec::with_capacity(8 + inner.len());
            v.extend_from_slice(&((8 + inner.len()) as u32).to_be_bytes());
            v.extend_from_slice(tag);
            v.extend_from_slice(inner);
            v
        }
        let moov = wrap(b"moov", &wrap(b"trak", &wrap(b"mdia", &wrap(b"minf", &wrap(b"stbl", &stco)))));
        buf.extend_from_slice(&moov);

        // free padding (200 bytes) so mdat starts after offset 100
        let free_box = wrap(b"free", &vec![0u8; 200]);
        buf.extend_from_slice(&free_box);

        let mdat_header_pos = buf.len();
        let mdat_payload_start = (mdat_header_pos + 8) as u32;
        let mdat = wrap(b"mdat", &vec![0xAAu8; 128]);
        buf.extend_from_slice(&mdat);

        repair_mp4_stco_if_needed(&mut buf);

        // Locate stco and verify both offsets shifted by (mdat_payload_start - 100)
        let stco_pos = buf.windows(4).position(|w| w == b"stco").unwrap();
        let off0 = u32::from_be_bytes(buf[stco_pos + 12..stco_pos + 16].try_into().unwrap());
        let off1 = u32::from_be_bytes(buf[stco_pos + 16..stco_pos + 20].try_into().unwrap());
        assert_eq!(off0, mdat_payload_start);
        assert_eq!(off1, mdat_payload_start + 40);
    }
}