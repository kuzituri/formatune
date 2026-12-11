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

impl FfmpegDecoder {
    pub fn open_bytes(
        data: &[u8],
        output_sample_rate: u32,
        file_name: &str,
    ) -> Result<Self, String> {
        if data.len() < 4 {
            return Err("File too small for FFmpeg".to_string());
        }
        let owned: Box<[u8]> = data.to_vec().into_boxed_slice();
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
        let needed = frames * ch;
        if self.raw_scratch.len() < needed {
            self.raw_scratch.resize(needed, 0.0);
        }
        let got = unsafe {
            sys::ffmpeg_bridge_read_f32(self.handle, self.raw_scratch.as_mut_ptr(), frames as u64)
        } as usize;

        if got == 0 {
            unsafe {
                sys::ffmpeg_bridge_seek_ms(self.handle, 0);
            }
            for _ in 0..frames {
                self.resample_buf.push([0.0, 0.0]);
            }
            return;
        }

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
            intro_length_ms: None,
            loop_length_ms: None,
            play_length_ms: duration_ms.unwrap_or(180_000),
            fade_length_ms: Some(0),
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
        unsafe {
            sys::ffmpeg_bridge_seek_ms(self.handle, ms);
        }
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
}