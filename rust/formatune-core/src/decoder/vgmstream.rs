use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr;
use std::sync::{Arc, OnceLock};

use formatune_vgmstream_sys as sys;

use crate::decoder::{capture_triggered_wave, AudioDecoder, CHANNEL_WAVE_SAMPLES, MAX_SCOPE_CHANNELS};
use crate::metadata::{DecoderSettings, TrackMetadata};

const VGMSTREAM_CHANNEL_RING_LEN: usize = 1024;

/// Returns the complete, deduplicated list of lowercase file extensions supported by the
/// bundled `libvgmstream` (`vgmstream_get_formats()`).
pub fn vgmstream_supported_extensions() -> &'static [&'static str] {
    static EXTS: OnceLock<Vec<&'static str>> = OnceLock::new();
    EXTS.get_or_init(|| {
        let mut count: c_int = 0;
        let raw_ptr = unsafe { sys::libvgmstream_get_extensions(&mut count) };
        if raw_ptr.is_null() || count <= 0 {
            return Vec::new();
        }
        let mut seen = HashSet::with_capacity(count as usize);
        let mut out = Vec::with_capacity(count as usize);
        let slice = unsafe { std::slice::from_raw_parts(raw_ptr, count as usize) };
        for &c_ptr in slice {
            if c_ptr.is_null() {
                continue;
            }
            if let Ok(s) = unsafe { CStr::from_ptr(c_ptr) }.to_str() {
                if !s.is_empty() && seen.insert(s) {
                    out.push(s);
                }
            }
        }
        out
    })
}

/// Returns `true` if `ext` (case-insensitive, without leading dot) is in vgmstream's format list.
pub fn is_vgmstream_extension(ext: &str) -> bool {
    static EXT_SET: OnceLock<HashSet<String>> = OnceLock::new();
    let set = EXT_SET.get_or_init(|| {
        vgmstream_supported_extensions()
            .iter()
            .map(|s| s.to_ascii_lowercase())
            .collect()
    });
    set.contains(&ext.trim_start_matches('.').to_ascii_lowercase())
}

struct MemSfData {
    bytes: Arc<Vec<u8>>,
    name: CString,
    name_str: String,
    libs: Arc<HashMap<String, Arc<Vec<u8>>>>,
}

unsafe extern "C" fn mem_sf_read(
    user_data: *mut c_void,
    dst: *mut u8,
    offset: i64,
    length: c_int,
) -> c_int {
    if user_data.is_null() || dst.is_null() || offset < 0 || length <= 0 {
        return 0;
    }
    let data = &*(user_data as *const MemSfData);
    let off = offset as usize;
    if off >= data.bytes.len() {
        return 0;
    }
    let avail = data.bytes.len() - off;
    let to_copy = avail.min(length as usize);
    ptr::copy_nonoverlapping(data.bytes.as_ptr().add(off), dst, to_copy);
    to_copy as c_int
}

unsafe extern "C" fn mem_sf_get_size(user_data: *mut c_void) -> i64 {
    if user_data.is_null() {
        return 0;
    }
    let data = &*(user_data as *const MemSfData);
    data.bytes.len() as i64
}

unsafe extern "C" fn mem_sf_get_name(user_data: *mut c_void) -> *const c_char {
    if user_data.is_null() {
        return ptr::null();
    }
    let data = &*(user_data as *const MemSfData);
    data.name.as_ptr()
}

unsafe extern "C" fn mem_sf_open(
    user_data: *mut c_void,
    filename: *const c_char,
) -> *mut sys::libstreamfile_t {
    if user_data.is_null() || filename.is_null() {
        return ptr::null_mut();
    }
    let data = &*(user_data as *const MemSfData);
    let requested = CStr::from_ptr(filename).to_string_lossy();
    let req_base = requested.rsplit(['/', '\\']).next().unwrap_or(&requested);
    let own_base = data.name_str.rsplit(['/', '\\']).next().unwrap_or(&data.name_str);
    if req_base.eq_ignore_ascii_case(own_base) {
        return create_mem_streamfile(
            Arc::clone(&data.bytes),
            &data.name_str,
            Arc::clone(&data.libs),
        );
    }
    if let Some(comp_bytes) = data.libs.get(&req_base.to_ascii_lowercase()) {
        return create_mem_streamfile(Arc::clone(comp_bytes), req_base, Arc::clone(&data.libs));
    }
    ptr::null_mut()
}

