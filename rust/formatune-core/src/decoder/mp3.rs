use std::ffi::c_void;
use std::ptr;

use formatune_vgmstream_sys as sys;

use crate::decoder::{capture_triggered_wave, AudioDecoder, CHANNEL_WAVE_SAMPLES};
use crate::metadata::TrackMetadata;

/// Standalone MP3 decoder backed by `dr_mp3` (Public Domain / MIT-0).
pub struct Mp3Decoder {
    handle: *mut c_void,
    /// Backing memory kept alive for `drmp3_init_memory`
    _data: Box<[u8]>,
    file_name: String,
    src_sample_rate: u32,
    output_sample_rate: u32,
    src_channels: usize,
    total_frames: u64,
    tempo: f64,
    mute_mask: u32,
    resample_buf: Vec<[f32; 2]>,
    resample_phase: f64,
    raw_scratch: Vec<f32>,
    title: String,
    artist: String,
    album: String,
    scope_ring: [[f32; 256]; 2],
    scope_pos: usize,
    channel_waves: [[f32; CHANNEL_WAVE_SAMPLES]; 2],
}

unsafe impl Send for Mp3Decoder {}

impl Drop for Mp3Decoder {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                sys::drmp3_bridge_close(self.handle);
            }
            self.handle = ptr::null_mut();
        }
    }
}

impl Mp3Decoder {
    pub fn open_bytes(
        data: &[u8],
        output_sample_rate: u32,
        file_name: &str,
    ) -> Result<Self, String> {
        if data.len() < 16 {
            return Err("File too small to be an MP3".to_string());
        }
        let owned: Box<[u8]> = data.to_vec().into_boxed_slice();
        let mut sr: u32 = 0;
        let mut ch: u32 = 0;
        let mut total_frames: u64 = 0;
        let handle = unsafe {
            sys::drmp3_bridge_open(
                owned.as_ptr(),
                owned.len(),
                &mut sr,
                &mut ch,
                &mut total_frames,
            )
        };
        if handle.is_null() || sr == 0 || ch == 0 {
            return Err(format!("dr_mp3 could not decode '{}'", file_name));
        }

        let (title, artist, album) = parse_id3v1(&owned);

        Ok(Self {
            handle,
            _data: owned,
            file_name: file_name.to_string(),
            src_sample_rate: sr,
            output_sample_rate: output_sample_rate.max(8000),
            src_channels: ch as usize,
            total_frames,
            tempo: 1.0,
            mute_mask: 0,
            resample_buf: Vec::with_capacity(2048),
            resample_phase: 0.0,
            raw_scratch: Vec::new(),
            title,
            artist,
            album,
            scope_ring: [[0.0; 256]; 2],
            scope_pos: 0,
            channel_waves: [[0.0; CHANNEL_WAVE_SAMPLES]; 2],
        })
    }

    fn pull_source_frames(&mut self, frames: usize) {
        let ch = self.src_channels.max(1);
        let needed = frames * ch;
        if self.raw_scratch.len() < needed {
            self.raw_scratch.resize(needed, 0.0);
        }
        let got = unsafe {
            sys::drmp3_bridge_read_f32(self.handle, self.raw_scratch.as_mut_ptr(), frames as u64)
        } as usize;

        if got == 0 {
            // Loop cleanly if LoopFadeController keeps requesting
            unsafe {
                sys::drmp3_bridge_seek(self.handle, 0);
            }
            for _ in 0..frames {
                self.resample_buf.push([0.0, 0.0]);
            }
            return;
        }

        let step = (got / 256).max(1);
        for i in (0..got).step_by(step) {
            let (mut l, mut r) = if ch == 1 {
                let s = self.raw_scratch[i];
                (s, s)
            } else {
                (self.raw_scratch[i * ch], self.raw_scratch[i * ch + 1])
            };
            if (self.mute_mask & 1) != 0 {
                l = 0.0;
            }
            if ch > 1 && (self.mute_mask & 2) != 0 {
                r = 0.0;
            }
            let idx = self.scope_pos & 255;
            self.scope_ring[0][idx] = l.clamp(-1.0, 1.0);
            self.scope_ring[1][idx] = r.clamp(-1.0, 1.0);
            self.scope_pos = self.scope_pos.wrapping_add(1);
        }
        let mut linear = [0.0f32; 256];
        let wave_ch = if ch == 1 { 1 } else { 2 };
        for c in 0..wave_ch {
            if (self.mute_mask & (1u32 << c)) != 0 {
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
            let (mut l, mut r) = if ch == 1 {
                let s = self.raw_scratch[i];
                (s, s)
            } else {
                (self.raw_scratch[i * ch], self.raw_scratch[i * ch + 1])
            };
            if (self.mute_mask & 1) != 0 {
                l = 0.0;
            }
            if (self.mute_mask & 2) != 0 {
                r = 0.0;
            }
            self.resample_buf.push([l * 32767.0, r * 32767.0]);
        }
    }
}

impl AudioDecoder for Mp3Decoder {
    fn format_name(&self) -> String {
        "MP3".to_string()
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
            .split('.')
            .next()
            .unwrap_or("MP3 Track")
            .to_string();

        let duration_ms = if self.src_sample_rate > 0 && self.total_frames > 0 {
            Some((self.total_frames * 1000) / self.src_sample_rate as u64)
        } else {
            None
        };

        TrackMetadata {
            track_index: 0,
            track_count: 1,
            format: "MP3".to_string(),
            system: format!(
                "MPEG Layer III ({} Hz, {}ch)",
                self.src_sample_rate, self.src_channels
            ),
            game: if self.album.is_empty() {
                "MP3 Audio".to_string()
            } else {
                self.album.clone()
            },
            song: if self.title.is_empty() {
                base_name
            } else {
                self.title.clone()
            },
            author: self.artist.clone(),
            copyright: String::new(),
            comment: String::new(),
            length_ms: duration_ms,
            intro_length_ms: None,
            loop_length_ms: None,
            play_length_ms: duration_ms.unwrap_or(180_000),
            fade_length_ms: Some(0),
        }
    }

    fn voice_names(&self) -> Vec<String> {
        if self.src_channels == 1 {
            vec!["Mono".to_string()]
        } else {
            vec!["Left".to_string(), "Right".to_string()]
        }
    }

    fn channel_waveforms(&self, out: &mut Vec<f32>) -> usize {
        out.clear();
        let count = if self.src_channels == 1 { 1 } else { 2 };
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
        unsafe {
            sys::drmp3_bridge_seek(self.handle, target_frame);
        }
        self.resample_buf.clear();
        self.resample_phase = 0.0;
        self.scope_ring = [[0.0; 256]; 2];
        self.scope_pos = 0;
        self.channel_waves = [[0.0; CHANNEL_WAVE_SAMPLES]; 2];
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

fn parse_id3v1(data: &[u8]) -> (String, String, String) {
    if data.len() < 128 {
        return (String::new(), String::new(), String::new());
    }
    let tail = &data[data.len() - 128..];
    if &tail[0..3] != b"TAG" {
        return (String::new(), String::new(), String::new());
    }
    let clean = |slice: &[u8]| -> String {
        let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
        String::from_utf8_lossy(&slice[..end]).trim().to_string()
    };
    (clean(&tail[3..33]), clean(&tail[33..63]), clean(&tail[63..93]))
}
