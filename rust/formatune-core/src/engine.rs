use std::collections::HashMap;

use crate::decoder::aopsf::AoPsf2Decoder;
use crate::decoder::demo::DemoChiptuneDecoder;
use crate::decoder::ftm::FtmDecoder;
use crate::decoder::gme::GmeDecoder;
use crate::decoder::gsf::GsfDecoder;
use crate::decoder::midi::{has_soundfont, soundfont_name, MidiDecoder};
use crate::decoder::mp3::Mp3Decoder;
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
use crate::dsp::pitch::PitchResampler;
use crate::metadata::{
    DecoderSettings, EngineSnapshot, LoopMode, PlaybackConfig, SubtrackSummary, TrackMetadata,
};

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
    file_name: String,
    is_playing: bool,
    config: PlaybackConfig,
    mixer: ChannelMixer,
    resampler: PitchResampler,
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
    master_lr_scratch_l: Vec<f32>,
    master_lr_scratch_r: Vec<f32>,
}

impl FormatuneEngine {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            decoder: None,
            file_name: String::new(),
            is_playing: false,
            config: PlaybackConfig::default(),
            mixer: ChannelMixer::default(),
            resampler: PitchResampler::new(),
            loop_fade: LoopFadeController::new(sample_rate),
            current_metadata: TrackMetadata::default(),
            subtracks: Vec::new(),
            waveform_preview: vec![0.0; 64],
            spectrum_preview: vec![0.0; 24],
            channel_waveforms: Vec::new(),
            channel_wave_count: 0,
            has_per_channel_waveforms: false,
            master_lr_scratch_l: Vec::new(),
            master_lr_scratch_r: Vec::new(),
        }
    }

    pub fn load_demo(&mut self) -> Result<EngineSnapshot, String> {
        let dec = DemoChiptuneDecoder::new(self.sample_rate);
        self.install_decoder(Box::new(dec), "Formatune Demo.chip".to_string())?;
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
                        self.install_decoder(Box::new(dec), file_name.to_string())?;
                    } else {
                        let dec = SexyPsfDecoder::open_bytes(data, self.sample_rate, file_name, lookup_lib)?;
                        self.install_decoder(Box::new(dec), file_name.to_string())?;
                    }
                    return Ok(self.snapshot());
                }
                0x02 => {
                    if has_psf_bios() && !self.config.decoder_settings.psf_prefer_hle {
                        let dec = PsfDecoder::open_bytes(data, self.sample_rate, file_name, lookup_lib)?;
                        self.install_decoder(Box::new(dec), file_name.to_string())?;
                    } else {
                        let dec = AoPsf2Decoder::open_bytes(data, self.sample_rate, file_name, lookup_lib)?;
                        self.install_decoder(Box::new(dec), file_name.to_string())?;
                    }
                    return Ok(self.snapshot());
                }
                0x21 => {
                    let dec = UsfDecoder::open_bytes(data, self.sample_rate, file_name, lookup_lib)?;
                    self.install_decoder(Box::new(dec), file_name.to_string())?;
                    return Ok(self.snapshot());
                }
                0x22 => {
                    let dec = GsfDecoder::open_bytes(data, self.sample_rate, file_name, lookup_lib)?;
                    self.install_decoder(Box::new(dec), file_name.to_string())?;
                    return Ok(self.snapshot());
                }
                0x24 => {
                    let dec = TwoSfDecoder::open_bytes(data, self.sample_rate, file_name, lookup_lib)?;
                    self.install_decoder(Box::new(dec), file_name.to_string())?;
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
            self.install_decoder(Box::new(dec), file_name.to_string())?;
            return Ok(self.snapshot());
        }

        // 2b. FamiTracker (.ftm)
        if matches!(ext.as_str(), "ftm" | "0cc" | "dnm") || crate::decoder::ftm::looks_like_ftm(data) {
            let dec = FtmDecoder::open_bytes(data, self.sample_rate, file_name)?;
            self.install_decoder(Box::new(dec), file_name.to_string())?;
            return Ok(self.snapshot());
        }

        // 2c. Standalone MP3 (.mp3)
        if ext == "mp3" {
            if let Ok(dec) = Mp3Decoder::open_bytes(data, self.sample_rate, file_name) {
                self.install_decoder(Box::new(dec), file_name.to_string())?;
                return Ok(self.snapshot());
            }
        }

        // 3. OpenMPT (.mptm) & Tracker modules (libxmp -> fallback to libopenmpt)
        if ext == "mptm" {
            let dec = OpenMptDecoder::open_bytes(data, self.sample_rate, file_name)?;
            self.install_decoder(Box::new(dec), file_name.to_string())?;
            return Ok(self.snapshot());
        }

        let prefer_xmp = matches!(
            ext.as_str(),
            "mod" | "xm" | "s3m" | "it" | "med" | "stm" | "mtm" | "ult" | "669" | "far" | "okt"
                | "ptm" | "mdl" | "imf" | "amf" | "dbm" | "umx"
        );
        if prefer_xmp {
            if let Ok(dec) = XmpDecoder::open_bytes(data, self.sample_rate, file_name) {
                self.install_decoder(Box::new(dec), file_name.to_string())?;
                return Ok(self.snapshot());
            }
            if let Ok(dec) = OpenMptDecoder::open_bytes(data, self.sample_rate, file_name) {
                self.install_decoder(Box::new(dec), file_name.to_string())?;
                return Ok(self.snapshot());
            }
        }

        // 4. GME chiptunes & SNES SPC
        let m3u_data = find_m3u_for_file(file_name, libs);
        let prefer_gme = matches!(
            ext.as_str(),
            "nsf" | "nsfe" | "spc" | "gbs" | "vgm" | "vgz" | "hes" | "ay" | "gym" | "kss" | "sap"
        ) || (data.len() >= 11 && &data[0..11] == b"SNES-SPC700");

        if prefer_gme {
            match GmeDecoder::open_bytes_with_m3u(data, self.sample_rate, file_name, m3u_data) {
                Ok(dec) => {
                    self.install_decoder(Box::new(dec), file_name.to_string())?;
                    return Ok(self.snapshot());
                }
                Err(gme_err) => {
                    if let Ok(vgm_dec) =
                        VgmstreamDecoder::open_bytes(data, self.sample_rate, file_name)
                    {
                        self.install_decoder(Box::new(vgm_dec), file_name.to_string())?;
                        return Ok(self.snapshot());
                    }
                    return Err(gme_err);
                }
            }
        }

        // 5. VGMStream -> fallback to libxmp -> fallback to GME
        match VgmstreamDecoder::open_bytes(data, self.sample_rate, file_name) {
            Ok(dec) => {
                self.install_decoder(Box::new(dec), file_name.to_string())?;
                Ok(self.snapshot())
            }
            Err(vgm_err) => {
                if let Ok(xmp_dec) = XmpDecoder::open_bytes(data, self.sample_rate, file_name) {
                    self.install_decoder(Box::new(xmp_dec), file_name.to_string())?;
                    return Ok(self.snapshot());
                }
                match GmeDecoder::open_bytes_with_m3u(data, self.sample_rate, file_name, m3u_data) {
                    Ok(gme_dec) => {
                        self.install_decoder(Box::new(gme_dec), file_name.to_string())?;
                        Ok(self.snapshot())
                    }
                    Err(_) => Err(vgm_err),
                }
            }
        }
    }

    fn install_decoder(
        &mut self,
        mut decoder: Box<dyn AudioDecoder>,
        file_name: String,
    ) -> Result<(), String> {
        let voices = decoder.voice_names();
        self.mixer.set_voices(voices);

        // Apply existing playback settings to newly loaded decoder
        decoder.set_tempo(self.effective_decoder_tempo());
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
        self.loop_fade.reset();
        self.loop_fade
            .reconfigure(&self.current_metadata, &self.config);
        self.is_playing = true;
        Ok(())
    }

    pub fn select_track(&mut self, index: usize) -> Result<EngineSnapshot, String> {
        let tempo = self.effective_decoder_tempo();
        let stereo_depth = self.config.stereo_depth;
        let mute_mask = self.mixer.effective_mute_mask();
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
        self.loop_fade.reset();
        self.loop_fade
            .reconfigure(&self.current_metadata, &self.config);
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
        let m3u_data = find_m3u_for_file(file_name, libs);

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
        let dec = self
            .decoder
            .as_mut()
            .ok_or_else(|| "No music file loaded".to_string())?;
        dec.seek_ms(ms)?;
        self.resampler.reset();
        self.loop_fade.seek_ms(ms);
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
    fn effective_decoder_tempo(&self) -> f64 {
        if self.config.link_tempo_pitch {
            // Tape-speed mode: resampler alone scales both speed and pitch
            1.0
        } else {
            // Independent mode: divide decoder tempo by pitch ratio so pitch shift keeps tempo constant!
            let pitch_ratio = PitchResampler::ratio_from_semitones(self.config.pitch_semitones);
            (self.config.tempo / pitch_ratio).clamp(0.25, 2.0)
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
        let tempo = self.effective_decoder_tempo();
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

    pub fn set_decoder_settings(&mut self, settings: DecoderSettings) {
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

    // --- Audio Render ---

    /// Renders stereo interleaved 16-bit PCM into `out`.
    pub fn render_pcm(&mut self, out: &mut [i16]) -> RenderStatus {
        if !self.is_playing {
            out.fill(0);
            return RenderStatus::Paused;
        }
        let semitones = self.effective_semitones();
        let Some(dec) = self.decoder.as_mut() else {
            out.fill(0);
            return RenderStatus::Paused;
        };

        let render_result = self
            .resampler
            .render(out, semitones, |src| dec.render_i16(src));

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

        let dec_ch = dec.channel_waveforms(&mut self.channel_waveforms);
        if dec_ch > 0 && self.channel_waveforms.len() >= dec_ch * CHANNEL_WAVE_SAMPLES {
            self.channel_wave_count = dec_ch;
            self.has_per_channel_waveforms = true;
        } else {
            let frames = out.len() / 2;
            if self.master_lr_scratch_l.len() != frames {
                self.master_lr_scratch_l.resize(frames, 0.0);
                self.master_lr_scratch_r.resize(frames, 0.0);
            }
            for f in 0..frames {
                self.master_lr_scratch_l[f] = out[f * 2] as f32 / 32768.0;
                self.master_lr_scratch_r[f] = out[f * 2 + 1] as f32 / 32768.0;
            }
            self.channel_waveforms.resize(2 * CHANNEL_WAVE_SAMPLES, 0.0);
            capture_triggered_wave(
                &self.master_lr_scratch_l[..frames],
                &mut self.channel_waveforms[0..CHANNEL_WAVE_SAMPLES],
            );
            capture_triggered_wave(
                &self.master_lr_scratch_r[..frames],
                &mut self.channel_waveforms[CHANNEL_WAVE_SAMPLES..2 * CHANNEL_WAVE_SAMPLES],
            );
            self.channel_wave_count = 2;
            self.has_per_channel_waveforms = false;
        }

        // Capture lightweight 64-point mono oscilloscope + 24-band smoothed spectrum
        let frames = out.len() / 2;
        if frames > 0 {
            let n_wave = self.waveform_preview.len();
            let stride = (frames / n_wave).max(1);
            for (i, slot) in self.waveform_preview.iter_mut().enumerate() {
                let frame_idx = (i * stride).min(frames - 1);
                let l = out[frame_idx * 2] as f32;
                let r = out[frame_idx * 2 + 1] as f32;
                *slot = ((l + r) * 0.5) / 32768.0;
            }

            // Compute 24-band real-time DFT magnitude on 64-sample Hann-windowed frame
            let bands = self.spectrum_preview.len();
            for b in 0..bands {
                let k = (b + 1) as f32;
                let mut re = 0.0f32;
                let mut im = 0.0f32;
                for (n, &s) in self.waveform_preview.iter().enumerate() {
                    let nf = n as f32;
                    let hann = 0.5 * (1.0 - (2.0 * std::f32::consts::PI * nf / (n_wave as f32)).cos());
                    let angle = 2.0 * std::f32::consts::PI * k * nf / (n_wave as f32);
                    let ws = s * hann;
                    re += ws * angle.cos();
                    im -= ws * angle.sin();
                }
                let mag = ((re * re + im * im).sqrt() / (n_wave as f32 * 0.18)).clamp(0.0, 1.0);
                let target = mag.sqrt();
                let prev = self.spectrum_preview[b];
                self.spectrum_preview[b] = if target > prev {
                    prev * 0.35 + target * 0.65
                } else {
                    prev * 0.80 + target * 0.20
                };
            }
        }

        if ended {
            RenderStatus::TrackEnded
        } else {
            RenderStatus::Playing
        }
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
            config: self.config.clone(),
            subtracks: self.subtracks.clone(),
            psf_bios_loaded: has_psf_bios(),
            soundfont_loaded: has_soundfont(),
            soundfont_name: soundfont_name(),
        }
    }
}

fn find_m3u_for_file<'a>(
    file_name: &str,
    libs: &'a HashMap<String, Vec<u8>>,
) -> Option<&'a [u8]> {
    if libs.is_empty() {
        return None;
    }
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let stem = base.rsplit_once('.').map(|(s, _)| s).unwrap_or(base);
    let target_m3u = format!("{stem}.m3u").to_ascii_lowercase();
    let target_m3u8 = format!("{stem}.m3u8").to_ascii_lowercase();

    for (key, bytes) in libs {
        let lower = key.to_ascii_lowercase();
        if lower == target_m3u || lower == target_m3u8 {
            return Some(bytes.as_slice());
        }
    }
    for (key, bytes) in libs {
        let lower = key.to_ascii_lowercase();
        if lower.ends_with(".m3u") || lower.ends_with(".m3u8") {
            return Some(bytes.as_slice());
        }
    }
    None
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
}
