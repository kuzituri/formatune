//! Direct sequence-data parsers for piano roll visualization.
//! Extracts exact note events from:
//! - Standard MIDI Files (SMF Format 0 / 1)
//! - Nintendo SNES N-SPC driver inside `.spc` RAM dumps
//! - Nintendo DS Nitro Composer (`SSEQ` / `SDAT`) inside `.2sf` ROM/RAM dumps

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

// ============================================================================
// 1. Standard MIDI File (SMF Format 0 / 1) Parser
// ============================================================================

fn read_vlq(data: &[u8], pos: &mut usize) -> Option<u32> {
    let mut val = 0u32;
    for _ in 0..4 {
        if *pos >= data.len() {
            return None;
        }
        let b = data[*pos];
        *pos += 1;
        val = (val << 7) | ((b & 0x7F) as u32);
        if (b & 0x80) == 0 {
            return Some(val);
        }
    }
    Some(val)
}

pub fn parse_smf_sequence(data: &[u8]) -> Option<SequenceTimeline> {
    if data.len() < 14 || &data[0..4] != b"MThd" {
        return None;
    }
    let header_len = u32::from_be_bytes([data[4], data[5], data[6], data[7]]) as usize;
    if header_len < 6 || 8 + header_len > data.len() {
        return None;
    }
    let division = u16::from_be_bytes([data[12], data[13]]);
    if (division & 0x8000) != 0 || division == 0 {
        return None;
    }
    let tpqn = division as u64;

    // Collect tempo changes (tick, us_per_quarter) and raw note events (tick, ch, note, vel_or_0)
    let mut tempos: Vec<(u64, u64)> = vec![(0, 500_000)]; // default 120 BPM
    let mut raw_notes: Vec<(u64, u8, u8, u8)> = Vec::new();
    let mut max_tick = 0u64;

    let mut pos = 8 + header_len;
    while pos + 8 <= data.len() {
        let tag = &data[pos..pos + 4];
        let chunk_len = u32::from_be_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]]) as usize;
        pos += 8;
        let chunk_end = pos.saturating_add(chunk_len).min(data.len());
        if tag == b"MTrk" {
            let mut p = pos;
            let mut tick = 0u64;
            let mut running_status = 0u8;
            while p < chunk_end {
                let Some(delta) = read_vlq(data, &mut p) else { break };
                tick = tick.saturating_add(delta as u64);
                if tick > max_tick {
                    max_tick = tick;
                }
                if p >= chunk_end {
                    break;
                }
                let mut status = data[p];
                if (status & 0x80) != 0 {
                    p += 1;
                    if status < 0xF0 {
                        running_status = status;
                    }
                } else {
                    if running_status == 0 {
                        break;
                    }
                    status = running_status;
                }

                match status & 0xF0 {
                    0x80 => {
                        if p + 2 > chunk_end { break; }
                        let note = data[p] & 0x7F;
                        p += 2;
                        raw_notes.push((tick, status & 0x0F, note, 0));
                    }
                    0x90 => {
                        if p + 2 > chunk_end { break; }
                        let note = data[p] & 0x7F;
                        let vel = data[p + 1] & 0x7F;
                        p += 2;
                        raw_notes.push((tick, status & 0x0F, note, vel));
                    }
                    0xA0 | 0xB0 | 0xE0 => {
                        p = p.saturating_add(2);
                    }
                    0xC0 | 0xD0 => {
                        p = p.saturating_add(1);
                    }
                    0xF0 => {
                        if status == 0xFF {
                            if p >= chunk_end { break; }
                            let meta_type = data[p];
                            p += 1;
                            let Some(mlen) = read_vlq(data, &mut p) else { break };
                            let mend = p.saturating_add(mlen as usize).min(chunk_end);
                            if meta_type == 0x51 && mend - p == 3 {
                                let us = ((data[p] as u64) << 16)
                                    | ((data[p + 1] as u64) << 8)
                                    | (data[p + 2] as u64);
                                if us > 0 {
                                    tempos.push((tick, us));
                                }
                            }
                            p = mend;
                            if meta_type == 0x2F {
                                break;
                            }
                        } else if status == 0xF0 || status == 0xF7 {
                            let Some(slen) = read_vlq(data, &mut p) else { break };
                            p = p.saturating_add(slen as usize).min(chunk_end);
                        } else {
                            break;
                        }
                    }
                    _ => break,
                }
            }
        }
        pos = chunk_end;
    }

    if raw_notes.is_empty() {
        return None;
    }

    tempos.sort_by_key(|&(t, _)| t);
    // Deduplicate same-tick tempos keeping the last
    let mut tempo_map: Vec<(u64, u64)> = Vec::with_capacity(tempos.len());
    for (t, us) in tempos {
        if let Some(last) = tempo_map.last_mut() {
            if last.0 == t {
                last.1 = us;
                continue;
            }
        }
        tempo_map.push((t, us));
    }

    let tick_to_ms = |target: u64| -> u64 {
        let mut ms_f = 0.0f64;
        let mut prev_t = 0u64;
        let mut cur_us = 500_000u64;
        for &(t, us) in &tempo_map {
            if t >= target {
                break;
            }
            if t > prev_t {
                ms_f += ((t - prev_t) as f64) * (cur_us as f64) / ((tpqn as f64) * 1000.0);
                prev_t = t;
            }
            cur_us = us;
        }
        if target > prev_t {
            ms_f += ((target - prev_t) as f64) * (cur_us as f64) / ((tpqn as f64) * 1000.0);
        }
        ms_f.round() as u64
    };

    raw_notes.sort_by_key(|&(t, _, _, v)| (t, if v == 0 { 0u8 } else { 1u8 }));

    let mut active: [[Option<(u64, u8)>; 128]; 16] = [[None; 128]; 16];
    let mut events = Vec::with_capacity(raw_notes.len() / 2);
    let mut max_ch = 0usize;

    for (tick, ch, note, vel) in raw_notes {
        let c = (ch as usize) & 15;
        let n = (note as usize) & 127;
        let ms = tick_to_ms(tick);
        if vel > 0 {
            if let Some((start_ms, prev_vel)) = active[c][n].take() {
                let end_ms = ms.max(start_ms + 20);
                events.push(NoteEvent {
                    channel: c as u8,
                    midi_note: n as u8,
                    velocity: (prev_vel as f32) / 127.0,
                    start_ms,
                    end_ms,
                });
            }
            active[c][n] = Some((ms, vel));
            if c + 1 > max_ch {
                max_ch = c + 1;
            }
        } else if let Some((start_ms, prev_vel)) = active[c][n].take() {
            let end_ms = ms.max(start_ms + 20);
            events.push(NoteEvent {
                channel: c as u8,
                midi_note: n as u8,
                velocity: (prev_vel as f32) / 127.0,
                start_ms,
                end_ms,
            });
        }
    }

    let total_ms = tick_to_ms(max_tick).max(1000);
    for c in 0..16 {
        for n in 0..128 {
            if let Some((start_ms, prev_vel)) = active[c][n].take() {
                events.push(NoteEvent {
                    channel: c as u8,
                    midi_note: n as u8,
                    velocity: (prev_vel as f32) / 127.0,
                    start_ms,
                    end_ms: total_ms.max(start_ms + 40),
                });
            }
        }
    }

    if events.is_empty() {
        return None;
    }

    Some(SequenceTimeline {
        channel_count: max_ch.clamp(1, 16),
        events,
        loop_start_ms: Some(0),
        total_ms,
    })
}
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