unsafe extern "C" fn mem_sf_close(libsf: *mut sys::libstreamfile_t) {
    if libsf.is_null() {
        return;
    }
    let sf = Box::from_raw(libsf);
    if !sf.user_data.is_null() {
        let _ = Box::from_raw(sf.user_data as *mut MemSfData);
    }
}

fn create_mem_streamfile(
    bytes: Arc<Vec<u8>>,
    name: &str,
    libs: Arc<HashMap<String, Arc<Vec<u8>>>>,
) -> *mut sys::libstreamfile_t {
    let safe_name = if name.is_empty() { "stream.bin" } else { name };
    let cname = CString::new(safe_name.replace('\0', "_")).unwrap_or_else(|_| CString::new("stream.bin").unwrap());
    let ud = Box::new(MemSfData {
        bytes,
        name: cname,
        name_str: safe_name.to_string(),
        libs,
    });
    let sf = Box::new(sys::libstreamfile_t {
        user_data: Box::into_raw(ud) as *mut c_void,
        read: Some(mem_sf_read),
        get_size: Some(mem_sf_get_size),
        get_name: Some(mem_sf_get_name),
        open: Some(mem_sf_open),
        close: Some(mem_sf_close),
    });
    Box::into_raw(sf)
}

pub struct VgmstreamDecoder {
    lib: *mut sys::libvgmstream_t,
    bytes: Arc<Vec<u8>>,
    libs: Arc<HashMap<String, Arc<Vec<u8>>>>,
    file_name: String,
    output_sample_rate: u32,
    src_sample_rate: u32,
    src_channels: usize,
    subsong_count: usize,
    current_track: usize,
    mute_mask: u32,
    tempo: f64,
    ignore_loop: bool,
    force_loop: bool,
    format_badge: String,
    meta_name: String,
    codec_name: String,
    stream_name: String,
    loop_flag: bool,
    loop_start: i64,
    loop_end: i64,
    stream_samples: i64,
    /// Stereo interleaved source frames after channel muting/downmixing, before rate/tempo conversion
    resample_buf: Vec<[f32; 2]>,
    resample_phase: f64,
    raw_scratch: Vec<i16>,
    channel_rings: Vec<Vec<f32>>,
    channel_waves: Vec<[f32; CHANNEL_WAVE_SAMPLES]>,
}

// Safety: VgmstreamDecoder owns its libvgmstream_t exclusively and is accessed via &mut self.
unsafe impl Send for VgmstreamDecoder {}

impl Drop for VgmstreamDecoder {
    fn drop(&mut self) {
        if !self.lib.is_null() {
            unsafe {
                sys::libvgmstream_free(self.lib);
            }
            self.lib = ptr::null_mut();
        }
    }
}

impl VgmstreamDecoder {
    pub fn open_bytes(
        data: &[u8],
        output_sample_rate: u32,
        file_name: &str,
    ) -> Result<Self, String> {
        Self::open_bytes_with_libs(data, output_sample_rate, file_name, &HashMap::new())
    }

    pub fn open_bytes_with_libs(
        data: &[u8],
        output_sample_rate: u32,
        file_name: &str,
        companion_libs: &HashMap<String, Vec<u8>>,
    ) -> Result<Self, String> {
        unsafe {
            sys::libvgmstream_set_log(sys::LIBVGMSTREAM_LOG_LEVEL_NONE, None);
        }
        let lib = unsafe { sys::libvgmstream_init() };
        if lib.is_null() {
            return Err("libvgmstream_init failed".to_string());
        }

        let bytes = Arc::new(data.to_vec());
        let libs = Arc::new(
            companion_libs
                .iter()
                .map(|(k, v)| {
                    let base = k.rsplit(['/', '\\']).next().unwrap_or(k).to_ascii_lowercase();
                    (base, Arc::new(v.clone()))
                })
                .collect::<HashMap<_, _>>(),
        );
        let format_badge = file_name
            .rsplit('.')
            .next()
            .unwrap_or("STM")
            .to_ascii_uppercase();

        let mut dec = Self {
            lib,
            bytes,
            libs,
            file_name: file_name.to_string(),
            output_sample_rate,
            src_sample_rate: output_sample_rate,
            src_channels: 2,
            subsong_count: 1,
            current_track: 0,
            mute_mask: 0,
            tempo: 1.0,
            ignore_loop: false,
            force_loop: false,
            format_badge,
            meta_name: String::new(),
            codec_name: String::new(),
            stream_name: String::new(),
            loop_flag: false,
            loop_start: 0,
            loop_end: 0,
            stream_samples: 0,
            resample_buf: Vec::with_capacity(2048),
            resample_phase: 0.0,
            raw_scratch: Vec::new(),
            channel_rings: Vec::new(),
            channel_waves: Vec::new(),
        };

        dec.open_subsong_internal(0)?;
        Ok(dec)
    }

