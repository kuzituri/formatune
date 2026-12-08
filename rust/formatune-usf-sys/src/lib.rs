//! Low-level FFI bindings to lazyusf2 (Nintendo 64 USF emulator, GPL-2.0).

use std::ffi::{c_char, c_void};
use std::os::raw::c_int;

extern "C" {
    pub fn usf_get_state_size() -> usize;
    pub fn usf_clear(state: *mut c_void);
    pub fn usf_set_compare(state: *mut c_void, enable: c_int);
    pub fn usf_set_fifo_full(state: *mut c_void, enable: c_int);
    pub fn usf_set_hle_audio(state: *mut c_void, enable: c_int);
    pub fn usf_upload_section(state: *mut c_void, data: *const u8, size: usize) -> c_int;
    pub fn usf_render_resampled(
        state: *mut c_void,
        buffer: *mut i16,
        count: usize,
        sample_rate: i32,
    ) -> *const c_char;
    pub fn usf_restart(state: *mut c_void);
    pub fn usf_shutdown(state: *mut c_void);
}
