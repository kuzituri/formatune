mod audio_out;
mod export;
mod inspect;

use std::collections::HashMap;
use std::ffi::{c_char, CStr, CString};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Stream, StreamConfig};
use formatune_core::{
    set_psf_bios, set_soundfont, DecoderSettings, EqConfig, ExportOptions, FormatuneEngine,
    LoopMode,
};

use crate::audio_out::{build_stream, VizBuffer};
use crate::export::{ExportState, LoadedSource};
use crate::inspect::{collect_companion_libs, inspect_file_meta_json, inspect_subtracks_json};

pub struct DesktopHandle {
    engine: Arc<Mutex<FormatuneEngine>>,
    viz: Arc<Mutex<VizBuffer>>,
    master_volume: Arc<AtomicU32>,
    track_ended: Arc<AtomicBool>,
    sample_rate: u32,
    _stream: Option<Stream>,
    source: Mutex<Option<LoadedSource>>,
    export: ExportState,
}

fn to_c_string(s: &str) -> *mut c_char {
    let sanitized = s.replace('\0', "");
    CString::new(sanitized)
        .unwrap_or_else(|_| CString::new("").unwrap())
        .into_raw()
}

fn from_c_str(ptr: *const c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .ok()
        .map(|s| s.to_string())
}

fn err_json(msg: &str) -> *mut c_char {
    let val = serde_json::json!({ "error": msg });
    to_c_string(&val.to_string())
}

fn with_engine_mut(h: *mut DesktopHandle, f: impl FnOnce(&mut FormatuneEngine)) {
    if !h.is_null() {
        if let Ok(mut eng) = unsafe { &*h }.engine.lock() {
            f(&mut eng);
        }
    }
}

fn copy_f32_slice(src: &[f32], out: *mut f32, max_len: u32) -> u32 {
    if out.is_null() || max_len == 0 {
        return 0;
    }
    let n = src.len().min(max_len as usize);
    unsafe {
        std::ptr::copy_nonoverlapping(src.as_ptr(), out, n);
    }
    n as u32
}

#[no_mangle]
pub extern "C" fn formatune_create() -> *mut DesktopHandle {
    let host = cpal::default_host();
    let mut sample_rate = 44_100u32;
    let mut setup = None;
    if let Some(dev) = host.default_output_device() {
        if let Ok(cfg) = dev.default_output_config() {
            sample_rate = cfg.sample_rate().0.clamp(22_050, 96_000);
            setup = Some((dev, cfg));
        }
    }

    let engine = Arc::new(Mutex::new(FormatuneEngine::new(sample_rate)));
    let viz = Arc::new(Mutex::new(VizBuffer::default()));
    let master_volume = Arc::new(AtomicU32::new(0.9_f32.to_bits()));
    let track_ended = Arc::new(AtomicBool::new(false));

    let stream = setup.and_then(|(dev, scfg)| {
        let ch = scfg.channels() as usize;
        let fmt = scfg.sample_format();
        let cfg: StreamConfig = scfg.into();
        build_stream(
            &dev,
            &cfg,
            fmt,
            ch,
            Arc::clone(&engine),
            Arc::clone(&viz),
            Arc::clone(&master_volume),
            Arc::clone(&track_ended),
        )
        .ok()
        .and_then(|s| s.play().ok().map(|_| s))
    });

    Box::into_raw(Box::new(DesktopHandle {
        engine,
        viz,
        master_volume,
        track_ended,
        sample_rate,
        _stream: stream,
        source: Mutex::new(None),
        export: ExportState::default(),
    }))
}

#[no_mangle]
pub extern "C" fn formatune_destroy(h: *mut DesktopHandle) {
    if !h.is_null() {
        unsafe {
            let _ = Box::from_raw(h);
        }
    }
}

#[no_mangle]
pub extern "C" fn formatune_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            let _ = CString::from_raw(ptr);
        }
    }
}

