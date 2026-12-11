use std::ffi::{c_char, c_void};

pub type HeReadfileCb = unsafe extern "C" fn(
    context: *mut c_void,
    path: *const c_char,
    offset: i32,
    buffer: *mut c_char,
    length: i32,
) -> i32;

extern "C" {
    pub fn he_init() -> i32;
    pub fn he_set_bios(data: *const u8, size: u32) -> i32;
    pub fn he_has_bios() -> i32;
    pub fn he_create(version: u8) -> *mut c_void;
    pub fn he_destroy(state: *mut c_void);
    pub fn he_upload_psxexe(state: *mut c_void, program: *const u8, size: u32) -> i32;
    pub fn he_set_refresh(state: *mut c_void, refresh: u32);
    pub fn he_set_cycles_per_sample(state: *mut c_void, cps: u32);
    pub fn he_set_reverb(state: *mut c_void, enable: u8);
    pub fn he_set_voice_mute(state: *mut c_void, channel: u8, mute: u8);
    pub fn he_set_readfile(
        state: *mut c_void,
        cb: Option<HeReadfileCb>,
        ctx: *mut c_void,
    ) -> *mut c_void;
    pub fn he_free_readfile_trampoline(tr: *mut c_void);
    pub fn he_execute(
        state: *mut c_void,
        cycles: i32,
        sound_buf: *mut i16,
        sound_samples: *mut u32,
    ) -> i32;
    pub fn he_get_channel_notes(state: *mut c_void, out_notes: *mut f32, max_channels: i32, base_sr: f32, mute_mask: u32) -> i32;
    pub fn he_get_channel_waveforms(
        state: *mut c_void,
        out: *mut f32,
        max_channels: i32,
        samples_per_ch: i32,
    ) -> i32;
}
