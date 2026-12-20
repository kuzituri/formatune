use std::collections::HashMap;
use std::ffi::{c_int, c_void, CString};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

use flacenc::bitsink::ByteSink;
use flacenc::component::BitRepr;
use flacenc::error::Verify;
use flacenc::source::MemSource;
use mp3lame_encoder::{Bitrate, Builder as Mp3Builder, FlushNoGap, Id3Tag, InterleavedPcm, Quality};
use serde::{Deserialize, Serialize};

use crate::engine::{FormatuneEngine, RenderStatus};
use crate::metadata::{DecoderSettings, LoopMode, TrackMetadata};

const RENDER_CHUNK_FRAMES: usize = 2048;
/// Hard safety cap (30 minutes at 44.1kHz) so malformed tracks never loop infinitely during export.
const MAX_EXPORT_SECONDS: u64 = 30 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Mp3,
    Wav,
    Ogg,
    Flac,
}

impl Default for ExportFormat {
    fn default() -> Self {
        Self::Mp3
    }
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Wav => "wav",
            Self::Ogg => "ogg",
            Self::Flac => "flac",
        }
    }
}

fn default_loop_count() -> u32 {
    2
}

fn default_true() -> bool {
    true
}

fn default_fade_secs() -> u32 {
    8
}

fn default_length_secs() -> u32 {
    150
}

fn default_sample_rate() -> u32 {
    44_100
}

fn default_mp3_bitrate() -> u32 {
    192
}

fn default_ogg_quality() -> f32 {
    0.5
}

