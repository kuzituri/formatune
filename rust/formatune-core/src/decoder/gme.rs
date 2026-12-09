use std::ffi::{c_int, c_long, c_void, CStr};
use std::io::Read;
use std::ptr;

use flate2::read::GzDecoder;
use formatune_gme_sys as sys;

use crate::decoder::AudioDecoder;
use crate::metadata::{DecoderSettings, TrackMetadata};

pub struct GmeDecoder {
    emu: *mut sys::Music_Emu,
    sample_rate: u32,
    track_count: usize,
    current_track: usize,
    format_ext: String,
    system_name: String,
    voice_names: Vec<String>,
    file_fallback_title: String,
    has_m3u: bool,
    nsf2_meta: Option<Nsf2Metadata>,
}

#[derive(Debug, Default, Clone)]
struct Nsf2Metadata {
    game: Option<String>,
    author: Option<String>,
    copyright: Option<String>,
    ripper: Option<String>,
    track_labels: Vec<String>,
    track_authors: Vec<String>,
    track_times_ms: Vec<i32>,
    track_fades_ms: Vec<i32>,
    playlist: Vec<usize>,
}

// Safety: Music_Emu instances are self-contained and only accessed exclusively via &mut self.
unsafe impl Send for GmeDecoder {}

impl Drop for GmeDecoder {
    fn drop(&mut self) {
        if !self.emu.is_null() {
            unsafe {
                sys::gme_delete(self.emu);
            }
            self.emu = ptr::null_mut();
        }
    }
}

impl GmeDecoder {
    pub fn open_bytes(data: &[u8], sample_rate: u32, file_name: &str) -> Result<Self, String> {
        Self::open_bytes_with_m3u(data, sample_rate, file_name, None)
    }

    pub fn open_bytes_with_m3u(
        data: &[u8],
        sample_rate: u32,
        file_name: &str,
        m3u_data: Option<&[u8]>,
    ) -> Result<Self, String> {
        if data.len() < 4 {
            return Err("File is too small to be a valid game music file".to_string());
        }

        // Transparently decompress GZIP streams (e.g., .vgz) without needing C zlib
        let decompressed: Vec<u8>;
        let payload: &[u8] = if data[0] == 0x1F && data[1] == 0x8B {
            let mut gz = GzDecoder::new(data);
            let mut buf = Vec::with_capacity(data.len().saturating_mul(3));
            gz.read_to_end(&mut buf)
                .map_err(|e| format!("Failed to decompress GZIP/VGZ data: {e}"))?;
            decompressed = buf;
            &decompressed
        } else {
            data
        };

        let mut emu: *mut sys::Music_Emu = ptr::null_mut();
        let err = unsafe {
            sys::gme_open_data(
                payload.as_ptr() as *const c_void,
                payload.len() as c_long,
                &mut emu,
                sample_rate as c_int,
            )
        };

        if !err.is_null() {
            let msg = unsafe { cstr_to_string(err) };
            return Err(format!("GME open failed: {msg}"));
        }
        if emu.is_null() {
            return Err("GME returned null emulator handle".to_string());
        }

        unsafe {
            // Let Formatune's LoopFadeController govern loop counts, infinite loops, and fades.
            sys::gme_set_autoload_playback_limit(emu, 0);
            sys::gme_ignore_silence(emu, 1);
            sys::gme_enable_accuracy(emu, 1);
        }

        let raw_track_count = unsafe { sys::gme_track_count(emu).max(1) as usize };

        let mut has_m3u = false;
        if let Some(raw_m3u) = m3u_data {
            if let Some(utf8_m3u) = prepare_m3u_for_file(raw_m3u, file_name) {
                let m3u_err = unsafe {
                    sys::gme_load_m3u_data(
                        emu,
                        utf8_m3u.as_ptr() as *const c_void,
                        utf8_m3u.len() as c_long,
                    )
                };
                has_m3u = m3u_err.is_null();
            }
        }

        let gme_count = unsafe { sys::gme_track_count(emu).max(1) as usize };
        let nsf2_meta = parse_nsf2_metadata(payload, raw_track_count);
        let track_count = if !has_m3u {
            nsf2_meta
                .as_ref()
                .filter(|m| !m.playlist.is_empty())
                .map(|m| m.playlist.len())
                .unwrap_or(gme_count)
        } else {
            gme_count
        };
        let gme_type = unsafe { sys::gme_type(emu) };
        let format_ext = if !gme_type.is_null() {
            let raw = unsafe { cstr_to_string(sys::gme_type_extension(gme_type)) };
            raw.to_ascii_uppercase()
        } else {
            "GME".to_string()
        };
        let system_name = if !gme_type.is_null() {
            unsafe { cstr_to_string(sys::gme_type_system(gme_type)) }
        } else {
            String::new()
        };

        let voice_count = unsafe { sys::gme_voice_count(emu).max(0) as usize };
        let mut voice_names = Vec::with_capacity(voice_count);
        for i in 0..voice_count {
            let name = unsafe { cstr_to_string(sys::gme_voice_name(emu, i as c_int)) };
            if name.is_empty() {
                voice_names.push(format!("Voice {}", i + 1));
            } else {
                voice_names.push(name);
            }
        }

        let file_fallback_title = file_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(file_name)
            .split('.')
            .next()
            .unwrap_or("Untitled")
            .to_string();

        let mut decoder = Self {
            emu,
            sample_rate,
            track_count,
            current_track: 0,
            format_ext,
            system_name,
            voice_names,
            file_fallback_title,
            has_m3u,
            nsf2_meta,
        };
        decoder.start_track(0)?;
        Ok(decoder)
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn map_emu_track(&self, index: usize) -> usize {
        if !self.has_m3u {
            if let Some(ref nsf2) = self.nsf2_meta {
                if let Some(&mapped) = nsf2.playlist.get(index) {
                    return mapped;
                }
            }
        }
        index
    }
}

impl AudioDecoder for GmeDecoder {
    fn format_name(&self) -> String {
        self.format_ext.clone()
    }

