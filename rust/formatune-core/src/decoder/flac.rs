use std::ffi::c_void;
use std::ptr;

use formatune_vgmstream_sys as sys;

use crate::decoder::{capture_triggered_wave, AudioDecoder, CHANNEL_WAVE_SAMPLES};
use crate::metadata::TrackMetadata;

/// Returns true if `data` starts with the native FLAC stream marker (`fLaC`).
pub fn looks_like_flac(data: &[u8]) -> bool {
    data.len() >= 4 && &data[0..4] == b"fLaC"
}

/// Standalone FLAC decoder backed by `dr_flac` (Public Domain / MIT-0).
pub struct FlacDecoder {
    handle: *mut c_void,
    /// Backing memory kept alive for `drflac_open_memory`
    _data: Box<[u8]>,
    file_name: String,
    src_sample_rate: u32,
    output_sample_rate: u32,
    src_channels: usize,
    bits_per_sample: u32,
    total_frames: u64,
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

unsafe impl Send for FlacDecoder {}

impl Drop for FlacDecoder {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                sys::drflac_bridge_close(self.handle);
            }
            self.handle = ptr::null_mut();
        }
    }
}

impl FlacDecoder {
    pub fn open_bytes(
        data: &[u8],
        output_sample_rate: u32,
        file_name: &str,
    ) -> Result<Self, String> {
        if data.len() < 4 {
            return Err("File too small to be a FLAC".to_string());
        }
        let owned: Box<[u8]> = data.to_vec().into_boxed_slice();
        let mut sr: u32 = 0;
        let mut ch: u32 = 0;
        let mut bps: u32 = 0;
        let mut total_frames: u64 = 0;
        let handle = unsafe {
            sys::drflac_bridge_open(
                owned.as_ptr(),
                owned.len(),
                &mut sr,
                &mut ch,
                &mut bps,
                &mut total_frames,
            )
        };
        if handle.is_null() || sr == 0 || ch == 0 {
            return Err(format!("dr_flac could not decode '{}'", file_name));
        }

        let tags = parse_flac_vorbis_comments(&owned);
        let scope_ch = (ch as usize).clamp(1, 8);

        Ok(Self {
            handle,
            _data: owned,
            file_name: file_name.to_string(),
            src_sample_rate: sr,
            output_sample_rate: output_sample_rate.max(8000),
            src_channels: ch as usize,
            bits_per_sample: bps,
            total_frames,
            tempo: 1.0,
            mute_mask: 0,
            resample_buf: Vec::with_capacity(2048),
            resample_phase: 0.0,
            raw_scratch: Vec::new(),
            title: tags.title,
            artist: tags.artist,
            album: tags.album,
            copyright: tags.copyright,
            comment: tags.comment,
            scope_ring: vec![[0.0; 256]; scope_ch],
            scope_pos: 0,
            channel_waves: vec![[0.0; CHANNEL_WAVE_SAMPLES]; scope_ch],
        })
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
            // Downmix 3..=8ch FLAC (FL, FR, FC, LFE, BL/SL, BR/SR, ...) to stereo
            let mut l = 0.0f32;
            let mut r = 0.0f32;
            for c in 0..ch {
                if c < 32 && (self.mute_mask & (1u32 << c)) != 0 {
                    continue;
                }
                let s = self.raw_scratch[frame_base + c];
                match c {
                    0 => l += s,              // Front Left
                    1 => r += s,              // Front Right
                    2 => {
                        l += s * 0.7071;      // Front Center
                        r += s * 0.7071;
                    }
                    3 => {
                        l += s * 0.5;         // LFE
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
            sys::drflac_bridge_read_f32(self.handle, self.raw_scratch.as_mut_ptr(), frames as u64)
        } as usize;

        if got == 0 {
            // Loop cleanly if LoopFadeController keeps requesting
            unsafe {
                sys::drflac_bridge_seek(self.handle, 0);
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

impl AudioDecoder for FlacDecoder {
    fn format_name(&self) -> String {
        "FLAC".to_string()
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
            .unwrap_or("FLAC Track")
            .to_string();

        let duration_ms = if self.src_sample_rate > 0 && self.total_frames > 0 {
            Some((self.total_frames.saturating_mul(1000)) / self.src_sample_rate as u64)
        } else {
            None
        };

        let system = if self.bits_per_sample > 0 {
            format!(
                "FLAC ({} Hz, {}-bit, {}ch)",
                self.src_sample_rate, self.bits_per_sample, self.src_channels
            )
        } else {
            format!("FLAC ({} Hz, {}ch)", self.src_sample_rate, self.src_channels)
        };

        TrackMetadata {
            track_index: 0,
            track_count: 1,
            format: "FLAC".to_string(),
            system,
            game: if self.album.is_empty() {
                "FLAC Audio".to_string()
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
        let target_frame = (ms.saturating_mul(self.src_sample_rate as u64)) / 1000;
        let clamped = if self.total_frames > 0 {
            target_frame.min(self.total_frames.saturating_sub(1))
        } else {
            target_frame
        };
        unsafe {
            sys::drflac_bridge_seek(self.handle, clamped);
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

#[derive(Default)]
struct FlacVorbisTags {
    title: String,
    artist: String,
    album: String,
    copyright: String,
    comment: String,
}

/// Parses the FLAC `VORBIS_COMMENT` metadata block (type 4) from a native FLAC stream.
fn parse_flac_vorbis_comments(data: &[u8]) -> FlacVorbisTags {
    let mut tags = FlacVorbisTags::default();
    if !looks_like_flac(data) {
        return tags;
    }

    let mut pos = 4usize;
    while pos + 4 <= data.len() {
        let header = data[pos];
        let is_last = (header & 0x80) != 0;
        let block_type = header & 0x7F;
        let block_len = ((data[pos + 1] as usize) << 16)
            | ((data[pos + 2] as usize) << 8)
            | (data[pos + 3] as usize);
        pos += 4;
        if pos + block_len > data.len() {
            break;
        }

        if block_type == 4 {
            let block = &data[pos..pos + block_len];
            let mut off = 0usize;
            if off + 4 <= block.len() {
                let vendor_len = u32::from_le_bytes([
                    block[off],
                    block[off + 1],
                    block[off + 2],
                    block[off + 3],
                ]) as usize;
                off = off.saturating_add(4).saturating_add(vendor_len);
            }
            if off + 4 <= block.len() {
                let count = u32::from_le_bytes([
                    block[off],
                    block[off + 1],
                    block[off + 2],
                    block[off + 3],
                ]) as usize;
                off += 4;
                for _ in 0..count.min(256) {
                    if off + 4 > block.len() {
                        break;
                    }
                    let len = u32::from_le_bytes([
                        block[off],
                        block[off + 1],
                        block[off + 2],
                        block[off + 3],
                    ]) as usize;
                    off += 4;
                    if off + len > block.len() {
                        break;
                    }
                    if let Ok(entry) = std::str::from_utf8(&block[off..off + len]) {
                        if let Some((k, v)) = entry.split_once('=') {
                            let val = v.trim();
                            if !val.is_empty() {
                                match k.trim().to_ascii_uppercase().as_str() {
                                    "TITLE" if tags.title.is_empty() => {
                                        tags.title = val.to_string();
                                    }
                                    "ARTIST" | "ALBUMARTIST" | "COMPOSER"
                                        if tags.artist.is_empty() =>
                                    {
                                        tags.artist = val.to_string();
                                    }
                                    "ALBUM" if tags.album.is_empty() => {
                                        tags.album = val.to_string();
                                    }
                                    "COPYRIGHT" if tags.copyright.is_empty() => {
                                        tags.copyright = val.to_string();
                                    }
                                    "COMMENT" | "DESCRIPTION" if tags.comment.is_empty() => {
                                        tags.comment = val.to_string();
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    off += len;
                }
            }
            break;
        }

        pos += block_len;
        if is_last {
            break;
        }
    }

    tags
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

    /// Builds a valid minimal 16-bit 44.1kHz stereo FLAC with VORBIS_COMMENT tags
    /// and a single CONSTANT-subframe audio frame (192 samples: L = +10000, R = -8000).
    fn build_test_flac() -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"fLaC");

        // 1. STREAMINFO metadata block (type 0, not last, length 34)
        let mut si = [0u8; 34];
        let block_size: u16 = 192;
        si[0..2].copy_from_slice(&block_size.to_be_bytes()); // min block size
        si[2..4].copy_from_slice(&block_size.to_be_bytes()); // max block size
        // min/max frame size = 0 (bytes 4..10)
        // sample_rate (20 bits) = 44100 (0x0AC44)
        // channels-1 (3 bits) = 1 (stereo)
        // bps-1 (5 bits) = 15 (16-bit)
        // total_samples (36 bits) = 192
        let sr: u64 = 44_100;
        let ch_m1: u64 = 1;
        let bps_m1: u64 = 15;
        let total: u64 = 192;
        let packed: u64 = (sr << 44) | (ch_m1 << 41) | (bps_m1 << 36) | total;
        si[10..18].copy_from_slice(&packed.to_be_bytes());
        // MD5 = zeros (bytes 18..34)
        out.push(0x00); // not last, type 0 (STREAMINFO)
        out.extend_from_slice(&[0x00, 0x00, 34]);
        out.extend_from_slice(&si);

        // 2. VORBIS_COMMENT metadata block (type 4, last)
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
        out.push(0x80 | 4); // last block, type 4 (VORBIS_COMMENT)
        let vc_len = vc.len();
        out.push(((vc_len >> 16) & 0xFF) as u8);
        out.push(((vc_len >> 8) & 0xFF) as u8);
        out.push((vc_len & 0xFF) as u8);
        out.extend_from_slice(&vc);

        // 3. Single FLAC audio frame: fixed blocksize=192, 44.1kHz, 2ch independent, 16-bit
        let mut frame = Vec::new();
        frame.push(0xFF);
        frame.push(0xF8); // sync 14-bit + reserved 0 + blocking strategy 0 (fixed)
        frame.push(0x19); // blocksize code 0b0001 (192) | sample rate code 0b1001 (44.1kHz)
        frame.push(0x18); // channel assignment 0b0001 (2ch L/R) | sample size 0b100 (16-bit) | reserved 0
        frame.push(0x00); // frame number 0 (UTF-8 coded)
        let crc8 = crc8_flac(&frame);
        frame.push(crc8);

        // Subframe 0 (Left): 0-bit pad + type 0b000000 (CONSTANT) + wasted 0 = 0x00, then 16-bit signed +10000
        frame.push(0x00);
        frame.extend_from_slice(&(10000i16).to_be_bytes());
        // Subframe 1 (Right): CONSTANT, 16-bit signed -8000
        frame.push(0x00);
        frame.extend_from_slice(&(-8000i16).to_be_bytes());

        let crc16 = crc16_flac(&frame);
        frame.extend_from_slice(&crc16.to_be_bytes());
        out.extend_from_slice(&frame);

        out
    }

    #[test]
    fn flac_decodes_metadata_audio_mute_and_seek() {
        let data = build_test_flac();
        assert!(looks_like_flac(&data));

        let mut dec = FlacDecoder::open_bytes(&data, 44_100, "test_track.flac")
            .expect("FlacDecoder should open valid FLAC");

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

        // Mute Left channel (bit 0) and seek back to 0
        dec.set_mute_mask(1);
        dec.seek_ms(0).expect("seek should succeed");
        let mut muted_pcm = vec![0i16; 32 * 2];
        dec.render_i16(&mut muted_pcm).expect("render after mute should succeed");
        assert!(
            muted_pcm.chunks_exact(2).all(|lr| lr[0] == 0),
            "left channel should be muted"
        );
        assert!(
            muted_pcm.chunks_exact(2).any(|lr| lr[1] < -4000),
            "right channel should remain active"
        );
    }
}