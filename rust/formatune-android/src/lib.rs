use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

use formatune_core::{
    export_track_to_file, set_psf_bios, set_soundfont, DecoderSettings, EqConfig, ExportError,
    ExportOptions, FormatuneEngine, LoopMode, RenderStatus,
};
use jni::objects::{JByteArray, JClass, JFloatArray, JObjectArray, JShortArray, JString};
use jni::sys::{jboolean, jdouble, jfloat, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;

static EXPORT_PROGRESS_PER_MILLE: AtomicU32 = AtomicU32::new(0);
static EXPORT_CANCELLED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct VizBuffer {
    waveform: Vec<f32>,
    spectrum: Vec<f32>,
    channel_count: usize,
    channel_waveforms: Vec<f32>,
    note_channel_count: usize,
    channel_notes: Vec<f32>,
    falling_supported: bool,
    falling_note_count: usize,
    falling_speed: f32,
    falling_pos_ms: f64,
    falling_notes: Vec<f32>,
}

struct EngineHandle {
    engine: Mutex<FormatuneEngine>,
    viz: Mutex<VizBuffer>,
    pcm_scratch: Mutex<Vec<i16>>,
}

fn with_engine<R>(handle: jlong, f: impl FnOnce(&mut FormatuneEngine) -> R) -> Option<R> {
    if handle == 0 {
        return None;
    }
    let ptr = handle as *const EngineHandle;
    let wrapper = unsafe { &*ptr };
    let mut guard = wrapper.engine.lock().ok()?;
    Some(f(&mut guard))
}

fn with_engine_viz<R>(
    handle: jlong,
    f: impl FnOnce(&mut FormatuneEngine, &Mutex<VizBuffer>) -> R,
) -> Option<R> {
    if handle == 0 {
        return None;
    }
    let ptr = handle as *const EngineHandle;
    let wrapper = unsafe { &*ptr };
    let mut guard = wrapper.engine.lock().ok()?;
    Some(f(&mut guard, &wrapper.viz))
}

fn with_viz<R>(handle: jlong, f: impl FnOnce(&VizBuffer) -> R) -> Option<R> {
    if handle == 0 {
        return None;
    }
    let ptr = handle as *const EngineHandle;
    let wrapper = unsafe { &*ptr };
    let guard = wrapper.viz.lock().ok()?;
    Some(f(&guard))
}

fn copy_engine_to_viz(eng: &FormatuneEngine, viz_mutex: &Mutex<VizBuffer>) {
    if let Ok(mut viz) = viz_mutex.lock() {
        viz.waveform.clear();
        viz.waveform.extend_from_slice(eng.waveform_preview());
        viz.spectrum.clear();
        viz.spectrum.extend_from_slice(eng.spectrum_preview());
        let (ch_count, ch_samples) = eng.channel_waveforms();
        viz.channel_count = ch_count;
        viz.channel_waveforms.clear();
        viz.channel_waveforms.extend_from_slice(ch_samples);
        let (note_ch, note_samples) = eng.channel_notes();
        viz.note_channel_count = note_ch;
        viz.channel_notes.clear();
        viz.channel_notes.extend_from_slice(note_samples);
        let (fsup, fcnt, fspd, fpos, fslice) = eng.falling_notes();
        viz.falling_supported = fsup;
        viz.falling_note_count = fcnt;
        viz.falling_speed = fspd;
        viz.falling_pos_ms = fpos;
        viz.falling_notes.clear();
        viz.falling_notes.extend_from_slice(fslice);
    }
}

fn to_jstring(env: &JNIEnv, s: &str) -> jstring {
    env.new_string(s)
        .map(|js| js.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeCreate(
    _env: JNIEnv,
    _class: JClass,
    sample_rate: jint,
) -> jlong {
    let sr = sample_rate.clamp(22_050, 96_000) as u32;
    let handle = Box::new(EngineHandle {
        engine: Mutex::new(FormatuneEngine::new(sr)),
        viz: Mutex::new(VizBuffer::default()),
        pcm_scratch: Mutex::new(Vec::with_capacity(4096)),
    });
    Box::into_raw(handle) as jlong
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeDestroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if handle != 0 {
        unsafe {
            let _ = Box::from_raw(handle as *mut EngineHandle);
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeLoadDemo(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let res = with_engine_viz(handle, |eng, viz| {
        let out = eng.load_demo();
        if out.is_ok() {
            copy_engine_to_viz(eng, viz);
        }
        out
    });
    match res {
        Some(Ok(snap)) => to_jstring(&env, &serde_json::to_string(&snap).unwrap_or_default()),
        Some(Err(e)) => to_jstring(&env, &format!("{{\"error\":\"{}\"}}", escape_json(&e))),
        None => to_jstring(&env, "{\"error\":\"Invalid engine handle\"}"),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeLoadBytes(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    data: JByteArray,
    file_name: JString,
) -> jstring {
    let bytes = match env.convert_byte_array(&data) {
        Ok(b) => b,
        Err(e) => {
            return to_jstring(
                &env,
                &format!("{{\"error\":\"Byte array read failed: {}\"}}", escape_json(&e.to_string())),
            )
        }
    };
    let name: String = env
        .get_string(&file_name)
        .map(|s| s.into())
        .unwrap_or_else(|_| "unknown".to_string());

    let res = with_engine_viz(handle, |eng, viz| {
        let out = eng.load_bytes(&bytes, &name);
        if out.is_ok() {
            copy_engine_to_viz(eng, viz);
        }
        out
    });
    match res {
        Some(Ok(snap)) => to_jstring(&env, &serde_json::to_string(&snap).unwrap_or_default()),
        Some(Err(e)) => to_jstring(&env, &format!("{{\"error\":\"{}\"}}", escape_json(&e))),
        None => to_jstring(&env, "{\"error\":\"Invalid engine handle\"}"),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeSelectTrack(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    track_index: jint,
) -> jstring {
    let idx = track_index.max(0) as usize;
    let res = with_engine_viz(handle, |eng, viz| {
        let out = eng.select_track(idx);
        if out.is_ok() {
            copy_engine_to_viz(eng, viz);
        }
        out
    });
    match res {
        Some(Ok(snap)) => to_jstring(&env, &serde_json::to_string(&snap).unwrap_or_default()),
        Some(Err(e)) => to_jstring(&env, &format!("{{\"error\":\"{}\"}}", escape_json(&e))),
        None => to_jstring(&env, "{\"error\":\"Invalid engine handle\"}"),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeSetPlaying(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    playing: jboolean,
) {
    let _ = with_engine(handle, |eng| eng.set_playing(playing != JNI_FALSE));
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeSeekMs(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    ms: jlong,
) -> jboolean {
    let res = with_engine(handle, |eng| eng.seek_ms(ms.max(0) as u64).is_ok());
    if res == Some(true) {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeToggleVoiceMute(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    voice_index: jint,
) {
    if voice_index >= 0 {
        let _ = with_engine(handle, |eng| eng.toggle_voice_mute(voice_index as usize));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeToggleVoiceSolo(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    voice_index: jint,
) {
    if voice_index >= 0 {
        let _ = with_engine(handle, |eng| eng.toggle_voice_solo(voice_index as usize));
    }
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeResetMixer(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let _ = with_engine(handle, |eng| eng.reset_mixer());
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeSetTempo(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    tempo: jdouble,
) {
    let _ = with_engine(handle, |eng| eng.set_tempo(tempo));
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeSetPitchSemitones(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    semitones: jdouble,
) {
    let _ = with_engine(handle, |eng| eng.set_pitch_semitones(semitones));
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeSetLinkTempoPitch(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    linked: jboolean,
) {
    let _ = with_engine(handle, |eng| eng.set_link_tempo_pitch(linked != JNI_FALSE));
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeResetTempoPitch(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let _ = with_engine(handle, |eng| eng.reset_tempo_pitch());
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeSetLoopMode(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    infinite: jboolean,
) {
    let mode = if infinite != JNI_FALSE {
        LoopMode::Infinite
    } else {
        LoopMode::Finite
    };
    let _ = with_engine(handle, |eng| eng.set_loop_mode(mode));
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeSetLoopCount(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    count: jint,
) {
    let _ = with_engine(handle, |eng| eng.set_loop_count(count.max(1) as u32));
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeSetDefaultLengthSecs(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    secs: jint,
) {
    let _ = with_engine(handle, |eng| eng.set_default_length_secs(secs.max(10) as u32));
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeSetFadeSecs(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    secs: jint,
) {
    let _ = with_engine(handle, |eng| eng.set_fade_secs(secs.max(0) as u32));
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeLoadBytesWithLibs(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    data: JByteArray,
    file_name: JString,
    lib_names: JObjectArray,
    lib_blobs: JObjectArray,
) -> jstring {
    let bytes = match env.convert_byte_array(&data) {
        Ok(b) => b,
        Err(e) => {
            return to_jstring(
                &env,
                &format!(
                    "{{\"error\":\"Byte array read failed: {}\"}}",
                    escape_json(&e.to_string())
                ),
            )
        }
    };
    let name: String = env
        .get_string(&file_name)
        .map(|s| s.into())
        .unwrap_or_else(|_| "unknown".to_string());

    let libs = extract_libs_map(&mut env, &lib_names, &lib_blobs);

    let res = with_engine_viz(handle, |eng, viz| {
        let out = eng.load_bytes_with_libs(&bytes, &name, &libs);
        if out.is_ok() {
            copy_engine_to_viz(eng, viz);
        }
        out
    });
    match res {
        Some(Ok(snap)) => to_jstring(&env, &serde_json::to_string(&snap).unwrap_or_default()),
        Some(Err(e)) => to_jstring(&env, &format!("{{\"error\":\"{}\"}}", escape_json(&e))),
        None => to_jstring(&env, "{\"error\":\"Invalid engine handle\"}"),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeSetPsfBios(
    env: JNIEnv,
    _class: JClass,
    data: JByteArray,
) -> jboolean {
    let Ok(bytes) = env.convert_byte_array(&data) else {
        return JNI_FALSE;
    };
    if set_psf_bios(&bytes).is_ok() {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeSetSoundFont(
    mut env: JNIEnv,
    _class: JClass,
    data: JByteArray,
    name: JString,
) -> jboolean {
    let Ok(bytes) = env.convert_byte_array(&data) else {
        return JNI_FALSE;
    };
    let sf_name: String = env
        .get_string(&name)
        .map(|s| s.into())
        .unwrap_or_else(|_| "SoundFont.sf2".to_string());
    if set_soundfont(&bytes, &sf_name).is_ok() {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeGetSpectrum(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    out_buf: JFloatArray,
) -> jint {
    let len = match env.get_array_length(&out_buf) {
        Ok(l) if l > 0 => l as usize,
        _ => return 0,
    };
    with_viz(handle, |viz| {
        let count = len.min(viz.spectrum.len());
        if count > 0 {
            let _ = env.set_float_array_region(&out_buf, 0, &viz.spectrum[..count]);
        }
        count as jint
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeSetEchoEnabled(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    enabled: jboolean,
) {
    let _ = with_engine(handle, |eng| eng.set_echo_enabled(enabled != JNI_FALSE));
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeSetStereoDepth(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    depth: jdouble,
) {
    let _ = with_engine(handle, |eng| eng.set_stereo_depth(depth));
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeSetEqConfig(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    config_json: JString,
) -> jboolean {
    let Ok(raw) = env.get_string(&config_json) else {
        return JNI_FALSE;
    };
    let s: String = raw.into();
    let Ok(cfg) = serde_json::from_str::<EqConfig>(&s) else {
        return JNI_FALSE;
    };
    let applied = with_engine(handle, |eng| {
        eng.set_eq_config(cfg);
    })
    .is_some();
    if applied { JNI_TRUE } else { JNI_FALSE }
}

/// Renders stereo interleaved PCM into `out_buf`.
/// Returns: 0 = Paused, 1 = Playing, 2 = TrackEnded.
#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeRenderPcm(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    out_buf: JShortArray,
    viz_enabled: jboolean,
) -> jint {
    if handle == 0 {
        return 0;
    }
    let len = match env.get_array_length(&out_buf) {
        Ok(l) if l > 0 => l as usize,
        _ => return 0,
    };

    let update_viz = viz_enabled != JNI_FALSE;
    let wrapper = unsafe { &*(handle as *const EngineHandle) };
    let Ok(mut scratch) = wrapper.pcm_scratch.lock() else {
        return 0;
    };
    if scratch.len() < len {
        scratch.resize(len, 0);
    }

    let status = {
        let Ok(mut eng) = wrapper.engine.lock() else {
            return 0;
        };
        let st = eng.render_pcm_with_viz(&mut scratch[..len], update_viz);
        if update_viz {
            copy_engine_to_viz(&eng, &wrapper.viz);
        }
        st
    };

    if env.set_short_array_region(&out_buf, 0, &scratch[..len]).is_err() {
        return 0;
    }

    match status {
        RenderStatus::Paused => 0,
        RenderStatus::Playing => 1,
        RenderStatus::TrackEnded => 2,
    }
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeGetPositionMs(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jlong {
    with_engine(handle, |eng| eng.position_ms() as jlong).unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeGetSnapshotJson(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    let json = with_engine(handle, |eng| {
        serde_json::to_string(&eng.snapshot()).unwrap_or_else(|_| "{}".to_string())
    })
    .unwrap_or_else(|| "{}".to_string());
    to_jstring(&env, &json)
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeGetWaveform(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    out_buf: JFloatArray,
) -> jint {
    let len = match env.get_array_length(&out_buf) {
        Ok(l) if l > 0 => l as usize,
        _ => return 0,
    };
    with_viz(handle, |viz| {
        let count = len.min(viz.waveform.len());
        if count > 0 {
            let _ = env.set_float_array_region(&out_buf, 0, &viz.waveform[..count]);
        }
        count as jint
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeGetChannelWaveforms(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    out_buf: JFloatArray,
) -> jint {
    let out_len = match env.get_array_length(&out_buf) {
        Ok(l) if l > 0 => l as usize,
        _ => return 0,
    };
    with_viz(handle, |viz| {
        let copy_len = out_len.min(viz.channel_waveforms.len());
        if copy_len > 0 {
            let _ = env.set_float_array_region(&out_buf, 0, &viz.channel_waveforms[..copy_len]);
        }
        viz.channel_count as jint
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeSetDecoderSettings(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    json_str: JString,
) -> jboolean {
    let raw: String = match env.get_string(&json_str) {
        Ok(s) => s.into(),
        Err(_) => return JNI_FALSE,
    };
    let parsed: DecoderSettings = match serde_json::from_str(&raw) {
        Ok(s) => s,
        Err(_) => return JNI_FALSE,
    };
    with_engine(handle, |eng| eng.set_decoder_settings(parsed));
    JNI_TRUE
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeInspectSubtracks(
    mut env: JNIEnv,
    _class: JClass,
    data: JByteArray,
    file_name: JString,
) -> jstring {
    let bytes = match env.convert_byte_array(&data) {
        Ok(b) => b,
        Err(_) => return to_jstring(&env, "[]"),
    };
    let name: String = env
        .get_string(&file_name)
        .map(|s| s.into())
        .unwrap_or_else(|_| "unknown".to_string());

    match FormatuneEngine::inspect_subtracks(&bytes, &name) {
        Ok(list) => to_jstring(&env, &serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())),
        Err(_) => to_jstring(&env, "[]"),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeInspectSubtracksWithLibs(
    mut env: JNIEnv,
    _class: JClass,
    data: JByteArray,
    file_name: JString,
    lib_names: JObjectArray,
    lib_blobs: JObjectArray,
) -> jstring {
    let bytes = match env.convert_byte_array(&data) {
        Ok(b) => b,
        Err(_) => return to_jstring(&env, "[]"),
    };
    let name: String = env
        .get_string(&file_name)
        .map(|s| s.into())
        .unwrap_or_else(|_| "unknown".to_string());
    let libs = extract_libs_map(&mut env, &lib_names, &lib_blobs);

    match FormatuneEngine::inspect_subtracks_with_libs(&bytes, &name, &libs) {
        Ok(list) => to_jstring(&env, &serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())),
        Err(_) => to_jstring(&env, "[]"),
    }
}

fn extract_libs_map(
    env: &mut JNIEnv,
    lib_names: &JObjectArray,
    lib_blobs: &JObjectArray,
) -> HashMap<String, Vec<u8>> {
    let mut libs = HashMap::new();
    let count = env.get_array_length(lib_names).unwrap_or(0).max(0);
    for i in 0..count {
        let Ok(name_obj) = env.get_object_array_element(lib_names, i) else {
            continue;
        };
        let Ok(blob_obj) = env.get_object_array_element(lib_blobs, i) else {
            continue;
        };
        let jstr = JString::from(name_obj);
        let jbytes = JByteArray::from(blob_obj);
        let key_opt: Option<String> = env.get_string(&jstr).ok().map(String::from);
        let val_opt: Option<Vec<u8>> = env.convert_byte_array(&jbytes).ok();
        if let (Some(k), Some(v)) = (key_opt, val_opt) {
            libs.insert(k, v);
        }
    }
    libs
}

fn escape_json(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeGetChannelNotes(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    out_buf: JFloatArray,
) -> jint {
    let out_len = match env.get_array_length(&out_buf) {
        Ok(l) if l > 0 => l as usize,
        _ => return 0,
    };
    with_viz(handle, |viz| {
        if viz.note_channel_count == 0 || viz.channel_notes.is_empty() {
            return 0;
        }
        let max_ch = out_len / 3;
        let copy_ch = viz.note_channel_count.min(max_ch);
        let count = (copy_ch * 3).min(viz.channel_notes.len());
        if count > 0 {
            let _ = env.set_float_array_region(&out_buf, 0, &viz.channel_notes[..count]);
        }
        copy_ch as jint
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeGetFallingNotes(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
    out_buf: JFloatArray,
) -> jint {
    let out_len = match env.get_array_length(&out_buf) {
        Ok(n) if n >= 3 => n as usize,
        _ => return -1,
    };
    with_viz(handle, |viz| {
        if !viz.falling_supported {
            return -1;
        }
        let pos_sec = (viz.falling_pos_ms / 1000.0).floor();
        let pos_rem_ms = (viz.falling_pos_ms - pos_sec * 1000.0) as f32;
        let header = [viz.falling_speed, pos_sec as f32, pos_rem_ms];
        let _ = env.set_float_array_region(&out_buf, 0, &header);
        let max_notes = (out_len - 3) / 5;
        let copy_notes = viz.falling_note_count.min(max_notes);
        let float_cnt = (copy_notes * 5).min(viz.falling_notes.len());
        if float_cnt > 0 {
            let _ = env.set_float_array_region(&out_buf, 3, &viz.falling_notes[..float_cnt]);
        }
        copy_notes as jint
    })
    .unwrap_or(-1)
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeExportTrack(
    mut env: JNIEnv,
    _class: JClass,
    data: JByteArray,
    file_name: JString,
    lib_names: JObjectArray,
    lib_blobs: JObjectArray,
    is_demo: jboolean,
    options_json: JString,
    output_path: JString,
) -> jstring {
    EXPORT_CANCELLED.store(false, Ordering::SeqCst);
    EXPORT_PROGRESS_PER_MILLE.store(0, Ordering::SeqCst);

    let raw_bytes: Option<Vec<u8>> = if is_demo != JNI_FALSE || data.is_null() {
        None
    } else {
        match env.convert_byte_array(&data) {
            Ok(b) => Some(b),
            Err(e) => {
                return to_jstring(
                    &env,
                    &format!("{{\"ok\":false,\"error\":\"Byte read failed: {}\"}}", escape_json(&e.to_string())),
                )
            }
        }
    };

    let name: String = env
        .get_string(&file_name)
        .map(|s| s.into())
        .unwrap_or_else(|_| "track".to_string());
    let opts_raw: String = env
        .get_string(&options_json)
        .map(|s| s.into())
        .unwrap_or_else(|_| "{}".to_string());
    let out_path_str: String = match env.get_string(&output_path) {
        Ok(s) => s.into(),
        Err(e) => {
            return to_jstring(
                &env,
                &format!("{{\"ok\":false,\"error\":\"Invalid output path: {}\"}}", escape_json(&e.to_string())),
            )
        }
    };

    let options: ExportOptions = match serde_json::from_str(&opts_raw) {
        Ok(o) => o,
        Err(e) => {
            return to_jstring(
                &env,
                &format!("{{\"ok\":false,\"error\":\"Invalid export options: {}\"}}", escape_json(&e.to_string())),
            )
        }
    };

    let libs = if lib_names.is_null() || lib_blobs.is_null() {
        HashMap::new()
    } else {
        extract_libs_map(&mut env, &lib_names, &lib_blobs)
    };

    let result = export_track_to_file(
        raw_bytes.as_deref(),
        &name,
        &libs,
        &options,
        Path::new(&out_path_str),
        |progress| {
            let pm = (progress.clamp(0.0, 1.0) * 1000.0).round() as u32;
            EXPORT_PROGRESS_PER_MILLE.store(pm, Ordering::Relaxed);
            !EXPORT_CANCELLED.load(Ordering::Relaxed)
        },
    );

    match result {
        Ok(res) => {
            EXPORT_PROGRESS_PER_MILLE.store(1000, Ordering::SeqCst);
            let json = format!(
                "{{\"ok\":true,\"bytesWritten\":{},\"durationMs\":{},\"sampleRate\":{}}}",
                res.bytes_written, res.duration_ms, res.sample_rate
            );
            to_jstring(&env, &json)
        }
        Err(ExportError::Cancelled) => to_jstring(&env, "{\"ok\":false,\"cancelled\":true}"),
        Err(ExportError::Failed(msg)) => to_jstring(
            &env,
            &format!("{{\"ok\":false,\"error\":\"{}\"}}", escape_json(&msg)),
        ),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeGetExportProgress(
    _env: JNIEnv,
    _class: JClass,
) -> jfloat {
    (EXPORT_PROGRESS_PER_MILLE.load(Ordering::Relaxed) as f32) / 1000.0
}

#[no_mangle]
pub extern "system" fn Java_com_formatune_app_audio_NativeEngine_nativeCancelExport(
    _env: JNIEnv,
    _class: JClass,
) {
    EXPORT_CANCELLED.store(true, Ordering::SeqCst);
}