    fn open_subsong_internal(&mut self, index: usize) -> Result<(), String> {
        let mut cfg = sys::libvgmstream_config_t {
            allow_play_forever: !self.ignore_loop,
            play_forever: !self.ignore_loop,
            ignore_loop: self.ignore_loop,
            force_loop: self.force_loop,
            force_sfmt: sys::LIBVGMSTREAM_SFMT_PCM16,
            ..Default::default()
        };

        let sf = create_mem_streamfile(Arc::clone(&self.bytes), &self.file_name, Arc::clone(&self.libs));
        let subsong_1based = (index + 1) as c_int;
        let rc = unsafe {
            sys::libvgmstream_setup(self.lib, &mut cfg);
            let res = sys::libvgmstream_open_stream(self.lib, sf, subsong_1based);
            sys::libstreamfile_close(sf);
            res
        };

        if rc < 0 {
            return Err(format!(
                "vgmstream could not open '{}' (code {rc})",
                self.file_name
            ));
        }

        let fmt_ptr = unsafe { (*self.lib).format };
        if fmt_ptr.is_null() {
            return Err("vgmstream returned null format info".to_string());
        }
        let fmt = unsafe { &*fmt_ptr };

        self.src_channels = fmt.channels.max(1) as usize;
        self.src_sample_rate = fmt.sample_rate.max(8_000) as u32;
        self.subsong_count = fmt.subsong_count.max(1) as usize;
        self.current_track = index.min(self.subsong_count.saturating_sub(1));
        self.loop_flag = fmt.loop_flag;
        self.loop_start = fmt.loop_start;
        self.loop_end = fmt.loop_end;
        self.stream_samples = fmt.stream_samples;
        self.meta_name = cchar_array_to_string(&fmt.meta_name);
        self.codec_name = cchar_array_to_string(&fmt.codec_name);
        self.stream_name = cchar_array_to_string(&fmt.stream_name);

        self.resample_buf.clear();
        self.resample_phase = 0.0;
        let scope_ch = self.src_channels.min(MAX_SCOPE_CHANNELS);
        self.channel_rings
            .resize_with(scope_ch, || vec![0.0; VGMSTREAM_CHANNEL_RING_LEN]);
        for ring in &mut self.channel_rings {
            ring.resize(VGMSTREAM_CHANNEL_RING_LEN, 0.0);
            ring.fill(0.0);
        }
        self.channel_waves
            .resize(scope_ch, [0.0; CHANNEL_WAVE_SAMPLES]);
        for w in &mut self.channel_waves {
            w.fill(0.0);
        }

        Ok(())
    }

