use std::ffi::c_void;
use std::io::Read;
use std::ptr;

use flate2::read::ZlibDecoder;
use formatune_2sf_sys as sys;

use crate::decoder::{capture_triggered_wave, AudioDecoder, CHANNEL_WAVE_SAMPLES};
use crate::dsp::sequence::{parse_nitro_sdat_sseq, parse_nitro_sseq_sequence, SequenceTimeline};
use crate::metadata::{DecoderSettings, TrackMetadata};
use crate::psf_common::{resolve_psf_chain, PsfContainer};

/// Nintendo DS (2SF / MINI2SF + .2sflib) decoder powered by open-source `vio2sf` (GPL-2.0).
pub struct TwoSfDecoder {
    handle: *mut c_void,
    rom: Vec<u8>,
    savestate: Vec<u8>,
    initial_frames: i32,
    sync_type: i32,
    arm9_clockdown: i32,
    arm7_clockdown: i32,
    interpolation: u32,
    main_container: PsfContainer,
    file_name: String,
    output_sample_rate: u32,
    tempo: f64,
    mute_mask: u32,
    resample_buf: Vec<[f32; 2]>,
    resample_phase: f64,
    raw_scratch: Vec<i16>,
    channel_waves: [[f32; CHANNEL_WAVE_SAMPLES]; 16],
    scope_scratch: Vec<f32>,
    sseq_sequence: Option<SequenceTimeline>,
    sseq_first_ev_ms: u64,
    sseq_onset_offset_ms: Option<i64>,
    rendered_frames: u64,
}

unsafe impl Send for TwoSfDecoder {}

impl Drop for TwoSfDecoder {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                sys::twosf_destroy(self.handle);
            }
            self.handle = ptr::null_mut();
        }
    }
}

fn read_le32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn overlay_map(dst: &mut Vec<u8>, is_save: bool, udata: &[u8]) -> Result<(), String> {
    if udata.len() < 8 {
        return Err("2SF map chunk too short".to_string());
    }
    let xofs = read_le32(udata, 0) as usize;
    let xsize = read_le32(udata, 4) as usize;
    if 8 + xsize > udata.len() {
        return Err("2SF map chunk out of bounds".to_string());
    }
    let needed = xofs.saturating_add(xsize);
    if needed > 64 * 1024 * 1024 {
        return Err("2SF map chunk exceeds 64MB safety limit".to_string());
    }
    if dst.len() < needed {
        let new_len = if is_save {
            needed
        } else {
            needed.next_power_of_two().max(4096)
        };
        dst.resize(new_len, 0);
    }
    dst[xofs..xofs + xsize].copy_from_slice(&udata[8..8 + xsize]);
    Ok(())
}

