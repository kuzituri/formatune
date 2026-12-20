use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use formatune_core::{
    is_supported_extension, DecoderSettings, EngineSnapshot, EqConfig, FormatuneEngine, LoopMode,
    PlaybackConfig, RenderStatus,
};

#[derive(Default, Clone)]
pub struct VizState {
    pub waveform: Vec<f32>,
    pub spectrum: Vec<f32>,
    pub channel_count: usize,
    pub channel_waveforms: Vec<f32>,
    pub note_channel_count: usize,
    pub channel_notes: Vec<f32>,
    pub falling_supported: bool,
    pub falling_note_count: usize,
    pub falling_speed: f32,
    pub falling_pos_ms: f64,
    pub falling_notes: Vec<f32>,
    pub position_ms: u64,
    pub is_fading: bool,
    pub is_playing: bool,
}

impl VizState {
    fn copy_from_engine(&mut self, eng: &FormatuneEngine) {
        self.waveform.clear();
        self.waveform.extend_from_slice(eng.waveform_preview());
        self.spectrum.clear();
        self.spectrum.extend_from_slice(eng.spectrum_preview());
        let (ch_count, ch_samples) = eng.channel_waveforms();
        self.channel_count = ch_count;
        self.channel_waveforms.clear();
        self.channel_waveforms.extend_from_slice(ch_samples);
        let (note_ch, note_samples) = eng.channel_notes();
        self.note_channel_count = note_ch;
        self.channel_notes.clear();
        self.channel_notes.extend_from_slice(note_samples);
        let (fsup, fcnt, fspd, fpos, fslice) = eng.falling_notes();
        self.falling_supported = fsup;
        self.falling_note_count = fcnt;
        self.falling_speed = fspd;
        self.falling_pos_ms = fpos;
        self.falling_notes.clear();
        self.falling_notes.extend_from_slice(fslice);
        self.position_ms = eng.position_ms();
        self.is_playing = eng.is_playing();
    }
}

pub struct AudioBackend {
    engine: Arc<Mutex<FormatuneEngine>>,
    viz: Arc<Mutex<VizState>>,
    master_volume: Arc<AtomicU32>,
    track_ended: Arc<AtomicBool>,
    sample_rate: u32,
    _stream: Option<Stream>,
    pub audio_device_error: Option<String>,
}