    fn track_count(&self) -> usize {
        self.track_count
    }

    fn current_track(&self) -> usize {
        self.current_track
    }

    fn start_track(&mut self, index: usize) -> Result<(), String> {
        let clamped = index.min(self.track_count.saturating_sub(1));
        let emu_track = self.map_emu_track(clamped);
        let err = unsafe { sys::gme_start_track(self.emu, emu_track as c_int) };
        if !err.is_null() {
            let msg = unsafe { cstr_to_string(err) };
            return Err(format!("GME start_track failed: {msg}"));
        }
        // Clear GME internal fade so LoopFadeController remains the single source of truth
        unsafe {
            sys::gme_set_fade(self.emu, -1);
        }
        self.current_track = clamped;
        Ok(())
    }

    fn track_metadata(&self, index: usize) -> TrackMetadata {
        let clamped = index.min(self.track_count.saturating_sub(1));
        let emu_track = self.map_emu_track(clamped);
        let mut info_ptr: *mut sys::gme_info_t = ptr::null_mut();
        let err = unsafe { sys::gme_track_info(self.emu, &mut info_ptr, emu_track as c_int) };

        if !err.is_null() || info_ptr.is_null() {
            return TrackMetadata {
                track_index: clamped,
                track_count: self.track_count,
                format: self.format_ext.clone(),
                system: self.system_name.clone(),
                song: format!("{} #{}", self.file_fallback_title, clamped + 1),
                ..Default::default()
            };
        }

        let info = unsafe { &*info_ptr };
        let system = unsafe { cstr_to_string(info.system) };
        let mut game = unsafe { cstr_to_string(info.game) };
        let mut song = unsafe { cstr_to_string(info.song) };
        let mut author = unsafe { cstr_to_string(info.author) };
        let mut copyright = unsafe { cstr_to_string(info.copyright) };
        let comment = unsafe { cstr_to_string(info.comment) };

        let mut length_ms = if info.length > 0 {
            Some(info.length as u64)
        } else {
            None
        };
        let intro_length_ms = if info.intro_length >= 0 {
            Some(info.intro_length as u64)
        } else {
            None
        };
        let loop_length_ms = if info.loop_length > 0 {
            Some(info.loop_length as u64)
        } else {
            None
        };
        let mut play_length_ms = if info.play_length > 0 {
            info.play_length as u64
        } else {
            150_000
        };
        let mut fade_length_ms = if info.fade_length > 0 {
            Some(info.fade_length as u64)
        } else {
            None
        };

        unsafe {
            sys::gme_free_info(info_ptr);
        }

        if !self.has_m3u {
            if let Some(ref nsf2) = self.nsf2_meta {
                if song.is_empty() {
                    if let Some(label) = nsf2.track_labels.get(emu_track) {
                        if !label.is_empty() {
                            song = label.clone();
                        }
                    }
                }
                if game.is_empty() {
                    if let Some(ref g) = nsf2.game {
                        game = g.clone();
                    }
                }
                if let Some(t_author) = nsf2.track_authors.get(emu_track) {
                    if !t_author.is_empty() {
                        author = t_author.clone();
                    }
                }
                if author.is_empty() {
                    if let Some(ref a) = nsf2.author {
                        author = a.clone();
                    }
                }
                if copyright.is_empty() {
                    if let Some(ref c) = nsf2.copyright {
                        copyright = c.clone();
                    }
                }
                if length_ms.is_none() {
                    if let Some(&t) = nsf2.track_times_ms.get(emu_track) {
                        if t > 0 {
                            length_ms = Some(t as u64);
                            play_length_ms = t as u64;
                        }
                    }
                }
                if fade_length_ms.is_none() {
                    if let Some(&f) = nsf2.track_fades_ms.get(emu_track) {
                        if f > 0 {
                            fade_length_ms = Some(f as u64);
                        }
                    }
                }
            }
        }

        let resolved_song = if !song.is_empty() {
            song
        } else if !game.is_empty() && self.track_count > 1 {
            format!("{} — Track {}", game, clamped + 1)
        } else if !game.is_empty() {
            game.clone()
        } else if self.track_count > 1 {
            format!("{} — Track {}", self.file_fallback_title, clamped + 1)
        } else {
            self.file_fallback_title.clone()
        };

        let resolved_game = if !game.is_empty() {
            game
        } else {
            self.file_fallback_title.clone()
        };

        let resolved_system = if !system.is_empty() {
            system
        } else {
            self.system_name.clone()
        };

        TrackMetadata {
            track_index: clamped,
            track_count: self.track_count,
            format: self.format_ext.clone(),
            system: resolved_system,
            game: resolved_game,
            song: resolved_song,
            author,
            copyright,
            comment,
            length_ms,
            intro_length_ms,
            loop_length_ms,
            play_length_ms,
            fade_length_ms,
        }
    }

