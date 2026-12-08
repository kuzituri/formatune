pub mod aopsf;
pub mod demo;
pub mod ftm;
pub mod gme;
pub mod gsf;
pub mod midi;
pub mod mp3;
pub mod openmpt;
pub mod psf;
pub mod sexypsf;
pub mod twosf;
pub mod usf;
pub mod vgmstream;
pub mod xmp;

use crate::metadata::{DecoderSettings, TrackMetadata};

/// Common decoder interface for all retro game music and tracker formats.
/// Designed so additional backends (SID, libvgm, OpenMPT, etc.) can plug in cleanly.
pub trait AudioDecoder: Send {
    fn format_name(&self) -> String;
    fn track_count(&self) -> usize;
    fn current_track(&self) -> usize;
    fn start_track(&mut self, index: usize) -> Result<(), String>;
    fn track_metadata(&self, index: usize) -> TrackMetadata;
    fn voice_names(&self) -> Vec<String>;
    fn set_mute_mask(&mut self, mask: u32);
    fn set_tempo(&mut self, tempo: f64);
    fn set_stereo_depth(&mut self, depth: f64);
    fn set_echo_enabled(&mut self, _enabled: bool) {}
    fn apply_decoder_settings(&mut self, _settings: &DecoderSettings) {}
    fn seek_ms(&mut self, ms: u64) -> Result<(), String>;
    fn render_i16(&mut self, out: &mut [i16]) -> Result<(), String>;
}

/// Supported file extensions for UI filtering & hints.
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    // GME (Console chiptunes & SPC)
    "nsf", "nsfe", "spc", "gbs", "vgm", "vgz", "hes", "ay", "gym", "kss", "sap",
    // Highly Experimental (PS1 / PS2)
    "psf", "minipsf", "psf2", "minipsf2",
    // viogsf (GBA)
    "gsf", "minigsf",
    // OpenMPT / libxmp (Tracker Modules)
    "mptm", "mod", "xm", "s3m", "it", "med", "stm", "mtm", "ult", "669", "far", "okt", "ptm", "mdl",
    "imf", "amf", "dbm", "umx",
    // RustySynth (MIDI)
    "mid", "midi", "smf", "rmi",
    // VGMStream (Console stream audio)
    "brstm", "bcstm", "bfstm", "adx", "hca", "dsp", "idsp", "vag", "xa", "wav", "fsb", "wem",
    "str", "aix", "genh", "hps", "ast", "rsd", "rwsd", "lwav",
];

pub fn is_supported_extension(ext: &str) -> bool {
    let lower = ext.trim_start_matches('.').to_ascii_lowercase();
    SUPPORTED_EXTENSIONS.iter().any(|&e| e == lower)
}