impl TwoSfDecoder {
    pub fn open_bytes<F>(
        data: &[u8],
        output_sample_rate: u32,
        file_name: &str,
        fetch_lib: F,
    ) -> Result<Self, String>
    where
        F: FnMut(&str) -> Option<Vec<u8>>,
    {
        let (main_container, chain) = resolve_psf_chain(file_name, data, Some(0x24), fetch_lib)?;

        let mut rom = Vec::new();
        let mut savestate = Vec::new();
        let mut mini_seq_id: Option<u32> = None;

        for c in &chain {
            if c.program.len() >= 8 {
                let xsize = read_le32(&c.program, 4) as usize;
                if xsize == 2 && c.program.len() >= 10 {
                    mini_seq_id = Some(u16::from_le_bytes([c.program[8], c.program[9]]) as u32);
                } else if xsize == 4 && c.program.len() >= 12 {
                    let v = read_le32(&c.program, 8);
                    if v < 8192 {
                        mini_seq_id = Some(v);
                    }
                }
                overlay_map(&mut rom, false, &c.program)?;
            }
            if c.reserved.len() >= 16 {
                let mut pos = 0usize;
                while pos + 12 <= c.reserved.len() {
                    let key = read_le32(&c.reserved, pos);
                    let save_size = read_le32(&c.reserved, pos + 4) as usize;
                    pos += 12;
                    if pos + save_size > c.reserved.len() {
                        break;
                    }
                    if key == 0x4556_4153 {
                        // "SAVE" chunk: zlib-compressed savestate overlay
                        let mut z = ZlibDecoder::new(&c.reserved[pos..pos + save_size]);
                        let mut decompressed = Vec::new();
                        z.read_to_end(&mut decompressed)
                            .map_err(|e| format!("2SF SAVE zlib error: {e}"))?;
                        overlay_map(&mut savestate, true, &decompressed)?;
                    }
                    pos += save_size;
                }
            }
        }

        if rom.is_empty() {
            return Err("2SF contains no ROM data (missing .2sflib?)".to_string());
        }

        let parse_tag_i32 = |key: &str, default: i32| -> i32 {
            main_container
                .tag(key)
                .and_then(|v| v.trim().parse::<i32>().ok())
                .unwrap_or(default)
        };

        let initial_frames = parse_tag_i32("_frames", -1);
        let sync_type = parse_tag_i32("_vio2sf_sync_type", 0);
        let arm9_clockdown = parse_tag_i32("_vio2sf_arm9_clockdown_level", 0);
        let arm7_clockdown = parse_tag_i32("_vio2sf_arm7_clockdown_level", 0);

        let sseq_sequence = mini_seq_id.and_then(|id| parse_nitro_sdat_sseq(&rom, id)).or_else(|| parse_nitro_sseq_sequence(&rom, &savestate));
        let sseq_first_ev_ms = sseq_sequence.as_ref().and_then(|s| s.events.iter().map(|e| e.start_ms).min()).unwrap_or(0);

        let mut dec = Self {
            handle: ptr::null_mut(),
            rom,
            savestate,
            initial_frames,
            sync_type,
            arm9_clockdown,
            arm7_clockdown,
            interpolation: 2, // Cosine default
            main_container,
            file_name: file_name.to_string(),
            output_sample_rate: output_sample_rate.max(8000),
            tempo: 1.0,
            mute_mask: 0,
            resample_buf: Vec::with_capacity(4096),
            resample_phase: 0.0,
            raw_scratch: Vec::with_capacity(4096),
            channel_waves: [[0.0; CHANNEL_WAVE_SAMPLES]; 16],
            scope_scratch: vec![0.0; 16 * 256],
            sseq_sequence,
            sseq_first_ev_ms,
            sseq_onset_offset_ms: None,
            rendered_frames: 0,
        };

        dec.reset_emulator()?;
        Ok(dec)
    }

    fn reset_emulator(&mut self) -> Result<(), String> {
        if !self.handle.is_null() {
            unsafe {
                sys::twosf_destroy(self.handle);
            }
            self.handle = ptr::null_mut();
        }

        let handle = unsafe {
            sys::twosf_create(
                self.rom.as_ptr(),
                self.rom.len() as u32,
                if self.savestate.is_empty() {
                    ptr::null()
                } else {
                    self.savestate.as_ptr()
                },
                self.savestate.len() as u32,
                self.initial_frames,
                self.sync_type,
                self.arm9_clockdown,
                self.arm7_clockdown,
                self.interpolation as std::os::raw::c_ulong,
            )
        };
        if handle.is_null() {
            return Err("vio2sf failed to initialize NDS emulator".to_string());
        }

        self.handle = handle;
        unsafe {
            sys::twosf_scope_reset();
            sys::twosf_set_mute_mask(self.handle, self.mute_mask);
        }
        self.channel_waves = [[0.0; CHANNEL_WAVE_SAMPLES]; 16];
        self.resample_buf.clear();
        self.resample_phase = 0.0;
        self.rendered_frames = 0;
        Ok(())
    }