#[no_mangle]
pub extern "C" fn formatune_sample_rate(h: *mut DesktopHandle) -> u32 {
    if h.is_null() {
        return 44_100;
    }
    unsafe { (*h).sample_rate }
}

#[no_mangle]
pub extern "C" fn formatune_load_file(h: *mut DesktopHandle, path_utf8: *const c_char) -> *mut c_char {
    formatune_load_file_track(h, path_utf8, 0)
}

#[no_mangle]
pub extern "C" fn formatune_load_file_track(
    h: *mut DesktopHandle,
    path_utf8: *const c_char,
    track_index: u32,
) -> *mut c_char {
    if h.is_null() {
        return err_json("Invalid handle");
    }
    let Some(path_str) = from_c_str(path_utf8) else {
        return err_json("Invalid UTF-8 path");
    };
    let path = PathBuf::from(&path_str);
    let data = match fs::read(&path) {
        Ok(b) => b,
        Err(e) => return err_json(&format!("Failed to read file: {e}")),
    };
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string();
    let libs = collect_companion_libs(&path);

    let handle = unsafe { &*h };
    let Ok(mut eng) = handle.engine.lock() else {
        return err_json("Engine lock poisoned");
    };
    match eng.load_bytes_with_libs(&data, &file_name, &libs) {
        Ok(_) => {
            if track_index > 0 {
                let _ = eng.select_track(track_index as usize);
            }
            eng.set_playing(true);
            handle.track_ended.store(false, Ordering::Release);
            if let Ok(mut v) = handle.viz.lock() {
                v.copy_from_engine(&eng);
            }
            if let Ok(mut src) = handle.source.lock() {
                *src = Some(LoadedSource {
                    file_name,
                    data: Some(data),
                    libs,
                });
            }
            let out = eng.snapshot();
            to_c_string(&serde_json::to_string(&out).unwrap_or_default())
        }
        Err(e) => err_json(&e),
    }
}

#[no_mangle]
pub extern "C" fn formatune_inspect_subtracks(path_utf8: *const c_char) -> *mut c_char {
    let Some(path_str) = from_c_str(path_utf8) else {
        return err_json("Invalid UTF-8 path");
    };
    match inspect_subtracks_json(&PathBuf::from(&path_str)) {
        Ok(json) => to_c_string(&json),
        Err(e) => err_json(&e),
    }
}

#[no_mangle]
pub extern "C" fn formatune_inspect_file_meta(path_utf8: *const c_char) -> *mut c_char {
    let Some(path_str) = from_c_str(path_utf8) else {
        return err_json("Invalid UTF-8 path");
    };
    match inspect_file_meta_json(&PathBuf::from(&path_str)) {
        Ok(json) => to_c_string(&json),
        Err(e) => err_json(&e),
    }
}

#[no_mangle]
pub extern "C" fn formatune_load_demo(h: *mut DesktopHandle) -> *mut c_char {
    if h.is_null() {
        return err_json("Invalid handle");
    }
    let handle = unsafe { &*h };
    let Ok(mut eng) = handle.engine.lock() else {
        return err_json("Engine lock poisoned");
    };
    match eng.load_demo() {
        Ok(snap) => {
            eng.set_playing(true);
            handle.track_ended.store(false, Ordering::Release);
            if let Ok(mut v) = handle.viz.lock() {
                v.copy_from_engine(&eng);
            }
            if let Ok(mut src) = handle.source.lock() {
                *src = Some(LoadedSource {
                    file_name: snap.file_name.clone(),
                    data: None,
                    libs: HashMap::new(),
                });
            }
            to_c_string(&serde_json::to_string(&eng.snapshot()).unwrap_or_default())
        }
        Err(e) => err_json(&e),
    }
}

