#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_void};

pub type FmAopsfReadfileCb = Option<
    unsafe extern "C" fn(
        ctx: *mut c_void,
        path: *const c_char,
        offset: c_int,
        buf: *mut c_char,
        len: c_int,
    ) -> c_int,
>;

extern "C" {
    pub fn fm_aopsf_open(
        read_cb: FmAopsfReadfileCb,
        read_ctx: *mut c_void,
        refresh_hz: u32,
        err_out: *mut c_char,
        err_cap: usize,
    ) -> *mut c_void;
    pub fn fm_aopsf_close(h: *mut c_void);
    pub fn fm_aopsf_render(h: *mut c_void, out_stereo: *mut i16, frames: u32) -> c_int;
    pub fn fm_aopsf_restart(h: *mut c_void) -> c_int;
    pub fn fm_aopsf_set_reverb(h: *mut c_void, enabled: c_int);
    pub fn fm_aopsf_get_channel_waveforms(
        h: *mut c_void,
        out: *mut f32,
        max_channels: c_int,
        samples_per_ch: c_int,
    ) -> c_int;
}