// ============================================================================
// 3. Nintendo DS Nitro Composer (SSEQ) Sequence Parser (.2sf ROM/RAM)
// ============================================================================

fn read_u24_le(data: &[u8], pos: usize) -> usize {
    if pos + 3 > data.len() {
        return 0;
    }
    (data[pos] as usize) | ((data[pos + 1] as usize) << 8) | ((data[pos + 2] as usize) << 16)
}

fn parse_sseq_block(sseq: &[u8]) -> Option<SequenceTimeline> {
    if sseq.len() < 0x24 || &sseq[0..4] != b"SSEQ" {
        return None;
    }
    if &sseq[0x10..0x14] != b"DATA" {
        return None;
    }
    let data_base = u32::from_le_bytes([sseq[0x18], sseq[0x19], sseq[0x1A], sseq[0x1B]]) as usize;
    if data_base >= sseq.len() {
        return None;
    }
    let seq = &sseq[data_base..];
    if seq.is_empty() {
        return None;
    }

    // Track 0 starts at offset 0 and opens other tracks via 0x93 <track_id> <off24>
    let mut track_starts: Vec<(u8, usize)> = vec![(0, 0)];
    let mut tempo_events: Vec<(u64, u16)> = vec![(0, 120)]; // (tick, bpm), Nitro SSEQ uses 48 TPQN
    let mut raw_events: Vec<(u8, u8, f32, u64, u64)> = Vec::new(); // (ch, midi, vel, start_tick, end_tick)
    let mut loop_tick: Option<u64> = None;
    let mut max_tick = 0u64;

    let mut t_idx = 0usize;
    while t_idx < track_starts.len() && t_idx < 16 {
        let (ch, start_off) = track_starts[t_idx];
        t_idx += 1;

        let mut pc = start_off;
        let mut tick = 0u64;
        let mut transpose: i32 = 0;
        let mut note_wait = false;
        let mut call_stack: Vec<usize> = Vec::new();
        let mut loop_stack: Vec<(usize, u8)> = Vec::new(); // (loop_start_pc, remaining_iters)
        let mut visited_ticks: std::collections::HashMap<usize, u64> = std::collections::HashMap::new();
        let mut back_jumps = 0u32;
        let mut steps = 0usize;

        while steps < 65536 && pc < seq.len() && tick < 48 * 800 {
            visited_ticks.entry(pc).or_insert(tick);
            let cmd = seq[pc];
            pc += 1;
            steps += 1;

            if cmd <= 0x7F {
                if pc >= seq.len() { break; }
                let vel = seq[pc] & 0x7F;
                pc += 1;
                let Some(dur) = read_vlq(seq, &mut pc) else { break };
                let midi = ((cmd as i32) + transpose).clamp(12, 115) as u8;
                let dur_u64 = (dur as u64).max(1);
                let end = tick.saturating_add(dur_u64);
                raw_events.push((ch, midi, (vel as f32 / 127.0).clamp(0.15, 1.0), tick, end));
                if note_wait {
                    tick = end;
                }
                if end > max_tick {
                    max_tick = end;
                }
            } else {
                match cmd {
                    0x80 => {
                        let Some(dur) = read_vlq(seq, &mut pc) else { break };
                        tick = tick.saturating_add(dur as u64);
                        if tick > max_tick {
                            max_tick = tick;
                        }
                    }
                    0x81 => {
                        let _ = read_vlq(seq, &mut pc);
                    }
                    0x93 => {
                        if pc + 4 > seq.len() { break; }
                        let sub_ch = seq[pc] & 0x0F;
                        let sub_off = read_u24_le(seq, pc + 1);
                        pc += 4;
                        if sub_off < seq.len() && !track_starts.iter().any(|&(c, _)| c == sub_ch) {
                            track_starts.push((sub_ch, sub_off));
                        }
                    }
                    0x94 => {
                        if pc + 3 > seq.len() { break; }
                        let target = read_u24_le(seq, pc);
                        pc += 3;
                        if target >= seq.len() {
                            break;
                        }
                        if let Some(&prev_tick) = visited_ticks.get(&target) {
                            if loop_tick.is_none() && ch == 0 {
                                loop_tick = Some(prev_tick);
                            }
                            if tick == prev_tick {
                                // Zero-length loop guard
                                break;
                            }
                            back_jumps += 1;
                            if back_jumps >= 16 {
                                break;
                            }
                            pc = target;
                        } else if target <= pc {
                            if loop_tick.is_none() && ch == 0 {
                                loop_tick = Some(0);
                            }
                            back_jumps += 1;
                            if back_jumps >= 16 {
                                break;
                            }
                            pc = target;
                        } else {
                            pc = target;
                        }
                    }
                    0x95 => {
                        if pc + 3 > seq.len() { break; }
                        let target = read_u24_le(seq, pc);
                        pc += 3;
                        if call_stack.len() < 8 && target < seq.len() {
                            call_stack.push(pc);
                            pc = target;
                        }
                    }
                    0xA0 => {
                        // Random prefix: <subcmd> [extra] <min:i16> <max:i16>
                        if pc >= seq.len() { break; }
                        let sub = seq[pc];
                        pc += 1;
                        if sub <= 0x7F {
                            // Randomize note duration: <vel:u8> <min:i16> <max:i16>
                            if pc + 5 > seq.len() { break; }
                            let vel = seq[pc] & 0x7F;
                            let min_v = i16::from_le_bytes([seq[pc + 1], seq[pc + 2]]).max(1) as u64;
                            let max_v = i16::from_le_bytes([seq[pc + 3], seq[pc + 4]]).max(1) as u64;
                            pc += 5;
                            let dur_u64 = ((min_v + max_v) / 2).max(1);
                            let midi = ((sub as i32) + transpose).clamp(12, 115) as u8;
                            let end = tick.saturating_add(dur_u64);
                            raw_events.push((ch, midi, (vel as f32 / 127.0).clamp(0.15, 1.0), tick, end));
                            if note_wait {
                                tick = end;
                            }
                            if end > max_tick {
                                max_tick = end;
                            }
                        } else if sub == 0x80 {
                            if pc + 4 > seq.len() { break; }
                            let min_v = i16::from_le_bytes([seq[pc], seq[pc + 1]]).max(0) as u64;
                            let max_v = i16::from_le_bytes([seq[pc + 2], seq[pc + 3]]).max(0) as u64;
                            pc += 4;
                            tick = tick.saturating_add((min_v + max_v) / 2);
                        } else if (0xB0..=0xBD).contains(&sub) {
                            pc = pc.saturating_add(5);
                        } else {
                            pc = pc.saturating_add(4);
                        }
                    }
                    0xA1 => {
                        // From variable prefix: <subcmd> [extra] <var_id:u8>
                        if pc >= seq.len() { break; }
                        let sub = seq[pc];
                        pc += 1;
                        if sub <= 0x7F {
                            pc = pc.saturating_add(2);
                        } else if (0xB0..=0xBD).contains(&sub) {
                            pc = pc.saturating_add(2);
                        } else {
                            pc = pc.saturating_add(1);
                        }
                    }
                    0xA2 => {
                        // Conditional prefix (no extra bytes)
                    }
                    0xB0..=0xBD => {
                        pc = pc.saturating_add(3);
                    }
                    0xC0..=0xDF => {
                        if pc >= seq.len() { break; }
                        let arg = seq[pc];
                        pc += 1;
                        match cmd {
                            0xC3 => transpose = (arg as i8) as i32,
                            0xC7 => note_wait = arg != 0,
                            0xD4 => {
                                // Loop Start: arg = repeat count (0 = infinite -> expand once as 2x)
                                let reps = if arg == 0 { 1 } else { arg };
                                if loop_stack.len() < 4 {
                                    loop_stack.push((pc, reps));
                                }
                            }
                            _ => {}
                        }
                    }
                    0xE0..=0xE3 => {
                        if pc + 2 > seq.len() { break; }
                        let val = u16::from_le_bytes([seq[pc], seq[pc + 1]]);
                        pc += 2;
                        if cmd == 0xE1 && val > 0 {
                            tempo_events.push((tick, val));
                        }
                    }
                    0xFC => {
                        // Loop End
                        if let Some((start_pc, rem)) = loop_stack.pop() {
                            if rem > 1 {
                                loop_stack.push((start_pc, rem - 1));
                                pc = start_pc;
                            }
                        }
                    }
                    0xFD => {
                        if let Some(ret) = call_stack.pop() {
                            pc = ret;
                        } else {
                            break;
                        }
                    }
                    0xFE => {
                        pc = pc.saturating_add(2);
                    }
                    0xFF => {
                        break;
                    }
                    _ => break,
                }
            }
        }
    }

    if raw_events.len() < 4 {
        return None;
    }

    tempo_events.sort_by_key(|&(t, _)| t);
    let tick_to_ms = |target: u64| -> u64 {
        let mut ms_f = 0.0f64;
        let mut prev_t = 0u64;
        let mut bpm = 120.0f64;
        for &(t, b) in &tempo_events {
            if t >= target {
                break;
            }
            if t > prev_t {
                ms_f += ((t - prev_t) as f64) * (60_000.0 / (bpm * 48.0));
                prev_t = t;
            }
            bpm = (b as f64).max(16.0);
        }
        if target > prev_t {
            ms_f += ((target - prev_t) as f64) * (60_000.0 / (bpm * 48.0));
        }
        ms_f.round() as u64
    };

    let mut max_ch = 1usize;
    let events: Vec<NoteEvent> = raw_events
        .into_iter()
        .map(|(ch, midi, vel, st, en)| {
            if (ch as usize) + 1 > max_ch {
                max_ch = (ch as usize) + 1;
            }
            let start_ms = tick_to_ms(st);
            let end_ms = tick_to_ms(en).max(start_ms + 20);
            NoteEvent {
                channel: ch,
                midi_note: midi,
                velocity: vel,
                start_ms,
                end_ms,
            }
        })
        .collect();

    Some(SequenceTimeline {
        channel_count: max_ch.clamp(1, 16),
        events,
        loop_start_ms: loop_tick.map(tick_to_ms),
        total_ms: tick_to_ms(max_tick).max(1000),
    })
}

