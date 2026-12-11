use std::ffi::c_void;

extern "C" {
    pub fn gsf_create(
        rom_data: *const u8,
        rom_size: u32,
        entry_point: u32,
        sample_rate: u32,
    ) -> *mut c_void;
    pub fn gsf_destroy(handle: *mut c_void);
    pub fn gsf_set_mute_mask(handle: *mut c_void, mute_mask: u32);
    pub fn gsf_set_options(
        handle: *mut c_void,
        interpolation: std::os::raw::c_int,
        declicking: std::os::raw::c_int,
        filtering: f32,
    );
    pub fn gsf_render(handle: *mut c_void, out_buf: *mut i16, sample_count: u32) -> i32;
    pub fn gsf_scope_reset(sample_rate: u32);
    pub fn gsf_get_live_notes(handle: *mut c_void, out_notes: *mut f32, max_channels: i32, mute_mask: u32, out_has_mp2k: *mut i32) -> i32;
    pub fn gsf_get_channel_ring(ch: i32, out: *mut f32, max_len: i32) -> i32;
    pub fn gsf_get_channel_waveforms(handle: *mut c_void, out: *mut f32, samples_per_ch: u32);
}