fn default_stereo_depth() -> f64 {
    0.2
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportOptions {
    #[serde(default)]
    pub format: ExportFormat,
    #[serde(default = "default_loop_count")]
    pub loop_count: u32,
    #[serde(default = "default_true")]
    pub fade_out: bool,
    #[serde(default = "default_fade_secs")]
    pub fade_secs: u32,
    #[serde(default = "default_length_secs")]
    pub default_length_secs: u32,
    #[serde(default = "default_sample_rate")]
    pub sample_rate: u32,
    #[serde(default)]
    pub track_index: usize,
    #[serde(default = "default_mp3_bitrate")]
    pub mp3_bitrate_kbps: u32,
    #[serde(default = "default_ogg_quality")]
    pub ogg_quality: f32,
    #[serde(default = "default_true")]
    pub echo_enabled: bool,
    #[serde(default = "default_stereo_depth")]
    pub stereo_depth: f64,
    #[serde(default)]
    pub decoder_settings: DecoderSettings,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: ExportFormat::Mp3,
            loop_count: 2,
            fade_out: true,
            fade_secs: 8,
            default_length_secs: 150,
            sample_rate: 44_100,
            track_index: 0,
            mp3_bitrate_kbps: 192,
            ogg_quality: 0.5,
            echo_enabled: true,
            stereo_depth: 0.2,
            decoder_settings: DecoderSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub bytes_written: u64,
    pub duration_ms: u64,
    pub sample_rate: u32,
    pub format: ExportFormat,
}

#[derive(Debug, Clone)]
pub enum ExportError {
    Cancelled,
    Failed(String),
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => write!(f, "Export cancelled"),
            Self::Failed(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for ExportError {}

/// Exports a track (either raw file bytes + companion libs, or built-in demo when `data` is `None`)
/// to `output_path` in the requested format.
///
/// `progress_cb` receives progress in `0.0..=1.0` and returns `false` to cancel.
pub fn export_track_to_file<F>(
    data: Option<&[u8]>,
    file_name: &str,
    libs: &HashMap<String, Vec<u8>>,
    options: &ExportOptions,
    output_path: &Path,
    mut progress_cb: F,
) -> Result<ExportResult, ExportError>
where
    F: FnMut(f32) -> bool,
{
    let sample_rate = options.sample_rate.clamp(22_050, 96_000);
    let mut engine = FormatuneEngine::new(sample_rate);
    engine.set_decoder_settings(options.decoder_settings.clone());
    engine.set_echo_enabled(options.echo_enabled);
    engine.set_stereo_depth(options.stereo_depth);
    engine.set_loop_mode(LoopMode::Finite);
    engine.set_loop_count(options.loop_count.clamp(1, 10));
    engine.set_default_length_secs(options.default_length_secs.clamp(10, 600));
    engine.set_fade_secs(if options.fade_out {
        options.fade_secs.clamp(1, 30)
    } else {
        0
    });

    if let Some(bytes) = data {
        engine
            .load_bytes_with_libs(bytes, file_name, libs)
            .map_err(ExportError::Failed)?;
    } else {
        engine.load_demo().map_err(ExportError::Failed)?;
    }

    if options.track_index > 0 {
        engine
            .select_track(options.track_index)
            .map_err(ExportError::Failed)?;
    }
    engine.set_playing(true);

    let snap = engine.snapshot();
    let metadata = snap.metadata.clone();
    let expected_ms = snap.effective_duration_ms.max(1_000);
    let expected_frames = ((expected_ms as u64) * (sample_rate as u64) / 1000).max(1);
    let max_frames = (expected_frames + (sample_rate as u64) * 15)
        .min(MAX_EXPORT_SECONDS * (sample_rate as u64));

    if !progress_cb(0.0) {
        return Err(ExportError::Cancelled);
    }

    let result = match options.format {
        ExportFormat::Wav => encode_wav(
            &mut engine,
            sample_rate,
            expected_frames,
            max_frames,
            output_path,
            &mut progress_cb,
        ),
        ExportFormat::Mp3 => encode_mp3(
            &mut engine,
            &metadata,
            sample_rate,
            options.mp3_bitrate_kbps,
            expected_frames,
            max_frames,
            output_path,
            &mut progress_cb,
        ),
        ExportFormat::Ogg => encode_ogg(
            &mut engine,
            &metadata,
            sample_rate,
            options.ogg_quality,
            expected_frames,
            max_frames,
            output_path,
            &mut progress_cb,
        ),
        ExportFormat::Flac => encode_flac(
            &mut engine,
            sample_rate,
            expected_frames,
            max_frames,
            output_path,
            &mut progress_cb,
        ),
    };

    if result.is_err() {
        let _ = std::fs::remove_file(output_path);
    } else {
        let _ = progress_cb(1.0);
    }
    result
}

fn write_wav_header<W: Write>(w: &mut W, sample_rate: u32, data_bytes: u32) -> std::io::Result<()> {
    let channels: u16 = 2;
    let bits_per_sample: u16 = 16;
    let byte_rate: u32 = sample_rate * (channels as u32) * (bits_per_sample as u32 / 8);
    let block_align: u16 = channels * (bits_per_sample / 8);
    let riff_size: u32 = 36u32.saturating_add(data_bytes);

    w.write_all(b"RIFF")?;
    w.write_all(&riff_size.to_le_bytes())?;
    w.write_all(b"WAVE")?;
    w.write_all(b"fmt ")?;
    w.write_all(&16u32.to_le_bytes())?; // PCM fmt chunk size
    w.write_all(&1u16.to_le_bytes())?; // PCM format = 1
    w.write_all(&channels.to_le_bytes())?;
    w.write_all(&sample_rate.to_le_bytes())?;
    w.write_all(&byte_rate.to_le_bytes())?;
    w.write_all(&block_align.to_le_bytes())?;
    w.write_all(&bits_per_sample.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&data_bytes.to_le_bytes())?;
    Ok(())
}

fn encode_wav<F: FnMut(f32) -> bool>(
    engine: &mut FormatuneEngine,
    sample_rate: u32,
    expected_frames: u64,
    max_frames: u64,
    output_path: &Path,
    progress_cb: &mut F,
) -> Result<ExportResult, ExportError> {
    let file = File::create(output_path)
        .map_err(|e| ExportError::Failed(format!("Failed to create output file: {e}")))?;
    let mut writer = BufWriter::new(file);
    write_wav_header(&mut writer, sample_rate, 0)
        .map_err(|e| ExportError::Failed(format!("Failed to write WAV header: {e}")))?;

    let mut pcm = vec![0i16; RENDER_CHUNK_FRAMES * 2];
    let mut byte_chunk = Vec::with_capacity(RENDER_CHUNK_FRAMES * 4);
    let mut total_frames: u64 = 0;

    while total_frames < max_frames {
        let status = engine.render_pcm_with_viz(&mut pcm, false);
        byte_chunk.clear();
        for &s in &pcm {
            byte_chunk.extend_from_slice(&s.to_le_bytes());
        }
        writer
            .write_all(&byte_chunk)
            .map_err(|e| ExportError::Failed(format!("WAV write failed: {e}")))?;
        total_frames += RENDER_CHUNK_FRAMES as u64;

        let progress = (total_frames as f32 / expected_frames as f32).clamp(0.0, 0.99);
        if !progress_cb(progress) {
            return Err(ExportError::Cancelled);
        }
        if status == RenderStatus::TrackEnded || status == RenderStatus::Paused {
            break;
        }
    }

    writer
        .flush()
        .map_err(|e| ExportError::Failed(format!("WAV flush failed: {e}")))?;
    let mut file = writer
        .into_inner()
        .map_err(|e| ExportError::Failed(format!("WAV finalize failed: {e}")))?;

    let data_bytes = (total_frames.saturating_mul(4)).min(u32::MAX as u64) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    file.seek(SeekFrom::Start(4))
        .and_then(|_| file.write_all(&riff_size.to_le_bytes()))
        .and_then(|_| file.seek(SeekFrom::Start(40)))
        .and_then(|_| file.write_all(&data_bytes.to_le_bytes()))
        .and_then(|_| file.flush())
        .map_err(|e| ExportError::Failed(format!("WAV header patch failed: {e}")))?;

    Ok(ExportResult {
        bytes_written: 44 + (data_bytes as u64),
        duration_ms: total_frames * 1000 / (sample_rate as u64),
        sample_rate,
        format: ExportFormat::Wav,
    })
}

fn select_mp3_bitrate(kbps: u32) -> Bitrate {
    match kbps {
        0..=112 => Bitrate::Kbps96,
        113..=144 => Bitrate::Kbps128,
        145..=176 => Bitrate::Kbps160,
        177..=224 => Bitrate::Kbps192,
        225..=288 => Bitrate::Kbps256,
        _ => Bitrate::Kbps320,
    }
}

fn encode_mp3<F: FnMut(f32) -> bool>(
    engine: &mut FormatuneEngine,
    metadata: &TrackMetadata,
    sample_rate: u32,
    bitrate_kbps: u32,
    expected_frames: u64,
    max_frames: u64,
    output_path: &Path,
    progress_cb: &mut F,
) -> Result<ExportResult, ExportError> {
    let mut builder = Mp3Builder::new()
        .ok_or_else(|| ExportError::Failed("Failed to create LAME MP3 encoder".to_string()))?;
    builder
        .set_num_channels(2)
        .map_err(|e| ExportError::Failed(format!("MP3 channels error: {e:?}")))?;
    builder
        .set_sample_rate(sample_rate)
        .map_err(|e| ExportError::Failed(format!("MP3 sample rate error: {e:?}")))?;
    builder
        .set_brate(select_mp3_bitrate(bitrate_kbps))
        .map_err(|e| ExportError::Failed(format!("MP3 bitrate error: {e:?}")))?;
    builder
        .set_quality(Quality::Best)
        .map_err(|e| ExportError::Failed(format!("MP3 quality error: {e:?}")))?;

    let title = metadata.song.as_bytes();
    let artist = metadata.author.as_bytes();
    let album = metadata.game.as_bytes();
    let _ = builder.set_id3_tag(Id3Tag {
        title,
        artist,
        album,
        album_art: &[],
        year: &[],
        comment: b"Exported by Formatune",
    });

    let mut encoder = builder
        .build()
        .map_err(|e| ExportError::Failed(format!("Failed to initialize MP3 encoder: {e:?}")))?;

    let file = File::create(output_path)
        .map_err(|e| ExportError::Failed(format!("Failed to create output file: {e}")))?;
    let mut writer = BufWriter::new(file);

    let mut pcm = vec![0i16; RENDER_CHUNK_FRAMES * 2];
    let mut mp3_buf: Vec<u8> = Vec::with_capacity(
        mp3lame_encoder::max_required_buffer_size(RENDER_CHUNK_FRAMES).max(8192),
    );
    let mut total_frames: u64 = 0;
    let mut bytes_written: u64 = 0;

    while total_frames < max_frames {
        let status = engine.render_pcm_with_viz(&mut pcm, false);

        mp3_buf.clear();
        let req = mp3lame_encoder::max_required_buffer_size(RENDER_CHUNK_FRAMES);
        mp3_buf.reserve(req);
        let encoded = encoder
            .encode(InterleavedPcm(&pcm), mp3_buf.spare_capacity_mut())
            .map_err(|e| ExportError::Failed(format!("MP3 encode failed: {e:?}")))?;
        unsafe {
            mp3_buf.set_len(encoded);
        }
        if !mp3_buf.is_empty() {
            writer
                .write_all(&mp3_buf)
                .map_err(|e| ExportError::Failed(format!("MP3 write failed: {e}")))?;
            bytes_written += mp3_buf.len() as u64;
        }

        total_frames += RENDER_CHUNK_FRAMES as u64;
        let progress = (total_frames as f32 / expected_frames as f32).clamp(0.0, 0.98);
        if !progress_cb(progress) {
            return Err(ExportError::Cancelled);
        }
        if status == RenderStatus::TrackEnded || status == RenderStatus::Paused {
            break;
        }
    }

    mp3_buf.clear();
    mp3_buf.reserve(8192);
    let flushed = encoder
        .flush::<FlushNoGap>(mp3_buf.spare_capacity_mut())
        .map_err(|e| ExportError::Failed(format!("MP3 flush failed: {e:?}")))?;
    unsafe {
        mp3_buf.set_len(flushed);
    }
    if !mp3_buf.is_empty() {
        writer
            .write_all(&mp3_buf)
            .map_err(|e| ExportError::Failed(format!("MP3 final write failed: {e}")))?;
        bytes_written += mp3_buf.len() as u64;
    }
    writer
        .flush()
        .map_err(|e| ExportError::Failed(format!("MP3 file flush failed: {e}")))?;

    Ok(ExportResult {
        bytes_written,
        duration_ms: total_frames * 1000 / (sample_rate as u64),
        sample_rate,
        format: ExportFormat::Mp3,
    })
}

struct OggWriteCtx {
    writer: BufWriter<File>,
    bytes_written: u64,
    io_error: Option<String>,
}

unsafe extern "C" fn ogg_write_callback(
    user_data: *mut c_void,
    data: *const u8,
    len: usize,
) -> c_int {
    if user_data.is_null() || data.is_null() || len == 0 {
        return 0;
    }
    let ctx = &mut *(user_data as *mut OggWriteCtx);
    let slice = std::slice::from_raw_parts(data, len);
    match ctx.writer.write_all(slice) {
        Ok(()) => {
            ctx.bytes_written += len as u64;
            0
        }
        Err(e) => {
            ctx.io_error = Some(e.to_string());
            -1
        }
    }
}

struct VorbisEncGuard(*mut c_void);

impl Drop for VorbisEncGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                formatune_vgmstream_sys::formatune_vorbis_enc_destroy(self.0);
            }
            self.0 = std::ptr::null_mut();
        }
    }
}

