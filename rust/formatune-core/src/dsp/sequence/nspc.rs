use super::{NoteEvent, SequenceTimeline};

// ============================================================================
// 2. Nintendo SNES N-SPC Driver Sequence Parser (.spc RAM)
// ============================================================================

fn read_u16_le(ram: &[u8], addr: usize) -> u16 {
    if addr + 1 >= ram.len() {
        return 0;
    }
    u16::from_le_bytes([ram[addr], ram[addr + 1]])
}

/// Standard Nintendo N-SPC VCMD ($E0..$FF) argument byte length table.
fn nspc_vcmd_len(cmd: u8) -> Option<usize> {
    match cmd {
        0xE0 => Some(1), // Instrument
        0xE1 => Some(1), // Pan
        0xE2 => Some(2), // Pan fade
        0xE3 => Some(3), // Vibrato on
        0xE4 => Some(0), // Vibrato off
        0xE5 => Some(1), // Master volume
        0xE6 => Some(2), // Master volume fade
        0xE7 => Some(1), // Tempo
        0xE8 => Some(2), // Tempo fade
        0xE9 => Some(1), // Global transpose
        0xEA => Some(1), // Channel transpose
        0xEB => Some(3), // Tremolo on
        0xEC => Some(0), // Tremolo off
        0xED => Some(1), // Channel volume
        0xEE => Some(2), // Channel volume fade
        0xEF => Some(3), // Call subroutine (addr_lo, addr_hi, count)
        0xF0 => Some(1), // Vibrato fade
        0xF1 => Some(3), // Pitch envelope (to)
        0xF2 => Some(3), // Pitch envelope (from)
        0xF3 => Some(0), // Pitch envelope off
        0xF4 => Some(1), // Tuning
        0xF5 => Some(3), // Echo volume
        0xF6 => Some(0), // Echo off
        0xF7 => Some(3), // Echo params
        0xF8 => Some(3), // Echo volume fade
        0xF9 => Some(3), // Pitch slide
        0xFA => Some(1), // Percussion patch base
        0xFB => Some(2), // Extension
        _ => None,
    }
}

/// Validates whether `start_addr` in 64KB SPC RAM looks like a real N-SPC track stream.
fn score_nspc_track(ram: &[u8], start_addr: usize) -> Option<usize> {
    if start_addr < 0x0200 || start_addr >= 0xFFE0 {
        return None;
    }
    let mut pc = start_addr;
    let mut notes = 0usize;
    let mut steps = 0usize;
    let mut saw_dur = false;

    while steps < 256 && pc < 0x10000 {
        let b = ram[pc];
        pc += 1;
        steps += 1;

        if b == 0x00 {
            return if notes >= 2 { Some(notes) } else { None };
        } else if b <= 0x7F {
            // Duration byte (optionally followed by velocity/quantize byte < 0x80)
            saw_dur = true;
            if pc < 0x10000 && ram[pc] < 0x80 && ram[pc] != 0x00 {
                pc += 1;
            }
        } else if b <= 0xC7 {
            if !saw_dur && notes == 0 {
                return None;
            }
            notes += 1;
        } else if b == 0xC8 || b == 0xC9 || (0xCA..=0xDF).contains(&b) {
            // Tie / Rest / Percussion
            if !saw_dur && notes == 0 && b != 0xC9 {
                return None;
            }
        } else if let Some(arg_len) = nspc_vcmd_len(b) {
            if pc + arg_len > 0x10000 {
                return None;
            }
            if b == 0xEF {
                let sub_addr = read_u16_le(ram, pc) as usize;
                let count = ram[pc + 2];
                if sub_addr < 0x0200 || sub_addr >= 0xFFE0 || count == 0 {
                    return None;
                }
            }
            pc += arg_len;
        } else {
            return None;
        }
    }
    if notes >= 4 { Some(notes) } else { None }
}

