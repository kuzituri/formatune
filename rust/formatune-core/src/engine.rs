use std::collections::HashMap;

use crate::decoder::aopsf::AoPsf2Decoder;
use crate::decoder::demo::DemoChiptuneDecoder;
use crate::decoder::ftm::FtmDecoder;
use crate::decoder::gme::GmeDecoder;
use crate::decoder::gsf::GsfDecoder;
use crate::decoder::midi::{has_soundfont, soundfont_name, MidiDecoder};
use crate::decoder::ffmpeg::{is_ffmpeg_primary_extension, looks_like_flac, FfmpegDecoder};
use crate::decoder::openmpt::OpenMptDecoder;
use crate::decoder::psf::{has_psf_bios, PsfDecoder};
use crate::decoder::sexypsf::SexyPsfDecoder;
use crate::decoder::twosf::TwoSfDecoder;
use crate::decoder::usf::UsfDecoder;
use crate::decoder::vgmstream::VgmstreamDecoder;
use crate::decoder::xmp::XmpDecoder;
use crate::decoder::{capture_triggered_wave, AudioDecoder, CHANNEL_WAVE_SAMPLES};
use crate::dsp::loop_fade::LoopFadeController;
use crate::dsp::mixer::ChannelMixer;
use crate::dsp::eq::{EqConfig, GraphicEq10};
use crate::dsp::pitch::PitchResampler;
use crate::dsp::pitch_detect::detect_midi_note_and_amp;
use crate::dsp::time_stretch::WsolaStretcher;
use crate::metadata::{
    DecoderSettings, EngineSnapshot, LoopMode, PlaybackConfig, SubtrackSummary, TrackMetadata,
};

