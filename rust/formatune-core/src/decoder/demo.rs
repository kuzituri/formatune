use crate::decoder::{capture_triggered_wave, AudioDecoder, CHANNEL_WAVE_SAMPLES};
use crate::metadata::TrackMetadata;

/// Built-in 4-channel Pure Rust 8-bit chiptune synthesizer (NES APU-inspired).
/// Lets users immediately explore Channel Mute/Solo, Tempo, Pitch, Loop/Fade,
/// and Subtrack switching out of the box—even before adding local NSF/SPC/VGM files.
pub struct DemoChiptuneDecoder {
    sample_rate: u32,
    current_track: usize,
    mute_mask: u32,
    tempo: f64,
    stereo_depth: f64,
    song_time_secs: f64,
    phase_p1: f64,
    phase_p2: f64,
    phase_tri: f64,
    lfsr: u16,
    noise_accum: f64,
    noise_sample: f32,
    channel_waves: [[f32; CHANNEL_WAVE_SAMPLES]; 4],
    ch_scratch: [Vec<f32>; 4],
}

struct DemoTrack {
    title: &'static str,
    bpm: f64,
    loop_bars: u32,
    /// MIDI note numbers (0 = rest) per 16th-note step
    lead: &'static [u8],
    harmony: &'static [u8],
    bass: &'static [u8],
    /// 0 = rest, 1 = hi-hat, 2 = snare, 3 = kick
    drums: &'static [u8],
}