impl AudioBackend {
    pub fn new(initial_config: &PlaybackConfig, initial_volume: f32) -> Self {
        let host = cpal::default_host();
        let mut sample_rate = 44_100u32;
        let mut stream_setup: Option<(cpal::Device, cpal::SupportedStreamConfig)> = None;
        let mut audio_device_error = None;

        match host.default_output_device() {
            Some(device) => match device.default_output_config() {
                Ok(cfg) => {
                    sample_rate = cfg.sample_rate().0.clamp(22_050, 96_000);
                    stream_setup = Some((device, cfg));
                }
                Err(e) => {
                    audio_device_error = Some(format!("Audio config error: {e}"));
                }
            },
            None => {
                audio_device_error = Some("No audio output device found".to_string());
            }
        }

        let mut eng = FormatuneEngine::new(sample_rate);
        apply_playback_config(&mut eng, initial_config);
        let engine = Arc::new(Mutex::new(eng));
        let viz = Arc::new(Mutex::new(VizState::default()));
        let master_volume = Arc::new(AtomicU32::new(initial_volume.clamp(0.0, 1.5).to_bits()));
        let track_ended = Arc::new(AtomicBool::new(false));

        let stream = if let Some((device, supported_cfg)) = stream_setup {
            let channels = supported_cfg.channels() as usize;
            let sample_format = supported_cfg.sample_format();
            let config: StreamConfig = supported_cfg.into();
            match build_stream(
                &device,
                &config,
                sample_format,
                channels,
                Arc::clone(&engine),
                Arc::clone(&viz),
                Arc::clone(&master_volume),
                Arc::clone(&track_ended),
            ) {
                Ok(s) => {
                    if let Err(e) = s.play() {
                        audio_device_error = Some(format!("Audio stream play error: {e}"));
                        None
                    } else {
                        Some(s)
                    }
                }
                Err(e) => {
                    audio_device_error = Some(format!("Audio stream build error: {e}"));
                    None
                }
            }
        } else {
            None
        };

        Self {
            engine,
            viz,
            master_volume,
            track_ended,
            sample_rate,
            _stream: stream,
            audio_device_error,
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn set_master_volume(&self, vol: f32) {
        self.master_volume
            .store(vol.clamp(0.0, 1.5).to_bits(), Ordering::Relaxed);
    }

    pub fn take_track_ended(&self) -> bool {
        self.track_ended.swap(false, Ordering::AcqRel)
    }

    pub fn viz_snapshot(&self) -> VizState {
        self.viz.lock().map(|v| v.clone()).unwrap_or_default()
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        self.engine
            .lock()
            .map(|e| e.snapshot())
            .unwrap_or_else(|_| FormatuneEngine::new(self.sample_rate).snapshot())
    }

    pub fn load_demo(&self) -> Result<EngineSnapshot, String> {
        let mut eng = self.engine.lock().map_err(|e| e.to_string())?;
        let snap = eng.load_demo()?;
        eng.set_playing(true);
        self.track_ended.store(false, Ordering::Release);
        if let Ok(mut viz) = self.viz.lock() {
            viz.copy_from_engine(&eng);
            viz.is_fading = snap.is_fading;
        }
        Ok(eng.snapshot())
    }

    pub fn load_file(&self, path: &Path) -> Result<(EngineSnapshot, Vec<u8>, HashMap<String, Vec<u8>>), String> {
        let data = fs::read(path).map_err(|e| format!("Failed to read file: {e}"))?;
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string();
        let libs = collect_companion_libs(path);

        let mut eng = self.engine.lock().map_err(|e| e.to_string())?;
        let snap = eng.load_bytes_with_libs(&data, &file_name, &libs)?;
        eng.set_playing(true);
        self.track_ended.store(false, Ordering::Release);
        if let Ok(mut viz) = self.viz.lock() {
            viz.copy_from_engine(&eng);
            viz.is_fading = snap.is_fading;
        }
        Ok((eng.snapshot(), data, libs))
    }

    pub fn select_track(&self, index: usize) -> Result<EngineSnapshot, String> {
        let mut eng = self.engine.lock().map_err(|e| e.to_string())?;
        let snap = eng.select_track(index)?;
        eng.set_playing(true);
        self.track_ended.store(false, Ordering::Release);
        if let Ok(mut viz) = self.viz.lock() {
            viz.copy_from_engine(&eng);
            viz.is_fading = snap.is_fading;
        }
        Ok(eng.snapshot())
    }

    #[allow(dead_code)]
    pub fn set_playing(&self, playing: bool) {
        if let Ok(mut eng) = self.engine.lock() {
            eng.set_playing(playing);
            if let Ok(mut viz) = self.viz.lock() {
                viz.is_playing = eng.is_playing();
            }
        }
    }

    pub fn toggle_play_pause(&self) -> bool {
        if let Ok(mut eng) = self.engine.lock() {
            let next = !eng.is_playing();
            eng.set_playing(next);
            if let Ok(mut viz) = self.viz.lock() {
                viz.is_playing = eng.is_playing();
            }
            eng.is_playing()
        } else {
            false
        }
    }

    pub fn seek_ms(&self, ms: u64) -> Result<(), String> {
        let mut eng = self.engine.lock().map_err(|e| e.to_string())?;
        eng.seek_ms(ms)?;
        self.track_ended.store(false, Ordering::Release);
        if let Ok(mut viz) = self.viz.lock() {
            viz.copy_from_engine(&eng);
        }
        Ok(())
    }

    pub fn toggle_voice_mute(&self, index: usize) -> EngineSnapshot {
        if let Ok(mut eng) = self.engine.lock() {
            eng.toggle_voice_mute(index);
            eng.snapshot()
        } else {
            self.snapshot()
        }
    }

    pub fn toggle_voice_solo(&self, index: usize) -> EngineSnapshot {
        if let Ok(mut eng) = self.engine.lock() {
            eng.toggle_voice_solo(index);
            eng.snapshot()
        } else {
            self.snapshot()
        }
    }

    pub fn reset_mixer(&self) -> EngineSnapshot {
        if let Ok(mut eng) = self.engine.lock() {
            eng.reset_mixer();
            eng.snapshot()
        } else {
            self.snapshot()
        }
    }

    pub fn set_tempo(&self, tempo: f64) {
        if let Ok(mut eng) = self.engine.lock() {
            eng.set_tempo(tempo);
        }
    }

    pub fn set_pitch_semitones(&self, semitones: f64) {
        if let Ok(mut eng) = self.engine.lock() {
            eng.set_pitch_semitones(semitones);
        }
    }

    pub fn set_link_tempo_pitch(&self, linked: bool) {
        if let Ok(mut eng) = self.engine.lock() {
            eng.set_link_tempo_pitch(linked);
        }
    }

    pub fn reset_tempo_pitch(&self) {
        if let Ok(mut eng) = self.engine.lock() {
            eng.reset_tempo_pitch();
        }
    }

    pub fn set_loop_mode(&self, mode: LoopMode) {
        if let Ok(mut eng) = self.engine.lock() {
            eng.set_loop_mode(mode);
        }
    }

    pub fn set_loop_count(&self, count: u32) {
        if let Ok(mut eng) = self.engine.lock() {
            eng.set_loop_count(count);
        }
    }

    #[allow(dead_code)]
    pub fn set_default_length_secs(&self, secs: u32) {
        if let Ok(mut eng) = self.engine.lock() {
            eng.set_default_length_secs(secs);
        }
    }

    pub fn set_fade_secs(&self, secs: u32) {
        if let Ok(mut eng) = self.engine.lock() {
            eng.set_fade_secs(secs);
        }
    }

    pub fn set_stereo_depth(&self, depth: f64) {
        if let Ok(mut eng) = self.engine.lock() {
            eng.set_stereo_depth(depth);
        }
    }

    pub fn set_echo_enabled(&self, enabled: bool) {
        if let Ok(mut eng) = self.engine.lock() {
            eng.set_echo_enabled(enabled);
        }
    }

    pub fn set_eq_config(&self, config: EqConfig) {
        if let Ok(mut eng) = self.engine.lock() {
            eng.set_eq_config(config);
        }
    }

    pub fn set_decoder_settings(&self, settings: DecoderSettings) {
        if let Ok(mut eng) = self.engine.lock() {
            eng.set_decoder_settings(settings);
        }
    }
}

fn apply_playback_config(eng: &mut FormatuneEngine, cfg: &PlaybackConfig) {
    eng.set_link_tempo_pitch(cfg.link_tempo_pitch);
    eng.set_tempo(cfg.tempo);
    eng.set_pitch_semitones(cfg.pitch_semitones);
    eng.set_loop_mode(cfg.loop_mode);
    eng.set_loop_count(cfg.loop_count);
    eng.set_default_length_secs(cfg.default_length_secs);
    eng.set_fade_secs(cfg.fade_secs);
    eng.set_stereo_depth(cfg.stereo_depth);
    eng.set_echo_enabled(cfg.echo_enabled);
    eng.set_eq_config(cfg.eq);
    eng.set_decoder_settings(cfg.decoder_settings.clone());
}

#[allow(clippy::too_many_arguments)]
fn build_stream(
    device: &cpal::Device,
    config: &StreamConfig,
    sample_format: SampleFormat,
    channels: usize,
    engine: Arc<Mutex<FormatuneEngine>>,
    viz: Arc<Mutex<VizState>>,
    master_volume: Arc<AtomicU32>,
    track_ended: Arc<AtomicBool>,
) -> Result<Stream, cpal::BuildStreamError> {
    let err_fn = |err| {
        eprintln!("Formatune audio stream error: {err}");
    };
    let mut scratch: Vec<i16> = Vec::with_capacity(4096);

    match sample_format {
        SampleFormat::F32 => device.build_output_stream(
            config,
            move |data: &mut [f32], _| {
                render_into_buffer(
                    data.len() / channels.max(1),
                    &mut scratch,
                    &engine,
                    &viz,
                    &track_ended,
                );
                let vol = f32::from_bits(master_volume.load(Ordering::Relaxed)) / 32768.0;
                for (frame_idx, frame) in data.chunks_mut(channels.max(1)).enumerate() {
                    let l = scratch.get(frame_idx * 2).copied().unwrap_or(0) as f32 * vol;
                    let r = scratch.get(frame_idx * 2 + 1).copied().unwrap_or(0) as f32 * vol;
                    if frame.len() == 1 {
                        frame[0] = (l + r) * 0.5;
                    } else if frame.len() >= 2 {
                        frame[0] = l;
                        frame[1] = r;
                        for ch in &mut frame[2..] {
                            *ch = 0.0;
                        }
                    }
                }
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_output_stream(
            config,
            move |data: &mut [i16], _| {
                render_into_buffer(
                    data.len() / channels.max(1),
                    &mut scratch,
                    &engine,
                    &viz,
                    &track_ended,
                );
                let vol = f32::from_bits(master_volume.load(Ordering::Relaxed));
                for (frame_idx, frame) in data.chunks_mut(channels.max(1)).enumerate() {
                    let l = ((scratch.get(frame_idx * 2).copied().unwrap_or(0) as f32) * vol)
                        .clamp(-32768.0, 32767.0) as i16;
                    let r = ((scratch.get(frame_idx * 2 + 1).copied().unwrap_or(0) as f32) * vol)
                        .clamp(-32768.0, 32767.0) as i16;
                    if frame.len() == 1 {
                        frame[0] = ((l as i32 + r as i32) / 2) as i16;
                    } else if frame.len() >= 2 {
                        frame[0] = l;
                        frame[1] = r;
                        for ch in &mut frame[2..] {
                            *ch = 0;
                        }
                    }
                }
            },
            err_fn,
            None,
        ),
        SampleFormat::U16 => device.build_output_stream(
            config,
            move |data: &mut [u16], _| {
                render_into_buffer(
                    data.len() / channels.max(1),
                    &mut scratch,
                    &engine,
                    &viz,
                    &track_ended,
                );
                let vol = f32::from_bits(master_volume.load(Ordering::Relaxed));
                for (frame_idx, frame) in data.chunks_mut(channels.max(1)).enumerate() {
                    let l = ((scratch.get(frame_idx * 2).copied().unwrap_or(0) as f32) * vol)
                        .clamp(-32768.0, 32767.0) as i32
                        + 32768;
                    let r = ((scratch.get(frame_idx * 2 + 1).copied().unwrap_or(0) as f32) * vol)
                        .clamp(-32768.0, 32767.0) as i32
                        + 32768;
                    if frame.len() == 1 {
                        frame[0] = ((l + r) / 2) as u16;
                    } else if frame.len() >= 2 {
                        frame[0] = l as u16;
                        frame[1] = r as u16;
                        for ch in &mut frame[2..] {
                            *ch = 32768;
                        }
                    }
                }
            },
            err_fn,
            None,
        ),
        other => {
            eprintln!("Unsupported sample format: {other:?}");
            Err(cpal::BuildStreamError::StreamConfigNotSupported)
        }
    }
}

fn render_into_buffer(
    frames: usize,
    scratch: &mut Vec<i16>,
    engine: &Arc<Mutex<FormatuneEngine>>,
    viz: &Arc<Mutex<VizState>>,
    track_ended: &Arc<AtomicBool>,
) {
    let needed = frames * 2;
    if scratch.len() < needed {
        scratch.resize(needed, 0);
    }
    let slice = &mut scratch[..needed];
    match engine.try_lock() {
        Ok(mut eng) => {
            let status = eng.render_pcm_with_viz(slice, true);
            if status == RenderStatus::TrackEnded {
                track_ended.store(true, Ordering::Release);
            }
            if let Ok(mut v) = viz.try_lock() {
                v.copy_from_engine(&eng);
                v.is_fading = false;
            }
        }
        Err(_) => {
            slice.fill(0);
        }
    }
}

/// Loads companion library files (`.psflib`, `.psf2lib`, `.usflib`, `.2sflib`, `.gsflib`, `.m3u`, etc.)
/// from the same directory as the target track.
pub fn collect_companion_libs(path: &Path) -> HashMap<String, Vec<u8>> {
    let mut libs = HashMap::new();
    let Some(parent) = path.parent() else {
        return libs;
    };
    let Ok(entries) = fs::read_dir(parent) else {
        return libs;
    };
    const LIB_EXTS: &[&str] = &[
        "psflib", "psf2lib", "usflib", "2sflib", "gsflib", "m3u", "txt",
    ];
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(ext) = p.extension().and_then(|s| s.to_str()) else {
            continue;
        };
        if LIB_EXTS.iter().any(|&e| e.eq_ignore_ascii_case(ext)) {
            // Skip unexpectedly huge files (> 32 MB)
            if let Ok(meta) = p.metadata() {
                if meta.len() > 32 * 1024 * 1024 {
                    continue;
                }
            }
            if let (Some(name), Ok(bytes)) = (p.file_name().and_then(|s| s.to_str()), fs::read(&p))
            {
                libs.insert(name.to_string(), bytes);
            }
        }
    }
    libs
}

/// Extended list of audio/game-music extensions supported by Formatune Core (including FFmpeg, 2SF, USF, FTM).
pub fn is_desktop_supported_file(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    if is_supported_extension(ext) {
        return true;
    }
    const EXTRA_EXTS: &[&str] = &[
        // 2SF / USF / FTM
        "2sf", "mini2sf", "usf", "miniusf", "ftm", "0cc", "dnm",
        // Additional vgmstream / FFmpeg formats
        "mp3", "mp2", "mp1", "flac", "fla", "ogg", "oga", "opus", "spx",
        "m4a", "m4b", "mp4", "aac", "wma", "aiff", "aif", "aifc", "caf",
        "ape", "wv", "tta", "tak", "mpc", "mka", "webm", "ac3", "eac3", "dts",
        "svs", "psh", "scd", "awb", "msf", "sgt", "psf1", "minipsf1",
    ];
    EXTRA_EXTS.iter().any(|&e| e.eq_ignore_ascii_case(ext))
}
