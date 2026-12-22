use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::DeviceTrait;
use cpal::{SampleFormat, Stream, StreamConfig};
use formatune_core::{FormatuneEngine, RenderStatus};

#[derive(Default, Clone)]
pub(crate) struct VizBuffer {
    pub waveform: Vec<f32>,
    pub spectrum: Vec<f32>,
    pub channel_count: usize,
    pub channel_waveforms: Vec<f32>,
    pub note_channel_count: usize,
    pub channel_notes: Vec<f32>,
    pub falling_supported: bool,
    pub falling_note_count: usize,
    pub falling_notes: Vec<f32>,
    pub position_ms: u64,
    pub is_fading: bool,
    pub is_playing: bool,
}

impl VizBuffer {
    pub fn copy_from_engine(&mut self, eng: &FormatuneEngine) {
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

/// Shared channel-mapping loop for F32 / I16 / U16 output streams.
fn write_output_frames<T: Copy>(
    data: &mut [T],
    channels: usize,
    scratch: &[i16],
    silence: T,
    mut convert_pair: impl FnMut(i16, i16) -> (T, T, T),
) {
    let ch = channels.max(1);
    for (i, frame) in data.chunks_mut(ch).enumerate() {
        let l_raw = scratch.get(i * 2).copied().unwrap_or(0);
        let r_raw = scratch.get(i * 2 + 1).copied().unwrap_or(0);
        let (l, r, mono) = convert_pair(l_raw, r_raw);
        if frame.len() == 1 {
            frame[0] = mono;
        } else if frame.len() >= 2 {
            frame[0] = l;
            frame[1] = r;
            for extra in &mut frame[2..] {
                *extra = silence;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_stream(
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
    let ch = channels.max(1);

    match sample_format {
        SampleFormat::F32 => device.build_output_stream(
            config,
            move |data: &mut [f32], _| {
                render_into_buffer(data.len() / ch, &mut scratch, &engine, &viz, &track_ended);
                let vol = f32::from_bits(master_volume.load(Ordering::Relaxed)) / 32768.0;
                write_output_frames(data, ch, &scratch, 0.0f32, |l_raw, r_raw| {
                    let l = l_raw as f32 * vol;
                    let r = r_raw as f32 * vol;
                    (l, r, (l + r) * 0.5)
                });
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_output_stream(
            config,
            move |data: &mut [i16], _| {
                render_into_buffer(data.len() / ch, &mut scratch, &engine, &viz, &track_ended);
                let vol = f32::from_bits(master_volume.load(Ordering::Relaxed));
                write_output_frames(data, ch, &scratch, 0i16, |l_raw, r_raw| {
                    let l = (l_raw as f32 * vol).clamp(-32768.0, 32767.0) as i16;
                    let r = (r_raw as f32 * vol).clamp(-32768.0, 32767.0) as i16;
                    (l, r, ((l as i32 + r as i32) / 2) as i16)
                });
            },
            err_fn,
            None,
        ),
        SampleFormat::U16 => device.build_output_stream(
            config,
            move |data: &mut [u16], _| {
                render_into_buffer(data.len() / ch, &mut scratch, &engine, &viz, &track_ended);
                let vol = f32::from_bits(master_volume.load(Ordering::Relaxed));
                write_output_frames(data, ch, &scratch, 32768u16, |l_raw, r_raw| {
                    let l = (l_raw as f32 * vol).clamp(-32768.0, 32767.0) as i32 + 32768;
                    let r = (r_raw as f32 * vol).clamp(-32768.0, 32767.0) as i32 + 32768;
                    (l as u16, r as u16, ((l + r) / 2) as u16)
                });
            },
            err_fn,
            None,
        ),
        _ => Err(cpal::BuildStreamError::StreamConfigNotSupported),
    }
}
