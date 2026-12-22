pub mod aopsf;
pub mod demo;
pub mod ffmpeg;
pub mod ftm;
pub mod gme;
pub(crate) mod gme_meta;
pub mod gsf;
pub(crate) mod loader;
pub mod midi;
pub mod openmpt;
pub mod psf;
pub mod sexypsf;
pub mod twosf;
pub mod usf;
pub mod vgmstream;
pub mod xmp;

use crate::metadata::{DecoderSettings, TrackMetadata};

pub const CHANNEL_WAVE_SAMPLES: usize = 64;
pub const MAX_SCOPE_CHANNELS: usize = 48;

/// Extracts `dst.len()` points from `src` (mono float samples in -1..=1),
/// locking onto the newest rising zero-crossing with sub-sample fractional
/// interpolation for a rock-steady oscilloscope trace.
pub fn capture_triggered_wave(src: &[f32], dst: &mut [f32]) {
    let out_len = dst.len();
    if out_len == 0 {
        return;
    }
    if src.is_empty() {
        dst.fill(0.0);
        return;
    }
    // Wide timebase (stride 1..=6) compresses wave cycles horizontally and locks on newest rising edge
    let stride = (src.len() / (out_len * 2)).clamp(1, 6);
    let window = out_len * stride;
    let search_end = src.len().saturating_sub(window);
    let mut trigger_pos = search_end as f32;
    if search_end > 1 {
        let search_start = search_end.saturating_sub(512).max(1);
        let span = &src[search_start - 1..=search_end];
        let mut mean = 0.0f32;
        for &v in span {
            mean += v;
        }
        mean /= span.len() as f32;
        for i in (search_start..=search_end).rev() {
            let prev = src[i - 1];
            let curr = src[i];
            if prev <= mean && curr > mean {
                let denom = curr - prev;
                let frac = if denom > 1e-6 {
                    ((mean - prev) / denom).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                trigger_pos = (i - 1) as f32 + frac;
                break;
            }
        }
    }
    let last_idx = src.len() - 1;
    let stride_f = stride as f32;
    for (i, slot) in dst.iter_mut().enumerate() {
        let pos = trigger_pos + i as f32 * stride_f;
        let idx = (pos.floor() as usize).min(last_idx);
        let next = (idx + 1).min(last_idx);
        let t = (pos - idx as f32).clamp(0.0, 1.0);
        let sample = src[idx] + (src[next] - src[idx]) * t;
        *slot = sample.clamp(-1.0, 1.0);
    }
}

/// Common decoder interface for all retro game music and tracker formats.
/// Designed so additional backends (SID, libvgm, OpenMPT, etc.) can plug in cleanly.
pub trait AudioDecoder: Send {
    fn format_name(&self) -> String;
    fn track_count(&self) -> usize;
    fn current_track(&self) -> usize;
    fn start_track(&mut self, index: usize) -> Result<(), String>;
    fn track_metadata(&self, index: usize) -> TrackMetadata;
    fn voice_names(&self) -> Vec<String>;
    /// Writes packed row-major per-channel waveforms (`count * CHANNEL_WAVE_SAMPLES` floats
    /// in `[-1.0, 1.0]`) into `out` and returns `count` (`0` if per-channel scopes are
    /// unsupported by this decoder).
    fn channel_waveforms(&self, _out: &mut Vec<f32>) -> usize {
        0
    }
    /// Writes packed per-channel [midi_note, velocity] pairs (count * 2 floats)
    /// into out and returns count (0 to fall back to engine waveform pitch estimation).
    fn has_direct_sequence(&self) -> bool { false }
    fn channel_notes(&self, _out: &mut Vec<f32>) -> usize {
        0
    }
    fn channel_notes_at(&self, _pos_ms: u64, out: &mut Vec<f32>) -> usize {
        self.channel_notes(out)
    }
    fn supports_falling_notes(&self) -> bool { false }
    fn falling_notes_at(&self, _pos_ms: u64, _lookahead_ms: u64, _out: &mut Vec<f32>) -> usize {
        0
    }
    fn set_mute_mask(&mut self, mask: u32);
    /// Returns true if set_tempo changes musical tempo without altering pitch.
    fn supports_independent_tempo(&self) -> bool { false }
    fn set_tempo(&mut self, tempo: f64);
    fn set_stereo_depth(&mut self, depth: f64);
    fn set_echo_enabled(&mut self, _enabled: bool) {}
    fn apply_decoder_settings(&mut self, _settings: &DecoderSettings) {}
    fn seek_ms(&mut self, ms: u64) -> Result<(), String>;
    fn render_i16(&mut self, out: &mut [i16]) -> Result<(), String>;
}

/// Supported file extensions for UI filtering & hints (kept in sync with Android & Qt frontends).
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    // GME (Console chiptunes & SPC)
    "nsf", "nsfe", "spc", "gbs", "vgm", "vgz", "hes", "ay", "gym", "kss", "sap",
    // PS1 / PS2 / GBA / NDS / N64 (xSF family)
    "psf", "minipsf", "psf2", "minipsf2", "gsf", "minigsf", "2sf", "mini2sf", "usf", "miniusf",
    // FamiTracker / Chiptune extras
    "ftm", "0cc", "dnm", "s98", "mdx", "sid", "psid", "rsid",
    // OpenMPT / libxmp (Tracker Modules)
    "mptm", "mod", "xm", "s3m", "it", "med", "stm", "mtm", "ult", "669", "far", "okt", "ptm",
    "mdl", "imf", "amf", "ams", "dbm", "dmf", "dsm", "gdm", "j2b", "mo3", "mt2", "plm", "psm",
    "umx", "sfx", "m15", "digi",
    // RustySynth (MIDI)
    "mid", "midi", "smf", "rmi",
    // Standard & Lossless Audio (FFmpeg / libvorbis)
    "mp3", "mp2", "mp1", "flac", "fla", "m4a", "m4b", "mp4", "aac", "alac", "opus", "oga", "spx",
    "ogg", "logg", "wav", "lwav", "wma", "aiff", "aif", "aifc", "caf", "ape", "wv", "tta", "tak",
    "mpc", "mka", "webm", "ac3", "eac3", "dts",
    // VGMStream (Console & PC game stream audio)
    "fsb", "wem", "svs", "psh", "vsv", "scd", "awb", "acb", "adx", "hca", "aix", "brstm", "bcstm",
    "bfstm", "bfwav", "bcwav", "brwav", "bwav", "dsp", "idsp", "vag", "svag", "xa", "str", "msf",
    "ss2", "ads", "genh", "txth", "hps", "ast", "rsd", "rwsd", "rws", "snd", "xwb", "xma", "at3",
    "aa3", "oma", "bnsf", "bns", "ktss", "bgw", "sfd", "thp", "baf", "asf", "ckd", "csb", "eaac",
    "g1l", "ikm", "isd", "mus", "nxa", "p3d", "sab", "sad", "sd9", "sgb", "sgd", "smh", "sng",
    "sps", "stma", "swav", "vgs", "vs", "mib", "mih", "int", "raw", "pcm", "adp", "bnk",
];

pub fn is_supported_extension(ext: &str) -> bool {
    let lower = ext.trim_start_matches('.').to_ascii_lowercase();
    SUPPORTED_EXTENSIONS.iter().any(|&e| e == lower) || vgmstream::is_vgmstream_extension(&lower)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_extensions_cover_all_engines_case_insensitively() {
        for ext in [
            "spc", ".NSF", "psf2", "2SF", "usf", "ftm", "mp3", ".FLAC", "svs", "PSH", "ast",
            "brstm", "scd", "awb", "acb", "mptm", "mid",
            // Additional vgmstream formats pulled directly from libvgmstream
            "9tav", "2dx9", "afs2", "aax", "ahx", "at9", "ckd", "hca", "ktss", "lopus", "mca",
            "nub2", "ras", "rwar", "s14", "swav", "txtp", "vgmstream", "xvag", "zwv",
        ] {
            assert!(is_supported_extension(ext), "expected {ext} to be supported");
        }
        assert!(
            vgmstream::vgmstream_supported_extensions().len() >= 700,
            "expected >= 700 vgmstream extensions, got {}",
            vgmstream::vgmstream_supported_extensions().len()
        );
        assert!(!is_supported_extension("txt"));
        assert!(!is_supported_extension(".exe"));
    }
}