    fn voice_names(&self) -> Vec<String> {
        self.voice_names.clone()
    }

    fn set_mute_mask(&mut self, mask: u32) {
        unsafe {
            sys::gme_mute_voices(self.emu, mask as c_int);
        }
    }

    fn set_tempo(&mut self, tempo: f64) {
        unsafe {
            sys::gme_set_tempo(self.emu, tempo.clamp(0.25, 2.0));
        }
    }

    fn set_stereo_depth(&mut self, depth: f64) {
        unsafe {
            sys::gme_set_stereo_depth(self.emu, depth.clamp(0.0, 1.0));
        }
    }

    fn set_echo_enabled(&mut self, enabled: bool) {
        unsafe {
            sys::gme_disable_echo(self.emu, if enabled { 0 } else { 1 });
        }
    }

    fn apply_decoder_settings(&mut self, settings: &DecoderSettings) {
        unsafe {
            sys::gme_enable_accuracy(self.emu, if settings.gme_accuracy { 1 } else { 0 });
        }
    }

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        let clamped = ms.min(i32::MAX as u64) as c_int;
        let err = unsafe { sys::gme_seek(self.emu, clamped) };
        if !err.is_null() {
            let msg = unsafe { cstr_to_string(err) };
            return Err(format!("GME seek failed: {msg}"));
        }
        Ok(())
    }