/// Scans 64KB SPC RAM for a Nintendo N-SPC song phrase list and parses its 8 channels
/// into a `SequenceTimeline`. Returns `None` for non-N-SPC drivers so the caller can fall back.
pub fn parse_nspc_sequence(spc_data: &[u8]) -> Option<SequenceTimeline> {
    if spc_data.len() < 0x10100 || &spc_data[0..11] != b"SNES-SPC700" {
        return None;
    }
    let ram = &spc_data[0x100..0x10100];

    // Candidate phrase-table finder:
    // In N-SPC, a song is a sequence of 16-bit pointers to 16-byte (8x u16) track pointer tables,
    // terminated by $0000 or $00FF <jump_addr>.
    // First check active N-SPC zero-page phrase pointer ($40/$41) and its loop target
    let zp40 = read_u16_le(ram, 0x40) as usize;
    let mut zp_candidates: Vec<usize> = Vec::new();
    if (0x0200..0xFFE0).contains(&zp40) {
        let w0 = read_u16_le(ram, zp40);
        if w0 == 0x00FF && zp40 + 4 <= 0x10000 {
            let jump = read_u16_le(ram, zp40 + 2) as usize;
            if (0x0200..0xFFE0).contains(&jump) {
                zp_candidates.push(jump);
            }
        }
        if zp40 >= 0x0202 {
            zp_candidates.push(zp40 - 2);
        }
        zp_candidates.push(zp40);
    }
    for cand in zp_candidates {
        let pat0 = read_u16_le(ram, cand) as usize;
        if (0x0200..0xFFE0).contains(&pat0) {
            if let Some(tl) = simulate_nspc_song(ram, cand) {
                if tl.events.len() >= 8 {
                    return Some(tl);
                }
            }
        }
    }

    let mut best_song_addr: Option<usize> = None;
    let mut best_score = 0usize;

    let mut addr = 0x0400usize;
    while addr + 32 < 0xFE00 {
        let first_pat = read_u16_le(ram, addr) as usize;
        if first_pat < 0x0400 || first_pat + 16 >= 0xFFE0 || (first_pat & 1) != 0 && first_pat > 0xFF00 {
            addr += 2;
            continue;
        }
        // Check first pattern's 8 channel pointers
        let mut active_ch = 0usize;
        let mut track_score = 0usize;
        let mut invalid = false;
        for ch in 0..8 {
            let trk = read_u16_le(ram, first_pat + ch * 2) as usize;
            if trk == 0 {
                continue;
            }
            if let Some(sc) = score_nspc_track(ram, trk) {
                active_ch += 1;
                track_score += sc;
            } else {
                invalid = true;
                break;
            }
        }
        if !invalid && active_ch >= 2 {
            // Walk phrase list up to 64 entries to verify termination ($0000 or $00FF)
            let mut p = addr;
            let mut pat_count = 0usize;
            let mut valid_term = false;
            while pat_count < 64 && p + 2 <= 0x10000 {
                let entry = read_u16_le(ram, p);
                p += 2;
                if entry == 0x0000 {
                    valid_term = true;
                    break;
                }
                if entry == 0x00FF {
                    if p + 2 <= 0x10000 {
                        let jump = read_u16_le(ram, p) as usize;
                        if jump >= addr && jump < p {
                            valid_term = true;
                        }
                    }
                    break;
                }
                if entry < 0x0100 {
                    // Repeat count (0x0001..0x007F) followed by jump address
                    if p + 2 <= 0x10000 {
                        p += 2;
                        continue;
                    }
                    break;
                }
                let pat_addr = entry as usize;
                if pat_addr < 0x0400 || pat_addr + 16 >= 0xFFE0 {
                    break;
                }
                pat_count += 1;
            }
            if valid_term && pat_count >= 1 {
                let total_score = active_ch * 100 + track_score + pat_count * 15;
                if total_score > best_score {
                    best_score = total_score;
                    best_song_addr = Some(addr);
                }
            }
        }
        addr += 2;
    }

    let song_addr = best_song_addr?;
    simulate_nspc_song(ram, song_addr)
}

