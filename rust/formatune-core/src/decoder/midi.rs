use std::io::Cursor;
use std::sync::{Arc, Mutex, OnceLock};

use rustysynth::{MidiFile, MidiFileSequencer, SoundFont, Synthesizer, SynthesizerSettings};

use crate::decoder::AudioDecoder;
use crate::dsp::sequence::{parse_smf_sequence, SequenceTimeline};
use crate::metadata::TrackMetadata;

static LOADED_SF2: OnceLock<Mutex<Option<(String, Arc<SoundFont>)>>> = OnceLock::new();

fn sf2_slot() -> &'static Mutex<Option<(String, Arc<SoundFont>)>> {
    LOADED_SF2.get_or_init(|| Mutex::new(None))
}

pub fn set_soundfont(bytes: &[u8], name: &str) -> Result<(), String> {
    let mut cursor = Cursor::new(bytes);
    let sf = SoundFont::new(&mut cursor)
        .map_err(|e| format!("Invalid SoundFont (.sf2): {e}"))?;
    let mut guard = sf2_slot()
        .lock()
        .map_err(|_| "SoundFont lock poisoned".to_string())?;
    *guard = Some((name.to_string(), Arc::new(sf)));
    Ok(())
}

pub fn has_soundfont() -> bool {
    sf2_slot()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|_| true))
        .unwrap_or(false)
}

pub fn soundfont_name() -> String {
    sf2_slot()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|(n, _)| n.clone()))
        .unwrap_or_default()
}

/// Pure-Rust MIDI (.mid / .smf) + SoundFont2 (.sf2) decoder powered by `rustysynth` (MIT).
pub struct MidiDecoder {
    sequencer: MidiFileSequencer,
    midi_file: Arc<MidiFile>,
    file_name: String,
    sf_name: String,
    sample_rate: u32,
    duration_ms: u64,
    mute_mask: u32,
    tempo: f64,
    left_buf: Vec<f32>,
    right_buf: Vec<f32>,
    scope_ring: [[f32; 256]; 2],
    scope_pos: usize,
    channel_waves: [[f32; crate::decoder::CHANNEL_WAVE_SAMPLES]; 2],
    sequence: Option<SequenceTimeline>,
}

impl MidiDecoder {
    pub fn open_bytes(data: &[u8], sample_rate: u32, file_name: &str) -> Result<Self, String> {
        let (sf_name, sf) = sf2_slot()
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .ok_or_else(|| {
                "MIDI playback requires a SoundFont (.sf2) — tap 'Set SF2' in Library to load one"
                    .to_string()
            })?;

        let sequence = parse_smf_sequence(data);
        let mut cursor = Cursor::new(data);
        let midi_file = Arc::new(
            MidiFile::new(&mut cursor).map_err(|e| format!("Invalid MIDI file: {e}"))?,
        );
        let duration_ms = (midi_file.get_length().max(1.0) * 1000.0).round() as u64;

        let mut settings = SynthesizerSettings::new(sample_rate as i32);
        settings.enable_reverb_and_chorus = true;
        let synth = Synthesizer::new(&sf, &settings)
            .map_err(|e| format!("RustySynth init failed: {e}"))?;

        let mut sequencer = MidiFileSequencer::new(synth);
        sequencer.play(&midi_file, true);

        Ok(Self {
            sequencer,
            midi_file,
            file_name: file_name.to_string(),
            sf_name,
            sample_rate,
            duration_ms,
            mute_mask: 0,
            tempo: 1.0,
            left_buf: Vec::new(),
            right_buf: Vec::new(),
            scope_ring: [[0.0; 256]; 2],
            scope_pos: 0,
            channel_waves: [[0.0; crate::decoder::CHANNEL_WAVE_SAMPLES]; 2],
            sequence,
        })
    }

    fn apply_mute_mask(&mut self) {}
}

impl AudioDecoder for MidiDecoder {
    fn format_name(&self) -> String {
        "MIDI".to_string()
    }

    fn track_count(&self) -> usize {
        1
    }

    fn current_track(&self) -> usize {
        0
    }

    fn start_track(&mut self, _index: usize) -> Result<(), String> {
        self.sequencer.play(&self.midi_file, true);
        self.sequencer.set_speed(self.tempo);
        self.apply_mute_mask();
        self.scope_ring = [[0.0; 256]; 2];
        self.scope_pos = 0;
        self.channel_waves = [[0.0; crate::decoder::CHANNEL_WAVE_SAMPLES]; 2];
        Ok(())
    }

    fn track_metadata(&self, _index: usize) -> TrackMetadata {
        let base_name = self
            .file_name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&self.file_name)
            .split('.')
            .next()
            .unwrap_or("MIDI Track")
            .to_string();

