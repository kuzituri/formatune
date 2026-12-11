//! Low-level FFI bindings to famitracker-cx (FamiTracker .ftm player).

use std::ffi::{c_char, c_void};
use std::os::raw::c_int;

extern "C" {
    pub fn ftm_open(
        data: *const u8,
        size: u32,
        sample_rate: u32,
        err_out: *mut c_char,
        err_cap: usize,
    ) -> *mut c_void;
    pub fn ftm_close(handle: *mut c_void);
    pub fn ftm_track_count(handle: *mut c_void) -> c_int;
    pub fn ftm_select_track(handle: *mut c_void, track_index: c_int) -> c_int;
    pub fn ftm_get_info(
        handle: *mut c_void,
        name_out: *mut c_char,
        name_cap: usize,
        artist_out: *mut c_char,
        artist_cap: usize,
        copyright_out: *mut c_char,
        copyright_cap: usize,
    );
    pub fn ftm_get_track_title(
        handle: *mut c_void,
        track_index: c_int,
        out: *mut c_char,
        cap: usize,
    );
    pub fn ftm_channel_count(handle: *mut c_void) -> c_int;
    pub fn ftm_channel_name(handle: *mut c_void, ch_index: c_int, out: *mut c_char, cap: usize);
    pub fn ftm_set_mute_mask(handle: *mut c_void, mask: u32);
    pub fn ftm_is_halted(handle: *mut c_void) -> c_int;
    pub fn ftm_estimate_timing(
        handle: *mut c_void,
        track_index: c_int,
        intro_ms_out: *mut u64,
        loop_ms_out: *mut u64,
        total_ms_out: *mut u64,
        is_looping_out: *mut c_int,
    ) -> c_int;
    pub fn ftm_render_stereo(handle: *mut c_void, out_stereo: *mut i16, stereo_frames: u32);
    pub fn ftm_extract_notes(handle: *mut c_void, track_index: c_int, out_events: *mut f32, max_events: c_int, loop_start_ms_out: *mut u64, total_ms_out: *mut u64) -> c_int;
    pub fn ftm_get_channel_notes(handle: *mut c_void, out: *mut f32, max_channels: c_int) -> c_int;
    pub fn ftm_get_channel_waveforms(
        handle: *mut c_void,
        out: *mut f32,
        max_channels: c_int,
        samples_per_ch: c_int,
    ) -> c_int;
}
