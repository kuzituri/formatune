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

        let track_count = unsafe { sys::gme_track_count(emu).max(1) as usize };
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
        };
        decoder.start_track(0)?;
        Ok(decoder)
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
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
        let err = unsafe { sys::gme_start_track(self.emu, clamped as c_int) };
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
        let mut info_ptr: *mut sys::gme_info_t = ptr::null_mut();
        let err = unsafe { sys::gme_track_info(self.emu, &mut info_ptr, clamped as c_int) };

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
        let game = unsafe { cstr_to_string(info.game) };
        let song = unsafe { cstr_to_string(info.song) };
        let author = unsafe { cstr_to_string(info.author) };
        let copyright = unsafe { cstr_to_string(info.copyright) };
        let comment = unsafe { cstr_to_string(info.comment) };

        let length_ms = if info.length > 0 {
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
        let play_length_ms = if info.play_length > 0 {
            info.play_length as u64
        } else {
            150_000
        };
        let fade_length_ms = if info.fade_length > 0 {
            Some(info.fade_length as u64)
        } else {
            None
        };

        unsafe {
            sys::gme_free_info(info_ptr);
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
    CStr::from_ptr(ptr).to_string_lossy().trim().to_string()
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
}