        TrackMetadata {
            track_index: 0,
            track_count: 1,
            format: "MIDI".to_string(),
            system: format!("General MIDI • {}", self.sf_name),
            game: base_name.clone(),
            song: base_name,
            author: String::new(),
            copyright: String::new(),
            comment: format!("RustySynth SoundFont2 • {} Hz", self.sample_rate),
            length_ms: Some(self.duration_ms),
            intro_length_ms: None,
            loop_length_ms: None,
            play_length_ms: self.duration_ms,
            fade_length_ms: Some(4_000),
        }
    }

    fn voice_names(&self) -> Vec<String> {
        vec!["Left".to_string(), "Right".to_string()]
    }

    fn channel_waveforms(&self, out: &mut Vec<f32>) -> usize {
        out.clear();
        for ch in 0..2 {
            out.extend_from_slice(&self.channel_waves[ch]);
        }
        2
    }

    fn has_direct_sequence(&self) -> bool { self.sequence.is_some() }

    fn channel_notes_at(&self, pos_ms: u64, out: &mut Vec<f32>) -> usize {
        if let Some(seq) = &self.sequence {
            seq.sample_active_notes(pos_ms, self.mute_mask, out)
        } else {
            0
        }
    }

    fn supports_falling_notes(&self) -> bool { self.sequence.is_some() }

    fn falling_notes_at(&self, pos_ms: u64, lookahead_ms: u64, out: &mut Vec<f32>) -> usize {
        if let Some(seq) = &self.sequence {
            seq.collect_window_notes(pos_ms, lookahead_ms, self.mute_mask, out, 384)
        } else {
            0
        }
    }

    fn set_mute_mask(&mut self, mask: u32) {
        self.mute_mask = mask;
        self.apply_mute_mask();
    }

    fn supports_independent_tempo(&self) -> bool { true }

    fn set_tempo(&mut self, tempo: f64) {
        self.tempo = tempo.clamp(0.25, 4.0);
        self.sequencer.set_speed(self.tempo);
    }

    fn set_stereo_depth(&mut self, _depth: f64) {}

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        // Restart and fast-forward silently if needed
        self.sequencer.play(&self.midi_file, true);
        self.sequencer.set_speed(self.tempo);
        self.apply_mute_mask();
        let target_frames = ((ms.min(300_000) as f64) * (self.sample_rate as f64) / 1000.0) as usize;
        let mut skip_l = vec![0.0f32; 1024];
        let mut skip_r = vec![0.0f32; 1024];
        let mut skipped = 0usize;
        while skipped < target_frames {
            let chunk = (target_frames - skipped).min(1024);
            self.sequencer.render(&mut skip_l[..chunk], &mut skip_r[..chunk]);
            skipped += chunk;
        }
        Ok(())
    }

    fn render_i16(&mut self, out: &mut [i16]) -> Result<(), String> {
        let frames = out.len() / 2;
        if frames == 0 {
            return Ok(());
        }
        if self.left_buf.len() < frames {
            self.left_buf.resize(frames, 0.0);
            self.right_buf.resize(frames, 0.0);
        }

        self.sequencer
            .render(&mut self.left_buf[..frames], &mut self.right_buf[..frames]);

        let mute_l = (self.mute_mask & 1) != 0;
        let mute_r = (self.mute_mask & 2) != 0;

        let step = (frames / 256).max(1);
        for i in (0..frames).step_by(step) {
            let idx = self.scope_pos & 255;
            self.scope_ring[0][idx] = if mute_l {
                0.0
            } else {
                self.left_buf[i].clamp(-1.0, 1.0)
            };
            self.scope_ring[1][idx] = if mute_r {
                0.0
            } else {
                self.right_buf[i].clamp(-1.0, 1.0)
            };
            self.scope_pos = self.scope_pos.wrapping_add(1);
        }
        let mut linear = [0.0f32; 256];
        for ch in 0..2 {
            if (self.mute_mask & (1u32 << ch)) != 0 {
                self.channel_waves[ch].fill(0.0);
                continue;
            }
            let start = self.scope_pos & 255;
            for j in 0..256 {
                linear[j] = self.scope_ring[ch][(start + j) & 255];
            }
            crate::decoder::capture_triggered_wave(&linear, &mut self.channel_waves[ch]);
        }
        for i in 0..frames {
            let l = if mute_l {
                0
            } else {
                (self.left_buf[i].clamp(-1.0, 1.0) * 32767.0).round() as i16
            };
            let r = if mute_r {
                0
            } else {
                (self.right_buf[i].clamp(-1.0, 1.0) * 32767.0).round() as i16
            };
            out[i * 2] = l;
            out[i * 2 + 1] = r;
        }
        Ok(())
    }
}
