use std::collections::HashMap;
use std::ffi::{c_char, CStr, CString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use formatune_core::{
    export_track_to_file, set_psf_bios, set_soundfont, DecoderSettings, EqConfig, ExportError,
    ExportOptions, FormatuneEngine, LoopMode, RenderStatus,
};

#[derive(Default, Clone)]
struct VizBuffer {
    waveform: Vec<f32>,
    spectrum: Vec<f32>,
    channel_count: usize,
    channel_waveforms: Vec<f32>,
    note_channel_count: usize,
    channel_notes: Vec<f32>,
    falling_supported: bool,
    falling_note_count: usize,
    falling_notes: Vec<f32>,
    position_ms: u64,
    is_fading: bool,
    is_playing: bool,
}

impl VizBuffer {
    fn copy_from_engine(&mut self, eng: &FormatuneEngine) {
        self.waveform.clear();
        self.waveform.extend_from_slice(eng.waveform_preview());
        self.spectrum.clear();
        self.spectrum.extend_from_slice(eng.spectrum_preview());
        let (ch_count, ch_samples) = eng.channel_waveforms();
        self.channel_count = ch_count;
        self.channel_waveforms.clear();
        self.channel_waveforms.extend_from_slice(ch_samples);
        let (note_ch, note_samples) = eng.channel_notes();
        self.note_channel_count = note_ch;
        self.channel_notes.clear();
        self.channel_notes.extend_from_slice(note_samples);
        let (fsup, fcnt, _fspd, _fpos, fslice) = eng.falling_notes();
        self.falling_supported = fsup;
        self.falling_note_count = fcnt;
        self.falling_notes.clear();
        self.falling_notes.extend_from_slice(fslice);
        self.position_ms = eng.position_ms();
        self.is_playing = eng.is_playing();
    }
}

#[derive(Clone)]
struct LoadedSource {
    file_name: String,
    data: Option<Vec<u8>>,
    libs: HashMap<String, Vec<u8>>,
}

pub struct DesktopHandle {
    engine: Arc<Mutex<FormatuneEngine>>,
    viz: Arc<Mutex<VizBuffer>>,
    master_volume: Arc<AtomicU32>,
    track_ended: Arc<AtomicBool>,
    sample_rate: u32,
    _stream: Option<Stream>,
    source: Mutex<Option<LoadedSource>>,
    export_running: Arc<AtomicBool>,
    export_progress: Arc<AtomicU32>,
    export_cancelled: Arc<AtomicBool>,
    export_result: Arc<Mutex<Option<String>>>,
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

fn collect_companion_libs(path: &Path) -> HashMap<String, Vec<u8>> {
    let mut libs = HashMap::new();
    let Some(parent) = path.parent() else {
        return libs;
    };
    let Ok(entries) = fs::read_dir(parent) else {
        return libs;
    };
    const LIB_EXTS: &[&str] = &[
        "psflib", "psf2lib", "usflib", "2sflib", "gsflib", "m3u", "m3u8", "txt",
    ];
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(ext) = p.extension().and_then(|s| s.to_str()) else {
            continue;
        };
        if LIB_EXTS.iter().any(|&e| e.eq_ignore_ascii_case(ext)) {
            if let Ok(meta) = p.metadata() {
                if meta.len() > 32 * 1024 * 1024 {
                    continue;
                }
            }
            if let (Some(name), Ok(bytes)) = (p.file_name().and_then(|s| s.to_str()), fs::read(&p))
            {
                libs.insert(name.to_string(), bytes);
            }
        }
    }
    libs
}

fn render_into_buffer(
    frames: usize,
    scratch: &mut Vec<i16>,
    engine: &Arc<Mutex<FormatuneEngine>>,
    viz: &Arc<Mutex<VizBuffer>>,
    track_ended: &Arc<AtomicBool>,
) {
    let needed = frames * 2;
    if scratch.len() < needed {
        scratch.resize(needed, 0);
    }
    let slice = &mut scratch[..needed];
    match engine.try_lock() {
        Ok(mut eng) => {
            let status = eng.render_pcm_with_viz(slice, true);
            if status == RenderStatus::TrackEnded {
                track_ended.store(true, Ordering::Release);
            }
            if let Ok(mut v) = viz.try_lock() {
                v.copy_from_engine(&eng);
                v.is_fading = false;
            }
        }
        Err(_) => slice.fill(0),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_stream(
    device: &cpal::Device,
    config: &StreamConfig,
    sample_format: SampleFormat,
    channels: usize,
    engine: Arc<Mutex<FormatuneEngine>>,
    viz: Arc<Mutex<VizBuffer>>,
    master_volume: Arc<AtomicU32>,
    track_ended: Arc<AtomicBool>,
) -> Result<Stream, cpal::BuildStreamError> {
    let err_fn = |err| eprintln!("Formatune FFI audio error: {err}");
    let mut scratch: Vec<i16> = Vec::with_capacity(4096);

    match sample_format {
        SampleFormat::F32 => device.build_output_stream(
            config,
            move |data: &mut [f32], _| {
                render_into_buffer(
                    data.len() / channels.max(1),
                    &mut scratch,
                    &engine,
                    &viz,
                    &track_ended,
                );
                let vol = f32::from_bits(master_volume.load(Ordering::Relaxed)) / 32768.0;
                for (i, frame) in data.chunks_mut(channels.max(1)).enumerate() {
                    let l = scratch.get(i * 2).copied().unwrap_or(0) as f32 * vol;
                    let r = scratch.get(i * 2 + 1).copied().unwrap_or(0) as f32 * vol;
                    if frame.len() == 1 {
                        frame[0] = (l + r) * 0.5;
                    } else if frame.len() >= 2 {
                        frame[0] = l;
                        frame[1] = r;
                        for ch in &mut frame[2..] {
                            *ch = 0.0;
                        }
                    }
                }
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_output_stream(
            config,
            move |data: &mut [i16], _| {
                render_into_buffer(
                    data.len() / channels.max(1),
                    &mut scratch,
                    &engine,
                    &viz,
                    &track_ended,
                );
                let vol = f32::from_bits(master_volume.load(Ordering::Relaxed));
                for (i, frame) in data.chunks_mut(channels.max(1)).enumerate() {
                    let l = ((scratch.get(i * 2).copied().unwrap_or(0) as f32) * vol)
                        .clamp(-32768.0, 32767.0) as i16;
                    let r = ((scratch.get(i * 2 + 1).copied().unwrap_or(0) as f32) * vol)
                        .clamp(-32768.0, 32767.0) as i16;
                    if frame.len() == 1 {
                        frame[0] = ((l as i32 + r as i32) / 2) as i16;
                    } else if frame.len() >= 2 {
                        frame[0] = l;
                        frame[1] = r;
                        for ch in &mut frame[2..] {
                            *ch = 0;
                        }
                    }
                }
            },
            err_fn,
            None,
        ),
        SampleFormat::U16 => device.build_output_stream(
            config,
            move |data: &mut [u16], _| {
                render_into_buffer(
                    data.len() / channels.max(1),
                    &mut scratch,
                    &engine,
                    &viz,
                    &track_ended,
                );
                let vol = f32::from_bits(master_volume.load(Ordering::Relaxed));
                for (i, frame) in data.chunks_mut(channels.max(1)).enumerate() {
                    let l = ((scratch.get(i * 2).copied().unwrap_or(0) as f32) * vol)
                        .clamp(-32768.0, 32767.0) as i32
                        + 32768;
                    let r = ((scratch.get(i * 2 + 1).copied().unwrap_or(0) as f32) * vol)
                        .clamp(-32768.0, 32767.0) as i32
                        + 32768;
                    if frame.len() == 1 {
                        frame[0] = ((l + r) / 2) as u16;
                    } else if frame.len() >= 2 {
                        frame[0] = l as u16;
                        frame[1] = r as u16;
                        for ch in &mut frame[2..] {
                            *ch = 32768;
                        }
                    }
                }
            },
            err_fn,
            None,
        ),
        _ => Err(cpal::BuildStreamError::StreamConfigNotSupported),
    }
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
        export_running: Arc::new(AtomicBool::new(false)),
        export_progress: Arc::new(AtomicU32::new(0)),
        export_cancelled: Arc::new(AtomicBool::new(false)),
        export_result: Arc::new(Mutex::new(None)),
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
    let path = PathBuf::from(&path_str);
    let data = match fs::read(&path) {
        Ok(b) => b,
        Err(e) => return err_json(&format!("Failed to read file: {e}")),
    };
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown");
    let libs = collect_companion_libs(&path);
    match FormatuneEngine::inspect_subtracks_with_libs(&data, file_name, &libs) {
        Ok(list) => to_c_string(&serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())),
        Err(e) => err_json(&e),
    }
}

fn parse_psf_tag_quick(data: &[u8]) -> Option<(String, u64)> {
    let needle = b"[TAG]";
    let start = data.windows(needle.len()).rposition(|w| w == needle)?;
    let tag_text = String::from_utf8_lossy(&data[start + needle.len()..]);
    let mut title = String::new();
    let mut dur_ms = 0u64;
    for line in tag_text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if key == "title" && !val.is_empty() {
                title = val.to_string();
            } else if key == "length" && !val.is_empty() {
                // Parse mm:ss(.ms) or ss(.ms)
                let parts: Vec<&str> = val.split(':').collect();
                let secs: f64 = match parts.as_slice() {
                    [m, s] => {
                        m.trim().parse::<f64>().unwrap_or(0.0) * 60.0
                            + s.trim().parse::<f64>().unwrap_or(0.0)
                    }
                    [h, m, s] => {
                        h.trim().parse::<f64>().unwrap_or(0.0) * 3600.0
                            + m.trim().parse::<f64>().unwrap_or(0.0) * 60.0
                            + s.trim().parse::<f64>().unwrap_or(0.0)
                    }
                    [s] => s.trim().parse::<f64>().unwrap_or(0.0),
                    _ => 0.0,
                };
                if secs > 0.0 {
                    dur_ms = (secs * 1000.0).round() as u64;
                }
            }
        }
    }
    Some((title, dur_ms))
}

#[no_mangle]
pub extern "C" fn formatune_inspect_file_meta(path_utf8: *const c_char) -> *mut c_char {
    let Some(path_str) = from_c_str(path_utf8) else {
        return err_json("Invalid UTF-8 path");
    };
    let path = PathBuf::from(&path_str);
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown");
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let data = match fs::read(&path) {
        Ok(b) => b,
        Err(e) => return err_json(&format!("Failed to read file: {e}")),
    };

    // Fast path 1: xSF / PSF family — parse [TAG] directly without booting emulators
    if matches!(
        ext.as_str(),
        "psf" | "minipsf" | "psf2" | "minipsf2" | "2sf" | "mini2sf" | "gsf" | "minigsf" | "usf" | "miniusf"
    ) {
        let (title, dur_ms) = parse_psf_tag_quick(&data).unwrap_or_default();
        let val = serde_json::json!({
            "title": title,
            "durationMs": dur_ms,
            "subtracks": [],
        });
        return to_c_string(&val.to_string());
    }

    // Fast path 2: GME / FTM / FSB — inspect_subtracks_with_libs gives tags + subtracks
    if matches!(
        ext.as_str(),
        "gbs" | "nsf" | "nsfe" | "spc" | "vgm" | "vgz" | "hes" | "ay" | "gym" | "kss" | "sap" | "ftm" | "0cc" | "dnm" | "fsb"
    ) {
        let libs = collect_companion_libs(&path);
        if let Ok(list) = FormatuneEngine::inspect_subtracks_with_libs(&data, file_name, &libs) {
            let title = list.first().map(|s| s.title.clone()).unwrap_or_default();
            let dur_ms = list.first().map(|s| s.duration_ms).unwrap_or(0);
            let val = serde_json::json!({
                "title": title,
                "durationMs": dur_ms,
                "subtracks": list,
            });
            return to_c_string(&val.to_string());
        }
    }

    // Fallback: temporary engine probe for FFmpeg / Tracker / MIDI tags
    let mut eng = FormatuneEngine::new(44_100);
    let libs = HashMap::new();
    match eng.load_bytes_with_libs(&data, file_name, &libs) {
        Ok(snap) => {
            let val = serde_json::json!({
                "title": snap.metadata.song,
                "durationMs": snap.effective_duration_ms,
                "subtracks": snap.subtracks,
            });
            to_c_string(&val.to_string())
        }
        Err(_) => to_c_string("{\"title\":\"\",\"durationMs\":0,\"subtracks\":[]}"),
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
        let handle = unsafe { &*h };
        handle
            .master_volume
            .store(vol.clamp(0.0, 1.5).to_bits(), Ordering::Relaxed);
    }
}

#[no_mangle]
pub extern "C" fn formatune_take_track_ended(h: *mut DesktopHandle) -> i32 {
    if h.is_null() {
        return 0;
    }
    let handle = unsafe { &*h };
    if handle.track_ended.swap(false, Ordering::AcqRel) { 1 } else { 0 }
}

#[no_mangle]
pub extern "C" fn formatune_toggle_voice_mute(h: *mut DesktopHandle, idx: u32) {
    if !h.is_null() {
        let handle = unsafe { &*h };
        if let Ok(mut eng) = handle.engine.lock() {
            eng.toggle_voice_mute(idx as usize);
        }
    }
}

#[no_mangle]
pub extern "C" fn formatune_toggle_voice_solo(h: *mut DesktopHandle, idx: u32) {
    if !h.is_null() {
        let handle = unsafe { &*h };
        if let Ok(mut eng) = handle.engine.lock() {
            eng.toggle_voice_solo(idx as usize);
        }
    }
}

#[no_mangle]
pub extern "C" fn formatune_reset_mixer(h: *mut DesktopHandle) {
    if !h.is_null() {
        let handle = unsafe { &*h };
        if let Ok(mut eng) = handle.engine.lock() {
            eng.reset_mixer();
        }
    }
}

#[no_mangle]
pub extern "C" fn formatune_set_tempo(h: *mut DesktopHandle, tempo: f64) {
    if !h.is_null() {
        if let Ok(mut eng) = unsafe { &*h }.engine.lock() {
            eng.set_tempo(tempo);
        }
    }
}

#[no_mangle]
pub extern "C" fn formatune_set_pitch(h: *mut DesktopHandle, semitones: f64) {
    if !h.is_null() {
        if let Ok(mut eng) = unsafe { &*h }.engine.lock() {
            eng.set_pitch_semitones(semitones);
        }
    }
}

#[no_mangle]
pub extern "C" fn formatune_set_link_tempo_pitch(h: *mut DesktopHandle, linked: i32) {
    if !h.is_null() {
        if let Ok(mut eng) = unsafe { &*h }.engine.lock() {
            eng.set_link_tempo_pitch(linked != 0);
        }
    }
}

#[no_mangle]
pub extern "C" fn formatune_reset_tempo_pitch(h: *mut DesktopHandle) {
    if !h.is_null() {
        if let Ok(mut eng) = unsafe { &*h }.engine.lock() {
            eng.reset_tempo_pitch();
        }
    }
}

#[no_mangle]
pub extern "C" fn formatune_set_loop_mode(h: *mut DesktopHandle, infinite: i32) {
    if !h.is_null() {
        if let Ok(mut eng) = unsafe { &*h }.engine.lock() {
            eng.set_loop_mode(if infinite != 0 {
                LoopMode::Infinite
            } else {
                LoopMode::Finite
            });
        }
    }
}

#[no_mangle]
pub extern "C" fn formatune_set_loop_count(h: *mut DesktopHandle, count: u32) {
    if !h.is_null() {
        if let Ok(mut eng) = unsafe { &*h }.engine.lock() {
            eng.set_loop_count(count);
        }
    }
}

#[no_mangle]
pub extern "C" fn formatune_set_fade_secs(h: *mut DesktopHandle, secs: u32) {
    if !h.is_null() {
        if let Ok(mut eng) = unsafe { &*h }.engine.lock() {
            eng.set_fade_secs(secs);
        }
    }
}

#[no_mangle]
pub extern "C" fn formatune_set_default_length_secs(h: *mut DesktopHandle, secs: u32) {
    if !h.is_null() {
        if let Ok(mut eng) = unsafe { &*h }.engine.lock() {
            eng.set_default_length_secs(secs);
        }
    }
}

#[no_mangle]
pub extern "C" fn formatune_set_stereo_depth(h: *mut DesktopHandle, depth: f64) {
    if !h.is_null() {
        if let Ok(mut eng) = unsafe { &*h }.engine.lock() {
            eng.set_stereo_depth(depth);
        }
    }
}

#[no_mangle]
pub extern "C" fn formatune_set_echo_enabled(h: *mut DesktopHandle, enabled: i32) {
    if !h.is_null() {
        if let Ok(mut eng) = unsafe { &*h }.engine.lock() {
            eng.set_echo_enabled(enabled != 0);
        }
    }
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
    let handle = unsafe { &*h };
    if let Ok(v) = handle.viz.lock() {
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
    if handle.export_running.load(Ordering::Acquire) {
        return 0;
    }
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

    handle.export_running.store(true, Ordering::Release);
    handle.export_progress.store(0, Ordering::Release);
    handle.export_cancelled.store(false, Ordering::Release);
    if let Ok(mut r) = handle.export_result.lock() {
        *r = None;
    }

    let running = Arc::clone(&handle.export_running);
    let prog = Arc::clone(&handle.export_progress);
    let cancel = Arc::clone(&handle.export_cancelled);
    let result_slot = Arc::clone(&handle.export_result);
    let output_path = PathBuf::from(out_str);

    std::thread::spawn(move || {
        let outcome = export_track_to_file(
            src.data.as_deref(),
            &src.file_name,
            &src.libs,
            &opts,
            &output_path,
            |p| {
                prog.store((p.clamp(0.0, 1.0) * 1000.0).round() as u32, Ordering::Relaxed);
                !cancel.load(Ordering::Relaxed)
            },
        );
        let json = match outcome {
            Ok(r) => serde_json::json!({
                "ok": true,
                "path": output_path.display().to_string(),
                "bytes": r.bytes_written,
                "durationMs": r.duration_ms,
            })
            .to_string(),
            Err(ExportError::Cancelled) => serde_json::json!({"error": "Export cancelled"}).to_string(),
            Err(ExportError::Failed(e)) => serde_json::json!({"error": e}).to_string(),
        };
        if let Ok(mut guard) = result_slot.lock() {
            *guard = Some(json);
        }
        running.store(false, Ordering::Release);
    });
    1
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
    let handle = unsafe { &*h };
    unsafe {
        if !out_progress_per_mille.is_null() {
            *out_progress_per_mille = handle.export_progress.load(Ordering::Relaxed);
        }
        if !out_running.is_null() {
            *out_running = if handle.export_running.load(Ordering::Acquire) { 1 } else { 0 };
        }
    }
    if let Ok(mut guard) = handle.export_result.lock() {
        if let Some(msg) = guard.take() {
            return to_c_string(&msg);
        }
    }
    std::ptr::null_mut()
}

#[no_mangle]
pub extern "C" fn formatune_export_cancel(h: *mut DesktopHandle) {
    if !h.is_null() {
        unsafe { &*h }.export_cancelled.store(true, Ordering::Release);
    }
}