    fn render_i16(&mut self, out: &mut [i16]) -> Result<(), String> {
        let err = unsafe { sys::gme_play(self.emu, out.len() as c_int, out.as_mut_ptr()) };
        if !err.is_null() {
            let msg = unsafe { cstr_to_string(err) };
            return Err(format!("GME play failed: {msg}"));
        }
        Ok(())
    }
}

unsafe fn cstr_to_string(ptr: *const std::ffi::c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    decode_text_bytes(CStr::from_ptr(ptr).to_bytes())
}

fn decode_text_bytes(raw: &[u8]) -> String {
    let bytes = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw);
    let mut end = bytes.len();
    while end > 0 && bytes[end - 1] == 0 {
        end -= 1;
    }
    let bytes = &bytes[..end];
    if bytes.is_empty() {
        return String::new();
    }
    if let Ok(utf8) = std::str::from_utf8(bytes) {
        return utf8.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string();
    }
    let (decoded, _, _) = encoding_rs::SHIFT_JIS.decode(bytes);
    decoded
        .trim_matches(|c: char| c == '\0' || c.is_whitespace())
        .to_string()
}

fn decode_m3u_to_utf8(raw: &[u8]) -> String {
    let text = if let Some(rest) = raw.strip_prefix(&[0xFF, 0xFE]) {
        encoding_rs::UTF_16LE.decode(rest).0.into_owned()
    } else if let Some(rest) = raw.strip_prefix(&[0xFE, 0xFF]) {
        encoding_rs::UTF_16BE.decode(rest).0.into_owned()
    } else if let Some(rest) = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        match std::str::from_utf8(rest) {
            Ok(s) => s.to_owned(),
            Err(_) => encoding_rs::SHIFT_JIS.decode(rest).0.into_owned(),
        }
    } else if let Ok(s) = std::str::from_utf8(raw) {
        s.to_owned()
    } else {
        encoding_rs::SHIFT_JIS.decode(raw).0.into_owned()
    };

    // Strip embedded NUL bytes (M3u_Playlist rejects NULs inside lines) and normalize EOLs.
    let no_nul = if text.contains('\0') {
        text.replace('\0', "")
    } else {
        text
    };
    no_nul.replace("\r\n", "\n").replace('\r', "\n")
}

fn extract_m3u_entry_basenames(line: &str) -> Vec<String> {
    let bytes = line.as_bytes();
    let mut raw_slice_end = bytes.len();
    let mut unescaped = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b':' && i + 2 < bytes.len() && bytes[i + 1] == b':' && bytes[i + 2] != b',' {
            raw_slice_end = i;
            break;
        }
        if b == b',' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            if j < bytes.len() && (bytes[j] == b'$' || bytes[j].is_ascii_digit()) {
                raw_slice_end = i;
                break;
            }
        }
        if b == b'\\' && i + 1 < bytes.len() {
            i += 1;
            let rest = &line[i..];
            if let Some(ch) = rest.chars().next() {
                unescaped.push(ch);
                i += ch.len_utf8();
                continue;
            }
        }
        let rest = &line[i..];
        if let Some(ch) = rest.chars().next() {
            unescaped.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    let mut out = Vec::new();
    let raw_field = line[..raw_slice_end].trim();
    if let Some(base) = raw_field.rsplit(['/', '\\']).next().map(str::trim) {
        if !base.is_empty() {
            out.push(base.to_ascii_lowercase());
        }
    }
    let unescaped_trimmed = unescaped.trim();
    if let Some(base) = unescaped_trimmed.rsplit(['/', '\\']).next().map(str::trim) {
        if !base.is_empty() {
            let lower = base.to_ascii_lowercase();
            if !out.contains(&lower) {
                out.push(lower);
            }
        }
    }
    out
}