fn to_clean_cstring(s: &str) -> CString {
    let clean: String = s.chars().filter(|&c| c != '\0').collect();
    CString::new(clean).unwrap_or_else(|_| CString::new("").unwrap())
}

fn encode_ogg<F: FnMut(f32) -> bool>(
    engine: &mut FormatuneEngine,
    metadata: &TrackMetadata,
    sample_rate: u32,
    quality: f32,
    expected_frames: u64,
    max_frames: u64,
    output_path: &Path,
    progress_cb: &mut F,
) -> Result<ExportResult, ExportError> {
    let file = File::create(output_path)
        .map_err(|e| ExportError::Failed(format!("Failed to create output file: {e}")))?;
    let mut ctx = Box::new(OggWriteCtx {
        writer: BufWriter::new(file),
        bytes_written: 0,
        io_error: None,
    });

    let c_title = to_clean_cstring(&metadata.song);
    let c_artist = to_clean_cstring(&metadata.author);
    let c_album = to_clean_cstring(&metadata.game);

    let handle = unsafe {
        formatune_vgmstream_sys::formatune_vorbis_enc_create(
            sample_rate as c_int,
            2,
            quality.clamp(-0.1, 1.0),
            c_title.as_ptr(),
            c_artist.as_ptr(),
            c_album.as_ptr(),
            ogg_write_callback,
            (&mut *ctx as *mut OggWriteCtx) as *mut c_void,
        )
    };
    if handle.is_null() {
        return Err(ExportError::Failed(
            "Failed to initialize Ogg Vorbis encoder".to_string(),
        ));
    }
    let guard = VorbisEncGuard(handle);

    let mut pcm = vec![0i16; RENDER_CHUNK_FRAMES * 2];
    let mut total_frames: u64 = 0;

    while total_frames < max_frames {
        let status = engine.render_pcm_with_viz(&mut pcm, false);
        let rc = unsafe {
            formatune_vgmstream_sys::formatune_vorbis_enc_write_i16(
                guard.0,
                pcm.as_ptr(),
                RENDER_CHUNK_FRAMES,
            )
        };
        if rc != 0 {
            let err = ctx
                .io_error
                .take()
                .unwrap_or_else(|| "Vorbis encode failed".to_string());
            return Err(ExportError::Failed(err));
        }

        total_frames += RENDER_CHUNK_FRAMES as u64;
        let progress = (total_frames as f32 / expected_frames as f32).clamp(0.0, 0.98);
        if !progress_cb(progress) {
            return Err(ExportError::Cancelled);
        }
        if status == RenderStatus::TrackEnded || status == RenderStatus::Paused {
            break;
        }
    }

    let rc = unsafe { formatune_vgmstream_sys::formatune_vorbis_enc_finish(guard.0) };
    drop(guard);

    if rc != 0 {
        let err = ctx
            .io_error
            .take()
            .unwrap_or_else(|| "Vorbis finish failed".to_string());
        return Err(ExportError::Failed(err));
    }

    ctx.writer
        .flush()
        .map_err(|e| ExportError::Failed(format!("OGG flush failed: {e}")))?;

    Ok(ExportResult {
        bytes_written: ctx.bytes_written,
        duration_ms: total_frames * 1000 / (sample_rate as u64),
        sample_rate,
        format: ExportFormat::Ogg,
    })
}

