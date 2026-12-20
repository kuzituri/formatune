pub mod decoder;
pub mod dsp;
pub mod engine;
pub mod export;
pub mod metadata;
pub mod psf_common;

pub use decoder::midi::{has_soundfont, set_soundfont, soundfont_name};
pub use decoder::psf::{has_psf_bios, set_psf_bios};
pub use decoder::{is_supported_extension, SUPPORTED_EXTENSIONS};
pub use engine::{FormatuneEngine, RenderStatus};
pub use export::{export_track_to_file, ExportError, ExportFormat, ExportOptions, ExportResult};
pub use metadata::{
    DecoderSettings, EngineSnapshot, LoopMode, PlaybackConfig, SubtrackSummary, TrackMetadata,
    VoiceInfo,
};
pub use dsp::eq::{EqConfig, EQ_BAND_COUNT, EQ_FREQUENCIES_HZ, EQ_MAX_DB, EQ_MIN_DB};
