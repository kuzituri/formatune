#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_double, c_int, c_long, c_void};

pub type xmp_context = *mut c_char;

pub const XMP_PLAYER_MIX: c_int = 1;
pub const XMP_PLAYER_INTERP: c_int = 2;
pub const XMP_PLAYER_DSP: c_int = 3;
pub const XMP_INTERP_NEAREST: c_int = 0;
pub const XMP_INTERP_LINEAR: c_int = 1;
pub const XMP_INTERP_SPLINE: c_int = 2;
pub const XMP_DSP_LOWPASS: c_int = 1;

#[repr(C)]
pub struct xmp_summary_t {
    pub name: [c_char; 64],
    pub kind: [c_char; 64],
    pub channels: c_int,
    pub num_sequences: c_int,
    pub total_time_ms: c_int,
    pub bpm: c_int,
    pub speed: c_int,
    pub patterns: c_int,
}

extern "C" {
    pub fn xmp_create_context() -> xmp_context;
    pub fn xmp_free_context(ctx: xmp_context);
    pub fn xmp_load_module_from_memory(ctx: xmp_context, mem: *const c_void, size: c_long)
        -> c_int;
    pub fn xmp_release_module(ctx: xmp_context);
    pub fn xmp_start_player(ctx: xmp_context, rate: c_int, format: c_int) -> c_int;
    pub fn xmp_end_player(ctx: xmp_context);
    pub fn xmp_play_buffer(
        ctx: xmp_context,
        out: *mut c_void,
        size: c_int,
        loop_count: c_int,
    ) -> c_int;
    pub fn xmp_restart_module(ctx: xmp_context);
    pub fn xmp_set_position(ctx: xmp_context, pos: c_int) -> c_int;
    pub fn xmp_seek_time(ctx: xmp_context, time: c_int) -> c_int;
    pub fn xmp_channel_mute(ctx: xmp_context, chn: c_int, status: c_int) -> c_int;
    pub fn xmp_set_tempo_factor(ctx: xmp_context, val: c_double) -> c_int;
    pub fn xmp_set_player(ctx: xmp_context, param: c_int, val: c_int) -> c_int;

    pub fn xmp_bridge_get_summary(
        ctx: xmp_context,
        seq_index: c_int,
        out: *mut xmp_summary_t,
    ) -> c_int;
    pub fn xmp_bridge_get_seq_entry(ctx: xmp_context, seq_index: c_int) -> c_int;
    pub fn xmp_bridge_get_channel_notes(ctx: xmp_context, out: *mut f32, max_channels: c_int) -> c_int;
    pub fn xmp_bridge_get_channel_waveforms(
        ctx: xmp_context,
        out: *mut f32,
        max_channels: c_int,
        samples_per_ch: c_int,
    ) -> c_int;
}
