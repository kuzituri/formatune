use std::collections::VecDeque;

use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use formatune_core::decoder::CHANNEL_WAVE_SAMPLES;
use formatune_core::VoiceInfo;

use crate::audio::VizState;
use crate::theme::{
    channel_color, ACCENT_COBALT, ACCENT_COBALT_LIGHT, ACCENT_CORAL, BG_CARD, BG_DEEP,
    BORDER_SUBTLE, TEXT_MUTED, TEXT_PRIMARY,
};

#[derive(Clone)]
struct RealtimeNoteSlice {
    /// (channel, midi_note, velocity)
    notes: Vec<(usize, f32, f32)>,
}

pub struct VisualizerState {
    /// Per-channel adaptive auto-gain smoothed peak levels.
    scope_peaks: Vec<f32>,
    /// Peak hold for 24-band spectrum analyzer.
    spectrum_peaks: Vec<f32>,
    /// History of realtime pitch notes for non-falling formats.
    realtime_history: VecDeque<RealtimeNoteSlice>,
    last_track_signature: String,
}

impl Default for VisualizerState {
    fn default() -> Self {
        Self {
            scope_peaks: vec![0.25; 48],
            spectrum_peaks: vec![0.0; 24],
            realtime_history: VecDeque::with_capacity(240),
            last_track_signature: String::new(),
        }
    }
}

impl VisualizerState {
    pub fn reset_if_track_changed(&mut self, sig: &str) {
        if self.last_track_signature != sig {
            self.last_track_signature = sig.to_string();
            self.realtime_history.clear();
            self.scope_peaks.fill(0.25);
            self.spectrum_peaks.fill(0.0);
        }
    }

    pub fn push_realtime_notes(&mut self, viz: &VizState) {
        if !viz.is_playing || viz.falling_supported {
            return;
        }
        let mut active = Vec::new();
        for ch in 0..viz.note_channel_count {
            let base = ch * 3;
            if base + 2 < viz.channel_notes.len() {
                let midi = viz.channel_notes[base];
                let vel = viz.channel_notes[base + 1];
                if midi >= 12.0 && midi <= 120.0 && vel > 0.03 {
                    active.push((ch, midi, vel.clamp(0.0, 1.0)));
                }
            }
        }
        if self.realtime_history.len() >= 180 {
            self.realtime_history.pop_front();
        }
        self.realtime_history.push_back(RealtimeNoteSlice { notes: active });
    }

