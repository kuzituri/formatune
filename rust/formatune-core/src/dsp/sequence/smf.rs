use super::{NoteEvent, SequenceTimeline};

// ============================================================================
// 1. Standard MIDI File (SMF Format 0 / 1) Parser
// ============================================================================

pub(super) fn read_vlq(data: &[u8], pos: &mut usize) -> Option<u32> {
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
