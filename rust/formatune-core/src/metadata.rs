use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::dsp::eq::EqConfig;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackMetadata {
    pub track_index: usize,
    pub track_count: usize,
    pub format: String,
    pub system: String,
    pub game: String,
    pub song: String,
    pub author: String,
    pub copyright: String,
    pub comment: String,
    /// Explicit total length in milliseconds, if known.
    pub length_ms: Option<u64>,
    /// Intro section length in milliseconds, if known.
    pub intro_length_ms: Option<u64>,
    /// Looping section length in milliseconds, if known.
    pub loop_length_ms: Option<u64>,
    /// Recommended play length in milliseconds.
    pub play_length_ms: u64,
    /// Suggested fade length in milliseconds, if known.
    pub fade_length_ms: Option<u64>,
}

impl Default for TrackMetadata {
    fn default() -> Self {
        Self {
            track_index: 0,
            track_count: 1,
            format: "UNKNOWN".to_string(),
            system: String::new(),
            game: String::new(),
            song: "Untitled".to_string(),
            author: String::new(),
            copyright: String::new(),
            comment: String::new(),
            length_ms: None,
            intro_length_ms: None,
            loop_length_ms: None,
            play_length_ms: 150_000,
            fade_length_ms: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceInfo {
    pub index: usize,
    pub name: String,
    pub muted: bool,
    pub solo: bool,
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LoopMode {
    Finite,
    Infinite,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecoderSettings {
    /// GME: enable high-accuracy synthesis (SPC700 / NES / etc.).
    #[serde(default = "default_true")]
    pub gme_accuracy: bool,
    /// GME (SPC700): enable SNES DSP hardware echo.
    #[serde(default = "default_true")]
    pub gme_echo_enabled: bool,
    /// PSF1: force built-in open-source HLE BIOS (sexypsf) even if a custom hebios.bin is loaded.
    #[serde(default)]
    pub psf_prefer_hle: bool,
    /// PSF / PSF2 (SPU): enable PlayStation SPU hardware reverb.
    #[serde(default = "default_true")]
    pub psf_reverb_enabled: bool,
    /// libxmp: interpolation mode (0 = Nearest, 1 = Linear, 2 = Cubic Spline).
    #[serde(default = "default_xmp_interp")]
    pub xmp_interp: u32,
    /// libxmp: enable Amiga / DSP low-pass filter.
    #[serde(default = "default_true")]
    pub xmp_dsp_lowpass: bool,
    /// libxmp: stereo separation percentage (0 = mono .. 100 = full hard pan).
    #[serde(default = "default_xmp_mix")]
    pub xmp_stereo_mix: u32,
    /// vgmstream: ignore embedded loop points (play once).
    #[serde(default)]
    pub vgmstream_ignore_loop: bool,
    /// vgmstream: force looping even when stream has no loop points.
    #[serde(default)]
    pub vgmstream_force_loop: bool,
    /// viogsf (GBA): DirectSound FIFO interpolation filter.
    #[serde(default = "default_true")]
    pub gsf_interpolation: bool,
    /// viogsf (GBA): GB APU declicking (pop-noise reduction).
    #[serde(default = "default_true")]
    pub gsf_declicking: bool,
    /// viogsf (GBA): low-pass filter strength (0.0 ..= 1.0, default 0.5).
    #[serde(default = "default_gsf_filtering")]
    pub gsf_filtering: f32,
    /// vio2sf (NDS): SPU resampling interpolation (0 = None, 1 = Linear, 2 = Cosine).
    #[serde(default = "default_twosf_interp")]
    pub twosf_interp: u32,
    /// lazyusf2 (N64): enable fast HLE RSP audio (true = fast HLE, false = accurate LLE).
    #[serde(default = "default_true")]
    pub usf_hle_audio: bool,
    /// Per-decoder output gain multipliers (0.0..=2.0, default 1.0).
    #[serde(default = "default_volume")]
    pub gme_volume: f32,
    #[serde(default = "default_volume")]
    pub vgmstream_volume: f32,
    #[serde(default = "default_volume")]
    pub xmp_volume: f32,
    #[serde(default = "default_volume")]
    pub openmpt_volume: f32,
    #[serde(default = "default_volume")]
    pub ftm_volume: f32,
    #[serde(default = "default_volume")]
    pub gsf_volume: f32,
    #[serde(default = "default_volume")]
    pub twosf_volume: f32,
    #[serde(default = "default_volume")]
    pub usf_volume: f32,
    #[serde(default = "default_volume")]
    pub psf_volume: f32,
    #[serde(default = "default_volume")]
    pub midi_volume: f32,
    #[serde(default = "default_volume")]
    pub ffmpeg_volume: f32,
    /// Per-format output gain multipliers (0.0..=2.0, default 1.0), keyed by uppercase format/extension (e.g. "SPC", "NSF", "MP3").
    #[serde(default)]
    pub format_volumes: BTreeMap<String, f32>,
}

fn default_true() -> bool {
    true
}
fn default_xmp_interp() -> u32 {
    2
}
fn default_xmp_mix() -> u32 {
    70
}
fn default_gsf_filtering() -> f32 {
    0.5
}
fn default_twosf_interp() -> u32 {
    2
}
fn default_volume() -> f32 {
    1.0
}

impl Default for DecoderSettings {
    fn default() -> Self {
        Self {
            gme_accuracy: true,
            gme_echo_enabled: true,
            psf_prefer_hle: false,
            psf_reverb_enabled: true,
            xmp_interp: 2,
            xmp_dsp_lowpass: true,
            xmp_stereo_mix: 70,
            vgmstream_ignore_loop: false,
            vgmstream_force_loop: false,
            gsf_interpolation: true,
            gsf_declicking: true,
            gsf_filtering: 0.5,
            twosf_interp: 2,
            usf_hle_audio: true,
            gme_volume: 1.0,
            vgmstream_volume: 1.0,
            xmp_volume: 1.0,
            openmpt_volume: 1.0,
            ftm_volume: 1.0,
            gsf_volume: 1.0,
            twosf_volume: 1.0,
            usf_volume: 1.0,
            psf_volume: 1.0,
            midi_volume: 1.0,
            ffmpeg_volume: 1.0,
            format_volumes: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackConfig {
    /// Tempo multiplier (0.25 ..= 2.0), independent of pitch unless linked.
    pub tempo: f64,
    /// Pitch shift in semitones (-12.0 ..= 12.0).
    pub pitch_semitones: f64,
    /// When true, changing pitch or tempo acts like tape speed (UI hint & engine sync).
    pub link_tempo_pitch: bool,
    /// Loop behavior: finite (with fade) or infinite loop.
    pub loop_mode: LoopMode,
    /// Number of loops when loop_length is available (1 ..= 10).
    pub loop_count: u32,
    /// Fallback track duration in seconds when file has no length metadata (10 ..= 600).
    pub default_length_secs: u32,
    /// Fade-out duration in seconds (0 ..= 30).
    pub fade_secs: u32,
    /// Stereo separation depth (0.0 ..= 1.0, supported by GME classic emus).
    pub stereo_depth: f64,
    /// Hardware echo / reverb toggle (SNES SPC echo, PS1/PS2 SPU reverb).
    pub echo_enabled: bool,
    /// 10-band graphic equalizer (32 Hz .. 16 kHz).
    #[serde(default)]
    pub eq: EqConfig,
    /// Per-decoder advanced settings.
    #[serde(default)]
    pub decoder_settings: DecoderSettings,
}

impl Default for PlaybackConfig {
    fn default() -> Self {
        Self {
            tempo: 1.0,
            pitch_semitones: 0.0,
            link_tempo_pitch: false,
            loop_mode: LoopMode::Finite,
            loop_count: 2,
            default_length_secs: 150,
            fade_secs: 8,
            stereo_depth: 0.2,
            echo_enabled: true,
            eq: EqConfig::default(),
            decoder_settings: DecoderSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtrackSummary {
    pub index: usize,
    pub title: String,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineSnapshot {
    pub loaded: bool,
    pub is_playing: bool,
    pub file_name: String,
    pub position_ms: u64,
    pub effective_duration_ms: u64,
    pub fade_start_ms: Option<u64>,
    pub is_fading: bool,
    pub metadata: TrackMetadata,
    pub voices: Vec<VoiceInfo>,
    #[serde(default)]
    pub has_per_channel_waveforms: bool,
    #[serde(default)]
    pub is_sequence_format: bool,
    #[serde(default)]
    pub has_direct_sequence: bool,
    pub config: PlaybackConfig,
    pub subtracks: Vec<SubtrackSummary>,
    pub psf_bios_loaded: bool,
    pub soundfont_loaded: bool,
    pub soundfont_name: String,
}