    fn pull_source_stereo_frames(&mut self, count: usize) -> Result<(), String> {
        let ch = self.src_channels.max(1);
        let needed_samples = count * ch;
        if self.raw_scratch.len() < needed_samples {
            self.raw_scratch.resize(needed_samples, 0);
        }

        let mut filled = 0usize;
        let mut zero_retries = 0u32;

        while filled < count {
            let rem = count - filled;
            let dst = unsafe { self.raw_scratch.as_mut_ptr().add(filled * ch) as *mut c_void };
            let rc = unsafe { sys::libvgmstream_fill(self.lib, dst, rem as c_int) };
            if rc < 0 {
                return Err(format!("vgmstream fill error ({rc})"));
            }

            let (got, done) = unsafe {
                let dec = (*self.lib).decoder;
                if dec.is_null() {
                    (rem, false)
                } else {
                    ((*dec).buf_samples.clamp(0, rem as c_int) as usize, (*dec).done)
                }
            };

            filled += got;

            if filled < count || done {
                if !self.ignore_loop && done {
                    unsafe {
                        sys::libvgmstream_reset(self.lib);
                    }
                    if got == 0 {
                        zero_retries += 1;
                        if zero_retries >= 2 {
                            // Safety guard against empty/corrupt stream
                            self.raw_scratch[filled * ch..count * ch].fill(0);
                            break;
                        }
                    } else {
                        zero_retries = 0;
                    }
                } else if got == 0 {
                    // ignore_loop=true or end-of-stream: pad remaining with silence
                    self.raw_scratch[filled * ch..count * ch].fill(0);
                    break;
                }
            }
        }

        let mask = self.mute_mask;
        for f in 0..count {
            let base = f * ch;
            let (l, r) = if ch == 1 {
                let s = if (mask & 1) == 0 {
                    self.raw_scratch[base] as f32
                } else {
                    0.0
                };
                (s, s)
            } else {
                // Mix even channels to Left, odd channels to Right, applying per-channel mute mask
                let mut acc_l = 0.0f32;
                let mut acc_r = 0.0f32;
                let pairs = ((ch + 1) / 2).max(1) as f32;
                let scale = 1.0 / pairs.sqrt();
                for c in 0..ch {
                    if c < 32 && ((mask >> c) & 1) != 0 {
                        continue;
                    }
                    let sample = self.raw_scratch[base + c] as f32;
                    if c % 2 == 0 {
                        acc_l += sample * scale;
                    } else {
                        acc_r += sample * scale;
                    }
                }
                (acc_l, acc_r)
            };
            self.resample_buf.push([l, r]);
        }
        let scope_ch = ch.min(MAX_SCOPE_CHANNELS);
        if self.channel_waves.len() != scope_ch {
            self.channel_waves.resize(scope_ch, [0.0; CHANNEL_WAVE_SAMPLES]);
        }
        self.channel_rings
            .resize_with(scope_ch, || vec![0.0; VGMSTREAM_CHANNEL_RING_LEN]);
        let take = count.min(VGMSTREAM_CHANNEL_RING_LEN);
        let start_frame = count - take;
        let write_off = VGMSTREAM_CHANNEL_RING_LEN - take;
        for c in 0..scope_ch {
            let ring = &mut self.channel_rings[c];
            if ring.len() != VGMSTREAM_CHANNEL_RING_LEN {
                ring.resize(VGMSTREAM_CHANNEL_RING_LEN, 0.0);
            }
            if c < 32 && ((mask >> c) & 1) != 0 {
                ring.fill(0.0);
                self.channel_waves[c].fill(0.0);
            } else {
                if take < VGMSTREAM_CHANNEL_RING_LEN {
                    ring.copy_within(take..VGMSTREAM_CHANNEL_RING_LEN, 0);
                }
                for i in 0..take {
                    let f = start_frame + i;
                    ring[write_off + i] =
                        (self.raw_scratch[f * ch + c] as f32 / 32768.0).clamp(-1.0, 1.0);
                }
                capture_triggered_wave(ring, &mut self.channel_waves[c]);
            }
        }

        Ok(())
    }
}

impl AudioDecoder for VgmstreamDecoder {
    fn format_name(&self) -> String {
        self.format_badge.clone()
    }

    fn track_count(&self) -> usize {
        self.subsong_count
    }

    fn current_track(&self) -> usize {
        self.current_track
    }

    fn start_track(&mut self, index: usize) -> Result<(), String> {
        self.open_subsong_internal(index)
    }

    fn track_metadata(&self, index: usize) -> TrackMetadata {
        let base_name = self
            .file_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&self.file_name)
            .split('.')
            .next()
            .unwrap_or("Stream")
            .to_string();

        let song = if !self.stream_name.is_empty() {
            self.stream_name.clone()
        } else if self.subsong_count > 1 {
            format!("{base_name} — Track {}", index + 1)
        } else {
            base_name.clone()
        };

        let sr = self.src_sample_rate.max(1) as u64;
        let (length_ms, intro_length_ms, loop_length_ms, play_length_ms) =
            if self.loop_flag && self.loop_end > self.loop_start && self.loop_start >= 0 {
                let intro = (self.loop_start as u64).saturating_mul(1000) / sr;
                let loop_len = ((self.loop_end - self.loop_start) as u64).saturating_mul(1000) / sr;
                (None, Some(intro), Some(loop_len), intro + loop_len * 2)
            } else if self.stream_samples > 0 {
                let total = (self.stream_samples as u64).saturating_mul(1000) / sr;
                (Some(total), None, None, total)
            } else {
                (None, None, None, 150_000)
            };

        let system = if !self.meta_name.is_empty() {
            format!("vgmstream • {}", self.meta_name)
        } else {
            "vgmstream".to_string()
        };

