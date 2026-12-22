//! Decoder dispatch (magic/extension probing with fallbacks) and per-decoder/per-format gain resolution.

use std::collections::HashMap;

use crate::decoder::aopsf::AoPsf2Decoder;
use crate::decoder::ffmpeg::{is_ffmpeg_primary_extension, looks_like_flac, FfmpegDecoder};
use crate::decoder::ftm::FtmDecoder;
use crate::decoder::gme::GmeDecoder;
use crate::decoder::gme_meta::find_m3u_for_file;
use crate::decoder::gsf::GsfDecoder;
use crate::decoder::midi::MidiDecoder;
use crate::decoder::openmpt::OpenMptDecoder;
use crate::decoder::psf::{has_psf_bios, PsfDecoder};
use crate::decoder::sexypsf::SexyPsfDecoder;
use crate::decoder::twosf::TwoSfDecoder;
use crate::decoder::usf::UsfDecoder;
use crate::decoder::vgmstream::VgmstreamDecoder;
use crate::decoder::xmp::XmpDecoder;
use crate::decoder::AudioDecoder;
use crate::metadata::DecoderSettings;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DecoderKind {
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

fn file_extension_lower(file_name: &str) -> String {
    file_name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn is_gme_extension(ext: &str) -> bool {
    matches!(
        ext,
        "nsf" | "nsfe" | "spc" | "gbs" | "vgm" | "vgz" | "hes" | "ay" | "gym" | "kss" | "sap"
    )
}

fn is_xmp_extension(ext: &str) -> bool {
    matches!(
        ext,
        "mod" | "xm" | "s3m" | "it" | "med" | "stm" | "mtm" | "ult" | "669" | "far" | "okt"
            | "ptm" | "mdl" | "imf" | "amf" | "dbm" | "umx"
    )
}

/// Probes magic bytes and extension to open the best matching decoder for playback.
pub(crate) fn open_decoder_for_bytes(
    data: &[u8],
    file_name: &str,
    libs: &HashMap<String, Vec<u8>>,
    sample_rate: u32,
    psf_prefer_hle: bool,
) -> Result<(Box<dyn AudioDecoder>, DecoderKind), String> {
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
                let dec: Box<dyn AudioDecoder> = if has_psf_bios() && !psf_prefer_hle {
                    Box::new(PsfDecoder::open_bytes(data, sample_rate, file_name, lookup_lib)?)
                } else {
                    Box::new(SexyPsfDecoder::open_bytes(data, sample_rate, file_name, lookup_lib)?)
                };
                return Ok((dec, DecoderKind::Psf));
            }
            0x02 => {
                let dec: Box<dyn AudioDecoder> = if has_psf_bios() && !psf_prefer_hle {
                    Box::new(PsfDecoder::open_bytes(data, sample_rate, file_name, lookup_lib)?)
                } else {
                    Box::new(AoPsf2Decoder::open_bytes(data, sample_rate, file_name, lookup_lib)?)
                };
                return Ok((dec, DecoderKind::Psf));
            }
            0x21 => {
                let dec = UsfDecoder::open_bytes(data, sample_rate, file_name, lookup_lib)?;
                return Ok((Box::new(dec), DecoderKind::Usf));
            }
            0x22 => {
                let dec = GsfDecoder::open_bytes(data, sample_rate, file_name, lookup_lib)?;
                return Ok((Box::new(dec), DecoderKind::Gsf));
            }
            0x24 => {
                let dec = TwoSfDecoder::open_bytes(data, sample_rate, file_name, lookup_lib)?;
                return Ok((Box::new(dec), DecoderKind::TwoSf));
            }
            _ => {}
        }
    }

    let ext = file_extension_lower(file_name);

    // 2. MIDI (.mid / .midi / .smf / .rmi or MThd magic)
    let is_midi = (data.len() >= 4 && &data[0..4] == b"MThd")
        || matches!(ext.as_str(), "mid" | "midi" | "smf" | "rmi");
    if is_midi {
        let dec = MidiDecoder::open_bytes(data, sample_rate, file_name)?;
        return Ok((Box::new(dec), DecoderKind::Midi));
    }

    // 2b. FamiTracker (.ftm / .0cc / .dnm)
    if matches!(ext.as_str(), "ftm" | "0cc" | "dnm") || crate::decoder::ftm::looks_like_ftm(data) {
        let dec = FtmDecoder::open_bytes(data, sample_rate, file_name)?;
        return Ok((Box::new(dec), DecoderKind::Ftm));
    }

    // 2c. Standalone general audio via FFmpeg
    if is_ffmpeg_primary_extension(ext.as_str()) || looks_like_flac(data) {
        if let Ok(dec) = FfmpegDecoder::open_bytes(data, sample_rate, file_name) {
            return Ok((Box::new(dec), DecoderKind::Ffmpeg));
        }
    }

    // 3. OpenMPT (.mptm) & Tracker modules (libxmp -> fallback to libopenmpt)
    if ext == "mptm" {
        let dec = OpenMptDecoder::open_bytes(data, sample_rate, file_name)?;
        return Ok((Box::new(dec), DecoderKind::OpenMpt));
    }
    if is_xmp_extension(ext.as_str()) {
        if let Ok(dec) = XmpDecoder::open_bytes(data, sample_rate, file_name) {
            return Ok((Box::new(dec), DecoderKind::Xmp));
        }
        if let Ok(dec) = OpenMptDecoder::open_bytes(data, sample_rate, file_name) {
            return Ok((Box::new(dec), DecoderKind::OpenMpt));
        }
    }

    // 4. GME chiptunes & SNES SPC
    let m3u_buf = find_m3u_for_file(file_name, libs);
    let m3u_data = m3u_buf.as_deref();
    let prefer_gme = is_gme_extension(ext.as_str())
        || (data.len() >= 11 && &data[0..11] == b"SNES-SPC700");

    if prefer_gme {
        return match GmeDecoder::open_bytes_with_m3u(data, sample_rate, file_name, m3u_data) {
            Ok(dec) => Ok((Box::new(dec), DecoderKind::Gme)),
            Err(gme_err) => {
                if let Ok(vgm_dec) = VgmstreamDecoder::open_bytes_with_libs(data, sample_rate, file_name, libs) {
                    Ok((Box::new(vgm_dec), DecoderKind::Vgmstream))
                } else {
                    Err(gme_err)
                }
            }
        };
    }

    // 5. VGMStream -> fallback to libxmp -> fallback to GME -> fallback to FFmpeg
    match VgmstreamDecoder::open_bytes_with_libs(data, sample_rate, file_name, libs) {
        Ok(dec) => Ok((Box::new(dec), DecoderKind::Vgmstream)),
        Err(vgm_err) => {
            if let Ok(xmp_dec) = XmpDecoder::open_bytes(data, sample_rate, file_name) {
                return Ok((Box::new(xmp_dec), DecoderKind::Xmp));
            }
            if let Ok(gme_dec) =
                GmeDecoder::open_bytes_with_m3u(data, sample_rate, file_name, m3u_data)
            {
                return Ok((Box::new(gme_dec), DecoderKind::Gme));
            }
            if let Ok(ff_dec) = FfmpegDecoder::open_bytes(data, sample_rate, file_name) {
                return Ok((Box::new(ff_dec), DecoderKind::Ffmpeg));
            }
            Err(vgm_err)
        }
    }
}

