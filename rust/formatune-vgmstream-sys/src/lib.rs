#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_double, c_int, c_void};

pub const LIBVGMSTREAM_SFMT_PCM16: c_int = 1;
pub const LIBVGMSTREAM_LOG_LEVEL_NONE: c_int = 100;

#[repr(C)]
pub struct libstreamfile_t {
    pub user_data: *mut c_void,
    pub read: Option<
        unsafe extern "C" fn(
            user_data: *mut c_void,
            dst: *mut u8,
            offset: i64,
            length: c_int,
        ) -> c_int,
    >,
    pub get_size: Option<unsafe extern "C" fn(user_data: *mut c_void) -> i64>,
    pub get_name: Option<unsafe extern "C" fn(user_data: *mut c_void) -> *const c_char>,
    pub open: Option<
        unsafe extern "C" fn(
            user_data: *mut c_void,
            filename: *const c_char,
        ) -> *mut libstreamfile_t,
    >,
    pub close: Option<unsafe extern "C" fn(libsf: *mut libstreamfile_t)>,
}

#[repr(C)]
pub struct libvgmstream_format_t {
    pub channels: c_int,
    pub sample_rate: c_int,
    pub sample_format: c_int,
    pub sample_size: c_int,
    pub channel_layout: u32,
    pub subsong_index: c_int,
    pub subsong_count: c_int,
    pub input_channels: c_int,
    pub stream_samples: i64,
    pub loop_start: i64,
    pub loop_end: i64,
    pub loop_flag: bool,
    pub play_forever: bool,
    pub play_samples: i64,
    pub stream_bitrate: c_int,
    pub codec_name: [c_char; 128],
    pub layout_name: [c_char; 128],
    pub meta_name: [c_char; 128],
    pub stream_name: [c_char; 256],
    pub format_id: c_int,
}

#[repr(C)]
pub struct libvgmstream_decoder_t {
    pub buf: *mut c_void,
    pub buf_samples: c_int,
    pub buf_bytes: c_int,
    pub done: bool,
}

#[repr(C)]
pub struct libvgmstream_t {
    pub priv_data: *mut c_void,
    pub format: *const libvgmstream_format_t,
    pub decoder: *mut libvgmstream_decoder_t,
}

#[repr(C)]
#[derive(Default)]
pub struct libvgmstream_config_t {
    pub disable_config_override: bool,
    pub allow_play_forever: bool,
    pub play_forever: bool,
    pub ignore_loop: bool,
    pub force_loop: bool,
    pub really_force_loop: bool,
    pub ignore_fade: bool,
    pub loop_count: c_double,
    pub fade_time: c_double,
    pub fade_delay: c_double,
    pub stereo_track: c_int,
    pub auto_downmix_channels: c_int,
    pub force_sfmt: c_int,
}

extern "C" {
    pub fn libvgmstream_init() -> *mut libvgmstream_t;
    pub fn libvgmstream_free(lib: *mut libvgmstream_t);
    pub fn libvgmstream_setup(lib: *mut libvgmstream_t, cfg: *mut libvgmstream_config_t);
    pub fn libvgmstream_open_stream(
        lib: *mut libvgmstream_t,
        libsf: *mut libstreamfile_t,
        subsong: c_int,
    ) -> c_int;
    pub fn libvgmstream_close_stream(lib: *mut libvgmstream_t);
    pub fn libvgmstream_render(lib: *mut libvgmstream_t) -> c_int;
    pub fn libvgmstream_fill(lib: *mut libvgmstream_t, buf: *mut c_void, buf_samples: c_int)
        -> c_int;
    pub fn libvgmstream_get_play_position(lib: *mut libvgmstream_t) -> i64;
    pub fn libvgmstream_seek(lib: *mut libvgmstream_t, sample: i64);
    pub fn libvgmstream_reset(lib: *mut libvgmstream_t);
    pub fn libvgmstream_set_log(
        level: c_int,
        callback: Option<unsafe extern "C" fn(level: c_int, s: *const c_char)>,
    );
    pub fn libvgmstream_get_extensions(size: *mut c_int) -> *const *const c_char;
    pub fn libvgmstream_get_common_extensions(size: *mut c_int) -> *const *const c_char;
    pub fn libstreamfile_close(libsf: *mut libstreamfile_t);

    // Direct FFmpeg bridge for standalone audio playback (FLAC, MP3, M4A/AAC/ALAC, Opus, WMA, etc.)
    pub fn ffmpeg_bridge_open(
        data: *const u8,
        size: usize,
        file_name: *const c_char,
        out_info: *mut FormatuneFfmpegInfo,
    ) -> *mut c_void;
    pub fn ffmpeg_bridge_read_f32(handle: *mut c_void, out: *mut f32, frames: u64) -> u64;
    pub fn ffmpeg_bridge_seek_ms(handle: *mut c_void, ms: u64) -> c_int;
    pub fn ffmpeg_bridge_seek_sample(handle: *mut c_void, target_sample: u64) -> c_int;
    pub fn ffmpeg_bridge_close(handle: *mut c_void);
    pub fn ffmpeg_bridge_get_meta(
        handle: *mut c_void,
        key: *const c_char,
        out_buf: *mut c_char,
        out_cap: usize,
    ) -> c_int;

    // Ogg Vorbis encoder bridge (using bundled libogg + libvorbisenc)
    pub fn formatune_vorbis_enc_create(
        sample_rate: c_int,
        channels: c_int,
        quality: f32,
        title: *const c_char,
        artist: *const c_char,
        album: *const c_char,
        write_cb: unsafe extern "C" fn(user_data: *mut c_void, data: *const u8, len: usize) -> c_int,
        user_data: *mut c_void,
    ) -> *mut c_void;
    pub fn formatune_vorbis_enc_write_i16(
        handle: *mut c_void,
        pcm: *const i16,
        frames: usize,
    ) -> c_int;
    pub fn formatune_vorbis_enc_finish(handle: *mut c_void) -> c_int;
    pub fn formatune_vorbis_enc_destroy(handle: *mut c_void);
}

#[repr(C)]
#[derive(Clone)]
pub struct FormatuneFfmpegInfo {
    pub sample_rate: u32,
    pub channels: u32,
    pub bits_per_sample: u32,
    pub duration_ms: u64,
    pub codec_name: [c_char; 64],
    pub format_name: [c_char; 64],
}

impl Default for FormatuneFfmpegInfo {
    fn default() -> Self {
        Self {
            sample_rate: 0,
            channels: 0,
            bits_per_sample: 0,
            duration_ms: 0,
            codec_name: [0; 64],
            format_name: [0; 64],
        }
    }
}