const DEMO_TRACKS: &[DemoTrack] = &[
    // Track 0: Starlight Horizon (Upbeat 8-bit Overworld / Title)
    DemoTrack {
        title: "Starlight Horizon (Overworld)",
        bpm: 138.0,
        loop_bars: 4,
        lead: &[
            76, 0, 79, 0, 83, 0, 81, 79, 76, 0, 74, 0, 72, 0, 74, 0,
            76, 0, 79, 0, 84, 0, 83, 81, 79, 0, 0, 0, 74, 0, 0, 0,
            81, 0, 83, 0, 84, 0, 83, 81, 79, 0, 76, 0, 74, 0, 72, 0,
            74, 0, 76, 0, 79, 0, 74, 0, 72, 0, 0, 0, 0, 0, 71, 0,
        ],
        harmony: &[
            64, 67, 72, 67, 64, 67, 72, 67, 62, 67, 71, 67, 60, 64, 67, 64,
            64, 67, 72, 67, 65, 69, 72, 69, 62, 67, 71, 67, 62, 67, 71, 67,
            65, 69, 72, 69, 65, 69, 72, 69, 64, 67, 72, 67, 60, 64, 67, 64,
            62, 65, 69, 65, 62, 67, 71, 67, 60, 64, 67, 72, 67, 64, 62, 59,
        ],
        bass: &[
            48, 0, 48, 0, 55, 0, 48, 0, 43, 0, 43, 0, 48, 0, 43, 0,
            48, 0, 48, 0, 53, 0, 53, 0, 43, 0, 47, 0, 50, 0, 43, 0,
            45, 0, 45, 0, 53, 0, 53, 0, 48, 0, 48, 0, 45, 0, 45, 0,
            50, 0, 50, 0, 43, 0, 47, 0, 48, 0, 55, 0, 48, 0, 43, 0,
        ],
        drums: &[
            3, 1, 2, 1, 3, 1, 2, 1, 3, 1, 2, 1, 3, 1, 2, 2,
            3, 1, 2, 1, 3, 1, 2, 1, 3, 1, 2, 1, 3, 2, 2, 1,
            3, 1, 2, 1, 3, 1, 2, 1, 3, 1, 2, 1, 3, 1, 2, 1,
            3, 1, 2, 1, 3, 1, 2, 2, 3, 1, 2, 1, 3, 2, 2, 2,
        ],
    },
    // Track 1: Crystal Cavern (Atmospheric Minor Arpeggios)
    DemoTrack {
        title: "Crystal Cavern (Underground)",
        bpm: 112.0,
        loop_bars: 4,
        lead: &[
            69, 0, 0, 72, 76, 0, 74, 0, 72, 0, 71, 0, 69, 0, 0, 0,
            65, 0, 0, 69, 72, 0, 71, 0, 69, 0, 67, 0, 64, 0, 0, 0,
            69, 0, 72, 0, 76, 0, 79, 0, 76, 0, 74, 0, 72, 0, 71, 0,
            72, 0, 69, 0, 67, 0, 64, 0, 69, 0, 0, 0, 0, 0, 0, 0,
        ],
        harmony: &[
            57, 60, 64, 69, 64, 60, 57, 60, 55, 59, 62, 67, 62, 59, 55, 59,
            53, 57, 60, 65, 60, 57, 53, 57, 52, 55, 59, 64, 59, 55, 52, 55,
            57, 60, 64, 69, 64, 60, 57, 60, 53, 57, 60, 65, 60, 57, 53, 57,
            55, 59, 62, 67, 52, 56, 59, 64, 57, 60, 64, 69, 64, 60, 57, 52,
        ],
        bass: &[
            45, 0, 0, 0, 45, 0, 52, 0, 43, 0, 0, 0, 43, 0, 50, 0,
            41, 0, 0, 0, 41, 0, 48, 0, 40, 0, 0, 0, 40, 0, 47, 0,
            45, 0, 0, 0, 45, 0, 52, 0, 41, 0, 0, 0, 41, 0, 48, 0,
            43, 0, 0, 0, 40, 0, 44, 0, 45, 0, 0, 0, 45, 0, 40, 0,
        ],
        drums: &[
            3, 0, 1, 0, 0, 0, 1, 0, 3, 0, 1, 0, 2, 0, 1, 0,
            3, 0, 1, 0, 0, 0, 1, 0, 3, 0, 1, 0, 2, 0, 1, 1,
            3, 0, 1, 0, 2, 0, 1, 0, 3, 0, 1, 0, 2, 0, 1, 0,
            3, 0, 1, 0, 2, 0, 1, 0, 3, 0, 1, 1, 2, 0, 1, 0,
        ],
    },
    // Track 2: Final Circuit (High-Energy Boss Theme)
    DemoTrack {
        title: "Final Circuit (Boss Rush)",
        bpm: 164.0,
        loop_bars: 4,
        lead: &[
            76, 76, 0, 79, 0, 78, 76, 74, 76, 0, 79, 0, 83, 0, 81, 0,
            79, 79, 0, 81, 0, 79, 78, 76, 74, 0, 71, 0, 74, 0, 76, 0,
            83, 83, 0, 84, 0, 83, 81, 79, 78, 0, 81, 0, 79, 0, 76, 0,
            74, 76, 78, 79, 81, 83, 81, 79, 76, 0, 0, 0, 71, 74, 76, 0,
        ],
        harmony: &[
            64, 67, 71, 67, 64, 67, 71, 67, 64, 67, 71, 67, 64, 67, 71, 67,
            60, 64, 67, 64, 60, 64, 67, 64, 62, 66, 69, 66, 62, 66, 69, 66,
            64, 67, 71, 67, 60, 64, 67, 64, 62, 66, 69, 66, 59, 63, 66, 63,
            60, 64, 67, 64, 62, 66, 69, 66, 64, 67, 71, 76, 71, 67, 64, 59,
        ],
        bass: &[
            40, 40, 52, 40, 40, 52, 40, 43, 40, 40, 52, 40, 47, 45, 43, 42,
            48, 48, 60, 48, 48, 60, 48, 50, 50, 50, 62, 50, 50, 47, 45, 43,
            40, 40, 52, 40, 48, 48, 60, 48, 50, 50, 62, 50, 47, 47, 59, 47,
            48, 48, 50, 50, 52, 52, 50, 47, 40, 40, 52, 40, 43, 45, 47, 42,
        ],
        drums: &[
            3, 1, 2, 1, 3, 3, 2, 1, 3, 1, 2, 1, 3, 1, 2, 2,
            3, 1, 2, 1, 3, 3, 2, 1, 3, 1, 2, 2, 3, 2, 2, 1,
            3, 1, 2, 1, 3, 3, 2, 1, 3, 1, 2, 1, 3, 1, 2, 2,
            3, 2, 3, 2, 3, 2, 2, 2, 3, 1, 2, 1, 2, 2, 2, 2,
        ],
    },
];