const WAVEFORM_PREVIEW_LEN: usize = 256;
const MASTER_RING_LEN: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DecoderKind {
    Demo,
    Gme,
    Vgmstream,
    Xmp,
    OpenMpt,
    Ftm,
    Gsf,
    TwoSf,
    Usf,
    Psf,
    Midi,
    Ffmpeg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderStatus {
    Playing,
    Paused,
    TrackEnded,
}

/// Core playback engine combining pluggable decoders, per-channel mute/solo mixer,
/// real-time tempo & pitch controls, and loop/fade management.
pub struct FormatuneEngine {
    sample_rate: u32,
    decoder: Option<Box<dyn AudioDecoder>>,
    decoder_kind: DecoderKind,
    file_name: String,
    is_playing: bool,
    config: PlaybackConfig,
    mixer: ChannelMixer,
    resampler: PitchResampler,
    stretcher: WsolaStretcher,
    eq: GraphicEq10,
    loop_fade: LoopFadeController,
    current_metadata: TrackMetadata,
    subtracks: Vec<SubtrackSummary>,
    /// Latest mono downmixed waveform samples (-1.0..1.0) for lightweight UI scope display.
    waveform_preview: Vec<f32>,
    /// 24-band smoothed magnitude spectrum (0.0..1.0) for real-time spectrum visualizer.
    spectrum_preview: Vec<f32>,
    /// Row-major per-channel waveforms (`channel_wave_count * CHANNEL_WAVE_SAMPLES`).
    channel_waveforms: Vec<f32>,
    channel_wave_count: usize,
    has_per_channel_waveforms: bool,
    channel_notes: Vec<f32>,
    channel_note_count: usize,
    falling_notes_supported: bool,
    falling_notes: Vec<f32>,
    falling_note_count: usize,
    falling_pos_ms: f64,
    master_mono_ring: Vec<f32>,
    master_l_ring: Vec<f32>,
    master_r_ring: Vec<f32>,
}

impl FormatuneEngine {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            decoder: None,
            decoder_kind: DecoderKind::Demo,
            file_name: String::new(),
            is_playing: false,
            config: PlaybackConfig::default(),
            mixer: ChannelMixer::default(),
            resampler: PitchResampler::new(),
            stretcher: WsolaStretcher::new(sample_rate),
            eq: GraphicEq10::new(sample_rate),
            loop_fade: LoopFadeController::new(sample_rate),
            current_metadata: TrackMetadata::default(),
            subtracks: Vec::new(),
            waveform_preview: vec![0.0; WAVEFORM_PREVIEW_LEN],
            spectrum_preview: vec![0.0; 24],
            channel_waveforms: Vec::new(),
            channel_wave_count: 0,
            has_per_channel_waveforms: false,
            channel_notes: Vec::new(),
            channel_note_count: 0,
            falling_notes_supported: false,
            falling_notes: Vec::new(),
            falling_note_count: 0,
            falling_pos_ms: 0.0,
            master_mono_ring: vec![0.0; MASTER_RING_LEN],
            master_l_ring: vec![0.0; MASTER_RING_LEN],
            master_r_ring: vec![0.0; MASTER_RING_LEN],
        }
    }

    pub fn load_demo(&mut self) -> Result<EngineSnapshot, String> {
        let dec = DemoChiptuneDecoder::new(self.sample_rate);
        self.install_decoder(
            Box::new(dec),
            DecoderKind::Demo,
            "Formatune Demo.chip".to_string(),
        )?;
        Ok(self.snapshot())
    }

    pub fn load_bytes(&mut self, data: &[u8], file_name: &str) -> Result<EngineSnapshot, String> {
        let empty = HashMap::new();
        self.load_bytes_with_libs(data, file_name, &empty)
    }

    /// Automatic Decoder Registry:
    /// 1. PSF1 / PSF2 (`PSF\x01`, `PSF\x02`) -> Highly Experimental (`PsfDecoder`)
    /// 2. GBA GSF (`PSF\x22`) -> `viogsf` (`GsfDecoder`)
    /// 3. MIDI (`MThd` / `.mid`, `.smf`, `.rmi`) -> `RustySynth` (`MidiDecoder`)
    /// 4. Tracker Modules (`.mod`, `.xm`, `.s3m`, `.it`, `.med`...) -> `libxmp` (`XmpDecoder`)
    /// 5. Console Chiptunes / SPC (`.spc`, `.nsf`, `.gbs`, `.vgm`, `.vgz`...) -> `libgme` (`GmeDecoder`)
    /// 6. Game Stream Audio (`.brstm`, `.bcstm`, `.adx`, `.hca`, `.dsp`, `.wav`...) -> `vgmstream` (`VgmstreamDecoder`)
    pub fn load_bytes_with_libs(
        &mut self,
        data: &[u8],
        file_name: &str,
        libs: &HashMap<String, Vec<u8>>,
    ) -> Result<EngineSnapshot, String> {
        let lookup_lib = |lib_name: &str| {
            let target = lib_name.to_ascii_lowercase();
            libs.iter()
                .find(|(k, _)| k.to_ascii_lowercase() == target)
                .map(|(_, v)| v.clone())
        };

        // 1. PSF family magic detection
        if data.len() >= 4 && &data[0..3] == b"PSF" {
            match data[3] {
                0x01 => {
                    if has_psf_bios() && !self.config.decoder_settings.psf_prefer_hle {
                        let dec = PsfDecoder::open_bytes(data, self.sample_rate, file_name, lookup_lib)?;
                        self.install_decoder(Box::new(dec), DecoderKind::Psf, file_name.to_string())?;
                    } else {
                        let dec = SexyPsfDecoder::open_bytes(data, self.sample_rate, file_name, lookup_lib)?;
                        self.install_decoder(Box::new(dec), DecoderKind::Psf, file_name.to_string())?;
                    }
                    return Ok(self.snapshot());
                }
                0x02 => {
                    if has_psf_bios() && !self.config.decoder_settings.psf_prefer_hle {
                        let dec = PsfDecoder::open_bytes(data, self.sample_rate, file_name, lookup_lib)?;
                        self.install_decoder(Box::new(dec), DecoderKind::Psf, file_name.to_string())?;
                    } else {
                        let dec = AoPsf2Decoder::open_bytes(data, self.sample_rate, file_name, lookup_lib)?;
                        self.install_decoder(Box::new(dec), DecoderKind::Psf, file_name.to_string())?;
                    }
                    return Ok(self.snapshot());
                }
                0x21 => {
                    let dec = UsfDecoder::open_bytes(data, self.sample_rate, file_name, lookup_lib)?;
                    self.install_decoder(Box::new(dec), DecoderKind::Usf, file_name.to_string())?;
                    return Ok(self.snapshot());
                }
                0x22 => {
                    let dec = GsfDecoder::open_bytes(data, self.sample_rate, file_name, lookup_lib)?;
                    self.install_decoder(Box::new(dec), DecoderKind::Gsf, file_name.to_string())?;
                    return Ok(self.snapshot());
                }
                0x24 => {
                    let dec = TwoSfDecoder::open_bytes(data, self.sample_rate, file_name, lookup_lib)?;
                    self.install_decoder(Box::new(dec), DecoderKind::TwoSf, file_name.to_string())?;
                    return Ok(self.snapshot());
                }
                _ => {}
            }
        }

        let ext = file_name
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();

        // 2. MIDI (.mid / .midi / .smf / .rmi or MThd magic)
        let is_midi = (data.len() >= 4 && &data[0..4] == b"MThd")
            || matches!(ext.as_str(), "mid" | "midi" | "smf" | "rmi");
        if is_midi {
            let dec = MidiDecoder::open_bytes(data, self.sample_rate, file_name)?;
            self.install_decoder(Box::new(dec), DecoderKind::Midi, file_name.to_string())?;
            return Ok(self.snapshot());
        }

        // 2b. FamiTracker (.ftm)
        if matches!(ext.as_str(), "ftm" | "0cc" | "dnm") || crate::decoder::ftm::looks_like_ftm(data) {
            let dec = FtmDecoder::open_bytes(data, self.sample_rate, file_name)?;
            self.install_decoder(Box::new(dec), DecoderKind::Ftm, file_name.to_string())?;
            return Ok(self.snapshot());
        }

        // 2c. Standalone general audio via FFmpeg (.mp3, .flac, .m4a, .aac, .alac, .opus, .wma, .aiff, etc.)
        if is_ffmpeg_primary_extension(ext.as_str()) || looks_like_flac(data) {
            if let Ok(dec) = FfmpegDecoder::open_bytes(data, self.sample_rate, file_name) {
                self.install_decoder(Box::new(dec), DecoderKind::Ffmpeg, file_name.to_string())?;
                return Ok(self.snapshot());
            }
        }

        // 3. OpenMPT (.mptm) & Tracker modules (libxmp -> fallback to libopenmpt)
        if ext == "mptm" {
            let dec = OpenMptDecoder::open_bytes(data, self.sample_rate, file_name)?;
            self.install_decoder(Box::new(dec), DecoderKind::OpenMpt, file_name.to_string())?;
            return Ok(self.snapshot());
        }

        let prefer_xmp = matches!(
            ext.as_str(),
            "mod" | "xm" | "s3m" | "it" | "med" | "stm" | "mtm" | "ult" | "669" | "far" | "okt"
                | "ptm" | "mdl" | "imf" | "amf" | "dbm" | "umx"
        );
        if prefer_xmp {
            if let Ok(dec) = XmpDecoder::open_bytes(data, self.sample_rate, file_name) {
                self.install_decoder(Box::new(dec), DecoderKind::Xmp, file_name.to_string())?;
                return Ok(self.snapshot());
            }
            if let Ok(dec) = OpenMptDecoder::open_bytes(data, self.sample_rate, file_name) {
                self.install_decoder(Box::new(dec), DecoderKind::OpenMpt, file_name.to_string())?;
                return Ok(self.snapshot());
            }
        }

        // 4. GME chiptunes & SNES SPC
        let m3u_buf = find_m3u_for_file(file_name, libs);
        let m3u_data = m3u_buf.as_deref();
        let prefer_gme = matches!(
            ext.as_str(),
            "nsf" | "nsfe" | "spc" | "gbs" | "vgm" | "vgz" | "hes" | "ay" | "gym" | "kss" | "sap"
        ) || (data.len() >= 11 && &data[0..11] == b"SNES-SPC700");

        if prefer_gme {
            match GmeDecoder::open_bytes_with_m3u(data, self.sample_rate, file_name, m3u_data) {
                Ok(dec) => {
                    self.install_decoder(Box::new(dec), DecoderKind::Gme, file_name.to_string())?;
                    return Ok(self.snapshot());
                }
                Err(gme_err) => {
                    if let Ok(vgm_dec) =
                        VgmstreamDecoder::open_bytes(data, self.sample_rate, file_name)
                    {
                        self.install_decoder(
                            Box::new(vgm_dec),
                            DecoderKind::Vgmstream,
                            file_name.to_string(),
                        )?;
                        return Ok(self.snapshot());
                    }
                    return Err(gme_err);
                }
            }
        }

        // 5. VGMStream -> fallback to libxmp -> fallback to GME
        match VgmstreamDecoder::open_bytes(data, self.sample_rate, file_name) {
            Ok(dec) => {
                self.install_decoder(Box::new(dec), DecoderKind::Vgmstream, file_name.to_string())?;
                Ok(self.snapshot())
            }
            Err(vgm_err) => {
                if let Ok(xmp_dec) = XmpDecoder::open_bytes(data, self.sample_rate, file_name) {
                    self.install_decoder(Box::new(xmp_dec), DecoderKind::Xmp, file_name.to_string())?;
                    return Ok(self.snapshot());
                }
                match GmeDecoder::open_bytes_with_m3u(data, self.sample_rate, file_name, m3u_data) {
                    Ok(gme_dec) => {
                        self.install_decoder(
                            Box::new(gme_dec),
                            DecoderKind::Gme,
                            file_name.to_string(),
                        )?;
                        Ok(self.snapshot())
                    }
                    Err(_) => {
                        if let Ok(ff_dec) = FfmpegDecoder::open_bytes(data, self.sample_rate, file_name) {
                            self.install_decoder(
                                Box::new(ff_dec),
                                DecoderKind::Ffmpeg,
                                file_name.to_string(),
                            )?;
                            return Ok(self.snapshot());
                        }
                        Err(vgm_err)
                    }
                }
            }
        }
    }

    fn install_decoder(
        &mut self,
        mut decoder: Box<dyn AudioDecoder>,
        decoder_kind: DecoderKind,
        file_name: String,
    ) -> Result<(), String> {
        self.decoder_kind = decoder_kind;
        let voices = decoder.voice_names();
        self.mixer.set_voices(voices);

        // Apply existing playback settings to newly loaded decoder
        decoder.set_tempo(self.effective_decoder_tempo_for(decoder.supports_independent_tempo()));
        decoder.set_stereo_depth(self.config.stereo_depth);
        decoder.set_echo_enabled(self.config.echo_enabled);
        decoder.apply_decoder_settings(&self.config.decoder_settings);
        decoder.set_mute_mask(self.mixer.effective_mute_mask());

        let count = decoder.track_count();
        let mut subtracks = Vec::with_capacity(count);
        for i in 0..count {
            let meta = decoder.track_metadata(i);
            let dur = self.loop_fade.effective_duration_ms(&meta, &self.config);
            subtracks.push(SubtrackSummary {
                index: i,
                title: meta.song,
                duration_ms: dur,
            });
        }

        let current_meta = decoder.track_metadata(0);
        self.current_metadata = current_meta;
        self.subtracks = subtracks;
        self.file_name = file_name;
        let ch_count = decoder.channel_waveforms(&mut self.channel_waveforms);
        if ch_count > 0 && self.channel_waveforms.len() >= ch_count * CHANNEL_WAVE_SAMPLES {
            self.channel_wave_count = ch_count;
            self.has_per_channel_waveforms = true;
        } else {
            self.channel_wave_count = 2;
            self.channel_waveforms.clear();
            self.channel_waveforms.resize(2 * CHANNEL_WAVE_SAMPLES, 0.0);
            self.has_per_channel_waveforms = false;
        }
        self.decoder = Some(decoder);

        self.resampler.reset();
        self.stretcher.reset();
        self.loop_fade.reset();
        self.loop_fade
            .reconfigure(&self.current_metadata, &self.config);
        self.master_mono_ring.fill(0.0);
        self.master_l_ring.fill(0.0);
        self.master_r_ring.fill(0.0);
        self.waveform_preview.fill(0.0);
        self.spectrum_preview.fill(0.0);
        self.is_playing = true;
        self.refresh_falling_notes();
        Ok(())
    }

    pub fn select_track(&mut self, index: usize) -> Result<EngineSnapshot, String> {
        let stereo_depth = self.config.stereo_depth;
        let mute_mask = self.mixer.effective_mute_mask();
        let supports_indep = self
            .decoder
            .as_ref()
            .map(|d| d.supports_independent_tempo())
            .unwrap_or(false);
        let tempo = self.effective_decoder_tempo_for(supports_indep);
        let dec = self
            .decoder
            .as_mut()
            .ok_or_else(|| "No music file loaded".to_string())?;
        dec.start_track(index)?;
        dec.set_tempo(tempo);
        dec.set_stereo_depth(stereo_depth);
        dec.set_echo_enabled(self.config.echo_enabled);
        dec.apply_decoder_settings(&self.config.decoder_settings);
        dec.set_mute_mask(mute_mask);

        self.current_metadata = dec.track_metadata(dec.current_track());
        let ch_count = dec.channel_waveforms(&mut self.channel_waveforms);
        if ch_count > 0 && self.channel_waveforms.len() >= ch_count * CHANNEL_WAVE_SAMPLES {
            self.channel_wave_count = ch_count;
            self.has_per_channel_waveforms = true;
        } else {
            self.channel_wave_count = 2;
            self.channel_waveforms.clear();
            self.channel_waveforms.resize(2 * CHANNEL_WAVE_SAMPLES, 0.0);
            self.has_per_channel_waveforms = false;
        }
        self.resampler.reset();
        self.stretcher.reset();
        self.loop_fade.reset();
        self.loop_fade
            .reconfigure(&self.current_metadata, &self.config);
        self.master_mono_ring.fill(0.0);
        self.master_l_ring.fill(0.0);
        self.master_r_ring.fill(0.0);
        self.waveform_preview.fill(0.0);
        self.spectrum_preview.fill(0.0);
        self.is_playing = true;
        Ok(self.snapshot())
    }

    pub fn set_playing(&mut self, playing: bool) {
        if self.decoder.is_some() {
            self.is_playing = playing;
        }
    }

    pub fn is_playing(&self) -> bool {
        self.is_playing && self.decoder.is_some()
    }

    /// Inspects subtracks of a multi-track file (NSF, NSFE, GBS, HES, AY, KSS, SAP, FSB, etc.)
    /// without disturbing the currently playing engine state.
    pub fn inspect_subtracks(data: &[u8], file_name: &str) -> Result<Vec<SubtrackSummary>, String> {
        Self::inspect_subtracks_with_libs(data, file_name, &HashMap::new())
    }

    pub fn inspect_subtracks_with_libs(
        data: &[u8],
        file_name: &str,
        libs: &HashMap<String, Vec<u8>>,
    ) -> Result<Vec<SubtrackSummary>, String> {
        let ext = file_name
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();

        let is_gme = matches!(
            ext.as_str(),
            "nsf" | "nsfe" | "spc" | "gbs" | "vgm" | "vgz" | "hes" | "ay" | "gym" | "kss" | "sap"
        );
        let m3u_buf = find_m3u_for_file(file_name, libs);
        let m3u_data = m3u_buf.as_deref();

        let dec: Box<dyn AudioDecoder> = if matches!(ext.as_str(), "ftm" | "0cc" | "dnm")
            || crate::decoder::ftm::looks_like_ftm(data)
        {
            Box::new(FtmDecoder::open_bytes(data, 44_100, file_name)?)
        } else if is_gme {
            match GmeDecoder::open_bytes_with_m3u_opts(data, 44_100, file_name, m3u_data, false) {
                Ok(d) => Box::new(d),
                Err(_) => Box::new(VgmstreamDecoder::open_bytes(data, 44_100, file_name)?),
            }
        } else {
            match VgmstreamDecoder::open_bytes(data, 44_100, file_name) {
                Ok(d) => Box::new(d),
                Err(_) => Box::new(GmeDecoder::open_bytes_with_m3u_opts(
                    data, 44_100, file_name, m3u_data, false,
                )?),
            }
        };

        let count = dec.track_count().min(512);
        let default_cfg = PlaybackConfig::default();
        let loop_fade = LoopFadeController::new(44_100);
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let meta = dec.track_metadata(i);
            let dur = loop_fade.effective_duration_ms(&meta, &default_cfg);
            out.push(SubtrackSummary {
                index: i,
                title: meta.song,
                duration_ms: dur,
            });
        }
        Ok(out)
    }

    pub fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        let mute_mask = self.mixer.effective_mute_mask();
        let dec = self
            .decoder
            .as_mut()
            .ok_or_else(|| "No music file loaded".to_string())?;
        dec.seek_ms(ms)?;
        dec.apply_decoder_settings(&self.config.decoder_settings);
        dec.set_mute_mask(mute_mask);
        self.resampler.reset();
        self.stretcher.reset();
        self.eq.reset_states();
        self.loop_fade.seek_ms(ms);
        self.refresh_falling_notes();
        Ok(())
    }

    // --- Channel Mixer ---

    pub fn toggle_voice_mute(&mut self, index: usize) {
        if self.mixer.toggle_mute(index) {
            self.sync_mute_mask();
        }
    }

    pub fn toggle_voice_solo(&mut self, index: usize) {
        if self.mixer.toggle_solo(index) {
            self.sync_mute_mask();
        }
    }

    pub fn reset_mixer(&mut self) {
        self.mixer.reset();
        self.sync_mute_mask();
    }

    fn sync_mute_mask(&mut self) {
        if let Some(dec) = self.decoder.as_mut() {
            dec.set_mute_mask(self.mixer.effective_mute_mask());
        }
    }

    // --- Tempo / Pitch ---

    /// Computes what tempo to feed the underlying decoder so pitch-shifting does not
    /// unintentionally alter song speed when `link_tempo_pitch == false`.
    fn effective_decoder_tempo_for(&self, supports_independent_tempo: bool) -> f64 {
        if self.config.link_tempo_pitch || !supports_independent_tempo {
            // Tape-speed mode or PCM/resampling-only decoder: keep decoder at native 1.0x
            // and let WsolaStretcher + PitchResampler handle tempo/pitch cleanly.
            1.0
        } else {
            // Native independent tempo decoder: divide tempo by pitch ratio so pitch shift keeps tempo constant.
            let pitch_ratio = PitchResampler::ratio_from_semitones(self.config.pitch_semitones);
            (self.config.tempo / pitch_ratio).clamp(0.25, 4.0)
        }
    }

    fn effective_stretch_speed_for(&self, supports_independent_tempo: bool) -> f64 {
        if self.config.link_tempo_pitch || supports_independent_tempo {
            1.0
        } else {
            let pitch_ratio = PitchResampler::ratio_from_semitones(self.config.pitch_semitones);
            (self.config.tempo / pitch_ratio).clamp(0.25, 4.0)
        }
    }

    fn effective_semitones(&self) -> f64 {
        if self.config.link_tempo_pitch {
            // Derive semitones from tempo multiplier so tape speed matches tempo slider
            12.0 * self.config.tempo.clamp(0.25, 2.0).log2()
        } else {
            self.config.pitch_semitones.clamp(-12.0, 12.0)
        }
    }

    pub fn set_tempo(&mut self, tempo: f64) {
        self.config.tempo = tempo.clamp(0.25, 2.0);
        if self.config.link_tempo_pitch {
            self.config.pitch_semitones =
                (12.0 * self.config.tempo.log2()).clamp(-12.0, 12.0);
        }
        self.sync_decoder_tempo();
    }

    pub fn set_pitch_semitones(&mut self, semitones: f64) {
        self.config.pitch_semitones = semitones.clamp(-12.0, 12.0);
        if self.config.link_tempo_pitch {
            self.config.tempo =
                PitchResampler::ratio_from_semitones(self.config.pitch_semitones).clamp(0.25, 2.0);
        }
        self.sync_decoder_tempo();
    }

    pub fn set_link_tempo_pitch(&mut self, linked: bool) {
        self.config.link_tempo_pitch = linked;
        if linked {
            self.config.pitch_semitones =
                (12.0 * self.config.tempo.log2()).clamp(-12.0, 12.0);
        }
        self.sync_decoder_tempo();
    }

    pub fn reset_tempo_pitch(&mut self) {
        self.config.tempo = 1.0;
        self.config.pitch_semitones = 0.0;
        self.sync_decoder_tempo();
    }

    fn sync_decoder_tempo(&mut self) {
        let supports_indep = self
            .decoder
            .as_ref()
            .map(|d| d.supports_independent_tempo())
            .unwrap_or(false);
        let tempo = self.effective_decoder_tempo_for(supports_indep);
        if let Some(dec) = self.decoder.as_mut() {
            dec.set_tempo(tempo);
        }
    }

    // --- Loop & Fade ---

    pub fn set_loop_mode(&mut self, mode: LoopMode) {
        self.config.loop_mode = mode;
        self.reconfigure_loop_fade();
    }

    pub fn set_loop_count(&mut self, count: u32) {
        self.config.loop_count = count.clamp(1, 10);
        self.reconfigure_loop_fade();
    }

    pub fn set_default_length_secs(&mut self, secs: u32) {
        self.config.default_length_secs = secs.clamp(10, 600);
        self.reconfigure_loop_fade();
    }

    pub fn set_fade_secs(&mut self, secs: u32) {
        self.config.fade_secs = secs.clamp(0, 30);
        self.reconfigure_loop_fade();
    }

    pub fn set_decoder_settings(&mut self, mut settings: DecoderSettings) {
        settings.format_volumes = settings
            .format_volumes
            .into_iter()
            .filter_map(|(k, v)| {
                let key = k.trim().trim_start_matches('.').to_ascii_uppercase();
                if key.is_empty() || !v.is_finite() {
                    None
                } else {
                    Some((key, v.clamp(0.0, 2.0)))
                }
            })
            .collect();
        self.config.decoder_settings = settings;
        if let Some(dec) = self.decoder.as_mut() {
            dec.apply_decoder_settings(&self.config.decoder_settings);
        }
    }

    pub fn set_stereo_depth(&mut self, depth: f64) {
        self.config.stereo_depth = depth.clamp(0.0, 1.0);
        if let Some(dec) = self.decoder.as_mut() {
            dec.set_stereo_depth(self.config.stereo_depth);
        }
    }

    pub fn set_echo_enabled(&mut self, enabled: bool) {
        self.config.echo_enabled = enabled;
        if let Some(dec) = self.decoder.as_mut() {
            dec.set_echo_enabled(enabled);
        }
    }

    pub fn set_eq_config(&mut self, config: EqConfig) {
        let normalized = config.normalized();
        self.config.eq = normalized;
        self.eq.set_config(normalized);
    }

    fn reconfigure_loop_fade(&mut self) {
        self.loop_fade
            .reconfigure(&self.current_metadata, &self.config);
        // Refresh cached subtrack durations
        if let Some(dec) = self.decoder.as_ref() {
            let count = dec.track_count();
            self.subtracks.clear();
            for i in 0..count {
                let meta = dec.track_metadata(i);
                let dur = self.loop_fade.effective_duration_ms(&meta, &self.config);
                self.subtracks.push(SubtrackSummary {
                    index: i,
                    title: meta.song,
                    duration_ms: dur,
                });
            }
        }
    }

    fn active_decoder_volume(&self) -> f32 {
        let s = &self.config.decoder_settings;
        let raw = match self.decoder_kind {
            DecoderKind::Demo => 1.0,
            DecoderKind::Gme => s.gme_volume,
            DecoderKind::Vgmstream => s.vgmstream_volume,
            DecoderKind::Xmp => s.xmp_volume,
            DecoderKind::OpenMpt => s.openmpt_volume,
            DecoderKind::Ftm => s.ftm_volume,
            DecoderKind::Gsf => s.gsf_volume,
            DecoderKind::TwoSf => s.twosf_volume,
            DecoderKind::Usf => s.usf_volume,
            DecoderKind::Psf => s.psf_volume,
            DecoderKind::Midi => s.midi_volume,
            DecoderKind::Ffmpeg => s.ffmpeg_volume,
        };
        if raw.is_finite() {
            raw.clamp(0.0, 2.0)
        } else {
            1.0
        }
    }

    fn active_format_volume(&self) -> f32 {
        let map = &self.config.decoder_settings.format_volumes;
        if map.is_empty() {
            return 1.0;
        }
        let lookup = |key: &str| -> Option<f32> {
            if key.is_empty() {
                return None;
            }
            map.get(key)
                .copied()
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(0.0, 2.0))
        };

        let ext_key = self
            .file_name
            .rsplit_once('.')
            .map(|(_, ext)| ext.trim().to_ascii_uppercase())
            .unwrap_or_default();
        if let Some(v) = lookup(&ext_key) {
            return v;
        }

        let meta_key = self.current_metadata.format.trim().to_ascii_uppercase();
        if let Some(v) = lookup(&meta_key) {
            return v;
        }

        let alias = match ext_key.as_str() {
            "MINIPSF" => "PSF",
            "MINIPSF2" => "PSF2",
            "MINIGSF" => "GSF",
            "MINI2SF" => "2SF",
            "MINIUSF" => "USF",
            "MID" | "RMI" | "SMF" => "MIDI",
            "FLA" => "FLAC",
            "M4B" => "M4A",
            "AIF" | "AIFC" => "AIFF",
            "OGA" => "OGG",
            "MP2" | "MP1" => "MP3",
            "0CC" | "DNM" => "FTM",
            _ => "",
        };
        if let Some(v) = lookup(alias) {
            return v;
        }
        1.0
    }

    fn active_output_gain(&self) -> f32 {
        self.active_decoder_volume() * self.active_format_volume()
    }

    // --- Audio Render ---

    /// Renders stereo interleaved 16-bit PCM into `out` and updates visualization buffers.
    pub fn render_pcm(&mut self, out: &mut [i16]) -> RenderStatus {
        self.render_pcm_with_viz(out, true)
    }

    /// Renders stereo interleaved 16-bit PCM into `out`.
    /// When `update_viz` is `false` (e.g. during background playback), skips oscilloscope
    /// trigger capture, per-channel waveform extraction, and 24-band DFT computation.
    pub fn render_pcm_with_viz(&mut self, out: &mut [i16], update_viz: bool) -> RenderStatus {
        if !self.is_playing {
            out.fill(0);
            return RenderStatus::Paused;
        }
        let semitones = self.effective_semitones();
        let decoder_gain = self.active_output_gain();
        let supports_indep = self
            .decoder
            .as_ref()
            .map(|d| d.supports_independent_tempo())
            .unwrap_or(false);
        let stretch_speed = self.effective_stretch_speed_for(supports_indep);
        let Some(dec) = self.decoder.as_mut() else {
            out.fill(0);
            return RenderStatus::Paused;
        };

        let stretcher = &mut self.stretcher;
        let render_result = self.resampler.render(out, semitones, |src| {
            stretcher.render(src, stretch_speed, |raw| dec.render_i16(raw))
        });

        if render_result.is_err() {
            out.fill(0);
            self.is_playing = false;
            return RenderStatus::TrackEnded;
        }

        let musical_speed = if self.config.link_tempo_pitch {
            PitchResampler::ratio_from_semitones(semitones)
        } else {
            self.config.tempo
        };

        let ended = self.loop_fade.process_in_place(out, musical_speed);
        self.eq.process_in_place(out);

        if (decoder_gain - 1.0).abs() > 0.0005 {
            for sample in out.iter_mut() {
                *sample = (*sample as f32 * decoder_gain)
                    .round()
                    .clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            }
        }

        if update_viz {
            let frames = out.len() / 2;
            if frames > 0 {
                let take = frames.min(MASTER_RING_LEN);
                let start_frame = frames - take;
                if take < MASTER_RING_LEN {
                    self.master_mono_ring.copy_within(take..MASTER_RING_LEN, 0);
                    self.master_l_ring.copy_within(take..MASTER_RING_LEN, 0);
                    self.master_r_ring.copy_within(take..MASTER_RING_LEN, 0);
                }
                let write_off = MASTER_RING_LEN - take;
                for i in 0..take {
                    let f = start_frame + i;
                    let l = out[f * 2] as f32 / 32768.0;
                    let r = out[f * 2 + 1] as f32 / 32768.0;
                    self.master_l_ring[write_off + i] = l;
                    self.master_r_ring[write_off + i] = r;
                    self.master_mono_ring[write_off + i] = (l + r) * 0.5;
                }
            }

            let dec_ch = dec.channel_waveforms(&mut self.channel_waveforms);
            if dec_ch > 0 && self.channel_waveforms.len() >= dec_ch * CHANNEL_WAVE_SAMPLES {
                self.channel_wave_count = dec_ch;
                self.has_per_channel_waveforms = true;
            } else {
                self.channel_waveforms.resize(2 * CHANNEL_WAVE_SAMPLES, 0.0);
                capture_triggered_wave(
                    &self.master_l_ring,
                    &mut self.channel_waveforms[0..CHANNEL_WAVE_SAMPLES],
                );
                capture_triggered_wave(
                    &self.master_r_ring,
                    &mut self.channel_waveforms[CHANNEL_WAVE_SAMPLES..2 * CHANNEL_WAVE_SAMPLES],
                );
                self.channel_wave_count = 2;
                self.has_per_channel_waveforms = false;
            }

            let is_seq = !matches!(self.decoder_kind, DecoderKind::Ffmpeg | DecoderKind::Vgmstream);
            if is_seq {
                let note_ch = dec.channel_notes_at(self.loop_fade.position_ms(), &mut self.channel_notes);
                if note_ch > 0 && self.channel_notes.len() >= note_ch * 3 {
                    self.channel_note_count = note_ch;
                } else if self.has_per_channel_waveforms && self.channel_wave_count > 0 {
                    self.channel_notes.clear();
                    let sr_eff = (self.sample_rate as f32) / 4.0;
                    for c in 0..self.channel_wave_count {
                        let start = c * CHANNEL_WAVE_SAMPLES;
                        let end = start + CHANNEL_WAVE_SAMPLES;
                        let (midi, vel) = detect_midi_note_and_amp(&self.channel_waveforms[start..end], sr_eff);
                        self.channel_notes.push(midi);
                        self.channel_notes.push(vel);
                        self.channel_notes.push(0.0);
                    }
                    self.channel_note_count = self.channel_wave_count;
                } else {
                    self.channel_notes.clear();
                    self.channel_note_count = 0;
                }
                if semitones.abs() > 0.01 && self.channel_note_count > 0 {
                    let shift = semitones as f32;
                    for c in 0..self.channel_note_count {
                        let m = self.channel_notes[c * 3];
                        if m >= 0.0 {
                            self.channel_notes[c * 3] = (m + shift).clamp(12.0, 115.0);
                        }
                    }
                }
                if dec.supports_falling_notes() {
                    self.falling_notes_supported = true;
                    const FALLING_LOOKBEHIND_MS: u64 = 700;
                    const FALLING_LOOKAHEAD_MS: u64 = 2800;
                    let pos_f64 = self.loop_fade.position_ms_f64();
                    let pos_ms = pos_f64 as u64;
                    let frac_ms = (pos_f64 - pos_ms as f64) as f32;
                    let query_ms = pos_ms.saturating_sub(FALLING_LOOKBEHIND_MS);
                    let behind_ms = (pos_ms - query_ms) as f32;
                    let fcount = dec.falling_notes_at(query_ms, FALLING_LOOKAHEAD_MS + (pos_ms - query_ms), &mut self.falling_notes);
                    let shift = semitones as f32;
                    let time_shift = behind_ms + frac_ms;
                    for i in 0..fcount {
                        let base = i * 5;
                        if base + 4 < self.falling_notes.len() {
                            if shift.abs() > 0.01 {
                                self.falling_notes[base + 1] = (self.falling_notes[base + 1] + shift).clamp(12.0, 115.0);
                            }
                            self.falling_notes[base + 3] -= time_shift;
                            self.falling_notes[base + 4] -= time_shift;
                        }
                    }
                    self.falling_note_count = fcount;
                    self.falling_pos_ms = pos_f64;
                } else {
                    self.falling_notes_supported = false;
                    self.falling_notes.clear();
                    self.falling_note_count = 0;
                }
            } else {
                self.channel_notes.clear();
                self.channel_note_count = 0;
                self.falling_notes_supported = false;
                self.falling_notes.clear();
                self.falling_note_count = 0;
            }

            // Capture smooth zero-crossing-triggered 128-point mono oscilloscope + 24-band spectrum
            if frames > 0 {
                capture_triggered_wave(&self.master_mono_ring, &mut self.waveform_preview);

                // Compute 24-band real-time DFT magnitude on 64 strided samples from recent mono audio
                const SPEC_N: usize = 64;
                const SPEC_STRIDE: usize = 4;
                let tail_start = MASTER_RING_LEN - SPEC_N * SPEC_STRIDE;
                let bands = self.spectrum_preview.len();
                for b in 0..bands {
                    let k = (b + 1) as f32;
                    let mut re = 0.0f32;
                    let mut im = 0.0f32;
                    for n in 0..SPEC_N {
                        let s = self.master_mono_ring[tail_start + n * SPEC_STRIDE];
                        let nf = n as f32;
                        let hann = 0.5 * (1.0 - (2.0 * std::f32::consts::PI * nf / (SPEC_N as f32)).cos());
                        let angle = 2.0 * std::f32::consts::PI * k * nf / (SPEC_N as f32);
                        let ws = s * hann;
                        re += ws * angle.cos();
                        im -= ws * angle.sin();
                    }
                    let mag = ((re * re + im * im).sqrt() / (SPEC_N as f32 * 0.18)).clamp(0.0, 1.0);
                    let target = mag.sqrt();
                    let prev = self.spectrum_preview[b];
                    self.spectrum_preview[b] = if target > prev {
                        prev * 0.35 + target * 0.65
                    } else {
                        prev * 0.80 + target * 0.20
                    };
                }
            }
        }

        if ended {
            RenderStatus::TrackEnded
        } else {
            RenderStatus::Playing
        }
    }

    pub fn position_ms(&self) -> u64 {
        self.loop_fade.position_ms()
    }

    pub fn waveform_preview(&self) -> &[f32] {
        &self.waveform_preview
    }

    pub fn spectrum_preview(&self) -> &[f32] {
        &self.spectrum_preview
    }

    pub fn channel_waveforms(&self) -> (usize, &[f32]) {
        let len = self.channel_wave_count * CHANNEL_WAVE_SAMPLES;
        if self.channel_wave_count == 0 || self.channel_waveforms.len() < len {
            (0, &[])
        } else {
            (self.channel_wave_count, &self.channel_waveforms[..len])
        }
    }

    fn refresh_falling_notes(&mut self) {
        let Some(dec) = self.decoder.as_ref() else {
            self.falling_notes_supported = false;
            self.falling_notes.clear();
            self.falling_note_count = 0;
            return;
        };
        if !dec.supports_falling_notes() {
            self.falling_notes_supported = false;
            self.falling_notes.clear();
            self.falling_note_count = 0;
            return;
        }
        self.falling_notes_supported = true;
        const FALLING_LOOKBEHIND_MS: u64 = 700;
        const FALLING_LOOKAHEAD_MS: u64 = 2800;
        let pos_f64 = self.loop_fade.position_ms_f64();
        let pos_ms = pos_f64 as u64;
        let frac_ms = (pos_f64 - pos_ms as f64) as f32;
        let query_ms = pos_ms.saturating_sub(FALLING_LOOKBEHIND_MS);
        let behind_ms = (pos_ms - query_ms) as f32;
        let count = dec.falling_notes_at(query_ms, FALLING_LOOKAHEAD_MS + (pos_ms - query_ms), &mut self.falling_notes);
        let shift = self.config.pitch_semitones as f32;
        let time_shift = behind_ms + frac_ms;
        for i in 0..count {
            let base = i * 5;
            if base + 4 < self.falling_notes.len() {
                if shift.abs() > 0.01 {
                    self.falling_notes[base + 1] = (self.falling_notes[base + 1] + shift).clamp(12.0, 115.0);
                }
                self.falling_notes[base + 3] -= time_shift;
                self.falling_notes[base + 4] -= time_shift;
            }
        }
        self.falling_note_count = count;
        self.falling_pos_ms = pos_f64;
    }

    pub fn channel_notes(&self) -> (usize, &[f32]) {
        let len = self.channel_note_count * 3;
        if self.channel_note_count == 0 || self.channel_notes.len() < len {
            (0, &[])
        } else {
            (self.channel_note_count, &self.channel_notes[..len])
        }
    }

    pub fn falling_notes(&self) -> (bool, usize, f32, f64, &[f32]) {
        if !self.falling_notes_supported {
            return (false, 0, 1.0, 0.0, &[]);
        }
        let len = self.falling_note_count * 5;
        let slice = if len <= self.falling_notes.len() {
            &self.falling_notes[..len]
        } else {
            &[]
        };
        let speed = self.config.tempo.clamp(0.25, 4.0) as f32;
        (true, self.falling_note_count, speed, self.falling_pos_ms, slice)
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        EngineSnapshot {
            loaded: self.decoder.is_some(),
            is_playing: self.is_playing && self.decoder.is_some(),
            file_name: self.file_name.clone(),
            position_ms: self.loop_fade.position_ms(),
            effective_duration_ms: self
                .loop_fade
                .effective_duration_ms(&self.current_metadata, &self.config),
            fade_start_ms: self.loop_fade.fade_start_ms(),
            is_fading: self.loop_fade.is_fading(),
            metadata: self.current_metadata.clone(),
            voices: self.mixer.voices(),
            has_per_channel_waveforms: self.has_per_channel_waveforms,
            is_sequence_format: !matches!(self.decoder_kind, DecoderKind::Ffmpeg | DecoderKind::Vgmstream),
            has_direct_sequence: self.decoder.as_ref().map(|d| d.has_direct_sequence()).unwrap_or(false),
            config: self.config.clone(),
            subtracks: self.subtracks.clone(),
            psf_bios_loaded: has_psf_bios(),
            soundfont_loaded: has_soundfont(),
            soundfont_name: soundfont_name(),
        }
    }
}

