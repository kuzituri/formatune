#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_double, c_int, c_long, c_short, c_void};

pub type gme_err_t = *const c_char;

#[repr(C)]
pub struct Music_Emu {
    _private: [u8; 0],
}

#[repr(C)]
pub struct gme_type_t_ {
    _private: [u8; 0],
}

pub type gme_type_t = *const gme_type_t_;

#[repr(C)]
pub struct gme_info_t {
    pub length: c_int,
    pub intro_length: c_int,
    pub loop_length: c_int,
    pub play_length: c_int,
    pub fade_length: c_int,
    pub is_utf8: c_int,
    pub i6: c_int,
    pub i7: c_int,
    pub i8: c_int,
    pub i9: c_int,
    pub i10: c_int,
    pub i11: c_int,
    pub i12: c_int,
    pub i13: c_int,
    pub i14: c_int,
    pub i15: c_int,
    pub system: *const c_char,
    pub game: *const c_char,
    pub song: *const c_char,
    pub author: *const c_char,
    pub copyright: *const c_char,
    pub comment: *const c_char,
    pub dumper: *const c_char,
    pub s7: *const c_char,
    pub s8: *const c_char,
    pub s9: *const c_char,
    pub s10: *const c_char,
    pub s11: *const c_char,
    pub s12: *const c_char,
    pub s13: *const c_char,
    pub s14: *const c_char,
    pub s15: *const c_char,
}

#[repr(C)]
pub struct gme_equalizer_t {
    pub treble: c_double,
    pub bass: c_double,
    pub d2: c_double,
    pub d3: c_double,
    pub d4: c_double,
    pub d5: c_double,
    pub d6: c_double,
    pub d7: c_double,
    pub d8: c_double,
    pub d9: c_double,
}

pub const GME_INFO_ONLY: c_int = -1;

extern "C" {
    pub fn gme_open_data(
        data: *const c_void,
        size: c_long,
        out: *mut *mut Music_Emu,
        sample_rate: c_int,
    ) -> gme_err_t;

    pub fn gme_load_m3u_data(
        emu: *mut Music_Emu,
        data: *const c_void,
        size: c_long,
    ) -> gme_err_t;
    pub fn gme_identify_extension(path_or_extension: *const c_char) -> gme_type_t;
    pub fn gme_new_emu_multi_channel(music_type: gme_type_t, sample_rate: c_int) -> *mut Music_Emu;
    pub fn gme_load_data(emu: *mut Music_Emu, data: *const c_void, size: c_long) -> gme_err_t;
    pub fn gme_multi_channel(emu: *const Music_Emu) -> c_int;

    pub fn gme_track_count(emu: *const Music_Emu) -> c_int;
    pub fn gme_start_track(emu: *mut Music_Emu, index: c_int) -> gme_err_t;
    pub fn gme_play(emu: *mut Music_Emu, count: c_int, out: *mut c_short) -> gme_err_t;
    pub fn gme_delete(emu: *mut Music_Emu);

    pub fn gme_set_fade(emu: *mut Music_Emu, start_msec: c_int);
    pub fn gme_set_fade_msecs(emu: *mut Music_Emu, start_msec: c_int, length_msecs: c_int);
    pub fn gme_set_autoload_playback_limit(emu: *mut Music_Emu, do_autoload_limit: c_int);
    pub fn gme_track_ended(emu: *const Music_Emu) -> c_int;
    pub fn gme_tell(emu: *const Music_Emu) -> c_int;
    pub fn gme_seek(emu: *mut Music_Emu, msec: c_int) -> gme_err_t;

    pub fn gme_track_info(
        emu: *const Music_Emu,
        out: *mut *mut gme_info_t,
        track: c_int,
    ) -> gme_err_t;
    pub fn gme_free_info(info: *mut gme_info_t);

    pub fn gme_set_stereo_depth(emu: *mut Music_Emu, depth: c_double);
    pub fn gme_ignore_silence(emu: *mut Music_Emu, ignore: c_int);
    pub fn gme_set_tempo(emu: *mut Music_Emu, tempo: c_double);

    pub fn gme_voice_count(emu: *const Music_Emu) -> c_int;
    pub fn gme_voice_name(emu: *const Music_Emu, i: c_int) -> *const c_char;
    pub fn gme_mute_voice(emu: *mut Music_Emu, index: c_int, mute: c_int);
    pub fn gme_mute_voices(emu: *mut Music_Emu, muting_mask: c_int);
    pub fn gme_disable_echo(emu: *mut Music_Emu, disable: c_int);
    pub fn gme_enable_accuracy(emu: *mut Music_Emu, enabled: c_int);

    pub fn gme_type(emu: *const Music_Emu) -> gme_type_t;
    pub fn gme_type_extension(music_type: gme_type_t) -> *const c_char;
    pub fn gme_type_system(music_type: gme_type_t) -> *const c_char;
    pub fn gme_identify_header(header: *const c_void) -> *const c_char;

    pub fn gme_scope_reset();
    pub fn gme_scope_spc_get_notes(out_notes: *mut f32, max_channels: c_int) -> c_int;
    pub fn gme_scope_vgm_get_notes(out_notes: *mut f32, max_channels: c_int) -> c_int;
    pub fn gme_scope_nes_get_notes(out_notes: *mut f32, max_channels: c_int) -> c_int;
    pub fn gme_scope_gb_get_notes(out_notes: *mut f32, max_channels: c_int) -> c_int;
    pub fn gme_scope_vrc6_get_notes(out_notes: *mut f32, max_channels: c_int) -> c_int;
    pub fn gme_scope_get_ring(mode: c_int, ch: c_int, out: *mut f32, out_len: c_int) -> c_int;
    pub fn gme_scope_get_waveforms(
        mode: c_int,
        out: *mut f32,
        max_channels: c_int,
        samples_per_ch: c_int,
    ) -> c_int;
}