/// Scans expanded 2SF ROM/savestate buffers for Nitro Composer `SSEQ` chunks and parses
/// the richest valid sequence found.
/// Resolves an exact `seq_id` inside a Nitro `SDAT` archive (INFO -> SSEQ -> FAT -> SSEQ chunk)
/// and parses it into a `SequenceTimeline`.
pub fn parse_nitro_sdat_sseq(rom: &[u8], seq_id: u32) -> Option<SequenceTimeline> {
    let sdat_off = rom.windows(4).position(|w| w == b"SDAT")?;
    if sdat_off + 0x28 > rom.len() {
        return None;
    }
    let rd32 = |off: usize| -> Option<usize> {
        if off + 4 > rom.len() {
            return None;
        }
        Some(u32::from_le_bytes([rom[off], rom[off + 1], rom[off + 2], rom[off + 3]]) as usize)
    };
    let info_off = rd32(sdat_off + 0x18)?;
    let fat_off = rd32(sdat_off + 0x20)?;
    let info_base = sdat_off.checked_add(info_off)?;
    let fat_base = sdat_off.checked_add(fat_off)?;

    let sseq_rec_off = rd32(info_base + 8)?;
    let sseq_rec_base = info_base.checked_add(sseq_rec_off)?;
    let sseq_count = rd32(sseq_rec_base)?;
    if (seq_id as usize) >= sseq_count {
        return None;
    }
    let entry_off = rd32(sseq_rec_base + 4 + (seq_id as usize) * 4)?;
    if entry_off == 0 {
        return None;
    }
    let file_id = rd32(info_base.checked_add(entry_off)?)?;
    let fat_count = rd32(fat_base + 8)?;
    if file_id >= fat_count {
        return None;
    }
    let fat_entry = fat_base + 12 + file_id * 16;
    let f_off = rd32(fat_entry)?;
    let f_sz = rd32(fat_entry + 4)?;
    let sseq_start = sdat_off.checked_add(f_off)?;
    let sseq_end = sseq_start.checked_add(f_sz)?.min(rom.len());
    if sseq_start >= sseq_end {
        return None;
    }
    parse_sseq_block(&rom[sseq_start..sseq_end])
}