fn prepare_m3u_for_file(raw: &[u8], file_name: &str) -> Option<Vec<u8>> {
    let utf8_text = decode_m3u_to_utf8(raw);
    let target_basename = file_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(file_name)
        .trim()
        .to_ascii_lowercase();

    let lines: Vec<&str> = utf8_text.lines().collect();
    let has_target_match = !target_basename.is_empty()
        && lines.iter().any(|line| {
            let trimmed = line.trim();
            !trimmed.is_empty()
                && !trimmed.starts_with('#')
                && extract_m3u_entry_basenames(trimmed)
                    .iter()
                    .any(|b| b == &target_basename)
        });

    let mut out = String::with_capacity(utf8_text.len() + 1);
    let mut entry_count = 0usize;
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('#') {
            out.push_str(trimmed);
            out.push('\n');
            continue;
        }
        if has_target_match
            && !extract_m3u_entry_basenames(trimmed)
                .iter()
                .any(|b| b == &target_basename)
        {
            continue;
        }
        out.push_str(trimmed);
        out.push('\n');
        entry_count += 1;
    }

    if entry_count == 0 {
        None
    } else {
        Some(out.into_bytes())
    }
}

fn split_nul_strings(body: &[u8]) -> Vec<String> {
    let trimmed = body.strip_suffix(&[0]).unwrap_or(body);
    trimmed.split(|&b| b == 0).map(decode_text_bytes).collect()
}