    pub fn draw_master_scope(&self, ui: &mut egui::Ui, viz: &VizState, height: f32) {
        let desired = Vec2::new(ui.available_width().max(120.0), height.max(90.0));
        let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
        let painter = ui.painter_at(rect);

        painter.rect(
            rect,
            CornerRadius::same(10),
            Color32::from_rgb(0x0B, 0x0E, 0x17),
            Stroke::new(1.0_f32, BORDER_SUBTLE),
            egui::StrokeKind::Inside,
        );

        // Subtle oscilloscope reticle lines
        let mid_y = rect.center().y;
        let q1_y = rect.top() + rect.height() * 0.25;
        let q3_y = rect.top() + rect.height() * 0.75;
        let grid_col = Color32::from_rgba_unmultiplied(0x52, 0x7A, 0xFF, 22);
        for y in [q1_y, q3_y] {
            painter.line_segment(
                [Pos2::new(rect.left() + 8.0, y), Pos2::new(rect.right() - 8.0, y)],
                Stroke::new(1.0_f32, grid_col),
            );
        }
        painter.line_segment(
            [Pos2::new(rect.left() + 8.0, mid_y), Pos2::new(rect.right() - 8.0, mid_y)],
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0x52, 0x7A, 0xFF, 52)),
        );

        let samples = &viz.waveform;
        if samples.len() >= 2 {
            let pad_x = 12.0;
            let w = (rect.width() - pad_x * 2.0).max(1.0);
            let amp = (rect.height() * 0.42).max(4.0);
            let n = samples.len();
            let mut pts = Vec::with_capacity(n);
            for (i, &s) in samples.iter().enumerate() {
                let x = rect.left() + pad_x + (i as f32 / (n - 1) as f32) * w;
                let y = mid_y - s.clamp(-1.0, 1.0) * amp;
                pts.push(Pos2::new(x, y));
            }
            painter.add(egui::Shape::line(
                pts.clone(),
                Stroke::new(4.5_f32, Color32::from_rgba_unmultiplied(0x26, 0x56, 0xFF, 50)),
            ));
            painter.add(egui::Shape::line(
                pts,
                Stroke::new(2.0_f32, ACCENT_COBALT_LIGHT),
            ));
        }
    }

    pub fn draw_spectrum(&mut self, ui: &mut egui::Ui, viz: &VizState, height: f32) {
        let desired = Vec2::new(ui.available_width().max(120.0), height.max(100.0));
        let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
        let painter = ui.painter_at(rect);

        painter.rect(
            rect,
            CornerRadius::same(10),
            Color32::from_rgb(0x0B, 0x0E, 0x17),
            Stroke::new(1.0_f32, BORDER_SUBTLE),
            egui::StrokeKind::Inside,
        );

        let pad_x = 12.0;
        let pad_y = 12.0;
        let usable_w = (rect.width() - pad_x * 2.0).max(1.0);
        let usable_h = (rect.height() - pad_y * 2.0).max(1.0);

        // Subtle horizontal dB guide lines
        let grid_col = Color32::from_rgba_unmultiplied(0x52, 0x7A, 0xFF, 20);
        for frac in [0.25_f32, 0.5, 0.75] {
            let y = rect.bottom() - pad_y - usable_h * frac;
            painter.line_segment(
                [Pos2::new(rect.left() + pad_x, y), Pos2::new(rect.right() - pad_x, y)],
                Stroke::new(1.0_f32, grid_col),
            );
        }

        let bands = &viz.spectrum;
        let count = bands.len().max(24);
        if self.spectrum_peaks.len() < count {
            self.spectrum_peaks.resize(count, 0.0);
        }

        let gap = 5.0;
        let bar_w = ((usable_w - gap * (count as f32 - 1.0)) / count as f32).max(2.0);

        for i in 0..count {
            let raw = bands.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0);
            let peak = &mut self.spectrum_peaks[i];
            if raw >= *peak {
                *peak = raw;
            } else {
                *peak = (*peak - 0.014).max(0.0);
            }

            let t = i as f32 / (count.saturating_sub(1).max(1)) as f32;
            let bar_color = lerp_color(ACCENT_COBALT, ACCENT_CORAL, t);

            let x = rect.left() + pad_x + i as f32 * (bar_w + gap);
            let bar_h = (raw * usable_h).max(2.0);
            let bar_rect = Rect::from_min_max(
                Pos2::new(x, rect.bottom() - pad_y - bar_h),
                Pos2::new(x + bar_w, rect.bottom() - pad_y),
            );
            painter.rect_filled(bar_rect, CornerRadius::same(3), bar_color);

            // Peak cap
            if *peak > 0.02 {
                let py = rect.bottom() - pad_y - (*peak * usable_h);
                painter.rect_filled(
                    Rect::from_min_max(Pos2::new(x, py - 2.0), Pos2::new(x + bar_w, py)),
                    CornerRadius::same(1),
                    TEXT_PRIMARY,
                );
            }
        }
    }

    /// Returns `(Option<mute_toggle_idx>, Option<solo_toggle_idx>)`
    pub fn draw_channel_scopes(
        &mut self,
        ui: &mut egui::Ui,
        viz: &VizState,
        voices: &[VoiceInfo],
        columns: usize,
    ) -> (Option<usize>, Option<usize>) {
        let mut mute_clicked = None;
        let mut solo_clicked = None;

        let ch_count = viz.channel_count.max(voices.len());
        if ch_count == 0 {
            ui.centered_and_justified(|ui| {
                ui.label(
                    egui::RichText::new("No per-channel oscilloscope data for this track")
                        .color(TEXT_MUTED),
                );
            });
            return (None, None);
        }

        if self.scope_peaks.len() < ch_count {
            self.scope_peaks.resize(ch_count, 0.25);
        }

        let cols = columns.clamp(1, 4);
        let spacing = 10.0;
        let total_w = (ui.available_width() - 4.0).max(240.0);
        let card_w = ((total_w - spacing * (cols as f32 - 1.0)) / cols as f32).max(160.0);
        let inner_w = (card_w - 20.0).max(120.0);
        let scope_h = match cols {
            1 => 104.0,
            2 => 84.0,
            3 => 72.0,
            _ => 62.0,
        };

        for row_start in (0..ch_count).step_by(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = spacing;
                for col_offset in 0..cols {
                    let ch = row_start + col_offset;
                    if ch >= ch_count {
                        break;
                    }
                    let voice = voices.get(ch);
                    let muted = voice.map(|v| v.muted).unwrap_or(false);
                    let solo = voice.map(|v| v.solo).unwrap_or(false);
                    let name = voice.map(|v| v.name.as_str()).unwrap_or("Channel");
                    let color = channel_color(ch);

                    egui::Frame::new()
                        .fill(BG_CARD)
                        .stroke(Stroke::new(
                            1.0_f32,
                            if solo { ACCENT_CORAL } else { BORDER_SUBTLE },
                        ))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(inner_w);
                            ui.vertical(|ui| {
                                ui.set_width(inner_w);

                                // Header row with fixed width so it never collapses the scope below
                                ui.allocate_ui_with_layout(
                                    Vec2::new(inner_w, 22.0),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        let label_color = if muted { TEXT_MUTED } else { color };
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(format!(
                                                    "{:02}  {}",
                                                    ch + 1,
                                                    name
                                                ))
                                                .strong()
                                                .size(12.0)
                                                .color(label_color),
                                            )
                                            .truncate(),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if voice.is_some() {
                                                    let s_btn = egui::Button::new(
                                                        egui::RichText::new("S")
                                                            .size(10.5)
                                                            .strong()
                                                            .color(TEXT_PRIMARY),
                                                    )
                                                    .fill(if solo {
                                                        ACCENT_CORAL
                                                    } else {
                                                        BG_DEEP
                                                    })
                                                    .min_size(Vec2::new(22.0, 20.0));
                                                    if ui.add(s_btn).clicked() {
                                                        solo_clicked = Some(ch);
                                                    }
                                                    let m_btn = egui::Button::new(
                                                        egui::RichText::new("M")
                                                            .size(10.5)
                                                            .strong()
                                                            .color(TEXT_PRIMARY),
                                                    )
                                                    .fill(if muted {
                                                        ACCENT_COBALT
                                                    } else {
                                                        BG_DEEP
                                                    })
                                                    .min_size(Vec2::new(22.0, 20.0));
                                                    if ui.add(m_btn).clicked() {
                                                        mute_clicked = Some(ch);
                                                    }
                                                }
                                            },
                                        );
                                    },
                                );

                                ui.add_space(4.0);

                                // Waveform viewport with explicit guaranteed width & height
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(inner_w, scope_h),
                                    Sense::click(),
                                );
                                if resp.clicked() && voice.is_some() {
                                    mute_clicked = Some(ch);
                                }

                                let painter = ui.painter_at(rect);
                                painter.rect_filled(
                                    rect,
                                    CornerRadius::same(6),
                                    Color32::from_rgb(0x0B, 0x0E, 0x17),
                                );
                                let mid_y = rect.center().y;
                                painter.line_segment(
                                    [Pos2::new(rect.left() + 4.0, mid_y), Pos2::new(rect.right() - 4.0, mid_y)],
                                    Stroke::new(
                                        1.0_f32,
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                                    ),
                                );

                                let start = ch * CHANNEL_WAVE_SAMPLES;
                                let end = start + CHANNEL_WAVE_SAMPLES;
                                if ch < viz.channel_count && end <= viz.channel_waveforms.len() {
                                    let slice = &viz.channel_waveforms[start..end];
                                    let mut frame_peak = 0.0f32;
                                    for &s in slice {
                                        frame_peak = frame_peak.max(s.abs());
                                    }
                                    let smoothed = &mut self.scope_peaks[ch];
                                    if frame_peak > *smoothed {
                                        *smoothed = *smoothed * 0.45 + frame_peak * 0.55;
                                    } else {
                                        *smoothed = (*smoothed * 0.96).max(0.12);
                                    }
                                    let gain = (0.85 / smoothed.max(0.12)).min(4.5);

                                    let pad_x = 4.0;
                                    let w = (rect.width() - pad_x * 2.0).max(1.0);
                                    let amp = (rect.height() * 0.44).max(2.0);
                                    let mut pts = Vec::with_capacity(CHANNEL_WAVE_SAMPLES);
                                    for (i, &s) in slice.iter().enumerate() {
                                        let x = rect.left()
                                            + pad_x
                                            + (i as f32 / (CHANNEL_WAVE_SAMPLES - 1) as f32) * w;
                                        let y = mid_y - (s * gain).clamp(-1.0, 1.0) * amp;
                                        pts.push(Pos2::new(x, y));
                                    }
                                    let stroke_col = if muted {
                                        Color32::from_rgba_unmultiplied(150, 160, 180, 55)
                                    } else {
                                        color
                                    };
                                    if !muted {
                                        let glow_col = Color32::from_rgba_unmultiplied(
                                            color.r(),
                                            color.g(),
                                            color.b(),
                                            55,
                                        );
                                        painter.add(egui::Shape::line(
                                            pts.clone(),
                                            Stroke::new(3.5_f32, glow_col),
                                        ));
                                    }
                                    painter.add(egui::Shape::line(
                                        pts,
                                        Stroke::new(1.8_f32, stroke_col),
                                    ));
                                }
                            });
                        });
                }
            });
            ui.add_space(spacing);
        }

        (mute_clicked, solo_clicked)
    }

    pub fn draw_piano_roll(
        &self,
        ui: &mut egui::Ui,
        viz: &VizState,
        min_midi: u8,
        max_midi: u8,
    ) {
        let min_note = min_midi.min(108) as i32;
        let max_note = max_midi.max(min_midi + 12).min(120) as i32;
        let note_span = (max_note - min_note + 1).max(12) as f32;

        let avail = ui.available_size();
        let total_h = avail.y.max(260.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(avail.x.max(200.0), total_h), Sense::hover());
        let painter = ui.painter_at(rect);

        painter.rect(
            rect,
            CornerRadius::same(10),
            Color32::from_rgb(0x0B, 0x0E, 0x17),
            Stroke::new(1.0_f32, BORDER_SUBTLE),
            egui::StrokeKind::Inside,
        );

        let keyboard_h = 58.0;
        let roll_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 2.0, rect.top() + 2.0),
            Pos2::new(rect.right() - 2.0, rect.bottom() - keyboard_h),
        );
        let key_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 2.0, rect.bottom() - keyboard_h),
            Pos2::new(rect.right() - 2.0, rect.bottom() - 2.0),
        );

        let key_w = roll_rect.width() / note_span;

        // Vertical octave / black-key lane guides
        for midi in min_note..=max_note {
            let x = roll_rect.left() + (midi - min_note) as f32 * key_w;
            let pc = midi.rem_euclid(12);
            if is_black_key(pc) {
                painter.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(x, roll_rect.top()),
                        Pos2::new(x + key_w, roll_rect.bottom()),
                    ),
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(0, 0, 0, 55),
                );
            }
            if pc == 0 {
                painter.line_segment(
                    [Pos2::new(x, roll_rect.top()), Pos2::new(x, roll_rect.bottom())],
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0x52, 0x7A, 0xFF, 45)),
                );
            }
        }

        let mut active_keys: Vec<(i32, Color32)> = Vec::new();

        if viz.falling_supported {
            let lookahead_ms = 2400.0f32;
            let roll_h = roll_rect.height().max(1.0);
            let px_per_ms = roll_h / lookahead_ms;

            for i in 0..viz.falling_note_count {
                let base = i * 5;
                if base + 4 >= viz.falling_notes.len() {
                    break;
                }
                let ch = viz.falling_notes[base] as usize;
                let midi_f = viz.falling_notes[base + 1];
                let start_ms = viz.falling_notes[base + 3];
                let end_ms = viz.falling_notes[base + 4].max(start_ms + 30.0);

                let midi_i = midi_f.round() as i32;
                if midi_i < min_note || midi_i > max_note {
                    continue;
                }

                let y_bottom = roll_rect.bottom() - start_ms * px_per_ms;
                let y_top = roll_rect.bottom() - end_ms * px_per_ms;

                if y_bottom < roll_rect.top() || y_top > roll_rect.bottom() {
                    continue;
                }

                let clamped_top = y_top.max(roll_rect.top());
                let clamped_bottom = y_bottom.min(roll_rect.bottom());
                if clamped_bottom <= clamped_top {
                    continue;
                }

                let x = roll_rect.left() + (midi_i - min_note) as f32 * key_w;
                let pad = (key_w * 0.1).min(1.8);
                let col = channel_color(ch);
                let is_hitting = start_ms <= 20.0 && end_ms >= -20.0;
                if is_hitting {
                    active_keys.push((midi_i, col));
                }

                let note_rect = Rect::from_min_max(
                    Pos2::new(x + pad, clamped_top),
                    Pos2::new((x + key_w - pad).max(x + pad + 2.0), clamped_bottom),
                );
                painter.rect(
                    note_rect,
                    CornerRadius::same(3),
                    if is_hitting { brighten(col, 40) } else { col },
                    Stroke::new(0.8_f32, Color32::from_rgba_unmultiplied(16, 19, 30, 180)),
                    egui::StrokeKind::Inside,
                );
            }
        } else {
            let history_len = self.realtime_history.len();
            let row_h = (roll_rect.height() / 180.0).max(1.8);
            for (age_idx, slice) in self.realtime_history.iter().rev().enumerate() {
                let y_bottom = roll_rect.bottom() - age_idx as f32 * row_h;
                let y_top = y_bottom - row_h - 0.5;
                if y_bottom < roll_rect.top() {
                    break;
                }
                let fade = (1.0 - age_idx as f32 / history_len.max(1) as f32).clamp(0.2, 1.0);
                for &(ch, midi_f, vel) in &slice.notes {
                    let midi_i = midi_f.round() as i32;
                    if midi_i < min_note || midi_i > max_note {
                        continue;
                    }
                    let base_col = channel_color(ch);
                    if age_idx == 0 {
                        active_keys.push((midi_i, base_col));
                    }
                    let alpha = (fade * (0.45 + 0.55 * vel) * 255.0) as u8;
                    let col = Color32::from_rgba_unmultiplied(
                        base_col.r(),
                        base_col.g(),
                        base_col.b(),
                        alpha,
                    );
                    let x = roll_rect.left() + (midi_i - min_note) as f32 * key_w;
                    let pad = (key_w * 0.08).min(1.5);
                    painter.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(x + pad, y_top.max(roll_rect.top())),
                            Pos2::new((x + key_w - pad).max(x + pad + 2.0), y_bottom),
                        ),
                        CornerRadius::same(2),
                        col,
                    );
                }
            }
        }

        // Hit line
        painter.line_segment(
            [
                Pos2::new(roll_rect.left(), roll_rect.bottom()),
                Pos2::new(roll_rect.right(), roll_rect.bottom()),
            ],
            Stroke::new(2.0_f32, ACCENT_COBALT),
        );

        // Piano keyboard (white keys then black keys)
        for midi in min_note..=max_note {
            let pc = midi.rem_euclid(12);
            if is_black_key(pc) {
                continue;
            }
            let x = key_rect.left() + (midi - min_note) as f32 * key_w;
            let hit = active_keys.iter().find(|(m, _)| *m == midi).map(|(_, c)| *c);
            let fill = hit.unwrap_or(Color32::from_rgb(0xE8, 0xEC, 0xF4));
            let kr = Rect::from_min_max(
                Pos2::new(x, key_rect.top()),
                Pos2::new(x + key_w, key_rect.bottom()),
            );
            painter.rect(
                kr,
                CornerRadius::same(2),
                fill,
                Stroke::new(0.6_f32, Color32::from_rgb(0x2A, 0x30, 0x42)),
                egui::StrokeKind::Inside,
            );
            if pc == 0 && key_w >= 8.0 {
                let octave = (midi / 12) - 1;
                painter.text(
                    Pos2::new(kr.center().x, kr.bottom() - 8.0),
                    egui::Align2::CENTER_CENTER,
                    format!("C{octave}"),
                    FontId::proportional(9.5),
                    if hit.is_some() {
                        BG_DEEP
                    } else {
                        Color32::from_rgb(0x45, 0x4E, 0x66)
                    },
                );
            }
        }
        for midi in min_note..=max_note {
            let pc = midi.rem_euclid(12);
            if !is_black_key(pc) {
                continue;
            }
            let x = key_rect.left() + (midi - min_note) as f32 * key_w;
            let hit = active_keys.iter().find(|(m, _)| *m == midi).map(|(_, c)| *c);
            let fill = hit.unwrap_or(Color32::from_rgb(0x18, 0x1D, 0x2B));
            let kr = Rect::from_min_max(
                Pos2::new(x + key_w * 0.05, key_rect.top()),
                Pos2::new(x + key_w * 0.95, key_rect.top() + keyboard_h * 0.62),
            );
            painter.rect(
                kr,
                CornerRadius::same(2),
                fill,
                Stroke::new(0.6_f32, Color32::from_rgb(0x0B, 0x0E, 0x17)),
                egui::StrokeKind::Inside,
            );
        }

        let mode_label = if viz.falling_supported {
            "FALLING LOOKAHEAD"
        } else {
            "REALTIME PITCH"
        };
        painter.text(
            Pos2::new(roll_rect.right() - 10.0, roll_rect.top() + 12.0),
            egui::Align2::RIGHT_CENTER,
            mode_label,
            FontId::monospace(10.5),
            TEXT_MUTED,
        );
    }
}

fn is_black_key(pitch_class: i32) -> bool {
    matches!(pitch_class, 1 | 3 | 6 | 8 | 10)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let r = a.r() as f32 + (b.r() as f32 - a.r() as f32) * t;
    let g = a.g() as f32 + (b.g() as f32 - a.g() as f32) * t;
    let bl = a.b() as f32 + (b.b() as f32 - a.b() as f32) * t;
    Color32::from_rgb(r as u8, g as u8, bl as u8)
}

fn brighten(c: Color32, amount: u8) -> Color32 {
    Color32::from_rgb(
        c.r().saturating_add(amount),
        c.g().saturating_add(amount),
        c.b().saturating_add(amount),
    )
}