pub fn parse_nitro_sseq_sequence(rom: &[u8], savestate: &[u8]) -> Option<SequenceTimeline> {
    let mut best: Option<SequenceTimeline> = None;
    for buf in [savestate, rom] {
        if buf.len() < 0x28 {
            continue;
        }
        let mut pos = 0usize;
        let mut scanned = 0usize;
        while pos + 0x24 <= buf.len() && scanned < 16 {
            let Some(rel) = buf[pos..].windows(4).position(|w| w == b"SSEQ") else {
                break;
            };
            let idx = pos + rel;
            pos = idx + 4;
            if idx + 0x24 > buf.len() {
                break;
            }
            // Nitro header check: BOM 0xFEFF at +4, "DATA" at +0x10
            if buf[idx + 4] == 0xFF && buf[idx + 5] == 0xFE && &buf[idx + 0x10..idx + 0x14] == b"DATA" {
                let declared_size = u32::from_le_bytes([
                    buf[idx + 8], buf[idx + 9], buf[idx + 10], buf[idx + 11],
                ]) as usize;
                let end = idx.saturating_add(declared_size.clamp(0x24, 256 * 1024)).min(buf.len());
                scanned += 1;
                if let Some(tl) = parse_sseq_block(&buf[idx..end]) {
                    if best.as_ref().map(|b| tl.events.len() > b.events.len()).unwrap_or(true) {
                        best = Some(tl);
                    }
                }
            }
        }
    }
    best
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