fn parse_nsf2_metadata(payload: &[u8], raw_track_count: usize) -> Option<Nsf2Metadata> {
    if payload.len() < 0x80 || &payload[0..5] != b"NESM\x1A" || payload[5] != 2 {
        return None;
    }
    let flags = payload[0x7C];
    if (flags & 0x80) == 0 {
        return None;
    }
    let prg_len = (payload[0x7D] as usize)
        | ((payload[0x7E] as usize) << 8)
        | ((payload[0x7F] as usize) << 16);
    let mut pos = 0x80usize.saturating_add(prg_len);
    if pos >= payload.len() {
        return None;
    }

    let mut meta = Nsf2Metadata::default();
    let mut has_any = false;

    while pos + 8 <= payload.len() {
        let chunk_len =
            u32::from_le_bytes([payload[pos], payload[pos + 1], payload[pos + 2], payload[pos + 3]])
                as usize;
        let tag = &payload[pos + 4..pos + 8];
        pos += 8;

        if tag == b"NEND" {
            break;
        }
        if pos.saturating_add(chunk_len) > payload.len() {
            break;
        }
        let body = &payload[pos..pos + chunk_len];
        pos += chunk_len;

        match tag {
            b"tlbl" => {
                meta.track_labels = split_nul_strings(body);
                has_any = true;
            }
            b"taut" => {
                meta.track_authors = split_nul_strings(body);
                has_any = true;
            }
            b"auth" => {
                let parts = split_nul_strings(body);
                if let Some(v) = parts.first().filter(|s| !s.is_empty()) {
                    meta.game = Some(v.clone());
                }
                if let Some(v) = parts.get(1).filter(|s| !s.is_empty()) {
                    meta.author = Some(v.clone());
                }
                if let Some(v) = parts.get(2).filter(|s| !s.is_empty()) {
                    meta.copyright = Some(v.clone());
                }
                if let Some(v) = parts.get(3).filter(|s| !s.is_empty()) {
                    meta.ripper = Some(v.clone());
                }
                has_any = true;
            }
            b"time" => {
                meta.track_times_ms = body
                    .chunks_exact(4)
                    .map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                    .collect();
                has_any = true;
            }
            b"fade" => {
                meta.track_fades_ms = body
                    .chunks_exact(4)
                    .map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                    .collect();
                has_any = true;
            }
            b"plst" => {
                meta.playlist = body
                    .iter()
                    .map(|&idx| idx as usize)
                    .filter(|&idx| idx < raw_track_count)
                    .collect();
                has_any = true;
            }
            _ => {}
        }
    }

    if has_any {
        Some(meta)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Synthesizes a minimal valid VGM 1.50 file (SN76489 PSG chord) in memory
    /// to verify end-to-end libgme C++ decoding, voice listing, and muting.
    fn build_minimal_vgm() -> Vec<u8> {
        let mut vgm = vec![0u8; 0x40];
        // "Vgm " magic
        vgm[0..4].copy_from_slice(b"Vgm ");
        // Version 1.50 (0x00000150)
        vgm[0x08..0x0C].copy_from_slice(&0x0000_0150u32.to_le_bytes());
        // SN76489 clock = 3,579,545 Hz
        vgm[0x0C..0x10].copy_from_slice(&3_579_545u32.to_le_bytes());
        // Total samples = 44100 (1 second)
        vgm[0x18..0x1C].copy_from_slice(&44_100u32.to_le_bytes());
        // VGM data offset (relative to 0x34): 0x0C -> starts at 0x40
        vgm[0x34..0x38].copy_from_slice(&0x0Cu32.to_le_bytes());

        // SN76489 commands: 0x50 dd
        // Ch0 tone period ~254 (440 Hz): latch 0x8E, data 0x0F; Ch0 vol = 0 (max): 0x90
        vgm.extend_from_slice(&[0x50, 0x8E, 0x50, 0x0F, 0x50, 0x90]);
        // Wait 60Hz frame (735 samples) x 60
        for _ in 0..60 {
            vgm.push(0x62);
        }
        // End of sound data
        vgm.push(0x66);

        // EoF offset (relative to 0x04)
        let eof_offset = (vgm.len() - 4) as u32;
        vgm[0x04..0x08].copy_from_slice(&eof_offset.to_le_bytes());
        vgm
    }

    #[test]
    fn gme_decodes_vgm_and_lists_voices() {
        let vgm = build_minimal_vgm();
        let mut dec = GmeDecoder::open_bytes(&vgm, 44_100, "test_psg.vgm").unwrap();
        assert_eq!(dec.format_name(), "VGM");
        assert!(!dec.voice_names().is_empty());

        let mut pcm = vec![0i16; 2048];
        dec.render_i16(&mut pcm).unwrap();
        let active_peak = pcm.iter().map(|&s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(active_peak > 500, "libgme VGM should produce audible PCM, got peak {active_peak}");

        // Mute all voices -> Blip_Buffer DC filter settles to silence
        dec.set_mute_mask(u32::MAX);
        let mut settle = vec![0i16; 16384];
        dec.render_i16(&mut settle).unwrap();
        let mut silent = vec![0i16; 2048];
        dec.render_i16(&mut silent).unwrap();
        let max_abs = silent.iter().map(|&s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(max_abs <= 16, "Muted VGM voices should settle to silence, got peak {max_abs}");
    }

    fn build_minimal_nsf(version: u8, track_count: u8, nsf2_flags: u8, prg: &[u8]) -> Vec<u8> {
        let mut nsf = vec![0u8; 0x80];
        nsf[0..5].copy_from_slice(b"NESM\x1A");
        nsf[5] = version;
        nsf[6] = track_count.max(1);
        nsf[7] = 1;
        // load/init/play = 0x8000
        nsf[8..10].copy_from_slice(&0x8000u16.to_le_bytes());
        nsf[10..12].copy_from_slice(&0x8000u16.to_le_bytes());
        nsf[12..14].copy_from_slice(&0x8000u16.to_le_bytes());
        // NTSC speed 16666 us, PAL speed 20000 us
        nsf[110..112].copy_from_slice(&16666u16.to_le_bytes());
        nsf[120..122].copy_from_slice(&20000u16.to_le_bytes());
        if version == 2 {
            nsf[0x7C] = nsf2_flags;
            let len = prg.len();
            nsf[0x7D] = (len & 0xFF) as u8;
            nsf[0x7E] = ((len >> 8) & 0xFF) as u8;
            nsf[0x7F] = ((len >> 16) & 0xFF) as u8;
        }
        nsf.extend_from_slice(prg);
        nsf
    }

    fn push_nsfe_chunk(out: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]) {
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(body);
    }

    #[test]
    fn gme_loads_shift_jis_m3u_track_titles_and_timings() {
        let nsf = build_minimal_nsf(1, 3, 0, &[0x60]);
        let m3u_text = concat!(
            "# @TITLE テストゲーム\r\n",
            "# @COMPOSER 作曲者A\r\n",
            "other_game.nsf::NSF,1,除外される曲,1:00,,5\r\n",
            "target_game.nsf::NSF,2,ソルの洞窟,1:30,,10\r\n",
            "target_game.nsf::NSF,1,表テーマ,0:45,-,8\r\n",
        );
        let (sjis_bytes, _, had_errors) = encoding_rs::SHIFT_JIS.encode(m3u_text);
        assert!(!had_errors);

        let dec =
            GmeDecoder::open_bytes_with_m3u(&nsf, 44_100, "target_game.nsf", Some(&sjis_bytes))
                .unwrap();
        assert_eq!(dec.track_count(), 2);

        let m0 = dec.track_metadata(0);
        assert_eq!(m0.song, "ソルの洞窟");
        assert_eq!(m0.game, "テストゲーム");
        assert_eq!(m0.length_ms, Some(90_000));
        assert_eq!(m0.fade_length_ms, Some(10_000));

        let m1 = dec.track_metadata(1);
        assert_eq!(m1.song, "表テーマ");
        assert_eq!(m1.length_ms, Some(45_000));
        assert_eq!(m1.loop_length_ms, Some(45_000));
        assert_eq!(m1.fade_length_ms, Some(8_000));
    }

    #[test]
    fn gme_parses_nsf2_embedded_tlbl_and_auth_metadata() {
        let prg = [0x60u8; 16];
        let mut nsf2 = build_minimal_nsf(2, 2, 0x80, &prg);
        push_nsfe_chunk(
            &mut nsf2,
            b"auth",
            b"Chrono Test\0Artist X\0\xc2\xa9 2026\0Ripper Y\0",
        );
        push_nsfe_chunk(&mut nsf2, b"tlbl", b"Title Screen\0Boss Battle\0");
        push_nsfe_chunk(&mut nsf2, b"plst", &[1, 0]);
        let mut times = Vec::new();
        times.extend_from_slice(&60_000i32.to_le_bytes());
        times.extend_from_slice(&120_000i32.to_le_bytes());
        push_nsfe_chunk(&mut nsf2, b"time", &times);
        let mut fades = Vec::new();
        fades.extend_from_slice(&5_000i32.to_le_bytes());
        fades.extend_from_slice(&9_000i32.to_le_bytes());
        push_nsfe_chunk(&mut nsf2, b"fade", &fades);
        push_nsfe_chunk(&mut nsf2, b"NEND", &[]);

        let dec = GmeDecoder::open_bytes(&nsf2, 44_100, "test_nsf2.nsf").unwrap();
        assert_eq!(dec.track_count(), 2);

        let m0 = dec.track_metadata(0);
        assert_eq!(m0.song, "Boss Battle");
        assert_eq!(m0.game, "Chrono Test");
        assert_eq!(m0.author, "Artist X");
        assert_eq!(m0.length_ms, Some(120_000));
        assert_eq!(m0.fade_length_ms, Some(9_000));

        let m1 = dec.track_metadata(1);
        assert_eq!(m1.song, "Title Screen");
        assert_eq!(m1.length_ms, Some(60_000));
        assert_eq!(m1.fade_length_ms, Some(5_000));
    }
}
