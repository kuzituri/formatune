//! Direct sequence-data parsers for piano roll visualization.
//! Extracts exact note events from:
//! - Standard MIDI Files (SMF Format 0 / 1)
//! - Nintendo SNES N-SPC driver inside `.spc` RAM dumps
//! - Nintendo DS Nitro Composer (`SSEQ` / `SDAT`) inside `.2sf` ROM/RAM dumps

mod nspc;
mod smf;
mod sseq;

pub use nspc::parse_nspc_sequence;
pub use smf::parse_smf_sequence;
pub use sseq::{parse_nitro_sdat_sseq, parse_nitro_sseq_sequence};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoteEvent {
    pub channel: u8,
    pub midi_note: u8,
    pub velocity: f32,
    pub start_ms: u64,
    pub end_ms: u64,
}

#[derive(Debug, Clone)]
pub struct SequenceTimeline {
    pub channel_count: usize,
    pub events: Vec<NoteEvent>,
    pub loop_start_ms: Option<u64>,
    pub total_ms: u64,
}

impl SequenceTimeline {
    pub fn sample_active_notes(&self, pos_ms: u64, mute_mask: u32, out: &mut Vec<f32>) -> usize {
        let ch_count = self.channel_count.clamp(1, 32);
        out.clear();
        out.resize(ch_count * 3, 0.0);
        for c in 0..ch_count {
            out[c * 3] = -1.0;
        }
        if self.events.is_empty() || self.total_ms == 0 {
            return ch_count;
        }

        let effective_ms = if pos_ms >= self.total_ms {
            let ls = self.loop_start_ms.unwrap_or(0).min(self.total_ms.saturating_sub(1));
            let loop_len = (self.total_ms - ls).max(1);
            ls + ((pos_ms - ls) % loop_len)
        } else {
            pos_ms
        };

        // Track the newest active note per channel with unique event ID for retrigger separation
        let mut best_start = [0u64; 32];
        let mut has_note = [false; 32];

        for (ev_idx, ev) in self.events.iter().enumerate() {
            let c = ev.channel as usize;
            if c >= ch_count {
                continue;
            }
            if c < 32 && ((mute_mask >> c) & 1) != 0 {
                continue;
            }
            if ev.start_ms <= effective_ms && effective_ms < ev.end_ms {
                if !has_note[c] || ev.start_ms >= best_start[c] {
                    has_note[c] = true;
                    best_start[c] = ev.start_ms;
                    out[c * 3] = (ev.midi_note as f32).clamp(12.0, 115.0);
                    out[c * 3 + 1] = ev.velocity.clamp(0.1, 1.0);
                    out[c * 3 + 2] = ((ev_idx % 65535) + 1) as f32;
                }
            }
        }
        ch_count
    }

