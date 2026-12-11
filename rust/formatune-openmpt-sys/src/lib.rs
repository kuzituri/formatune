#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_void};

extern "C" {
    pub fn fm_openmpt_open(
        data: *const u8,
        size: usize,
        err_out: *mut c_char,
        err_cap: usize,
    ) -> *mut c_void;
    pub fn fm_openmpt_close(h: *mut c_void);
    pub fn fm_openmpt_num_subsongs(h: *mut c_void) -> i32;
    pub fn fm_openmpt_select_subsong(h: *mut c_void, index: i32) -> i32;
    pub fn fm_openmpt_subsong_name(h: *mut c_void, index: i32, out: *mut c_char, cap: usize);
    pub fn fm_openmpt_metadata(
        h: *mut c_void,
        key: *const c_char,
        out: *mut c_char,
        cap: usize,
    );
    pub fn fm_openmpt_duration_ms(h: *mut c_void) -> u64;
    pub fn fm_openmpt_num_channels(h: *mut c_void) -> i32;
    pub fn fm_openmpt_channel_name(h: *mut c_void, ch: i32, out: *mut c_char, cap: usize);
    pub fn fm_openmpt_set_mute_mask(h: *mut c_void, mask: u32);
    pub fn fm_openmpt_set_tempo(h: *mut c_void, factor: f64);
    pub fn fm_openmpt_set_stereo_separation(h: *mut c_void, percent: i32);
    pub fn fm_openmpt_set_interp(h: *mut c_void, taps: i32);
    pub fn fm_openmpt_seek_ms(h: *mut c_void, ms: u64) -> i32;
    pub fn fm_openmpt_render_i16(
        h: *mut c_void,
        sample_rate: i32,
        out_stereo: *mut i16,
        frames: usize,
    ) -> usize;
    pub fn fm_openmpt_get_channel_notes(h: *mut c_void, out_notes: *mut f32, max_channels: i32) -> i32;
    pub fn fm_openmpt_get_channel_vu(
        h: *mut c_void,
        out_vu: *mut f32,
        max_channels: i32,
    ) -> i32;
}