impl DemoChiptuneDecoder {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            current_track: 0,
            mute_mask: 0,
            tempo: 1.0,
            stereo_depth: 0.25,
            song_time_secs: 0.0,
            phase_p1: 0.0,
            phase_p2: 0.0,
            phase_tri: 0.0,
            lfsr: 0xACE1,
            noise_accum: 0.0,
            noise_sample: 0.0,
            channel_waves: [[0.0; CHANNEL_WAVE_SAMPLES]; 4],
            ch_scratch: [Vec::new(), Vec::new(), Vec::new(), Vec::new()],
        }
    }

    fn midi_to_hz(note: u8) -> f64 {
        440.0 * 2.0_f64.powf((note as f64 - 69.0) / 12.0)
    }

    fn track_loop_ms(track: &DemoTrack) -> u64 {
        let secs_per_beat = 60.0 / track.bpm;
        let secs_per_bar = secs_per_beat * 4.0;
        (secs_per_bar * track.loop_bars as f64 * 1000.0).round() as u64
    }
}

impl AudioDecoder for DemoChiptuneDecoder {
    fn format_name(&self) -> String {
        "CHIP".to_string()
    }

    fn track_count(&self) -> usize {
        DEMO_TRACKS.len()
    }

    fn current_track(&self) -> usize {
        self.current_track
    }

    fn start_track(&mut self, index: usize) -> Result<(), String> {
        self.current_track = index.min(DEMO_TRACKS.len() - 1);
        self.song_time_secs = 0.0;
        self.phase_p1 = 0.0;
        self.phase_p2 = 0.0;
        self.phase_tri = 0.0;
        self.lfsr = 0xACE1;
        self.channel_waves = [[0.0; CHANNEL_WAVE_SAMPLES]; 4];
        Ok(())
    }

    fn track_metadata(&self, index: usize) -> TrackMetadata {
        let idx = index.min(DEMO_TRACKS.len() - 1);
        let t = &DEMO_TRACKS[idx];
        let loop_ms = Self::track_loop_ms(t);
        TrackMetadata {
            track_index: idx,
            track_count: DEMO_TRACKS.len(),
            format: "DEMO".to_string(),
            system: "Formatune 8-bit APU (Built-in)".to_string(),
            game: "Formatune Chiptune Showcase".to_string(),
            song: t.title.to_string(),
            author: "Formatune Synth Engine".to_string(),
            copyright: "Built-in Demo".to_string(),
            comment: "4-channel real-time Rust chiptune demo — test Mute/Solo, Tempo, Pitch & Loop!".to_string(),
            length_ms: None,
            intro_length_ms: Some(0),
            loop_length_ms: Some(loop_ms),
            play_length_ms: loop_ms * 2,
            fade_length_ms: Some(6_000),
        }
    }

    fn voice_names(&self) -> Vec<String> {
        vec![
            "Pulse 1 (Lead)".to_string(),
            "Pulse 2 (Arp)".to_string(),
            "Triangle (Bass)".to_string(),
            "Noise (Drums)".to_string(),
        ]
    }

    fn channel_waveforms(&self, out: &mut Vec<f32>) -> usize {
        out.clear();
        for ch in &self.channel_waves {
            out.extend_from_slice(ch);
        }
        4
    }

    fn set_mute_mask(&mut self, mask: u32) {
        self.mute_mask = mask;
    }

    fn supports_independent_tempo(&self) -> bool { true }

    fn set_tempo(&mut self, tempo: f64) {
        self.tempo = tempo.clamp(0.25, 4.0);
    }

    fn set_stereo_depth(&mut self, depth: f64) {
        self.stereo_depth = depth.clamp(0.0, 1.0);
    }

    fn seek_ms(&mut self, ms: u64) -> Result<(), String> {
        self.song_time_secs = (ms as f64) / 1000.0;
        Ok(())
    }