#[no_mangle]
pub extern "C" fn formatune_select_track(h: *mut DesktopHandle, index: u32) -> *mut c_char {
    if h.is_null() {
        return err_json("Invalid handle");
    }
    let handle = unsafe { &*h };
    let Ok(mut eng) = handle.engine.lock() else {
        return err_json("Engine lock poisoned");
    };
    match eng.select_track(index as usize) {
        Ok(_) => {
            eng.set_playing(true);
            handle.track_ended.store(false, Ordering::Release);
            if let Ok(mut v) = handle.viz.lock() {
                v.copy_from_engine(&eng);
            }
            to_c_string(&serde_json::to_string(&eng.snapshot()).unwrap_or_default())
        }
        Err(e) => err_json(&e),
    }
}

#[no_mangle]
pub extern "C" fn formatune_snapshot_json(h: *mut DesktopHandle) -> *mut c_char {
    if h.is_null() {
        return err_json("Invalid handle");
    }
    let handle = unsafe { &*h };
    if let Ok(eng) = handle.engine.lock() {
        to_c_string(&serde_json::to_string(&eng.snapshot()).unwrap_or_default())
    } else {
        err_json("Engine lock poisoned")
    }
}

#[no_mangle]
pub extern "C" fn formatune_toggle_play(h: *mut DesktopHandle) -> i32 {
    if h.is_null() {
        return 0;
    }
    let handle = unsafe { &*h };
    if let Ok(mut eng) = handle.engine.lock() {
        let next = !eng.is_playing();
        eng.set_playing(next);
        if let Ok(mut v) = handle.viz.lock() {
            v.is_playing = eng.is_playing();
        }
        if eng.is_playing() { 1 } else { 0 }
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn formatune_seek_ms(h: *mut DesktopHandle, ms: u64) -> i32 {
    if h.is_null() {
        return 0;
    }
    let handle = unsafe { &*h };
    if let Ok(mut eng) = handle.engine.lock() {
        let ok = eng.seek_ms(ms).is_ok();
        handle.track_ended.store(false, Ordering::Release);
        if let Ok(mut v) = handle.viz.lock() {
            v.copy_from_engine(&eng);
        }
        if ok { 1 } else { 0 }
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn formatune_set_master_volume(h: *mut DesktopHandle, vol: f32) {
    if !h.is_null() {
        unsafe { &*h }
            .master_volume
            .store(vol.clamp(0.0, 1.5).to_bits(), Ordering::Relaxed);
    }
}

#[no_mangle]
pub extern "C" fn formatune_take_track_ended(h: *mut DesktopHandle) -> i32 {
    if h.is_null() {
        return 0;
    }
    if unsafe { &*h }.track_ended.swap(false, Ordering::AcqRel) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn formatune_toggle_voice_mute(h: *mut DesktopHandle, idx: u32) {
    with_engine_mut(h, |eng| eng.toggle_voice_mute(idx as usize));
}

#[no_mangle]
pub extern "C" fn formatune_toggle_voice_solo(h: *mut DesktopHandle, idx: u32) {
    with_engine_mut(h, |eng| eng.toggle_voice_solo(idx as usize));
}

#[no_mangle]
pub extern "C" fn formatune_reset_mixer(h: *mut DesktopHandle) {
    with_engine_mut(h, FormatuneEngine::reset_mixer);
}

#[no_mangle]
pub extern "C" fn formatune_set_tempo(h: *mut DesktopHandle, tempo: f64) {
    with_engine_mut(h, |eng| eng.set_tempo(tempo));
}

#[no_mangle]
pub extern "C" fn formatune_set_pitch(h: *mut DesktopHandle, semitones: f64) {
    with_engine_mut(h, |eng| eng.set_pitch_semitones(semitones));
}

#[no_mangle]
pub extern "C" fn formatune_set_link_tempo_pitch(h: *mut DesktopHandle, linked: i32) {
    with_engine_mut(h, |eng| eng.set_link_tempo_pitch(linked != 0));
}

#[no_mangle]
pub extern "C" fn formatune_reset_tempo_pitch(h: *mut DesktopHandle) {
    with_engine_mut(h, FormatuneEngine::reset_tempo_pitch);
}

#[no_mangle]
pub extern "C" fn formatune_set_loop_mode(h: *mut DesktopHandle, infinite: i32) {
    let mode = if infinite != 0 {
        LoopMode::Infinite
    } else {
        LoopMode::Finite
    };
    with_engine_mut(h, |eng| eng.set_loop_mode(mode));
}

#[no_mangle]
pub extern "C" fn formatune_set_loop_count(h: *mut DesktopHandle, count: u32) {
    with_engine_mut(h, |eng| eng.set_loop_count(count));
}

#[no_mangle]
pub extern "C" fn formatune_set_fade_secs(h: *mut DesktopHandle, secs: u32) {
    with_engine_mut(h, |eng| eng.set_fade_secs(secs));
}

#[no_mangle]
pub extern "C" fn formatune_set_default_length_secs(h: *mut DesktopHandle, secs: u32) {
    with_engine_mut(h, |eng| eng.set_default_length_secs(secs));
}

#[no_mangle]
pub extern "C" fn formatune_set_stereo_depth(h: *mut DesktopHandle, depth: f64) {
    with_engine_mut(h, |eng| eng.set_stereo_depth(depth));
}

#[no_mangle]
pub extern "C" fn formatune_set_echo_enabled(h: *mut DesktopHandle, enabled: i32) {
    with_engine_mut(h, |eng| eng.set_echo_enabled(enabled != 0));
}

#[no_mangle]
pub extern "C" fn formatune_set_eq_json(h: *mut DesktopHandle, json_utf8: *const c_char) -> i32 {
    if h.is_null() {
        return 0;
    }
    let Some(s) = from_c_str(json_utf8) else {
        return 0;
    };
    let Ok(cfg) = serde_json::from_str::<EqConfig>(&s) else {
        return 0;
    };
    if let Ok(mut eng) = unsafe { &*h }.engine.lock() {
        eng.set_eq_config(cfg);
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn formatune_set_decoder_settings_json(
    h: *mut DesktopHandle,
    json_utf8: *const c_char,
) -> i32 {
    if h.is_null() {
        return 0;
    }
    let Some(s) = from_c_str(json_utf8) else {
        return 0;
    };
    let Ok(ds) = serde_json::from_str::<DecoderSettings>(&s) else {
        return 0;
    };
    if let Ok(mut eng) = unsafe { &*h }.engine.lock() {
        eng.set_decoder_settings(ds);
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn formatune_set_soundfont_file(path_utf8: *const c_char) -> *mut c_char {
    let Some(path_str) = from_c_str(path_utf8) else {
        return err_json("Invalid path");
    };
    let path = PathBuf::from(&path_str);
    let Ok(bytes) = fs::read(&path) else {
        return err_json("Failed to read SoundFont");
    };
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("soundfont.sf2");
    match set_soundfont(&bytes, name) {
        Ok(()) => to_c_string("{\"ok\":true}"),
        Err(e) => err_json(&e),
    }
}

#[no_mangle]
pub extern "C" fn formatune_set_psf_bios_file(path_utf8: *const c_char) -> *mut c_char {
    let Some(path_str) = from_c_str(path_utf8) else {
        return err_json("Invalid path");
    };
    let Ok(bytes) = fs::read(&path_str) else {
        return err_json("Failed to read BIOS");
    };
    match set_psf_bios(&bytes) {
        Ok(()) => to_c_string("{\"ok\":true}"),
        Err(e) => err_json(&e),
    }
}

#[no_mangle]
pub extern "C" fn formatune_get_viz_header(
    h: *mut DesktopHandle,
    out_pos_ms: *mut u64,
    out_playing: *mut i32,
    out_fading: *mut i32,
    out_ch_count: *mut u32,
    out_note_ch_count: *mut u32,
    out_falling_sup: *mut i32,
    out_falling_cnt: *mut u32,
) {
    if h.is_null() {
        return;
    }
    if let Ok(v) = unsafe { &*h }.viz.lock() {
        unsafe {
            if !out_pos_ms.is_null() { *out_pos_ms = v.position_ms; }
            if !out_playing.is_null() { *out_playing = if v.is_playing { 1 } else { 0 }; }
            if !out_fading.is_null() { *out_fading = if v.is_fading { 1 } else { 0 }; }
            if !out_ch_count.is_null() { *out_ch_count = v.channel_count as u32; }
            if !out_note_ch_count.is_null() { *out_note_ch_count = v.note_channel_count as u32; }
            if !out_falling_sup.is_null() { *out_falling_sup = if v.falling_supported { 1 } else { 0 }; }
            if !out_falling_cnt.is_null() { *out_falling_cnt = v.falling_note_count as u32; }
        }
    }
}

#[no_mangle]
pub extern "C" fn formatune_copy_waveform(h: *mut DesktopHandle, out: *mut f32, max_len: u32) -> u32 {
    if h.is_null() { return 0; }
    unsafe { &*h }
        .viz
        .lock()
        .map(|v| copy_f32_slice(&v.waveform, out, max_len))
        .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn formatune_copy_spectrum(h: *mut DesktopHandle, out: *mut f32, max_len: u32) -> u32 {
    if h.is_null() { return 0; }
    unsafe { &*h }
        .viz
        .lock()
        .map(|v| copy_f32_slice(&v.spectrum, out, max_len))
        .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn formatune_copy_channel_waveforms(h: *mut DesktopHandle, out: *mut f32, max_len: u32) -> u32 {
    if h.is_null() { return 0; }
    unsafe { &*h }
        .viz
        .lock()
        .map(|v| copy_f32_slice(&v.channel_waveforms, out, max_len))
        .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn formatune_copy_channel_notes(h: *mut DesktopHandle, out: *mut f32, max_len: u32) -> u32 {
    if h.is_null() { return 0; }
    unsafe { &*h }
        .viz
        .lock()
        .map(|v| copy_f32_slice(&v.channel_notes, out, max_len))
        .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn formatune_copy_falling_notes(h: *mut DesktopHandle, out: *mut f32, max_len: u32) -> u32 {
    if h.is_null() { return 0; }
    unsafe { &*h }
        .viz
        .lock()
        .map(|v| copy_f32_slice(&v.falling_notes, out, max_len))
        .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn formatune_export_start(
    h: *mut DesktopHandle,
    out_path_utf8: *const c_char,
    options_json_utf8: *const c_char,
) -> i32 {
    if h.is_null() {
        return 0;
    }
    let handle = unsafe { &*h };
    let Some(out_str) = from_c_str(out_path_utf8) else {
        return 0;
    };
    let Some(opt_str) = from_c_str(options_json_utf8) else {
        return 0;
    };
    let Ok(opts) = serde_json::from_str::<ExportOptions>(&opt_str) else {
        return 0;
    };
    let Some(src) = handle.source.lock().ok().and_then(|g| g.clone()) else {
        return 0;
    };
    if handle.export.start(src, PathBuf::from(out_str), opts) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn formatune_export_poll(
    h: *mut DesktopHandle,
    out_progress_per_mille: *mut u32,
    out_running: *mut i32,
) -> *mut c_char {
    if h.is_null() {
        return std::ptr::null_mut();
    }
    let (progress, running, result) = unsafe { &*h }.export.poll();
    unsafe {
        if !out_progress_per_mille.is_null() {
            *out_progress_per_mille = progress;
        }
        if !out_running.is_null() {
            *out_running = if running { 1 } else { 0 };
        }
    }
    result.map(|msg| to_c_string(&msg)).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn formatune_export_cancel(h: *mut DesktopHandle) {
    if !h.is_null() {
        unsafe { &*h }.export.cancel();
    }
}

#[no_mangle]
pub extern "C" fn formatune_vgmstream_extensions_json() -> *mut c_char {
    let exts = formatune_core::decoder::vgmstream::vgmstream_supported_extensions();
    let json = serde_json::to_string(exts).unwrap_or_else(|_| "[]".to_string());
    to_c_string(&json)
}
