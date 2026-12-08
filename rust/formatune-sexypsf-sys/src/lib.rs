//! Low-level FFI bindings to sexypsf (open-source HLE PS1 BIOS PSF1 decoder).

use std::os::raw::c_int;

extern "C" {
    pub fn spsf_open_chain(
        exes: *const *const u8,
        sizes: *const u32,
        count: u32,
        refresh_hz: u32,
    ) -> c_int;

    pub fn spsf_render(out: *mut i16, stereo_frames: u32) -> u32;

    pub fn spsf_set_reverb(enabled: c_int);

    pub fn spsf_close();
}
