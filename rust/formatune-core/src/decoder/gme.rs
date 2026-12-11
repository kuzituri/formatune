use std::ffi::{c_int, c_long, c_void, CStr};
use std::io::Read;
use std::ptr;

use flate2::read::GzDecoder;
use formatune_gme_sys as sys;

use crate::decoder::{capture_triggered_wave, AudioDecoder, CHANNEL_WAVE_SAMPLES};
use crate::dsp::pitch_detect::detect_midi_note_and_amp;
use crate::metadata::{DecoderSettings, TrackMetadata};

const GME_CHANNEL_RING_LEN: usize = 1024;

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
    multi_channel: bool,
    internal_scope_mode: i32,
    mute_mask: u32,
    multi_scratch: Vec<i16>,
    channel_mono_scratch: Vec<Vec<f32>>,
    channel_waves: Vec<[f32; CHANNEL_WAVE_SAMPLES]>,
    flat_scope_scratch: Vec<f32>,
    spc_notes_cache: [f32; 24],
    vgm_notes_cache: [f32; 30],
    nes_notes_cache: [f32; 9],
    gb_notes_cache: [f32; 9],
    vrc6_notes_cache: [f32; 9],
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
        Self::open_bytes_with_m3u_opts(data, sample_rate, file_name, None, true)
    }

    pub fn open_bytes_with_m3u(
        data: &[u8],
        sample_rate: u32,
        file_name: &str,
        m3u_data: Option<&[u8]>,
    ) -> Result<Self, String> {
        Self::open_bytes_with_m3u_opts(data, sample_rate, file_name, m3u_data, true)
    }

    pub fn open_bytes_with_m3u_opts(
        data: &[u8],
        sample_rate: u32,
        file_name: &str,
        m3u_data: Option<&[u8]>,
        try_multi_channel: bool,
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
        if try_multi_channel {
            let hdr_ext = unsafe { sys::gme_identify_header(payload.as_ptr() as *const c_void) };
            if !hdr_ext.is_null() {
                let first_byte = unsafe { *hdr_ext };
                if first_byte != 0 {
                    let gme_t = unsafe { sys::gme_identify_extension(hdr_ext) };
                    if !gme_t.is_null() {
                        let mc_emu =
                            unsafe { sys::gme_new_emu_multi_channel(gme_t, sample_rate as c_int) };
                        if !mc_emu.is_null() {
                            let load_err = unsafe {
                                sys::gme_load_data(
                                    mc_emu,
                                    payload.as_ptr() as *const c_void,
                                    payload.len() as c_long,
                                )
                            };
                            if load_err.is_null() {
                                emu = mc_emu;
                            } else {
                                unsafe { sys::gme_delete(mc_emu) };
                            }
                        }
                    }
                }
            }
        }

        if emu.is_null() {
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
        }

        let multi_channel = unsafe { sys::gme_multi_channel(emu) != 0 };

        unsafe {
            // Let Formatune's LoopFadeController govern loop counts, infinite loops, and fades.
            sys::gme_set_autoload_playback_limit(emu, 0);
            sys::gme_ignore_silence(emu, 1);
            sys::gme_enable_accuracy(emu, 1);
        }

        let raw_track_count = unsafe { sys::gme_track_count(emu).max(1) as usize };

        let mut has_m3u = false;
        if let Some(raw_m3u) = m3u_data {
            if let Some(utf8_m3u) = prepare_m3u_for_file(raw_m3u, file_name, raw_track_count) {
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

        if try_multi_channel {
            unsafe {
                sys::gme_scope_reset();
            }
        }

        let scope_channels = if multi_channel {
            voice_names.len().clamp(1, 8)
        } else {
            0
        };
        let internal_scope_mode = if multi_channel || !try_multi_channel {
            0
        } else if format_ext == "SPC" || format_ext == "SP2" {
            1
        } else if (format_ext == "VGM" || format_ext == "VGZ" || format_ext == "GYM")
            && voice_names.len() == 8
        {
            2
        } else if (format_ext == "VGM" || format_ext == "VGZ") && voice_names.len() == 4 {
            3
        } else {
            0
        };
        let total_scope_channels = if scope_channels > 0 {
            scope_channels
        } else if internal_scope_mode > 0 {
            voice_names.len().clamp(1, 8)
        } else {
            0
        };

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
            multi_channel,
            internal_scope_mode,
            mute_mask: 0,
            multi_scratch: Vec::new(),
            channel_mono_scratch: vec![vec![0.0; GME_CHANNEL_RING_LEN]; scope_channels],
            channel_waves: vec![[0.0; CHANNEL_WAVE_SAMPLES]; total_scope_channels],
            flat_scope_scratch: vec![0.0; total_scope_channels * CHANNEL_WAVE_SAMPLES],
            spc_notes_cache: [-1.0; 24],
            vgm_notes_cache: [-1.0; 30],
            nes_notes_cache: [-1.0; 9],
            gb_notes_cache: [-1.0; 9],
            vrc6_notes_cache: [-1.0; 9],
        };
        decoder.start_track(0)?;
        Ok(decoder)
    }

    fn refresh_direct_notes(&mut self) {
        if self.internal_scope_mode == 1 {
            unsafe { sys::gme_scope_spc_get_notes(self.spc_notes_cache.as_mut_ptr(), 8); }
        } else if self.internal_scope_mode == 2 {
            unsafe { sys::gme_scope_vgm_get_notes(self.vgm_notes_cache.as_mut_ptr(), 10); }
        }
        if self.format_ext == "NSF" || self.format_ext == "NSFE" {
            unsafe {
                sys::gme_scope_nes_get_notes(self.nes_notes_cache.as_mut_ptr(), 3);
                sys::gme_scope_vrc6_get_notes(self.vrc6_notes_cache.as_mut_ptr(), 3);
            }
        } else if self.format_ext == "GBS" {
            unsafe { sys::gme_scope_gb_get_notes(self.gb_notes_cache.as_mut_ptr(), 3); }
        }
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
        unsafe {
            sys::gme_scope_reset();
        }
        for row in &mut self.channel_waves {
            row.fill(0.0);
        }
        for ring in &mut self.channel_mono_scratch {
            ring.fill(0.0);
        }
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

    fn channel_waveforms(&self, out: &mut Vec<f32>) -> usize {
        if self.channel_waves.is_empty() {
            return 0;
        }
        out.clear();
        for ch in &self.channel_waves {
            out.extend_from_slice(ch);
        }
        self.channel_waves.len()
    }

    fn has_direct_sequence(&self) -> bool {
        self.internal_scope_mode == 1
            || self.internal_scope_mode == 2
            || self.format_ext == "NSF"
            || self.format_ext == "NSFE"
            || self.format_ext == "GBS"
    }

    fn channel_notes_at(&self, _pos_ms: u64, out: &mut Vec<f32>) -> usize {
        self.channel_notes(out)
    }

    fn channel_notes(&self, out: &mut Vec<f32>) -> usize {
        out.clear();
        if self.internal_scope_mode == 1 {
            for ch in 0..8 {
                if ((self.mute_mask >> ch) & 1) != 0 {
                    out.push(-1.0);
                    out.push(0.0);
                    out.push(0.0);
                } else {
                    out.push(self.spc_notes_cache[ch * 3]);
                    out.push(self.spc_notes_cache[ch * 3 + 1]);
                    out.push(self.spc_notes_cache[ch * 3 + 2]);
                }
            }
            return 8;
        }
        if self.internal_scope_mode == 2 {
            for ch in 0..10 {
                let mute_bit = if ch >= 7 { 7 } else { ch };
                if ((self.mute_mask >> mute_bit) & 1) != 0 {
                    out.push(-1.0);
                    out.push(0.0);
                    out.push(0.0);
                } else {
                    out.push(self.vgm_notes_cache[ch * 3]);
                    out.push(self.vgm_notes_cache[ch * 3 + 1]);
                    out.push(self.vgm_notes_cache[ch * 3 + 2]);
                }
            }
            return 10;
        }
        if self.multi_channel && !self.channel_mono_scratch.is_empty() {
            let count = self.channel_mono_scratch.len();
            let sr = self.sample_rate as f32;
            for v in 0..count {
                if ((self.mute_mask >> v) & 1) != 0 {
                    out.push(-1.0);
                    out.push(0.0);
                    out.push(0.0);
                } else if (self.format_ext == "NSF" || self.format_ext == "NSFE") && v < 3 {
                    out.push(self.nes_notes_cache[v * 3]);
                    out.push(self.nes_notes_cache[v * 3 + 1]);
                    out.push(self.nes_notes_cache[v * 3 + 2]);
                } else if (self.format_ext == "NSF" || self.format_ext == "NSFE") && (v == 3 || v == 4) {
                    // NES Noise / DMC: unpitched
                    out.push(-1.0);
                    out.push(0.0);
                    out.push(0.0);
                } else if (self.format_ext == "NSF" || self.format_ext == "NSFE")
                    && self.voice_names.get(v).map(|n| n.as_str()) == Some("Saw Wave")
                {
                    out.push(self.vrc6_notes_cache[0]);
                    out.push(self.vrc6_notes_cache[1]);
                    out.push(self.vrc6_notes_cache[2]);
                } else if (self.format_ext == "NSF" || self.format_ext == "NSFE")
                    && self.voice_names.get(v).map(|n| n.as_str()) == Some("Square 3")
                {
                    out.push(self.vrc6_notes_cache[3]);
                    out.push(self.vrc6_notes_cache[4]);
                    out.push(self.vrc6_notes_cache[5]);
                } else if (self.format_ext == "NSF" || self.format_ext == "NSFE")
                    && self.voice_names.get(v).map(|n| n.as_str()) == Some("Square 4")
                {
                    out.push(self.vrc6_notes_cache[6]);
                    out.push(self.vrc6_notes_cache[7]);
                    out.push(self.vrc6_notes_cache[8]);
                } else if self.format_ext == "GBS" && v < 3 {
                    out.push(self.gb_notes_cache[v * 3]);
                    out.push(self.gb_notes_cache[v * 3 + 1]);
                    out.push(self.gb_notes_cache[v * 3 + 2]);
                } else if self.format_ext == "GBS" && v == 3 {
                    // GB Noise: unpitched
                    out.push(-1.0);
                    out.push(0.0);
                    out.push(0.0);
                } else {
                    let (midi, vel) = detect_midi_note_and_amp(&self.channel_mono_scratch[v], sr);
                    out.push(midi);
                    out.push(vel);
                    out.push(0.0);
                }
            }
            return count;
        }
        if self.internal_scope_mode > 0 && !self.channel_waves.is_empty() {
            let count = self.channel_waves.len();
            let mut ring = [0.0f32; 1024];
            for v in 0..count {
                if ((self.mute_mask >> v) & 1) != 0 {
                    out.push(-1.0);
                    out.push(0.0);
                    out.push(0.0);
                    continue;
                }
                let native_sr = unsafe {
                    sys::gme_scope_get_ring(
                        self.internal_scope_mode,
                        v as c_int,
                        ring.as_mut_ptr(),
                        ring.len() as c_int,
                    )
                };
                if native_sr > 0 {
                    let (midi, vel) = detect_midi_note_and_amp(&ring, native_sr as f32);
                    out.push(midi);
                    out.push(vel);
                    out.push(0.0);
                } else {
                    let (midi, vel) = detect_midi_note_and_amp(&self.channel_waves[v], 11_025.0);
                    out.push(midi);
                    out.push(vel);
                    out.push(0.0);
                }
            }
            return count;
        }
        if self.format_ext == "NSF" || self.format_ext == "NSFE" {
            let count = self.voice_names.len().clamp(3, 8);
            for v in 0..count {
                if ((self.mute_mask >> v) & 1) != 0 {
                    out.extend_from_slice(&[-1.0, 0.0, 0.0]);
                } else if v < 3 {
                    out.extend_from_slice(&self.nes_notes_cache[v * 3..v * 3 + 3]);
                } else if self.voice_names.get(v).map(|n| n.as_str()) == Some("Saw Wave") {
                    out.extend_from_slice(&self.vrc6_notes_cache[0..3]);
                } else if self.voice_names.get(v).map(|n| n.as_str()) == Some("Square 3") {
                    out.extend_from_slice(&self.vrc6_notes_cache[3..6]);
                } else if self.voice_names.get(v).map(|n| n.as_str()) == Some("Square 4") {
                    out.extend_from_slice(&self.vrc6_notes_cache[6..9]);
                } else {
                    out.extend_from_slice(&[-1.0, 0.0, 0.0]);
                }
            }
            return count;
        }
        if self.format_ext == "GBS" {
            for v in 0..4 {
                if ((self.mute_mask >> v) & 1) != 0 || v == 3 {
                    out.extend_from_slice(&[-1.0, 0.0, 0.0]);
                } else {
                    out.extend_from_slice(&self.gb_notes_cache[v * 3..v * 3 + 3]);
                }
            }
            return 4;
        }
        0
    }

    fn set_mute_mask(&mut self, mask: u32) {
        self.mute_mask = mask;
        unsafe {
            sys::gme_mute_voices(self.emu, mask as c_int);
        }
    }

    fn supports_independent_tempo(&self) -> bool { true }

    fn set_tempo(&mut self, tempo: f64) {
        unsafe {
            sys::gme_set_tempo(self.emu, tempo.clamp(0.25, 4.0));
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
            sys::gme_disable_echo(self.emu, if settings.gme_echo_enabled { 0 } else { 1 });
        }
    }

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        if self.format_ext.eq_ignore_ascii_case("SPC") {
            // SPC's Spc_Emu::skip_ uses apu.skip() which can violate Snes_Spc::end_frame
            // cpu_lag_max assertion; restart track and advance in small normal render chunks.
            self.start_track(self.current_track)?;
            let capped_ms = ms.min(600_000);
            let target_frames = ((capped_ms as u128)
                * (self.sample_rate as u128)
                / 1000u128) as usize;
            let mut remaining = target_frames * 2;
            let mut scratch = [0i16; 2048];
            while remaining >= 2 {
                let chunk = remaining.min(scratch.len()) & !1;
                self.render_i16(&mut scratch[..chunk])?;
                remaining -= chunk;
            }
            return Ok(());
        }

        let clamped = ms.min(i32::MAX as u64) as c_int;
        let err = unsafe { sys::gme_seek(self.emu, clamped) };
        if !err.is_null() {
            let msg = unsafe { cstr_to_string(err) };
            return Err(format!("GME seek failed: {msg}"));
        }
        Ok(())
    }

    fn render_i16(&mut self, out: &mut [i16]) -> Result<(), String> {
        if !self.multi_channel {
            let even_len = out.len() & !1;
            if even_len == 0 { return Ok(()); }
            let err = unsafe { sys::gme_play(self.emu, even_len as c_int, out.as_mut_ptr()) };
            if !err.is_null() {
                let msg = unsafe { cstr_to_string(err) };
                return Err(format!("GME play failed: {msg}"));
            }
            self.refresh_direct_notes();
            if self.internal_scope_mode > 0 && !self.channel_waves.is_empty() {
                let max_ch = self.channel_waves.len();
                let needed = max_ch * CHANNEL_WAVE_SAMPLES;
                if self.flat_scope_scratch.len() < needed {
                    self.flat_scope_scratch.resize(needed, 0.0);
                }
                if self.internal_scope_mode == 1 {
                    unsafe {
                        sys::gme_scope_spc_get_notes(self.spc_notes_cache.as_mut_ptr(), 8);
                    }
                } else if self.internal_scope_mode == 2 {
                    unsafe {
                        sys::gme_scope_vgm_get_notes(self.vgm_notes_cache.as_mut_ptr(), 10);
                    }
                }
                let got = unsafe {
                    sys::gme_scope_get_waveforms(
                        self.internal_scope_mode,
                        self.flat_scope_scratch.as_mut_ptr(),
                        max_ch as c_int,
                        CHANNEL_WAVE_SAMPLES as c_int,
                    )
                }
                .max(0) as usize;
                for v in 0..got.min(max_ch) {
                    if ((self.mute_mask >> v) & 1) != 0 {
                        self.channel_waves[v].fill(0.0);
                    } else {
                        let src = &self.flat_scope_scratch
                            [v * CHANNEL_WAVE_SAMPLES..(v + 1) * CHANNEL_WAVE_SAMPLES];
                        self.channel_waves[v].copy_from_slice(src);
                    }
                }
            }
            return Ok(());
        }

        let frames = out.len() / 2;
        if frames == 0 {
            return Ok(());
        }
        let multi_len = frames * 16;
        if self.multi_scratch.len() < multi_len {
            self.multi_scratch.resize(multi_len, 0);
        }
        let err = unsafe {
            sys::gme_play(
                self.emu,
                multi_len as c_int,
                self.multi_scratch.as_mut_ptr(),
            )
        };
        if !err.is_null() {
            let msg = unsafe { cstr_to_string(err) };
            return Err(format!("GME play failed: {msg}"));
        }

        self.refresh_direct_notes();
        let scope_ch = self.channel_waves.len().min(8);
        let take = frames.min(GME_CHANNEL_RING_LEN);
        let start_frame = frames - take;
        let write_off = GME_CHANNEL_RING_LEN - take;
        for buf in &mut self.channel_mono_scratch[..scope_ch] {
            if buf.len() != GME_CHANNEL_RING_LEN {
                buf.resize(GME_CHANNEL_RING_LEN, 0.0);
            }
            if take < GME_CHANNEL_RING_LEN {
                buf.copy_within(take..GME_CHANNEL_RING_LEN, 0);
            }
        }

        for f in 0..frames {
            let base = f * 16;
            let mut sum_l: i32 = 0;
            let mut sum_r: i32 = 0;
            for v in 0..8 {
                sum_l += self.multi_scratch[base + v * 2] as i32;
                sum_r += self.multi_scratch[base + v * 2 + 1] as i32;
            }
            out[f * 2] = sum_l.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            out[f * 2 + 1] = sum_r.clamp(i16::MIN as i32, i16::MAX as i32) as i16;

            if f >= start_frame {
                let dst_idx = write_off + (f - start_frame);
                for v in 0..scope_ch {
                    let l = self.multi_scratch[base + v * 2] as f32;
                    let r = self.multi_scratch[base + v * 2 + 1] as f32;
                    self.channel_mono_scratch[v][dst_idx] =
                        (((l + r) * 0.5) / 32768.0 * 1.8).clamp(-1.0, 1.0);
                }
            }
        }

        for v in 0..scope_ch {
            capture_triggered_wave(&self.channel_mono_scratch[v], &mut self.channel_waves[v]);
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

fn parse_m3u_track_token(line: &str) -> Option<(usize, usize, bool, usize, Option<&str>)> {
    let bytes = line.as_bytes();
    let skip_spaces = |mut pos: usize| -> usize {
        while pos < bytes.len() && bytes[pos] == b' ' {
            pos += 1;
        }
        pos
    };

    let mut i = 0;
    let mut track_start: Option<usize> = None;
    let mut type_tag: Option<&str> = None;

    while i < bytes.len() {
        let b = bytes[i];
        i += 1;
        if b == b',' {
            let p = skip_spaces(i);
            if p < bytes.len() && (bytes[p] == b'$' || bytes[p].is_ascii_digit()) {
                track_start = Some(p);
                break;
            }
        }
        if b == b':' && i + 1 < bytes.len() && bytes[i] == b':' {
            // Match GME M3u_Playlist::parse_filename ::type delimiter
            if i + 2 >= bytes.len() || bytes[i + 2] != b',' {
                let tag_start = i + 1;
                let mut j = tag_start;
                while j < bytes.len() && bytes[j] != b',' {
                    j += 1;
                }
                type_tag = Some(&line[tag_start..j]);
                if j < bytes.len() && bytes[j] == b',' {
                    track_start = Some(skip_spaces(j + 1));
                }
                break;
            }
        }
        if b == b'\\' && i < bytes.len() {
            i += 1;
        }
    }

    let start = track_start?;
    if start >= bytes.len() {
        return None;
    }

    if bytes[start] == b'$' {
        let mut end = start + 1;
        while end < bytes.len() && bytes[end].is_ascii_hexdigit() {
            end += 1;
        }
        if end == start + 1 {
            return None;
        }
        let val = usize::from_str_radix(&line[start + 1..end], 16).ok()?;
        Some((start, end, true, val, type_tag))
    } else if bytes[start].is_ascii_digit() {
        let mut end = start;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        let val = line[start..end].parse::<usize>().ok()?;
        Some((start, end, false, val, type_tag))
    } else {
        None
    }
}

fn prepare_m3u_for_file(raw: &[u8], file_name: &str, raw_track_count: usize) -> Option<Vec<u8>> {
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

    let mut kept_lines: Vec<&str> = Vec::with_capacity(lines.len());
    let mut entry_count = 0usize;
    let mut is_gbs = target_basename.ends_with(".gbs");
    let mut has_decimal = false;
    let mut has_zero_decimal = false;
    let mut max_decimal = 0usize;

    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('#') {
            kept_lines.push(trimmed);
            continue;
        }
        if has_target_match
            && !extract_m3u_entry_basenames(trimmed)
                .iter()
                .any(|b| b == &target_basename)
        {
            continue;
        }
        if let Some((_, _, is_hex, val, tag)) = parse_m3u_track_token(trimmed) {
            if tag.is_some_and(|t| t.eq_ignore_ascii_case("GBS")) {
                is_gbs = true;
            }
            if !is_hex {
                has_decimal = true;
                if val == 0 {
                    has_zero_decimal = true;
                }
                max_decimal = max_decimal.max(val);
            }
        }
        kept_lines.push(trimmed);
        entry_count += 1;
    }

    if entry_count == 0 {
        return None;
    }

    // GME's M3U parser treats decimal track numbers as 1-based for formats without the
    // 0-based flag (including GBS), whereas standard NEZplug GBS M3U files are 0-based.
    // Rewriting 0-based decimal tokens as `$HEX` keeps GME's 0-based track index intact.
    let rewrite_decimal_to_zero_based_hex = if is_gbs {
        has_decimal && (has_zero_decimal || max_decimal < raw_track_count)
    } else {
        has_decimal && has_zero_decimal
    };

    let mut out = String::with_capacity(utf8_text.len() + 16);
    for trimmed in kept_lines {
        if !trimmed.starts_with('#') && rewrite_decimal_to_zero_based_hex {
            if let Some((start, end, is_hex, val, _)) = parse_m3u_track_token(trimmed) {
                if !is_hex {
                    out.push_str(&trimmed[..start]);
                    out.push_str(&format!("${val:X}"));
                    out.push_str(&trimmed[end..]);
                    out.push('\n');
                    continue;
                }
            }
        }
        out.push_str(trimmed);
        out.push('\n');
    }

    Some(out.into_bytes())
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

        let mut waves = Vec::new();
        let wave_ch = dec.channel_waveforms(&mut waves);
        assert_eq!(wave_ch, 4, "Minimal PSG VGM should expose 4 scope channels");
        assert_eq!(waves.len(), 4 * CHANNEL_WAVE_SAMPLES);
        let ch0_peak = waves[0..CHANNEL_WAVE_SAMPLES]
            .iter()
            .fold(0.0f32, |m, &v| m.max(v.abs()));
        assert!(ch0_peak > 0.05, "Active VGM PSG channel 0 waveform should be non-zero, got peak {ch0_peak}");

        // Mute all voices -> Blip_Buffer DC filter settles to silence
        dec.set_mute_mask(u32::MAX);
        let mut settle = vec![0i16; 16384];
        dec.render_i16(&mut settle).unwrap();
        let mut silent = vec![0i16; 2048];
        dec.render_i16(&mut silent).unwrap();
        let max_abs = silent.iter().map(|&s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(max_abs <= 16, "Muted VGM voices should settle to silence, got peak {max_abs}");

        let mut muted_waves = Vec::new();
        assert_eq!(dec.channel_waveforms(&mut muted_waves), 4);
        let muted_peak = muted_waves.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
        assert!(muted_peak < 0.001, "Muted VGM scope channels should be flat zero, got peak {muted_peak}");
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

    #[test]
    fn gme_multi_channel_nsf_captures_per_channel_waveforms() {
        let mut prg = vec![0x60u8; 0x30];
        // Init at $8000: enable Pulse 1 ($4015 = $01), duty 50% vol 15 ($4000 = $BF), period $00FD ($4002/$4003)
        let init_code = [
            0xA9, 0x01, 0x8D, 0x15, 0x40, // LDA #$01; STA $4015
            0xA9, 0xBF, 0x8D, 0x00, 0x40, // LDA #$BF; STA $4000
            0xA9, 0xFD, 0x8D, 0x02, 0x40, // LDA #$FD; STA $4002
            0xA9, 0x00, 0x8D, 0x03, 0x40, // LDA #$00; STA $4003
            0x60,                         // RTS
        ];
        prg[..init_code.len()].copy_from_slice(&init_code);

        let mut nsf = build_minimal_nsf(1, 1, 0, &prg);
        // Set play address to $8020 (contains RTS)
        nsf[12..14].copy_from_slice(&0x8020u16.to_le_bytes());

        let mut dec = GmeDecoder::open_bytes(&nsf, 44_100, "pulse_test.nsf").unwrap();
        assert!(dec.multi_channel, "NSF should open in multi-channel mode");
        assert_eq!(dec.voice_names().len(), 5);

        let mut pcm = vec![0i16; 2048];
        dec.render_i16(&mut pcm).unwrap();
        dec.render_i16(&mut pcm).unwrap();

        let mut ch_waves = Vec::new();
        let ch_count = dec.channel_waveforms(&mut ch_waves);
        assert_eq!(ch_count, 5);
        assert_eq!(ch_waves.len(), 5 * CHANNEL_WAVE_SAMPLES);
        let ch0_peak = ch_waves[0..CHANNEL_WAVE_SAMPLES]
            .iter()
            .fold(0.0f32, |m, &v| m.max(v.abs()));
        assert!(ch0_peak > 0.05, "Pulse 1 waveform should be active, got peak {ch0_peak}");
        let ch2_peak = ch_waves[2 * CHANNEL_WAVE_SAMPLES..3 * CHANNEL_WAVE_SAMPLES]
            .iter()
            .fold(0.0f32, |m, &v| m.max(v.abs()));
        assert!(ch2_peak < 0.01, "Inactive Triangle channel should stay silent, got {ch2_peak}");
    }

    fn build_minimal_gbs(track_count: u8) -> Vec<u8> {
        let mut gbs = vec![0u8; 0x70];
        gbs[0..3].copy_from_slice(b"GBS");
        gbs[3] = 1; // version
        gbs[4] = track_count.max(1);
        gbs[5] = 1; // first song
        // load = 0x0400, init = 0x0400, play = 0x0400, sp = 0xFFFE
        gbs[6..8].copy_from_slice(&0x0400u16.to_le_bytes());
        gbs[8..10].copy_from_slice(&0x0400u16.to_le_bytes());
        gbs[10..12].copy_from_slice(&0x0400u16.to_le_bytes());
        gbs[12..14].copy_from_slice(&0xFFFEu16.to_le_bytes());
        gbs[0x10..0x18].copy_from_slice(b"Test GBS");
        // Single `RET` ($C9) instruction at load_addr
        gbs.push(0xC9);
        gbs
    }

    #[test]
    fn gbs_m3u_zero_based_indices_do_not_shift() {
        let gbs = build_minimal_gbs(3);
        let m3u = concat!(
            "# @TITLE Pocket Sample\n",
            "game.gbs::GBS,0,Title Track,1:00,,5\n",
            "game.gbs::GBS,1,Stage One,1:30,,5\n",
            "game.gbs::GBS,2,Ending,2:00,,5\n",
        );
        let dec =
            GmeDecoder::open_bytes_with_m3u(&gbs, 44_100, "game.gbs", Some(m3u.as_bytes()))
                .unwrap();
        assert_eq!(dec.track_count(), 3);
        assert_eq!(dec.track_metadata(0).song, "Title Track");
        assert_eq!(dec.track_metadata(1).song, "Stage One");
        assert_eq!(dec.track_metadata(2).song, "Ending");
    }

    #[test]
    fn gbs_m3u_skipping_zero_with_max_below_count_uses_zero_based_index() {
        let prepared = prepare_m3u_for_file(
            b"game.gbs::GBS,1,Second Song,1:00\ngame.gbs::GBS,2,Third Song,1:00\n",
            "game.gbs",
            10,
        )
        .unwrap();
        let text = String::from_utf8(prepared).unwrap();
        assert!(text.contains("::GBS,$1,Second Song"));
        assert!(text.contains("::GBS,$2,Third Song"));
    }

    #[test]
    fn gbs_m3u_explicit_one_based_stays_one_based() {
        let m3u = concat!(
            "game.gbs::GBS,1,First Song,1:00\n",
            "game.gbs::GBS,10,Tenth Song,1:00\n",
        );
        let prepared = prepare_m3u_for_file(m3u.as_bytes(), "game.gbs", 10).unwrap();
        let text = String::from_utf8(prepared).unwrap();
        assert!(text.contains("::GBS,1,First Song"));
        assert!(text.contains("::GBS,10,Tenth Song"));
    }

    #[test]
    fn gbs_m3u_hex_and_nsf_one_based_preserved() {
        let gbs_hex = "game.gbs::GBS,$00,Track Zero,1:00\ngame.gbs::GBS,$01,Track One,1:00\n";
        let prepared_gbs = prepare_m3u_for_file(gbs_hex.as_bytes(), "game.gbs", 10).unwrap();
        let gbs_out = String::from_utf8(prepared_gbs).unwrap();
        assert!(gbs_out.contains("::GBS,$00,Track Zero"));
        assert!(gbs_out.contains("::GBS,$01,Track One"));

        let nsf_one = "game.nsf::NSF,1,First Track,1:00\ngame.nsf::NSF,2,Second Track,1:00\n";
        let prepared_nsf = prepare_m3u_for_file(nsf_one.as_bytes(), "game.nsf", 10).unwrap();
        let nsf_out = String::from_utf8(prepared_nsf).unwrap();
        assert!(nsf_out.contains("::NSF,1,First Track"));
        assert!(nsf_out.contains("::NSF,2,Second Track"));
    }

    #[test]
    fn gme_spc_live_dsp_brr_notes_produces_active_notes() {
        let bytes = include_bytes!("../../../../android/app/src/main/assets/samples/crystal_echo.spc");
        let mut dec = GmeDecoder::open_bytes(bytes, 44_100, "crystal_echo.spc").unwrap();
        assert!(dec.has_direct_sequence());
        let mut pcm = vec![0i16; 2048 * 2];
        let mut notes = Vec::new();
        let mut saw_note = false;
        for _ in 0..8 {
            dec.render_i16(&mut pcm).unwrap();
            let ch = dec.channel_notes(&mut notes);
            assert_eq!(ch, 8);
            if notes.chunks_exact(3).any(|p| p[0] >= 12.0 && p[1] > 0.1) {
                saw_note = true;
                break;
            }
        }
        assert!(saw_note, "Bundled SPC should emit BRR-calibrated DSP notes, got {notes:?}");
    }
}