    fn capture_channel_waves(&mut self) {
        unsafe {
            sys::twosf_get_channel_waveforms(
                self.handle,
                self.scope_scratch.as_mut_ptr(),
                256,
            );
        }
        for ch in 0..16 {
            if (self.mute_mask & (1u32 << ch)) != 0 {
                self.channel_waves[ch].fill(0.0);
            } else {
                let slice = &self.scope_scratch[ch * 256..(ch + 1) * 256];
                capture_triggered_wave(slice, &mut self.channel_waves[ch]);
            }
        }
    }

    fn pull_native(&mut self, frames: usize) {
        let samples = frames * 2;
        if self.raw_scratch.len() < samples {
            self.raw_scratch.resize(samples, 0);
        }
        unsafe {
            sys::twosf_render(self.handle, self.raw_scratch.as_mut_ptr(), frames as u32);
        }
        self.capture_channel_waves();
        for i in 0..frames {
            let l = self.raw_scratch[i * 2] as f32;
            let r = self.raw_scratch[i * 2 + 1] as f32;
            self.resample_buf.push([l, r]);
        }
    }
}

impl AudioDecoder for TwoSfDecoder {
    fn format_name(&self) -> String {
        "2SF".to_string()
    }

    fn track_count(&self) -> usize {
        1
    }

    fn current_track(&self) -> usize {
        0
    }

    fn start_track(&mut self, _index: usize) -> Result<(), String> {
        self.reset_emulator()
    }

    fn track_metadata(&self, _index: usize) -> TrackMetadata {
        let base_name = self
            .file_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&self.file_name)
            .split('.')
            .next()
            .unwrap_or("2SF Track")
            .to_string();