fn simulate_nspc_song(ram: &[u8], song_addr: usize) -> Option<SequenceTimeline> {
    // Collect pattern addresses and optional loop index
    let mut patterns: Vec<usize> = Vec::new();
    let mut loop_pat_idx: Option<usize> = None;
    let mut pat_entry_addrs: Vec<usize> = Vec::new();

    let mut p = song_addr;
    while patterns.len() < 128 && p + 2 <= 0x10000 {
        let entry_pos = p;
        let entry = read_u16_le(ram, p);
        p += 2;
        if entry == 0x0000 {
            break;
        }
        if entry == 0x00FF {
            if p + 2 <= 0x10000 {
                let jump = read_u16_le(ram, p) as usize;
                loop_pat_idx = pat_entry_addrs.iter().position(|&a| a == jump);
            }
            break;
        }
        if entry < 0x0100 {
            p = p.saturating_add(2);
            continue;
        }
        let pat_addr = entry as usize;
        if pat_addr < 0x0200 || pat_addr + 16 > 0x10000 {
            break;
        }
        pat_entry_addrs.push(entry_pos);
        patterns.push(pat_addr);
    }

    if patterns.is_empty() {
        return None;
    }

    // N-SPC default tempo: ~$30 (~120 BPM). Tick duration in ms = 256 * 2.0ms / tempo_val
    // (Timer 0 runs at 500 Hz -> 2ms per tick, tempo accumulates by tempo_val / 256 per 2ms)
    let zp_tempo = ram[0x51];
    let mut tempo_val: f64 = if (0x08..=0x7F).contains(&zp_tempo) {
        zp_tempo as f64
    } else {
        48.0
    };
    let mut global_transpose: i32 = 0;
    let mut cur_ms: f64 = 0.0;
    let mut loop_start_ms: Option<u64> = None;
    let mut events: Vec<NoteEvent> = Vec::new();

    for (pat_idx, &pat_addr) in patterns.iter().enumerate() {
        if loop_pat_idx == Some(pat_idx) && loop_start_ms.is_none() {
            loop_start_ms = Some(cur_ms.round() as u64);
        }

        let mut pat_max_ms = cur_ms;
        let mut pat_end_tempo = tempo_val;
        let mut pat_end_gtrans = global_transpose;

        for ch in 0..8 {
            let trk_start = read_u16_le(ram, pat_addr + ch * 2) as usize;
            if trk_start < 0x0200 || trk_start >= 0xFFE0 {
                continue;
            }
            let mut pc = trk_start;
            let mut ch_ms = cur_ms;
            let mut ch_tempo = tempo_val;
            let mut ch_gtrans = global_transpose;
            let mut ch_trans: i32 = 0;
            let mut cur_dur: u8 = 24;
            let mut cur_vel: f32 = 0.85;
            let mut sub_ret: Option<(usize, u8, usize)> = None; // (return_pc, remaining_reps, sub_start)
            let mut last_note_idx: Option<usize> = None;

            let mut steps = 0usize;
            while steps < 4096 && pc < 0x10000 {
                let b = ram[pc];
                pc += 1;
                steps += 1;

                if b == 0x00 {
                    if let Some((ret_pc, reps, sub_start)) = sub_ret.take() {
                        if reps > 1 {
                            sub_ret = Some((ret_pc, reps - 1, sub_start));
                            pc = sub_start;
                        } else {
                            pc = ret_pc;
                        }
                        continue;
                    }
                    break;
                } else if b <= 0x7F {
                    cur_dur = b.max(1);
                    if pc < 0x10000 && ram[pc] < 0x80 && ram[pc] != 0x00 {
                        let qv = ram[pc];
                        pc += 1;
                        let vel_nibble = (qv & 0x0F) as f32;
                        cur_vel = (0.25 + (vel_nibble / 15.0) * 0.75).clamp(0.2, 1.0);
                    }
                } else if b <= 0xC7 {
                    let tick_ms = (256.0 * 2.0) / ch_tempo.max(4.0);
                    let dur_ms = (cur_dur as f64) * tick_ms;
                    let midi = ((b as i32) - 0x80 + 24 + ch_gtrans + ch_trans).clamp(12, 115) as u8;
                    let start = ch_ms.round() as u64;
                    let end = (ch_ms + dur_ms * 0.95).round().max(start as f64 + 15.0) as u64;
                    events.push(NoteEvent {
                        channel: ch as u8,
                        midi_note: midi,
                        velocity: cur_vel,
                        start_ms: start,
                        end_ms: end,
                    });
                    last_note_idx = Some(events.len() - 1);
                    ch_ms += dur_ms;
                } else if b == 0xC8 {
                    // Tie: extend previous note
                    let tick_ms = (256.0 * 2.0) / ch_tempo.max(4.0);
                    let dur_ms = (cur_dur as f64) * tick_ms;
                    if let Some(idx) = last_note_idx {
                        events[idx].end_ms = (ch_ms + dur_ms).round() as u64;
                    }
                    ch_ms += dur_ms;
                } else if b == 0xC9 || (0xCA..=0xDF).contains(&b) {
                    // Rest or percussion
                    let tick_ms = (256.0 * 2.0) / ch_tempo.max(4.0);
                    let dur_ms = (cur_dur as f64) * tick_ms;
                    last_note_idx = None;
                    ch_ms += dur_ms;
                } else if let Some(arg_len) = nspc_vcmd_len(b) {
                    if pc + arg_len > 0x10000 {
                        break;
                    }
                    match b {
                        0xE7 => {
                            let tv = ram[pc];
                            if tv > 0 {
                                ch_tempo = tv as f64;
                            }
                        }
                        0xE9 => {
                            ch_gtrans = (ram[pc] as i8) as i32;
                        }
                        0xEA => {
                            ch_trans = (ram[pc] as i8) as i32;
                        }
                        0xED => {
                            cur_vel = ((ram[pc] as f32) / 255.0).clamp(0.15, 1.0);
                        }
                        0xEF => {
                            if sub_ret.is_none() {
                                let sub_addr = read_u16_le(ram, pc) as usize;
                                let count = ram[pc + 2].max(1);
                                let ret_pc = pc + 3;
                                if sub_addr >= 0x0200 && sub_addr < 0xFFE0 {
                                    sub_ret = Some((ret_pc, count, sub_addr));
                                    pc = sub_addr;
                                    continue;
                                }
                            }
                        }
                        _ => {}
                    }
                    pc += arg_len;
                } else {
                    break;
                }
            }

            if ch_ms > pat_max_ms {
                pat_max_ms = ch_ms;
            }
            if ch == 0 {
                pat_end_tempo = ch_tempo;
                pat_end_gtrans = ch_gtrans;
            }
        }

        cur_ms = pat_max_ms;
        tempo_val = pat_end_tempo;
        global_transpose = pat_end_gtrans;
        if cur_ms > 600_000.0 {
            break;
        }
    }

    if events.len() < 4 {
        return None;
    }

    Some(SequenceTimeline {
        channel_count: 8,
        events,
        loop_start_ms,
        total_ms: (cur_ms.round() as u64).max(1000),
    })
}