        TrackMetadata {
            track_index: index.min(self.subsong_count.saturating_sub(1)),
            track_count: self.subsong_count,
            format: self.format_badge.clone(),
            system,
            game: base_name,
            song,
            author: self.codec_name.clone(),
            copyright: String::new(),
            comment: format!("{} Hz • {} ch", self.src_sample_rate, self.src_channels),
            length_ms,
            intro_length_ms,
            loop_length_ms,
            play_length_ms,
            fade_length_ms: Some(8_000),
        }
    }

    fn voice_names(&self) -> Vec<String> {
        match self.src_channels {
            1 => vec!["Mono".to_string()],
            2 => vec!["Left".to_string(), "Right".to_string()],
            n => (0..n)
                .map(|i| {
                    let pair = i / 2 + 1;
                    let side = if i % 2 == 0 { "L" } else { "R" };
                    format!("Stream {pair} ({side})")
                })
                .collect(),
        }
    }

    fn channel_waveforms(&self, out: &mut Vec<f32>) -> usize {
        let count = self.channel_waves.len().min(MAX_SCOPE_CHANNELS);
        if count == 0 {
            return 0;
        }
        out.clear();
        for ch in &self.channel_waves[..count] {
            out.extend_from_slice(ch);
        }
        count
    }

    fn set_mute_mask(&mut self, mask: u32) {
        self.mute_mask = mask;
    }

    fn set_tempo(&mut self, tempo: f64) {
        self.tempo = tempo.clamp(0.25, 2.0);
    }

    fn set_stereo_depth(&mut self, _depth: f64) {}

    fn apply_decoder_settings(&mut self, settings: &DecoderSettings) {
        let changed = self.ignore_loop != settings.vgmstream_ignore_loop
            || self.force_loop != settings.vgmstream_force_loop;
        self.ignore_loop = settings.vgmstream_ignore_loop;
        self.force_loop = settings.vgmstream_force_loop;
        if changed {
            let track = self.current_track;
            let _ = self.open_subsong_internal(track);
        }
    }

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        let target_sample = ((ms as f64) * (self.src_sample_rate as f64) / 1000.0).round() as i64;
        unsafe {
            sys::libvgmstream_seek(self.lib, target_sample.max(0));
        }
        self.resample_buf.clear();
        self.resample_phase = 0.0;
        let scope_ch = self.src_channels.min(MAX_SCOPE_CHANNELS);
        self.channel_rings
            .resize_with(scope_ch, || vec![0.0; VGMSTREAM_CHANNEL_RING_LEN]);
        for ring in &mut self.channel_rings {
            ring.resize(VGMSTREAM_CHANNEL_RING_LEN, 0.0);
            ring.fill(0.0);
        }
        self.channel_waves
            .resize(scope_ch, [0.0; CHANNEL_WAVE_SAMPLES]);
        for w in &mut self.channel_waves {
            w.fill(0.0);
        }

        Ok(())
    }

    fn render_i16(&mut self, out: &mut [i16]) -> Result<(), String> {
        let out_frames = out.len() / 2;
        if out_frames == 0 {
            return Ok(());
        }

        let rate_ratio =
            (self.src_sample_rate as f64 / self.output_sample_rate as f64) * self.tempo;

        // Fast exact-rate path
        if (rate_ratio - 1.0).abs() < 1e-4 {
            self.resample_buf.clear();
            self.resample_phase = 0.0;
            self.pull_source_stereo_frames(out_frames)?;
            for i in 0..out_frames {
                let f = self.resample_buf[i];
                out[i * 2] = f[0].round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
                out[i * 2 + 1] = f[1].round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            }
            self.resample_buf.clear();
            return Ok(());
        }

        // Batch-pull source frames for the entire chunk so channel scopes stay well-fed
        let end_phase = self.resample_phase + (out_frames as f64) * rate_ratio;
        let total_needed = end_phase.floor() as usize + 2;
        if self.resample_buf.len() < total_needed {
            let pull_count = total_needed - self.resample_buf.len();
            self.pull_source_stereo_frames(pull_count)?;
        }

        // Linear/Hermite resampled path for non-44.1kHz streams or tempo changes
        for i in 0..out_frames {
            let base = self.resample_phase.floor() as usize;
            let needed = base + 2;
            if self.resample_buf.len() < needed {
                let pull_count = needed - self.resample_buf.len();
                self.pull_source_stereo_frames(pull_count)?;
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

    /// Synthesizes a valid RIFF WAV (16-bit stereo 32kHz with smpl loop chunk) in memory
    /// to verify vgmstream decoding, sample-rate conversion, loop metadata, and channel muting.
    fn build_looping_wav() -> Vec<u8> {
        let sr = 32_000u32;
        let frames = 4096usize;
        let data_bytes = (frames * 4) as u32;
        let mut pcm = Vec::with_capacity(data_bytes as usize);
        for i in 0..frames {
            let t = i as f64 / sr as f64;
            let l = ((2.0 * std::f64::consts::PI * 440.0 * t).sin() * 14000.0) as i16;
            let r = ((2.0 * std::f64::consts::PI * 660.0 * t).sin() * 14000.0) as i16;
            pcm.extend_from_slice(&l.to_le_bytes());
            pcm.extend_from_slice(&r.to_le_bytes());
        }

        // Build smpl chunk with 1 loop from frame 512 to 4096
        let mut smpl = Vec::new();
        smpl.extend_from_slice(b"smpl");
        smpl.extend_from_slice(&60u32.to_le_bytes()); // chunk size: 36 + 24
        for _ in 0..7 {
            smpl.extend_from_slice(&0u32.to_le_bytes());
        }
        smpl.extend_from_slice(&1u32.to_le_bytes()); // num sample loops
        smpl.extend_from_slice(&0u32.to_le_bytes()); // sampler data
        // Loop struct
        smpl.extend_from_slice(&0u32.to_le_bytes()); // cue point id
        smpl.extend_from_slice(&0u32.to_le_bytes()); // type = forward
        smpl.extend_from_slice(&512u32.to_le_bytes()); // start
        smpl.extend_from_slice(&(frames as u32 - 1).to_le_bytes()); // end
        smpl.extend_from_slice(&0u32.to_le_bytes()); // fraction
        smpl.extend_from_slice(&0u32.to_le_bytes()); // play count

        let riff_size = 4 + (8 + 16) + (8 + data_bytes) + smpl.len() as u32;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&riff_size.to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        // fmt chunk
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&2u16.to_le_bytes()); // Stereo
        wav.extend_from_slice(&sr.to_le_bytes());
        wav.extend_from_slice(&(sr * 4).to_le_bytes());
        wav.extend_from_slice(&4u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        // data chunk
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        wav.extend_from_slice(&pcm);
        wav.extend_from_slice(&smpl);
        wav
    }

    #[test]
    fn vgmstream_decodes_looping_stream_and_mutes_channels() {
        let wav = build_looping_wav();
        let mut dec = VgmstreamDecoder::open_bytes(&wav, 44_100, "stage_theme.wav").unwrap();
        assert_eq!(dec.voice_names(), vec!["Left", "Right"]);
        let meta = dec.track_metadata(0);
        assert!(meta.loop_length_ms.unwrap_or(0) > 0, "Should detect smpl loop metadata");

        let mut out = vec![0i16; 2048];
        dec.render_i16(&mut out).unwrap();
        assert!(out.iter().any(|&s| s.abs() > 1000));

        let mut waves = Vec::new();
        assert_eq!(dec.channel_waveforms(&mut waves), 2);
        let ch0_min = waves[0..CHANNEL_WAVE_SAMPLES]
            .iter()
            .fold(1.0f32, |m, &v| m.min(v));
        let ch0_max = waves[0..CHANNEL_WAVE_SAMPLES]
            .iter()
            .fold(-1.0f32, |m, &v| m.max(v));
        assert!(
            ch0_min < -0.1 && ch0_max > 0.1,
            "Resampled vgmstream ch0 waveform should oscillate cleanly: min={ch0_min}, max={ch0_max}"
        );

        // Mute Left channel (bit 0) -> Left silent, Right audible
        dec.set_mute_mask(0b01);
        let mut settle = vec![0i16; 16];
        dec.render_i16(&mut settle).unwrap();
        let mut muted = vec![0i16; 2048];
        dec.render_i16(&mut muted).unwrap();
        let max_l = muted.chunks_exact(2).map(|c| c[0].abs()).max().unwrap_or(0);
        let max_r = muted.chunks_exact(2).map(|c| c[1].abs()).max().unwrap_or(0);
        assert_eq!(max_l, 0);
        assert!(max_r > 1000);

        let mut muted_waves = Vec::new();
        assert_eq!(dec.channel_waveforms(&mut muted_waves), 2);
        assert!(
            muted_waves[0..CHANNEL_WAVE_SAMPLES]
                .iter()
                .all(|&v| v == 0.0),
            "Muted vgmstream ch0 waveform should stay flat zero"
        );
    }
}