    fn render_i16(&mut self, out: &mut [i16]) -> Result<(), String> {
        let track = &DEMO_TRACKS[self.current_track];
        let sr = self.sample_rate as f64;
        let step_dur = 60.0 / track.bpm / 4.0; // 16th-note duration
        let dt_audio = 1.0 / sr;
        let dt_song = dt_audio * self.tempo;
        let frames = out.len() / 2;

        let mute_p1 = (self.mute_mask & 1) != 0;
        let mute_p2 = (self.mute_mask & 2) != 0;
        let mute_tri = (self.mute_mask & 4) != 0;
        let mute_noise = (self.mute_mask & 8) != 0;
        let pan = (0.15 + 0.35 * self.stereo_depth) as f32;

        for buf in &mut self.ch_scratch {
            if buf.len() != frames {
                buf.resize(frames, 0.0);
            }
        }

        for i in 0..frames {
            let total_steps = (self.song_time_secs / step_dur).floor() as usize;
            let step_frac = ((self.song_time_secs / step_dur) % 1.0) as f32;
            let idx = total_steps % track.lead.len();

            // 1. Pulse 1 (Lead) - 25% duty cycle with crisp decay
            let s_p1 = if !mute_p1 && track.lead[idx] > 0 {
                let freq = Self::midi_to_hz(track.lead[idx]);
                self.phase_p1 = (self.phase_p1 + freq * dt_audio) % 1.0;
                let wave = if self.phase_p1 < 0.25 { 1.0 } else { -1.0 };
                let env = (1.0 - step_frac * 0.65).max(0.2);
                wave * env * 0.24
            } else {
                0.0
            };

            // 2. Pulse 2 (Harmony / Arp) - 50% duty cycle softer
            let s_p2 = if !mute_p2 && track.harmony[idx] > 0 {
                let freq = Self::midi_to_hz(track.harmony[idx]);
                self.phase_p2 = (self.phase_p2 + freq * dt_audio) % 1.0;
                let wave = if self.phase_p2 < 0.5 { 1.0 } else { -1.0 };
                let env = (1.0 - step_frac * 0.85).max(0.08);
                wave * env * 0.14
            } else {
                0.0
            };

            // 3. Triangle (Bass) - 4-bit quantized NES-like triangle
            let s_tri = if !mute_tri && track.bass[idx] > 0 {
                let freq = Self::midi_to_hz(track.bass[idx]);
                self.phase_tri = (self.phase_tri + freq * dt_audio) % 1.0;
                let raw = 4.0 * (self.phase_tri - 0.5).abs() - 1.0;
                let quant = ((raw as f32) * 7.5).round() / 7.5;
                let env = if step_frac < 0.9 { 1.0 } else { (1.0 - step_frac) * 10.0 };
                quant * env * 0.30
            } else {
                0.0
            };

            // 4. Noise (Drums) - LFSR noise with drum envelopes
            let s_noise = if !mute_noise && track.drums[idx] > 0 {
                let drum = track.drums[idx];
                let (rate, decay, amp) = match drum {
                    1 => (14_000.0, 0.22, 0.10), // Hi-hat
                    2 => (5_500.0, 0.55, 0.22),  // Snare
                    _ => (1_200.0, 0.35, 0.28),  // Kick
                };
                self.noise_accum += rate * dt_audio;
                if self.noise_accum >= 1.0 {
                    self.noise_accum -= self.noise_accum.floor();
                    let bit = ((self.lfsr >> 0) ^ (self.lfsr >> 1)) & 1;
                    self.lfsr = (self.lfsr >> 1) | (bit << 14);
                    self.noise_sample = if (self.lfsr & 1) != 0 { 1.0 } else { -1.0 };
                }
                let env = (1.0 - step_frac / decay).max(0.0);
                self.noise_sample * env * env * amp
            } else {
                0.0
            };

            self.ch_scratch[0][i] = (s_p1 * 2.8).clamp(-1.0, 1.0);
            self.ch_scratch[1][i] = (s_p2 * 3.6).clamp(-1.0, 1.0);
            self.ch_scratch[2][i] = (s_tri * 2.4).clamp(-1.0, 1.0);
            self.ch_scratch[3][i] = (s_noise * 2.8).clamp(-1.0, 1.0);

            // Stereo panning for lively retro soundstage
            let left = s_p1 * (0.5 + pan) + s_p2 * (0.5 - pan) + s_tri * 0.5 + s_noise * 0.5;
            let right = s_p1 * (0.5 - pan) + s_p2 * (0.5 + pan) + s_tri * 0.5 + s_noise * 0.5;

            out[i * 2] = (left.clamp(-0.98, 0.98) * 32767.0) as i16;
            out[i * 2 + 1] = (right.clamp(-0.98, 0.98) * 32767.0) as i16;

            self.song_time_secs += dt_song;
        }

        for v in 0..4 {
            capture_triggered_wave(&self.ch_scratch[v], &mut self.channel_waves[v]);
        }

        Ok(())
    }
}