    /// Collects all notes overlapping `[pos_ms, pos_ms + lookahead_ms)` for falling piano roll rendering.
    /// Each note is written as 5 floats: `[channel, midi_note, velocity, rel_start_ms, rel_end_ms]`.
    /// Handles loop wrap seamlessly when `pos_ms + lookahead_ms` crosses `total_ms`.
    pub fn collect_window_notes(
        &self,
        pos_ms: u64,
        lookahead_ms: u64,
        mute_mask: u32,
        out: &mut Vec<f32>,
        max_notes: usize,
    ) -> usize {
        out.clear();
        if self.events.is_empty() || self.total_ms == 0 || lookahead_ms == 0 || max_notes == 0 {
            return 0;
        }
        let ch_count = self.channel_count.clamp(1, 32);
        let ls = self.loop_start_ms.unwrap_or(0).min(self.total_ms.saturating_sub(1));
        let loop_len = (self.total_ms - ls).max(1);

        let effective_ms = if pos_ms >= self.total_ms {
            ls + ((pos_ms - ls) % loop_len)
        } else {
            pos_ms
        };

        let mut count = 0usize;
        let push_pass = |win_start: u64, win_end: u64, time_offset: f32, out: &mut Vec<f32>, count: &mut usize| {
            for ev in &self.events {
                if *count >= max_notes {
                    break;
                }
                let c = ev.channel as usize;
                if c >= ch_count {
                    continue;
                }
                if c < 32 && ((mute_mask >> c) & 1) != 0 {
                    continue;
                }
                if ev.end_ms > win_start && ev.start_ms < win_end {
                    let rel_start = (ev.start_ms as f64 - win_start as f64) as f32 + time_offset;
                    let rel_end = (ev.end_ms as f64 - win_start as f64) as f32 + time_offset;
                    out.push(c as f32);
                    out.push((ev.midi_note as f32).clamp(12.0, 115.0));
                    out.push(ev.velocity.clamp(0.15, 1.0));
                    out.push(rel_start);
                    out.push(rel_end);
                    *count += 1;
                }
            }
        };

        // Pass 0: current cycle [effective_ms, min(total_ms, effective_ms + lookahead_ms))
        let pass0_end = effective_ms.saturating_add(lookahead_ms);
        push_pass(effective_ms, pass0_end.min(self.total_ms), 0.0, out, &mut count);

        // Pass 1..2: wrapped cycles if lookahead crosses total_ms
        if pass0_end > self.total_ms && count < max_notes {
            let mut rem = pass0_end - self.total_ms;
            let mut offset = (self.total_ms - effective_ms) as f32;
            for _ in 0..2 {
                if rem == 0 || count >= max_notes {
                    break;
                }
                let seg_end = ls.saturating_add(rem).min(self.total_ms);
                push_pass(ls, seg_end, offset, out, &mut count);
                let consumed = seg_end.saturating_sub(ls);
                if consumed == 0 {
                    break;
                }
                rem = rem.saturating_sub(consumed);
                offset += consumed as f32;
            }
        }

        count
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smf_parser_extracts_exact_notes_and_samples_active() {
        // Minimal Format 0 SMF: 480 TPQN, 120 BPM (500000 us), C4 (60) for 1 quarter note (500ms)
        let mut smf = Vec::new();
        smf.extend_from_slice(b"MThd");
        smf.extend_from_slice(&6u32.to_be_bytes());
        smf.extend_from_slice(&0u16.to_be_bytes()); // format 0
        smf.extend_from_slice(&1u16.to_be_bytes()); // 1 track
        smf.extend_from_slice(&480u16.to_be_bytes()); // 480 tpqn

        let mut trk = Vec::new();
        trk.extend_from_slice(&[0x00, 0x90, 60, 100]); // t=0: ch0 NoteOn C4 vel=100
        trk.extend_from_slice(&[0x83, 0x60, 0x80, 60, 0]); // t=480 (500ms): ch0 NoteOff C4
        trk.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]); // End of track

        smf.extend_from_slice(b"MTrk");
        smf.extend_from_slice(&(trk.len() as u32).to_be_bytes());
        smf.extend_from_slice(&trk);

        let tl = parse_smf_sequence(&smf).expect("SMF should parse");
        assert_eq!(tl.events.len(), 1);
        assert_eq!(tl.events[0].midi_note, 60);
        assert_eq!(tl.events[0].start_ms, 0);
        assert_eq!(tl.events[0].end_ms, 500);