fn encode_flac<F: FnMut(f32) -> bool>(
    engine: &mut FormatuneEngine,
    sample_rate: u32,
    expected_frames: u64,
    max_frames: u64,
    output_path: &Path,
    progress_cb: &mut F,
) -> Result<ExportResult, ExportError> {
    let mut samples_i32: Vec<i32> =
        Vec::with_capacity(((expected_frames.min(max_frames)) as usize).saturating_mul(2));
    let mut pcm = vec![0i16; RENDER_CHUNK_FRAMES * 2];
    let mut total_frames: u64 = 0;

    while total_frames < max_frames {
        let status = engine.render_pcm_with_viz(&mut pcm, false);
        samples_i32.extend(pcm.iter().map(|&s| s as i32));
        total_frames += RENDER_CHUNK_FRAMES as u64;

        let progress = (total_frames as f32 / expected_frames as f32).clamp(0.0, 1.0) * 0.80;
        if !progress_cb(progress) {
            return Err(ExportError::Cancelled);
        }
        if status == RenderStatus::TrackEnded || status == RenderStatus::Paused {
            break;
        }
    }

    if !progress_cb(0.85) {
        return Err(ExportError::Cancelled);
    }

    let config = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|(_, e)| ExportError::Failed(format!("FLAC config error: {e}")))?;
    let source = MemSource::from_samples(&samples_i32, 2, 16, sample_rate as usize);
    let flac_stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
        .map_err(|e| ExportError::Failed(format!("FLAC encode failed: {e}")))?;

    if !progress_cb(0.95) {
        return Err(ExportError::Cancelled);
    }

    let mut sink = ByteSink::new();
    flac_stream
        .write(&mut sink)
        .map_err(|e| ExportError::Failed(format!("FLAC serialize failed: {e}")))?;

    let bytes = sink.as_slice();
    std::fs::write(output_path, bytes)
        .map_err(|e| ExportError::Failed(format!("FLAC write failed: {e}")))?;

    Ok(ExportResult {
        bytes_written: bytes.len() as u64,
        duration_ms: total_frames * 1000 / (sample_rate as u64),
        sample_rate,
        format: ExportFormat::Flac,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_out_path(ext: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!("formatune_export_test_{nanos}.{ext}"))
    }

    #[test]
    fn default_export_options_match_spec() {
        let opts = ExportOptions::default();
        assert_eq!(opts.format, ExportFormat::Mp3);
        assert_eq!(opts.loop_count, 2);
        assert!(opts.fade_out);
        assert_eq!(opts.fade_secs, 8);
    }

    #[test]
    fn export_demo_to_all_four_formats() {
        let libs = HashMap::new();
        for (format, magic) in [
            (ExportFormat::Wav, b"RIFF".as_slice()),
            (ExportFormat::Ogg, b"OggS".as_slice()),
            (ExportFormat::Flac, b"fLaC".as_slice()),
            (ExportFormat::Mp3, b"ID3".as_slice()),
        ] {
            let out = temp_out_path(format.extension());
            let opts = ExportOptions {
                format,
                loop_count: 1,
                fade_out: false,
                default_length_secs: 10,
                ..Default::default()
            };
            let res = export_track_to_file(None, "Demo.chip", &libs, &opts, &out, |_| true)
                .unwrap_or_else(|e| panic!("export {:?} failed: {e}", format));
            assert!(res.bytes_written > 1024, "{:?} output too small", format);
            let data = std::fs::read(&out).expect("read exported file");
            let _ = std::fs::remove_file(&out);
            if format == ExportFormat::Mp3 {
                let is_id3 = data.starts_with(magic);
                let is_mpeg_sync = data.len() >= 2 && data[0] == 0xFF && (data[1] & 0xE0) == 0xE0;
                assert!(is_id3 || is_mpeg_sync, "MP3 output missing ID3/MPEG header");
            } else {
                assert!(
                    data.starts_with(magic),
                    "{:?} output missing expected magic header",
                    format
                );
            }
        }
    }

    #[test]
    fn export_can_be_cancelled_and_cleans_up_file() {
        let libs = HashMap::new();
        let out = temp_out_path("wav");
        let opts = ExportOptions {
            format: ExportFormat::Wav,
            loop_count: 2,
            fade_out: true,
            fade_secs: 2,
            default_length_secs: 10,
            ..Default::default()
        };
        let mut calls = 0u32;
        let res = export_track_to_file(None, "Demo.chip", &libs, &opts, &out, |_| {
            calls += 1;
            calls < 3
        });
        assert!(matches!(res, Err(ExportError::Cancelled)));
        assert!(!out.exists(), "cancelled export must delete partial file");
    }
}