fn count_m3u_lines(bytes: &[u8], target_base_lower: &str) -> (usize, usize) {
    let text = String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes));
    let mut matching = 0usize;
    let mut total = 0usize;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        total += 1;
        let head = line.split("::").next().unwrap_or(line);
        let head = head.split(',').next().unwrap_or(head).trim();
        let entry_base = head.rsplit(['/', '\\']).next().unwrap_or(head).to_ascii_lowercase();
        if entry_base == target_base_lower {
            matching += 1;
        }
    }
    (matching, total)
}

fn find_m3u_for_file(
    file_name: &str,
    libs: &HashMap<String, Vec<u8>>,
) -> Option<Vec<u8>> {
    if libs.is_empty() {
        return None;
    }
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let base_lower = base.to_ascii_lowercase();
    let stem = base.rsplit_once('.').map(|(s, _)| s).unwrap_or(base);
    let target_m3u = format!("{stem}.m3u").to_ascii_lowercase();
    let target_m3u8 = format!("{stem}.m3u8").to_ascii_lowercase();

    let mut m3us: Vec<(&str, &[u8], usize, usize)> = libs
        .iter()
        .filter_map(|(k, v)| {
            let lower = k.to_ascii_lowercase();
            if lower.ends_with(".m3u") || lower.ends_with(".m3u8") {
                let (matching, total) = count_m3u_lines(v, &base_lower);
                Some((k.as_str(), v.as_slice(), matching, total))
            } else {
                None
            }
        })
        .collect();
    if m3us.is_empty() {
        return None;
    }
    m3us.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));

    // 1. Exact stem match (<game>.m3u) with multiple entries
    if let Some((_, bytes, _, _)) = m3us.iter().find(|(k, _, _, total)| {
        let lower = k.to_ascii_lowercase();
        (lower == target_m3u || lower == target_m3u8) && *total >= 2
    }) {
        return Some(bytes.to_vec());
    }

    // 2. Any multi-entry playlist referencing this file (pick the most complete one)
    if let Some((_, bytes, _, _)) = m3us
        .iter()
        .filter(|(_, _, matching, _)| *matching >= 2)
        .max_by_key(|(_, _, matching, _)| *matching)
    {
        return Some(bytes.to_vec());
    }

    // 3. Multiple per-track .m3u files (e.g. "01 Title.m3u", "02 Stage.m3u" for GBS/NSF rips)
    let per_track: Vec<&[u8]> = m3us
        .iter()
        .filter(|(_, _, matching, _)| *matching >= 1)
        .map(|(_, bytes, _, _)| *bytes)
        .collect();
    if per_track.len() >= 2 {
        let mut merged = Vec::new();
        for bytes in per_track {
            let clean = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
            merged.extend_from_slice(clean);
            if !merged.ends_with(b"\n") {
                merged.push(b'\n');
            }
        }
        return Some(merged);
    }

    // 4. Fallback: exact stem match or single multi-entry M3U
    if let Some((_, bytes, _, _)) = m3us.iter().find(|(k, _, _, _)| {
        let lower = k.to_ascii_lowercase();
        lower == target_m3u || lower == target_m3u8
    }) {
        return Some(bytes.to_vec());
    }
    m3us.iter()
        .filter(|(_, _, _, total)| *total >= 2)
        .max_by_key(|(_, _, _, total)| *total)
        .map(|(_, bytes, _, _)| bytes.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_engine_renders_audio_and_supports_controls() {
        let mut engine = FormatuneEngine::new(44_100);
        let snap = engine.load_demo().unwrap();
        assert!(snap.loaded);
        assert!(snap.is_playing);
        assert_eq!(snap.voices.len(), 4);
        assert_eq!(snap.subtracks.len(), 3);

        let mut pcm = vec![0i16; 2048];
        let status = engine.render_pcm(&mut pcm);
        assert_eq!(status, RenderStatus::Playing);
        assert!(pcm.iter().any(|&s| s != 0), "Demo synth should emit audio");

        // Mute all channels -> silence
        for ch in 0..4 {
            engine.toggle_voice_mute(ch);
        }
        let mut silent = vec![0i16; 1024];
        engine.render_pcm(&mut silent);
        assert!(silent.iter().all(|&s| s == 0), "All muted should be silent");

        // Solo ch0 -> audible again
        engine.toggle_voice_solo(0);
        let mut solo_buf = vec![0i16; 2048];
        engine.render_pcm(&mut solo_buf);
        assert!(solo_buf.iter().any(|&s| s != 0));

        // Tempo and pitch adjustments work cleanly
        engine.set_tempo(1.5);
        engine.set_pitch_semitones(4.0);
        let mut shifted = vec![0i16; 2048];
        assert_eq!(engine.render_pcm(&mut shifted), RenderStatus::Playing);
    }

    #[test]
    fn demo_engine_exposes_per_channel_waveforms() {
        let mut engine = FormatuneEngine::new(44_100);
        let snap = engine.load_demo().unwrap();
        assert!(snap.has_per_channel_waveforms);

        let mut pcm = vec![0i16; 2048];
        engine.render_pcm(&mut pcm);
        let (ch_count, waves) = engine.channel_waveforms();
        assert_eq!(ch_count, 4);
        assert_eq!(waves.len(), 4 * CHANNEL_WAVE_SAMPLES);
        assert!(
            waves[0..CHANNEL_WAVE_SAMPLES].iter().any(|&v| v.abs() > 0.05),
            "Channel 0 (Pulse 1) waveform should be active before mute"
        );

        // Muting ch 0 flattens ch 0's waveform to 0.0 while keeping ch 2 alive
        engine.toggle_voice_mute(0);
        engine.render_pcm(&mut pcm);
        let (ch_count_after, waves_after) = engine.channel_waveforms();
        assert_eq!(ch_count_after, 4);
        assert!(
            waves_after[0..CHANNEL_WAVE_SAMPLES].iter().all(|&v| v == 0.0),
            "Muted channel 0 waveform should be flat zero"
        );
    }

    #[test]
    fn decoder_volume_scales_and_mutes_output() {
        let mut engine = FormatuneEngine::new(44_100);
        engine.load_demo().unwrap();
        engine.decoder_kind = DecoderKind::Gme;

        let mut pcm_full = vec![0i16; 1024];
        engine.render_pcm(&mut pcm_full);
        let peak_full = pcm_full.iter().map(|&s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak_full > 100);

        let mut half_settings = DecoderSettings::default();
        half_settings.gme_volume = 0.5;
        engine.set_decoder_settings(half_settings);
        let mut pcm_half = vec![0i16; 1024];
        engine.render_pcm(&mut pcm_half);
        let peak_half = pcm_half.iter().map(|&s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak_half > 20 && peak_half < peak_full, "peak_half={peak_half} peak_full={peak_full}");

        let mut zero_settings = DecoderSettings::default();
        zero_settings.gme_volume = 0.0;
        engine.set_decoder_settings(zero_settings);
        let mut pcm_zero = vec![0i16; 1024];
        engine.render_pcm(&mut pcm_zero);
        assert!(pcm_zero.iter().all(|&s| s == 0), "0.0 volume should produce silence");
    }

    #[test]
    fn format_volume_scales_and_combines_with_decoder_volume() {
        let mut engine = FormatuneEngine::new(44_100);
        engine.load_demo().unwrap();
        engine.decoder_kind = DecoderKind::Gme;
        engine.file_name = "boss_theme.spc".to_string();
        engine.current_metadata.format = "SPC".to_string();

        // Normalize lowercase key and verify multiplicative gain (plugin 0.5 * format 2.0 = 1.0)
        let mut settings = DecoderSettings::default();
        settings.gme_volume = 0.5;
        settings.format_volumes.insert("spc".to_string(), 2.0);
        engine.set_decoder_settings(settings);
        assert!((engine.active_format_volume() - 2.0).abs() < 1e-5);
        assert!((engine.active_output_gain() - 1.0).abs() < 1e-5);

        // Format-only mute produces silence even when plugin volume is 1.0
        let mut mute_fmt = DecoderSettings::default();
        mute_fmt.format_volumes.insert("SPC".to_string(), 0.0);
        engine.set_decoder_settings(mute_fmt);
        let mut pcm_zero = vec![0i16; 1024];
        engine.render_pcm(&mut pcm_zero);
        assert!(pcm_zero.iter().all(|&s| s == 0), "0.0 format volume should produce silence");

        // Alias resolution (MINIPSF -> PSF)
        engine.file_name = "track.minipsf".to_string();
        engine.current_metadata.format = "PSF".to_string();
        let mut psf_settings = DecoderSettings::default();
        psf_settings.format_volumes.insert("PSF".to_string(), 1.5);
        engine.set_decoder_settings(psf_settings);
        assert!((engine.active_format_volume() - 1.5).abs() < 1e-5);

        // Exact extension takes precedence over canonical metadata format
        let mut exact_settings = DecoderSettings::default();
        exact_settings.format_volumes.insert("PSF".to_string(), 1.5);
        exact_settings.format_volumes.insert("MINIPSF".to_string(), 0.75);
        engine.set_decoder_settings(exact_settings);
        assert!((engine.active_format_volume() - 0.75).abs() < 1e-5);
    }

    #[test]
    fn render_pcm_without_viz_produces_audio_and_skips_viz_updates() {
        let mut engine_a = FormatuneEngine::new(44_100);
        let mut engine_b = FormatuneEngine::new(44_100);
        engine_a.load_demo().unwrap();
        engine_b.load_demo().unwrap();

        let mut pcm_a = vec![0i16; 2048];
        let mut pcm_b = vec![0i16; 2048];

        assert_eq!(engine_a.render_pcm_with_viz(&mut pcm_a, true), RenderStatus::Playing);
        assert_eq!(engine_b.render_pcm_with_viz(&mut pcm_b, false), RenderStatus::Playing);
        assert_eq!(pcm_a, pcm_b, "Audio output must be identical regardless of update_viz");
        assert_eq!(engine_a.position_ms(), engine_b.position_ms());
        assert!(engine_a.waveform_preview().iter().any(|&v| v.abs() > 0.01));
        assert!(
            engine_b.waveform_preview().iter().all(|&v| v == 0.0),
            "waveform_preview should stay untouched when update_viz is false"
        );
    }
}