/// Lightweight decoder probe used by `FormatuneEngine::inspect_subtracks_with_libs`.
pub(crate) fn open_decoder_for_subtrack_inspect(
    data: &[u8],
    file_name: &str,
    libs: &HashMap<String, Vec<u8>>,
) -> Result<Box<dyn AudioDecoder>, String> {
    let ext = file_extension_lower(file_name);
    let m3u_buf = find_m3u_for_file(file_name, libs);
    let m3u_data = m3u_buf.as_deref();

    if matches!(ext.as_str(), "ftm" | "0cc" | "dnm") || crate::decoder::ftm::looks_like_ftm(data) {
        Ok(Box::new(FtmDecoder::open_bytes(data, 44_100, file_name)?))
    } else if is_gme_extension(ext.as_str()) {
        match GmeDecoder::open_bytes_with_m3u_opts(data, 44_100, file_name, m3u_data, false) {
            Ok(d) => Ok(Box::new(d)),
            Err(_) => Ok(Box::new(VgmstreamDecoder::open_bytes_with_libs(
                data, 44_100, file_name, libs,
            )?)),
        }
    } else {
        match VgmstreamDecoder::open_bytes_with_libs(data, 44_100, file_name, libs) {
            Ok(d) => Ok(Box::new(d)),
            Err(_) => Ok(Box::new(GmeDecoder::open_bytes_with_m3u_opts(
                data, 44_100, file_name, m3u_data, false,
            )?)),
        }
    }
}

pub(crate) fn resolve_decoder_volume(kind: DecoderKind, s: &DecoderSettings) -> f32 {
    let raw = match kind {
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

pub(crate) fn resolve_format_volume(
    file_name: &str,
    meta_format: &str,
    s: &DecoderSettings,
) -> f32 {
    let map = &s.format_volumes;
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

    let ext_key = file_name
        .rsplit_once('.')
        .map(|(_, ext)| ext.trim().to_ascii_uppercase())
        .unwrap_or_default();
    if let Some(v) = lookup(&ext_key) {
        return v;
    }

    let meta_key = meta_format.trim().to_ascii_uppercase();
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
    lookup(alias).unwrap_or(1.0)
}