        let song = self
            .main_container
            .tag("title")
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| base_name.clone());

        let game = self
            .main_container
            .tag("game")
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or(base_name);

        let author = self
            .main_container
            .tag("artist")
            .or_else(|| self.main_container.tag("composer"))
            .unwrap_or("")
            .to_string();

        let copyright = self
            .main_container
            .tag("copyright")
            .or_else(|| self.main_container.tag("year"))
            .unwrap_or("")
            .to_string();

        let comment = self
            .main_container
            .tag("comment")
            .or_else(|| self.main_container.tag("2sfby"))
            .unwrap_or("")
            .to_string();

        let length_ms = self.main_container.length_ms();
        let fade_ms = self.main_container.fade_ms();

        TrackMetadata {
            track_index: 0,
            track_count: 1,
            format: "2SF".to_string(),
            system: "Nintendo DS (vio2sf)".to_string(),
            game,
            song,
            author,
            copyright,
            comment,
            length_ms,
            intro_length_ms: None,
            loop_length_ms: None,
            play_length_ms: length_ms.unwrap_or(150_000),
            fade_length_ms: fade_ms,
        }
    }

    fn voice_names(&self) -> Vec<String> {
        (1..=16).map(|i| format!("NDS SPU Ch {i}")).collect()
    }

    fn channel_waveforms(&self, out: &mut Vec<f32>) -> usize {
        out.clear();
        for ch in 0..16 {
            out.extend_from_slice(&self.channel_waves[ch]);
        }
        16
    }

    fn has_direct_sequence(&self) -> bool { self.sseq_sequence.is_some() }

    fn channel_notes_at(&self, pos_ms: u64, out: &mut Vec<f32>) -> usize {
        if let Some(seq) = &self.sseq_sequence {
            let offset = self.sseq_onset_offset_ms.unwrap_or(320).max(0) as u64;
            if pos_ms < offset {
                let ch = seq.channel_count.clamp(1, 32);
                out.clear();
                out.resize(ch * 3, 0.0);
                for c in 0..ch {
                    out[c * 3] = -1.0;
                }
                return ch;
            }
            seq.sample_active_notes(pos_ms - offset, self.mute_mask, out)
        } else {
            0
        }
    }

    fn supports_falling_notes(&self) -> bool { self.sseq_sequence.is_some() }

    fn falling_notes_at(&self, pos_ms: u64, lookahead_ms: u64, out: &mut Vec<f32>) -> usize {
        if let Some(seq) = &self.sseq_sequence {
            let offset = self.sseq_onset_offset_ms.unwrap_or(320).max(0) as u64;
            if pos_ms < offset {
                let delay = offset - pos_ms;
                if delay >= lookahead_ms {
                    out.clear();
                    return 0;
                }
                let n = seq.collect_window_notes(0, lookahead_ms - delay, self.mute_mask, out, 384);
                let shift = delay as f32;
                for i in 0..n {
                    out[i * 5 + 3] += shift;
                    out[i * 5 + 4] += shift;
                }
                n
            } else {
                seq.collect_window_notes(pos_ms - offset, lookahead_ms, self.mute_mask, out, 384)
            }
        } else {
            0
        }
    }

    fn set_mute_mask(&mut self, mask: u32) {
        self.mute_mask = mask;
        if !self.handle.is_null() {
            unsafe {
                sys::twosf_set_mute_mask(self.handle, mask);
            }
        }
    }

    fn set_tempo(&mut self, tempo: f64) {
        self.tempo = tempo.clamp(0.25, 2.0);
    }

    fn set_stereo_depth(&mut self, _depth: f64) {}

    fn apply_decoder_settings(&mut self, settings: &DecoderSettings) {
        self.interpolation = settings.twosf_interp.min(2);
        if !self.handle.is_null() {
            unsafe {
                sys::twosf_set_interpolation(self.handle, self.interpolation);
            }
        }
    }

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        self.reset_emulator()?;
        if ms == 0 {
            return Ok(());
        }
        let target_frames = ((ms.min(300_000) as f64) * 44_100.0 / 1000.0) as usize;
        let mut remaining = target_frames;
        let mut discard = vec![0i16; 2048 * 2];
        while remaining > 0 {
            let chunk = remaining.min(2048);
            unsafe {
                sys::twosf_render(self.handle, discard.as_mut_ptr(), chunk as u32);
            }
            remaining -= chunk;
        }
        Ok(())
    }

    fn render_i16(&mut self, out: &mut [i16]) -> Result<(), String> {
        let out_frames = out.len() / 2;
        if out_frames == 0 {
            return Ok(());
        }
        let step = (44_100.0 / self.output_sample_rate as f64) * self.tempo;

        if (step - 1.0).abs() < 1e-6 && self.resample_buf.is_empty() {
            unsafe {
                sys::twosf_render(self.handle, out.as_mut_ptr(), out_frames as u32);
            }
            if self.sseq_onset_offset_ms.is_none() {
                if let Some(idx) = out.iter().position(|&s| (s as i32).abs() > 96) {
                    let frame_off = (idx / 2) as u64;
                    let onset_ms = ((self.rendered_frames + frame_off) * 1000) / self.output_sample_rate.max(1) as u64;
                    let delta = (onset_ms as i64 - self.sseq_first_ev_ms as i64).clamp(0, 3000);
                    self.sseq_onset_offset_ms = Some(delta);
                }
            }
            self.rendered_frames = self.rendered_frames.saturating_add(out_frames as u64);
            self.capture_channel_waves();
            return Ok(());
        }

        for frame_idx in 0..out_frames {
            let needed = (self.resample_phase.floor() as usize) + 2;
            while self.resample_buf.len() < needed {
                self.pull_native(512);
            }
            let idx = self.resample_phase.floor() as usize;
            let frac = (self.resample_phase - idx as f64) as f32;
            let s0 = self.resample_buf[idx];
            let s1 = self.resample_buf[idx + 1];
            let l = s0[0] + (s1[0] - s0[0]) * frac;
            let r = s0[1] + (s1[1] - s0[1]) * frac;
            out[frame_idx * 2] = l.clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            out[frame_idx * 2 + 1] = r.clamp(i16::MIN as f32, i16::MAX as f32) as i16;
            self.resample_phase += step;
        }

        let consume = self.resample_phase.floor() as usize;
        if consume > 0 && consume <= self.resample_buf.len() {
            self.resample_buf.drain(..consume);
            self.resample_phase -= consume as f64;
        }
        Ok(())
    }
}
