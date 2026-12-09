//! Low-level FFI bindings to vio2sf (Nintendo DS 2SF emulator).

use std::ffi::c_void;
use std::os::raw::{c_int, c_ulong};

extern "C" {
    pub fn twosf_create(
        rom: *const u8,
        rom_size: u32,
        savestate: *const u8,
        savestate_size: u32,
        initial_frames: c_int,
        sync_type: c_int,
        arm9_clockdown: c_int,
        arm7_clockdown: c_int,
        interpolation: c_ulong,
    ) -> *mut c_void;

    pub fn twosf_destroy(handle: *mut c_void);
    pub fn twosf_set_mute_mask(handle: *mut c_void, mask: u32);
    pub fn twosf_set_interpolation(handle: *mut c_void, interp: u32);
    pub fn twosf_render(handle: *mut c_void, out: *mut i16, stereo_frames: u32);
    pub fn twosf_scope_reset();
    pub fn twosf_get_channel_waveforms(handle: *mut c_void, out: *mut f32, samples_per_ch: u32);
}