        let mut out = Vec::new();
        let ch = tl.sample_active_notes(250, 0, &mut out);
        assert_eq!(ch, 1);
        assert_eq!(out[0], 60.0);
        assert!(out[1] > 0.7);
    }

    #[test]
    fn nspc_parser_detects_and_parses_synthetic_spc_ram() {
        let mut spc = vec![0u8; 0x10100];
        spc[0..11].copy_from_slice(b"SNES-SPC700");
        let ram = &mut spc[0x100..0x10100];

        // Song phrase table at 0x1000: [0x1010, 0x0000]
        ram[0x1000..0x1002].copy_from_slice(&0x1010u16.to_le_bytes());
        ram[0x1002..0x1004].copy_from_slice(&0x0000u16.to_le_bytes());

        // Pattern at 0x1010: ch0 -> 0x1030, ch1 -> 0x1050
        ram[0x1010..0x1012].copy_from_slice(&0x1030u16.to_le_bytes());
        ram[0x1012..0x1014].copy_from_slice(&0x1050u16.to_le_bytes());

        // Track 0 at 0x1030: tempo $E7 0x30, dur 24, C4 ($80+36=$A4), E4 ($A8), G4 ($AB), end $00
        let t0 = [0xE7u8, 0x30, 24, 0x7F, 0xA4, 0xA8, 0xAB, 0x00];
        ram[0x1030..0x1030 + t0.len()].copy_from_slice(&t0);

        // Track 1 at 0x1050: dur 48, C3 ($98), G3 ($9F), end $00
        let t1 = [48u8, 0x7F, 0x98, 0x9F, 0x00];
        ram[0x1050..0x1050 + t1.len()].copy_from_slice(&t1);

        let tl = parse_nspc_sequence(&spc).expect("N-SPC should be detected and parsed");
        assert_eq!(tl.channel_count, 8);
        assert!(tl.events.iter().any(|e| e.channel == 0 && e.midi_note == 60));
        assert!(tl.events.iter().any(|e| e.channel == 1 && e.midi_note == 48));
    }

    #[test]
    fn nitro_sseq_parser_detects_and_parses_sseq_chunk() {
        let mut sseq = Vec::new();
        sseq.extend_from_slice(b"SSEQ");
        sseq.extend_from_slice(&[0xFF, 0xFE, 0x00, 0x01]); // BOM + version
        sseq.extend_from_slice(&64u32.to_le_bytes()); // file size
        sseq.extend_from_slice(&16u16.to_le_bytes()); // header size
        sseq.extend_from_slice(&1u16.to_le_bytes()); // block count
        sseq.extend_from_slice(b"DATA");
        sseq.extend_from_slice(&48u32.to_le_bytes());
        sseq.extend_from_slice(&0x1Cu32.to_le_bytes()); // data offset = 28

        // SSEQ bytecode at offset 0x1C: Tempo 120, C4 vel 100 dur 48, Rest 48, E4 vel 100 dur 48, G4, C5, End
        let code = [
            0xE1u8, 120, 0, // Tempo 120 BPM
            60, 100, 48, // C4
            0x80, 48, // Rest 48
            64, 100, 48, // E4
            0x80, 48,
            67, 100, 48, // G4
            0x80, 48,
            72, 100, 48, // C5
            0xFF,
        ];
        sseq.extend_from_slice(&code);

        let tl = parse_nitro_sseq_sequence(&sseq, &[]).expect("SSEQ should parse");
        assert_eq!(tl.events.len(), 4);
        assert_eq!(tl.events[0].midi_note, 60);
        assert_eq!(tl.events[1].midi_note, 64);
        assert_eq!(tl.events[2].midi_note, 67);
        assert_eq!(tl.events[3].midi_note, 72);
    }

    #[test]
    fn nitro_sseq_note_wait_advances_time_without_explicit_rest() {
        let mut sseq = Vec::new();
        sseq.extend_from_slice(b"SSEQ");
        sseq.extend_from_slice(&[0xFF, 0xFE, 0x00, 0x01]);
        sseq.extend_from_slice(&64u32.to_le_bytes());
        sseq.extend_from_slice(&16u16.to_le_bytes());
        sseq.extend_from_slice(&1u16.to_le_bytes());
        sseq.extend_from_slice(b"DATA");
        sseq.extend_from_slice(&48u32.to_le_bytes());
        sseq.extend_from_slice(&0x1Cu32.to_le_bytes());
        let code = [
            0xE1u8, 120, 0, // 120 BPM (48 ticks = 500ms)
            0xC7, 1,        // Note Wait ON
            60, 100, 48,    // C4: 0..500ms
            64, 100, 48,    // E4: 500..1000ms
            67, 100, 48,    // G4: 1000..1500ms
            72, 100, 48,    // C5: 1500..2000ms
            0xFF,
        ];
        sseq.extend_from_slice(&code);
        let tl = parse_nitro_sseq_sequence(&sseq, &[]).expect("SSEQ note wait should parse");
        assert_eq!(tl.events.len(), 4);
        assert_eq!(tl.events[0].start_ms, 0);
        assert_eq!(tl.events[1].start_ms, 500);
        assert_eq!(tl.events[2].start_ms, 1000);
        assert_eq!(tl.events[3].start_ms, 1500);
    }

    #[test]
    fn sequence_timeline_collect_window_notes_wraps_across_loop() {
        let tl = SequenceTimeline {
            channel_count: 2,
            events: vec![
                NoteEvent { channel: 0, midi_note: 60, velocity: 0.8, start_ms: 0, end_ms: 500 },
                NoteEvent { channel: 1, midi_note: 64, velocity: 0.9, start_ms: 800, end_ms: 1000 },
            ],
            loop_start_ms: Some(0),
            total_ms: 1000,
        };
        let mut out = Vec::new();
        let n = tl.collect_window_notes(900, 500, 0, &mut out, 64);
        assert_eq!(n, 2);
        // Active note at 800..1000 -> rel -100..+100
        assert_eq!(out[1], 64.0);
        assert_eq!(out[3], -100.0);
        assert_eq!(out[4], 100.0);
        // Wrapped note at 0..500 -> rel +100..+600
        assert_eq!(out[6], 60.0);
        assert_eq!(out[8], 100.0);
        assert_eq!(out[9], 600.0);
    }
}