use super::{NoteEvent, SequenceTimeline};
use super::smf::read_vlq;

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

