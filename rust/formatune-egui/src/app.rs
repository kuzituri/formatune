use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, Color32, CornerRadius, Key, RichText, Stroke, Vec2};
use formatune_core::{
    export_track_to_file, has_psf_bios, has_soundfont, set_psf_bios, set_soundfont, soundfont_name,
    EngineSnapshot, ExportError, ExportFormat, ExportOptions, LoopMode, EQ_BAND_COUNT,
    EQ_FREQUENCIES_HZ, EQ_MAX_DB, EQ_MIN_DB,
};

use crate::audio::{is_desktop_supported_file, AudioBackend, VizState};
use crate::config::{AppConfig, UiLanguage};
use crate::theme::{
    channel_color, ACCENT_COBALT, ACCENT_COBALT_LIGHT, ACCENT_CORAL, BG_CARD, BG_DEEP,
    BG_ELEVATED, BG_SURFACE, BORDER_SUBTLE, TEXT_MUTED, TEXT_PRIMARY,
};
use crate::visualizers::VisualizerState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MainTab {
    NowPlaying,
    Oscilloscope,
    PianoRoll,
    MixerDsp,
    Settings,
}

#[derive(Clone)]
struct LibraryEntry {
    path: PathBuf,
    display_name: String,
    ext_upper: String,
}

#[derive(Clone)]
struct LoadedTrackSource {
    file_name: String,
    data: Option<Vec<u8>>, // None = built-in demo
    libs: HashMap<String, Vec<u8>>,
}

struct ExportJobState {
    running: bool,
    progress_per_mille: Arc<AtomicU32>,
    cancelled: Arc<AtomicBool>,
    result_message: Arc<Mutex<Option<Result<String, String>>>>,
}

impl Default for ExportJobState {
    fn default() -> Self {
        Self {
            running: false,
            progress_per_mille: Arc::new(AtomicU32::new(0)),
            cancelled: Arc::new(AtomicBool::new(false)),
            result_message: Arc::new(Mutex::new(None)),
        }
    }
}

pub struct FormatuneApp {
    config: AppConfig,
    audio: AudioBackend,
    snapshot: EngineSnapshot,
    viz_state: VisualizerState,

    active_tab: MainTab,
    library_entries: Vec<LibraryEntry>,
    library_filter: String,
    current_entry_idx: Option<usize>,
    current_source: Option<LoadedTrackSource>,

    status_banner: Option<(String, bool)>, // (message, is_error)
    new_format_vol_key: String,

    // Export modal state
    show_export_modal: bool,
    export_format: ExportFormat,
    export_loop_count: u32,
    export_fade_out: bool,
    export_fade_secs: u32,
    export_job: ExportJobState,
}

impl FormatuneApp {
    pub fn new() -> Self {
        let config = AppConfig::load();

        // Restore persisted SoundFont / PSF BIOS if files still exist
        if let Some(sf_path) = &config.soundfont_path {
            if let Ok(bytes) = fs::read(sf_path) {
                let name = sf_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("soundfont.sf2");
                let _ = set_soundfont(&bytes, name);
            }
        }
        if let Some(bios_path) = &config.psf_bios_path {
            if let Ok(bytes) = fs::read(bios_path) {
                let _ = set_psf_bios(&bytes);
            }
        }

        let audio = AudioBackend::new(&config.playback, config.master_volume);
        let status_banner = audio
            .audio_device_error
            .as_ref()
            .map(|e| (e.clone(), true));

        let mut app = Self {
            snapshot: audio.snapshot(),
            audio,
            viz_state: VisualizerState::default(),
            active_tab: MainTab::NowPlaying,
            library_entries: Vec::new(),
            library_filter: String::new(),
            current_entry_idx: None,
            current_source: None,
            status_banner,
            new_format_vol_key: String::new(),
            show_export_modal: false,
            export_format: ExportFormat::Mp3,
            export_loop_count: 2,
            export_fade_out: true,
            export_fade_secs: 8,
            export_job: ExportJobState::default(),
            config,
        };

        if let Some(folder) = app.config.last_folder.clone() {
            if folder.is_dir() {
                app.scan_folder(&folder);
            }
        }

        app
    }

    fn t<'a>(&self, ja: &'a str, en: &'a str) -> &'a str {
        match self.config.language {
            UiLanguage::Ja => ja,
            UiLanguage::En => en,
        }
    }

    fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_banner = Some((msg.into(), is_error));
    }

    fn scan_folder(&mut self, folder: &Path) {
        let mut entries = Vec::new();
        collect_folder_files(folder, &mut entries, 0);
        entries.sort_by(|a, b| {
            a.display_name
                .to_ascii_lowercase()
                .cmp(&b.display_name.to_ascii_lowercase())
        });
        self.library_entries = entries;
        self.config.last_folder = Some(folder.to_path_buf());
        self.config.save();
    }

    fn open_file_path(&mut self, path: &Path) {
        if path.is_dir() {
            self.scan_folder(path);
            let msg = format!(
                "{} ({} {})",
                path.display(),
                self.library_entries.len(),
                self.t("曲", "tracks")
            );
            self.set_status(msg, false);
            return;
        }

        // Also scan parent folder if library is empty or from another folder
        if let Some(parent) = path.parent() {
            let need_scan = self
                .config
                .last_folder
                .as_deref()
                .map(|p| p != parent)
                .unwrap_or(true);
            if need_scan {
                self.scan_folder(parent);
            }
        }

        match self.audio.load_file(path) {
            Ok((snap, data, libs)) => {
                let file_name = snap.file_name.clone();
                self.snapshot = snap;
                self.current_source = Some(LoadedTrackSource {
                    file_name,
                    data: Some(data),
                    libs,
                });
                self.current_entry_idx = self
                    .library_entries
                    .iter()
                    .position(|e| e.path == path);
                self.status_banner = None;
            }
            Err(e) => {
                self.set_status(format!("{}: {e}", self.t("読み込みエラー", "Load error")), true);
            }
        }
    }

    fn load_demo(&mut self) {
        match self.audio.load_demo() {
            Ok(snap) => {
                self.current_source = Some(LoadedTrackSource {
                    file_name: snap.file_name.clone(),
                    data: None,
                    libs: HashMap::new(),
                });
                self.snapshot = snap;
                self.current_entry_idx = None;
                self.status_banner = None;
            }
            Err(e) => {
                self.set_status(format!("Demo error: {e}"), true);
            }
        }
    }

    fn play_next(&mut self) {
        if self.snapshot.loaded && self.snapshot.subtracks.len() > 1 {
            let next_sub = self.snapshot.metadata.track_index + 1;
            if next_sub < self.snapshot.subtracks.len() {
                if let Ok(snap) = self.audio.select_track(next_sub) {
                    self.snapshot = snap;
                    return;
                }
            }
        }
        if self.library_entries.is_empty() {
            return;
        }
        let next_idx = match self.current_entry_idx {
            Some(i) => (i + 1) % self.library_entries.len(),
            None => 0,
        };
        let path = self.library_entries[next_idx].path.clone();
        self.open_file_path(&path);
    }

    fn play_prev(&mut self) {
        if self.snapshot.loaded && self.snapshot.subtracks.len() > 1 {
            let cur = self.snapshot.metadata.track_index;
            if cur > 0 {
                if let Ok(snap) = self.audio.select_track(cur - 1) {
                    self.snapshot = snap;
                    return;
                }
            }
        }
        if self.library_entries.is_empty() {
            return;
        }
        let prev_idx = match self.current_entry_idx {
            Some(0) | None => self.library_entries.len() - 1,
            Some(i) => i - 1,
        };
        let path = self.library_entries[prev_idx].path.clone();
        self.open_file_path(&path);
    }

    fn start_export(&mut self, output_path: PathBuf) {
        let Some(src) = self.current_source.clone() else {
            return;
        };
        let opts = ExportOptions {
            format: self.export_format,
            loop_count: self.export_loop_count,
            fade_out: self.export_fade_out,
            fade_secs: self.export_fade_secs,
            default_length_secs: self.config.playback.default_length_secs,
            sample_rate: 44_100,
            track_index: self.snapshot.metadata.track_index,
            mp3_bitrate_kbps: 192,
            ogg_quality: 0.5,
            echo_enabled: self.config.playback.echo_enabled,
            stereo_depth: self.config.playback.stereo_depth,
            decoder_settings: self.config.playback.decoder_settings.clone(),
        };

        self.export_job.running = true;
        self.export_job.progress_per_mille.store(0, Ordering::Release);
        self.export_job.cancelled.store(false, Ordering::Release);
        if let Ok(mut res) = self.export_job.result_message.lock() {
            *res = None;
        }

        let prog = Arc::clone(&self.export_job.progress_per_mille);
        let cancel = Arc::clone(&self.export_job.cancelled);
        let res_slot = Arc::clone(&self.export_job.result_message);

        std::thread::spawn(move || {
            let outcome = export_track_to_file(
                src.data.as_deref(),
                &src.file_name,
                &src.libs,
                &opts,
                &output_path,
                |p| {
                    let pm = (p.clamp(0.0, 1.0) * 1000.0).round() as u32;
                    prog.store(pm, Ordering::Relaxed);
                    !cancel.load(Ordering::Relaxed)
                },
            );
            let msg = match outcome {
                Ok(r) => Ok(format!(
                    "Saved {} ({:.2} MB, {})",
                    output_path.display(),
                    r.bytes_written as f64 / (1024.0 * 1024.0),
                    format_ms(r.duration_ms)
                )),
                Err(ExportError::Cancelled) => Err("Export cancelled".to_string()),
                Err(ExportError::Failed(e)) => Err(format!("Export failed: {e}")),
            };
            if let Ok(mut guard) = res_slot.lock() {
                *guard = Some(msg);
            }
        });
    }

    fn poll_export_job(&mut self) {
        if !self.export_job.running {
            return;
        }
        let finished = self
            .export_job
            .result_message
            .lock()
            .ok()
            .and_then(|g| g.clone());
        if let Some(outcome) = finished {
            self.export_job.running = false;
            match outcome {
                Ok(msg) => self.set_status(msg, false),
                Err(err) => self.set_status(err, true),
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(first) = dropped.first() {
            self.open_file_path(first);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let space = ctx.input(|i| i.key_pressed(Key::Space));
        let left = ctx.input(|i| i.key_pressed(Key::ArrowLeft));
        let right = ctx.input(|i| i.key_pressed(Key::ArrowRight));
        if space && self.snapshot.loaded {
            self.snapshot.is_playing = self.audio.toggle_play_pause();
        }
        if left && self.snapshot.loaded {
            let target = self.snapshot.position_ms.saturating_sub(5_000);
            let _ = self.audio.seek_ms(target);
        }
        if right && self.snapshot.loaded {
            let target = (self.snapshot.position_ms + 5_000)
                .min(self.snapshot.effective_duration_ms.max(1));
            let _ = self.audio.seek_ms(target);
        }
    }

    fn ui_top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(14, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // Brand title
                    ui.label(
                        RichText::new("FORMATUNE")
                            .strong()
                            .size(18.0)
                            .color(TEXT_PRIMARY),
                    );
                    ui.label(
                        RichText::new("egui")
                            .size(11.5)
                            .strong()
                            .color(ACCENT_CORAL),
                    );

                    if self.snapshot.loaded {
                        egui::Frame::new()
                            .fill(ACCENT_COBALT)
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(8, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&self.snapshot.metadata.format)
                                        .strong()
                                        .size(11.0)
                                        .color(TEXT_PRIMARY),
                                );
                            });
                    }

                    ui.separator();

                    if ui.button(self.t("ファイルを開く", "Open File")).clicked() {
                        if let Some(path) = rfd::FileDialog::new().pick_file() {
                            self.open_file_path(&path);
                        }
                    }
                    if ui.button(self.t("フォルダを開く", "Open Folder")).clicked() {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            self.scan_folder(&folder);
                        }
                    }
                    if ui.button(self.t("デモ曲", "Demo")).clicked() {
                        self.load_demo();
                    }

                    ui.add_enabled_ui(self.snapshot.loaded, |ui| {
                        if ui.button(self.t("変換 / 書き出し", "Export")).clicked() {
                            self.show_export_modal = true;
                        }
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let lang_btn = match self.config.language {
                            UiLanguage::Ja => "JP / EN",
                            UiLanguage::En => "EN / JP",
                        };
                        if ui.button(lang_btn).clicked() {
                            self.config.language = match self.config.language {
                                UiLanguage::Ja => UiLanguage::En,
                                UiLanguage::En => UiLanguage::Ja,
                            };
                            self.config.save();
                        }

                        ui.label(
                            RichText::new(format!("{} Hz", self.audio.sample_rate()))
                                .size(11.0)
                                .color(TEXT_MUTED),
                        );
                    });
                });

                if let Some((msg, is_err)) = self.status_banner.clone() {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let col = if is_err { ACCENT_CORAL } else { ACCENT_COBALT_LIGHT };
                        ui.label(RichText::new(msg).size(12.0).color(col));
                        if ui.small_button("×").clicked() {
                            self.status_banner = None;
                        }
                    });
                }
            });
    }

    fn ui_left_sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("library_panel")
            .resizable(true)
            .default_width(270.0)
            .min_width(200.0)
            .max_width(440.0)
            .frame(
                egui::Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::same(10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(self.t("ライブラリ", "Library"))
                            .strong()
                            .size(14.0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{}", self.library_entries.len()))
                                .size(11.5)
                                .color(TEXT_MUTED),
                        );
                    });
                });

                if let Some(folder) = &self.config.last_folder {
                    let folder_name = folder
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Folder");
                    ui.label(
                        RichText::new(folder_name)
                            .size(11.0)
                            .color(TEXT_MUTED),
                    );
                }

                ui.add_space(4.0);
                let filter_hint = self.t("曲名・拡張子で検索...", "Filter tracks...");
                ui.horizontal(|ui| {
                    let w = if self.library_filter.is_empty() {
                        ui.available_width()
                    } else {
                        (ui.available_width() - 28.0).max(80.0)
                    };
                    ui.add(
                        egui::TextEdit::singleline(&mut self.library_filter)
                            .hint_text(filter_hint)
                            .desired_width(w),
                    );
                    if !self.library_filter.is_empty() && ui.small_button("×").clicked() {
                        self.library_filter.clear();
                    }
                });
                ui.add_space(6.0);

                let has_subtracks = self.snapshot.loaded && self.snapshot.subtracks.len() > 1;
                let avail_h = ui.available_height();
                let list_h = if has_subtracks {
                    (avail_h * 0.62).max(120.0)
                } else {
                    avail_h.max(120.0)
                };

                let filter_lower = self.library_filter.trim().to_ascii_lowercase();
                let mut clicked_path: Option<PathBuf> = None;

                egui::ScrollArea::vertical()
                    .id_salt("library_scroll")
                    .max_height(list_h)
                    .show(ui, |ui| {
                        if self.library_entries.is_empty() {
                            ui.add_space(16.0);
                            ui.label(
                                RichText::new(self.t(
                                    "フォルダを開くか、音声ファイルを\nウィンドウにドラッグ＆ドロップしてください。",
                                    "Open a folder or drag & drop\naudio files into this window.",
                                ))
                                .size(12.0)
                                .color(TEXT_MUTED),
                            );
                        } else {
                            for (idx, entry) in self.library_entries.iter().enumerate() {
                                if !filter_lower.is_empty()
                                    && !entry
                                        .display_name
                                        .to_ascii_lowercase()
                                        .contains(&filter_lower)
                                    && !entry
                                        .ext_upper
                                        .to_ascii_lowercase()
                                        .contains(&filter_lower)
                                {
                                    continue;
                                }
                                let selected = self.current_entry_idx == Some(idx);
                                let bg = if selected { BG_ELEVATED } else { Color32::TRANSPARENT };
                                let stroke = if selected {
                                    Stroke::new(1.0_f32, ACCENT_COBALT)
                                } else {
                                    Stroke::NONE
                                };
                                let resp = egui::Frame::new()
                                    .fill(bg)
                                    .stroke(stroke)
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(egui::Margin::symmetric(6, 4))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            let badge_bg = if selected {
                                                Color32::from_rgba_unmultiplied(0xFF, 0x57, 0x38, 40)
                                            } else {
                                                Color32::from_rgba_unmultiplied(0x26, 0x56, 0xFF, 32)
                                            };
                                            egui::Frame::new()
                                                .fill(badge_bg)
                                                .corner_radius(CornerRadius::same(4))
                                                .inner_margin(egui::Margin::symmetric(5, 1))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new(&entry.ext_upper)
                                                            .monospace()
                                                            .size(9.5)
                                                            .strong()
                                                            .color(if selected {
                                                                ACCENT_CORAL
                                                            } else {
                                                                ACCENT_COBALT_LIGHT
                                                            }),
                                                    );
                                                });
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&entry.display_name)
                                                        .size(12.0)
                                                        .color(if selected {
                                                            TEXT_PRIMARY
                                                        } else {
                                                            Color32::from_rgb(0xD4, 0xDC, 0xEC)
                                                        }),
                                                )
                                                .truncate(),
                                            );
                                        });
                                    })
                                    .response
                                    .interact(egui::Sense::click());
                                if resp.clicked() {
                                    clicked_path = Some(entry.path.clone());
                                }
                            }
                        }
                    });

                if let Some(p) = clicked_path {
                    self.open_file_path(&p);
                }

                if has_subtracks {
                    ui.add_space(6.0);
                    ui.separator();
                    ui.label(
                        RichText::new(format!(
                            "{} ({})",
                            self.t("サブトラック", "Subtracks"),
                            self.snapshot.subtracks.len()
                        ))
                        .strong()
                        .size(13.0),
                    );
                    let mut sub_clicked: Option<usize> = None;
                    egui::ScrollArea::vertical()
                        .id_salt("subtracks_scroll")
                        .show(ui, |ui| {
                            for sub in &self.snapshot.subtracks {
                                let is_cur = sub.index == self.snapshot.metadata.track_index;
                                let label = format!(
                                    "{:02}. {} ({})",
                                    sub.index + 1,
                                    sub.title,
                                    format_ms(sub.duration_ms)
                                );
                                if ui.selectable_label(is_cur, label).clicked() {
                                    sub_clicked = Some(sub.index);
                                }
                            }
                        });
                    if let Some(idx) = sub_clicked {
                        match self.audio.select_track(idx) {
                            Ok(snap) => self.snapshot = snap,
                            Err(e) => self.set_status(e, true),
                        }
                    }
                }
            });
    }

    fn ui_bottom_transport(&mut self, ctx: &egui::Context, viz: &VizState) {
        egui::TopBottomPanel::bottom("transport_bar")
            .frame(
                egui::Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(16, 10)),
            )
            .show(ctx, |ui| {
                let pos_ms = viz.position_ms;
                let dur_ms = self.snapshot.effective_duration_ms.max(1);
                let is_infinite = self.config.playback.loop_mode == LoopMode::Infinite;

                // Seek bar row
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format_ms(pos_ms))
                            .monospace()
                            .size(12.0)
                            .color(TEXT_PRIMARY),
                    );

                    let mut slider_val = (pos_ms as f64).min(dur_ms as f64);
                    let slider = egui::Slider::new(&mut slider_val, 0.0..=(dur_ms as f64))
                        .show_value(false)
                        .trailing_fill(true);
                    ui.style_mut().spacing.slider_width = (ui.available_width() - 90.0).max(120.0);
                    let resp = ui.add_enabled(self.snapshot.loaded, slider);
                    if resp.changed() || resp.drag_stopped() {
                        let _ = self.audio.seek_ms(slider_val as u64);
                    }

                    let right_label = if is_infinite {
                        "∞".to_string()
                    } else if viz.is_fading {
                        format!("{} (Fade)", format_ms(dur_ms))
                    } else {
                        format_ms(dur_ms)
                    };
                    ui.label(
                        RichText::new(right_label)
                            .monospace()
                            .size(12.0)
                            .color(if viz.is_fading {
                                ACCENT_CORAL
                            } else {
                                TEXT_MUTED
                            }),
                    );
                });

                ui.add_space(4.0);

                // Controls row
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new("⏮").min_size(Vec2::new(36.0, 30.0)))
                        .clicked()
                    {
                        self.play_prev();
                    }

                    let play_label = if viz.is_playing { "⏸" } else { "▶" };
                    let play_btn = egui::Button::new(
                        RichText::new(play_label)
                            .size(15.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    )
                    .fill(ACCENT_COBALT)
                    .corner_radius(CornerRadius::same(8))
                    .min_size(Vec2::new(48.0, 30.0));
                    if ui.add_enabled(self.snapshot.loaded, play_btn).clicked() {
                        self.snapshot.is_playing = self.audio.toggle_play_pause();
                    }

                    if ui
                        .add(
                            egui::Button::new(RichText::new("⏭").color(TEXT_PRIMARY))
                                .min_size(Vec2::new(36.0, 30.0)),
                        )
                        .clicked()
                    {
                        self.play_next();
                    }

                    ui.add_space(8.0);
                    let loop_text = if is_infinite {
                        self.t("∞ 無限ループ", "∞ Infinite")
                    } else {
                        self.t("🔁 有限ループ", "🔁 Finite")
                    };
                    let loop_btn = egui::Button::new(
                        RichText::new(loop_text)
                            .size(12.0)
                            .color(if is_infinite { TEXT_PRIMARY } else { TEXT_MUTED }),
                    )
                    .fill(if is_infinite { ACCENT_CORAL } else { BG_CARD })
                    .min_size(Vec2::new(0.0, 30.0));
                    if ui.add(loop_btn).clicked() {
                        self.config.playback.loop_mode = if is_infinite {
                            LoopMode::Finite
                        } else {
                            LoopMode::Infinite
                        };
                        self.audio.set_loop_mode(self.config.playback.loop_mode);
                        self.snapshot = self.audio.snapshot();
                        self.config.save();
                    }

                    ui.add_space(12.0);
                    if self.snapshot.loaded {
                        let title = if !self.snapshot.metadata.song.is_empty() {
                            self.snapshot.metadata.song.as_str()
                        } else {
                            self.snapshot.file_name.as_str()
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(title).strong().size(13.0).color(TEXT_PRIMARY),
                            )
                            .truncate(),
                        );
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut vol_pct = (self.config.master_volume * 100.0).round();
                        ui.label(
                            RichText::new(format!("{:3.0}%", vol_pct))
                                .monospace()
                                .size(11.5)
                                .color(TEXT_MUTED),
                        );
                        ui.style_mut().spacing.slider_width = 110.0;
                        if ui
                            .add(
                                egui::Slider::new(&mut vol_pct, 0.0..=150.0)
                                    .show_value(false)
                                    .trailing_fill(true),
                            )
                            .changed()
                        {
                            self.config.master_volume = vol_pct / 100.0;
                            self.audio.set_master_volume(self.config.master_volume);
                            self.config.save();
                        }
                        ui.label(RichText::new("🔊").size(13.0).color(TEXT_MUTED));
                    });
                });
            });
    }

    fn ui_center_panel(&mut self, ctx: &egui::Context, viz: &VizState) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG_DEEP)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(ctx, |ui| {
                // Navigation tabs in a sleek pill bar
                egui::Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let tabs = [
                                (MainTab::NowPlaying, self.t("プレーヤー", "Now Playing")),
                                (MainTab::Oscilloscope, self.t("オシロスコープ", "Oscilloscope")),
                                (MainTab::PianoRoll, self.t("ピアノロール", "Piano Roll")),
                                (MainTab::MixerDsp, self.t("ミキサー & DSP/EQ", "Mixer & DSP/EQ")),
                                (MainTab::Settings, self.t("設定", "Settings")),
                            ];
                            for (tab, label) in tabs {
                                let selected = self.active_tab == tab;
                                let btn = egui::Button::new(
                                    RichText::new(label)
                                        .size(12.5)
                                        .strong()
                                        .color(if selected { TEXT_PRIMARY } else { TEXT_MUTED }),
                                )
                                .fill(if selected { ACCENT_COBALT } else { Color32::TRANSPARENT })
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(7))
                                .min_size(Vec2::new(0.0, 28.0));
                                if ui.add(btn).clicked() {
                                    self.active_tab = tab;
                                }
                            }
                        });
                    });

                ui.add_space(10.0);

                match self.active_tab {
                    MainTab::NowPlaying => self.ui_tab_now_playing(ui, viz),
                    MainTab::Oscilloscope => self.ui_tab_oscilloscope(ui, viz),
                    MainTab::PianoRoll => self.ui_tab_piano_roll(ui, viz),
                    MainTab::MixerDsp => self.ui_tab_mixer_dsp(ui),
                    MainTab::Settings => self.ui_tab_settings(ui),
                }
            });
    }

    fn ui_tab_now_playing(&mut self, ui: &mut egui::Ui, viz: &VizState) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            // Track Metadata Card
            egui::Frame::new()
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::same(16))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if !self.snapshot.loaded {
                        ui.label(
                            RichText::new(self.t(
                                "再生中の曲はありません",
                                "No track loaded",
                            ))
                            .size(18.0)
                            .strong(),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(self.t(
                                "「ファイルを開く」「フォルダを開く」「デモ曲」またはドラッグ＆ドロップで再生できます。",
                                "Use Open File, Open Folder, Demo, or drag & drop files to begin.",
                            ))
                            .color(TEXT_MUTED),
                        );
                    } else {
                        let m = &self.snapshot.metadata;
                        let title = if m.song.is_empty() {
                            &self.snapshot.file_name
                        } else {
                            &m.song
                        };
                        ui.label(RichText::new(title).size(22.0).strong().color(TEXT_PRIMARY));
                        if !m.game.is_empty() {
                            ui.label(
                                RichText::new(&m.game)
                                    .size(14.5)
                                    .color(ACCENT_COBALT_LIGHT),
                            );
                        }
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            if !m.author.is_empty() {
                                ui.label(
                                    RichText::new(format!(
                                        "{}: {}",
                                        self.t("作曲", "Author"),
                                        m.author
                                    ))
                                    .size(12.5)
                                    .color(TEXT_MUTED),
                                );
                                ui.separator();
                            }
                            if !m.system.is_empty() {
                                ui.label(
                                    RichText::new(format!(
                                        "{}: {}",
                                        self.t("システム", "System"),
                                        m.system
                                    ))
                                    .size(12.5)
                                    .color(TEXT_MUTED),
                                );
                                ui.separator();
                            }
                            ui.label(
                                RichText::new(format!(
                                    "{}: {}",
                                    self.t("ファイル", "File"),
                                    self.snapshot.file_name
                                ))
                                .size(12.0)
                                .color(TEXT_MUTED),
                            );
                            if m.track_count > 1 {
                                ui.separator();
                                ui.label(
                                    RichText::new(format!(
                                        "Track {}/{}",
                                        m.track_index + 1,
                                        m.track_count
                                    ))
                                    .size(12.0)
                                    .color(ACCENT_CORAL),
                                );
                            }
                        });
                        if !m.copyright.is_empty() {
                            ui.label(RichText::new(&m.copyright).size(11.5).color(TEXT_MUTED));
                        }
                        if !m.comment.is_empty() {
                            ui.add_space(4.0);
                            ui.label(RichText::new(&m.comment).size(11.5).color(TEXT_MUTED));
                        }
                    }
                });

            let remaining_h = (ui.available_height() - 68.0).max(240.0);
            let scope_h = (remaining_h * 0.46).clamp(120.0, 240.0);
            let spec_h = (remaining_h * 0.54).clamp(140.0, 280.0);

            ui.add_space(12.0);
            ui.label(
                RichText::new(self.t("マスター波形オシロスコープ", "Master Waveform Oscilloscope"))
                    .strong()
                    .size(12.5)
                    .color(TEXT_MUTED),
            );
            self.viz_state.draw_master_scope(ui, viz, scope_h);

            ui.add_space(12.0);
            ui.label(
                RichText::new(self.t("24バンド・スペクトラムアナライザー", "24-Band Spectrum Analyzer"))
                    .strong()
                    .size(12.5)
                    .color(TEXT_MUTED),
            );
            self.viz_state.draw_spectrum(ui, viz, spec_h);
        });
    }

    fn ui_tab_oscilloscope(&mut self, ui: &mut egui::Ui, viz: &VizState) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(self.t("列数:", "Columns:")).color(TEXT_MUTED));
            for cols in 1..=4 {
                if ui
                    .selectable_label(self.config.scope_columns == cols, format!("{cols}"))
                    .clicked()
                {
                    self.config.scope_columns = cols;
                    self.config.save();
                }
            }
            ui.separator();
            if ui.button(self.t("ミュート/ソロ全解除", "Reset Mixer")).clicked() {
                self.snapshot = self.audio.reset_mixer();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} ch",
                        viz.channel_count.max(self.snapshot.voices.len())
                    ))
                    .size(12.0)
                    .color(TEXT_MUTED),
                );
            });
        });

        ui.add_space(8.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            let (mute_idx, solo_idx) = self.viz_state.draw_channel_scopes(
                ui,
                viz,
                &self.snapshot.voices,
                self.config.scope_columns,
            );
            if let Some(ch) = mute_idx {
                self.snapshot = self.audio.toggle_voice_mute(ch);
            }
            if let Some(ch) = solo_idx {
                self.snapshot = self.audio.toggle_voice_solo(ch);
            }
        });
    }

    fn ui_tab_piano_roll(&mut self, ui: &mut egui::Ui, viz: &VizState) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(self.t("音域プリセット:", "Range:")).color(TEXT_MUTED));
            let presets = [
                ("C0–C9 (Full)", 12u8, 120u8),
                ("C1–C7", 24u8, 96u8),
                ("C2–C6", 36u8, 84u8),
            ];
            for (label, lo, hi) in presets {
                let active = self.config.piano_min_midi == lo && self.config.piano_max_midi == hi;
                if ui.selectable_label(active, label).clicked() {
                    self.config.piano_min_midi = lo;
                    self.config.piano_max_midi = hi;
                    self.config.save();
                }
            }
        });
        ui.add_space(8.0);
        self.viz_state.draw_piano_roll(
            ui,
            viz,
            self.config.piano_min_midi,
            self.config.piano_max_midi,
        );
    }

    fn ui_tab_mixer_dsp(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            // 1. Tempo / Pitch / Playback controls
            egui::Frame::new()
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(self.t("テンポ / ピッチ / ループ", "Tempo / Pitch / Loop"))
                                .strong()
                                .size(14.0),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(self.t("リセット", "Reset")).clicked() {
                                self.audio.reset_tempo_pitch();
                                self.config.playback.tempo = 1.0;
                                self.config.playback.pitch_semitones = 0.0;
                                self.snapshot = self.audio.snapshot();
                                self.config.save();
                            }
                        });
                    });

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let mut tempo = self.config.playback.tempo;
                        ui.label(self.t("テンポ:", "Tempo:"));
                        if ui
                            .add(
                                egui::Slider::new(&mut tempo, 0.25..=2.0)
                                    .suffix("x")
                                    .fixed_decimals(2),
                            )
                            .changed()
                        {
                            self.config.playback.tempo = tempo;
                            self.audio.set_tempo(tempo);
                            self.config.save();
                        }

                        ui.add_space(12.0);
                        let mut pitch = self.config.playback.pitch_semitones;
                        ui.label(self.t("ピッチ:", "Pitch:"));
                        if ui
                            .add(
                                egui::Slider::new(&mut pitch, -12.0..=12.0)
                                    .suffix(" st")
                                    .fixed_decimals(1),
                            )
                            .changed()
                        {
                            self.config.playback.pitch_semitones = pitch;
                            self.audio.set_pitch_semitones(pitch);
                            self.config.save();
                        }

                        ui.add_space(12.0);
                        let link_label = self.t("連動 (テープ速度)", "Link (Tape)");
                        if ui
                            .checkbox(&mut self.config.playback.link_tempo_pitch, link_label)
                            .changed()
                        {
                            self.audio
                                .set_link_tempo_pitch(self.config.playback.link_tempo_pitch);
                            self.config.save();
                        }
                    });

                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(self.t("ループ回数:", "Loops:"));
                        if ui
                            .add(egui::Slider::new(&mut self.config.playback.loop_count, 1..=10))
                            .changed()
                        {
                            self.audio.set_loop_count(self.config.playback.loop_count);
                            self.snapshot = self.audio.snapshot();
                            self.config.save();
                        }

                        ui.label(self.t("フェード:", "Fade:"));
                        if ui
                            .add(
                                egui::Slider::new(&mut self.config.playback.fade_secs, 0..=30)
                                    .suffix("s"),
                            )
                            .changed()
                        {
                            self.audio.set_fade_secs(self.config.playback.fade_secs);
                            self.snapshot = self.audio.snapshot();
                            self.config.save();
                        }

                        ui.label(self.t("ステレオ深度:", "Stereo:"));
                        if ui
                            .add(
                                egui::Slider::new(&mut self.config.playback.stereo_depth, 0.0..=1.0)
                                    .fixed_decimals(2),
                            )
                            .changed()
                        {
                            self.audio.set_stereo_depth(self.config.playback.stereo_depth);
                            self.config.save();
                        }

                        let echo_label = self.t("ハードウェアエコー/リバーブ", "HW Echo / Reverb");
                        if ui
                            .checkbox(&mut self.config.playback.echo_enabled, echo_label)
                            .changed()
                        {
                            self.audio.set_echo_enabled(self.config.playback.echo_enabled);
                            self.config.save();
                        }
                    });
                });

            ui.add_space(10.0);

            // 2. 10-Band Graphic Equalizer
            egui::Frame::new()
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let mut eq_changed = false;
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(self.t("10バンド・グラフィックイコライザー", "10-Band Graphic Equalizer"))
                                .strong()
                                .size(14.0),
                        );
                        let eq_en_label = self.t("有効", "Enabled");
                        if ui
                            .checkbox(&mut self.config.playback.eq.enabled, eq_en_label)
                            .changed()
                        {
                            eq_changed = true;
                        }
                        ui.separator();
                        let presets: [(&str, [f32; EQ_BAND_COUNT]); 5] = [
                            ("Flat", [0.0; EQ_BAND_COUNT]),
                            ("Bass Boost", [6.0, 5.0, 3.5, 1.5, 0.0, 0.0, 0.0, 0.0, 0.5, 1.0]),
                            ("Vocal/Mid", [-2.0, -1.5, 0.0, 2.0, 3.5, 4.0, 3.0, 1.5, 0.0, -1.0]),
                            ("Treble Boost", [0.0, 0.0, 0.0, 0.0, 0.5, 1.5, 3.0, 4.5, 5.5, 6.0]),
                            ("V-Shape", [5.0, 4.0, 2.0, -1.0, -2.5, -2.0, 0.5, 2.5, 4.5, 5.5]),
                        ];
                        for (name, gains) in presets {
                            if ui.small_button(name).clicked() {
                                self.config.playback.eq.gains_db = gains;
                                self.config.playback.eq.enabled = name != "Flat";
                                eq_changed = true;
                            }
                        }
                    });

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        for i in 0..EQ_BAND_COUNT {
                            ui.vertical(|ui| {
                                ui.set_width(54.0);
                                let gain = &mut self.config.playback.eq.gains_db[i];
                                ui.label(
                                    RichText::new(format!("{:+.1}", *gain))
                                        .monospace()
                                        .size(10.5)
                                        .color(if gain.abs() > 0.05 {
                                            ACCENT_COBALT_LIGHT
                                        } else {
                                            TEXT_MUTED
                                        }),
                                );
                                let slider = egui::Slider::new(gain, EQ_MIN_DB..=EQ_MAX_DB)
                                    .vertical()
                                    .show_value(false);
                                if ui.add_sized([28.0, 120.0], slider).changed() {
                                    eq_changed = true;
                                }
                                let hz = EQ_FREQUENCIES_HZ[i];
                                let label = if hz >= 1000.0 {
                                    format!("{}k", (hz / 1000.0) as u32)
                                } else {
                                    format!("{}", hz as u32)
                                };
                                ui.label(RichText::new(label).size(10.5).color(TEXT_MUTED));
                            });
                        }
                    });

                    if eq_changed {
                        self.audio.set_eq_config(self.config.playback.eq);
                        self.config.save();
                    }
                });

            ui.add_space(10.0);

            // 3. Channel Mixer (Mute / Solo)
            egui::Frame::new()
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} ({})",
                                self.t("チャンネルミキサー", "Channel Mixer"),
                                self.snapshot.voices.len()
                            ))
                            .strong()
                            .size(14.0),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(self.t("全解除", "Reset All")).clicked() {
                                self.snapshot = self.audio.reset_mixer();
                            }
                        });
                    });

                    ui.add_space(6.0);
                    if self.snapshot.voices.is_empty() {
                        ui.label(
                            RichText::new(self.t("チャンネル情報なし", "No channels available"))
                                .color(TEXT_MUTED),
                        );
                    } else {
                        let mut mute_hit = None;
                        let mut solo_hit = None;
                        egui::Grid::new("mixer_grid")
                            .num_columns(4)
                            .spacing([10.0, 6.0])
                            .show(ui, |ui| {
                                for (idx, v) in self.snapshot.voices.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        let col = channel_color(idx);
                                        ui.label(
                                            RichText::new(format!("{:02}", idx + 1))
                                                .monospace()
                                                .color(col),
                                        );
                                        ui.label(
                                            RichText::new(&v.name)
                                                .color(if v.muted {
                                                    TEXT_MUTED
                                                } else {
                                                    TEXT_PRIMARY
                                                }),
                                        );
                                        if ui
                                            .add(
                                                egui::Button::new("M")
                                                    .fill(if v.muted {
                                                        ACCENT_COBALT
                                                    } else {
                                                        BG_DEEP
                                                    })
                                                    .min_size(Vec2::new(24.0, 20.0)),
                                            )
                                            .clicked()
                                        {
                                            mute_hit = Some(idx);
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new("S")
                                                    .fill(if v.solo {
                                                        ACCENT_CORAL
                                                    } else {
                                                        BG_DEEP
                                                    })
                                                    .min_size(Vec2::new(24.0, 20.0)),
                                            )
                                            .clicked()
                                        {
                                            solo_hit = Some(idx);
                                        }
                                    });
                                    if (idx + 1) % 4 == 0 {
                                        ui.end_row();
                                    }
                                }
                            });
                        if let Some(i) = mute_hit {
                            self.snapshot = self.audio.toggle_voice_mute(i);
                        }
                        if let Some(i) = solo_hit {
                            self.snapshot = self.audio.toggle_voice_solo(i);
                        }
                    }
                });
        });
    }

    fn ui_tab_settings(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            // SoundFont & PSF BIOS
            egui::Frame::new()
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(self.t("外部リソース (SoundFont / BIOS)", "External Assets (SoundFont / BIOS)"))
                            .strong()
                            .size(14.0),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("MIDI SoundFont (.sf2):");
                        let sf_label = if has_soundfont() {
                            soundfont_name()
                        } else {
                            self.t("未設定", "Not loaded").to_string()
                        };
                        ui.label(RichText::new(sf_label).color(ACCENT_COBALT_LIGHT));
                        if ui.button(self.t("選択...", "Select...")).clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("SoundFont", &["sf2", "SF2"])
                                .pick_file()
                            {
                                match fs::read(&path) {
                                    Ok(bytes) => {
                                        let name = path
                                            .file_name()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or("soundfont.sf2");
                                        match set_soundfont(&bytes, name) {
                                            Ok(()) => {
                                                self.config.soundfont_path = Some(path);
                                                self.config.save();
                                                self.set_status("SoundFont loaded", false);
                                            }
                                            Err(e) => self.set_status(e, true),
                                        }
                                    }
                                    Err(e) => self.set_status(e.to_string(), true),
                                }
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("PSF BIOS (hebios.bin):");
                        let bios_label = if has_psf_bios() {
                            self.t("読み込み済み", "Loaded")
                        } else {
                            self.t("未設定 (内蔵HLEを使用)", "Not loaded (using built-in HLE)")
                        };
                        ui.label(RichText::new(bios_label).color(ACCENT_COBALT_LIGHT));
                        if ui.button(self.t("選択...", "Select...")).clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("BIOS", &["bin", "BIN"])
                                .pick_file()
                            {
                                match fs::read(&path) {
                                    Ok(bytes) => match set_psf_bios(&bytes) {
                                        Ok(()) => {
                                            self.config.psf_bios_path = Some(path);
                                            self.config.save();
                                            self.set_status("PSF BIOS loaded", false);
                                        }
                                        Err(e) => self.set_status(e, true),
                                    },
                                    Err(e) => self.set_status(e.to_string(), true),
                                }
                            }
                        }
                    });
                });

            ui.add_space(10.0);

            // Per-decoder settings
            let mut changed = false;
            egui::Frame::new()
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(self.t("プラグイン詳細設定", "Decoder Plugin Settings"))
                            .strong()
                            .size(14.0),
                    );
                    ui.add_space(6.0);
                    let ds = &mut self.config.playback.decoder_settings;

                    ui.horizontal_wrapped(|ui| {
                        changed |= ui.checkbox(&mut ds.gme_accuracy, "GME High Accuracy").changed();
                        changed |= ui.checkbox(&mut ds.gme_echo_enabled, "SPC700 Echo").changed();
                        changed |= ui.checkbox(&mut ds.psf_prefer_hle, "PSF1 Prefer HLE").changed();
                        changed |= ui.checkbox(&mut ds.psf_reverb_enabled, "PSF SPU Reverb").changed();
                        changed |= ui.checkbox(&mut ds.xmp_dsp_lowpass, "libxmp Low-Pass").changed();
                        changed |= ui.checkbox(&mut ds.vgmstream_ignore_loop, "vgmstream Ignore Loop").changed();
                        changed |= ui.checkbox(&mut ds.vgmstream_force_loop, "vgmstream Force Loop").changed();
                        changed |= ui.checkbox(&mut ds.gsf_interpolation, "GSF Interpolation").changed();
                        changed |= ui.checkbox(&mut ds.gsf_declicking, "GSF Declicking").changed();
                        changed |= ui.checkbox(&mut ds.usf_hle_audio, "USF Fast HLE RSP").changed();
                    });

                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("libxmp Stereo Mix:");
                        changed |= ui
                            .add(egui::Slider::new(&mut ds.xmp_stereo_mix, 0..=100).suffix("%"))
                            .changed();
                        ui.label("GSF LPF:");
                        changed |= ui
                            .add(egui::Slider::new(&mut ds.gsf_filtering, 0.0..=1.0).fixed_decimals(2))
                            .changed();
                    });
                });

            ui.add_space(10.0);

            // Per-plugin & Per-format volumes
            egui::Frame::new()
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(self.t("プラグイン別音量 (0–200%)", "Per-Plugin Volume (0–200%)"))
                            .strong()
                            .size(14.0),
                    );
                    ui.add_space(6.0);
                    let ds = &mut self.config.playback.decoder_settings;
                    let mut sliders: [(&str, &mut f32); 11] = [
                        ("GME", &mut ds.gme_volume),
                        ("vgmstream", &mut ds.vgmstream_volume),
                        ("FFmpeg", &mut ds.ffmpeg_volume),
                        ("libxmp", &mut ds.xmp_volume),
                        ("OpenMPT", &mut ds.openmpt_volume),
                        ("FamiTracker", &mut ds.ftm_volume),
                        ("GSF (GBA)", &mut ds.gsf_volume),
                        ("2SF (NDS)", &mut ds.twosf_volume),
                        ("USF (N64)", &mut ds.usf_volume),
                        ("PSF / PSF2", &mut ds.psf_volume),
                        ("MIDI", &mut ds.midi_volume),
                    ];
                    egui::Grid::new("plugin_vol_grid")
                        .num_columns(2)
                        .spacing([20.0, 4.0])
                        .show(ui, |ui| {
                            for (label, val) in &mut sliders {
                                ui.label(*label);
                                let mut pct = (**val * 100.0).round();
                                if ui
                                    .add(
                                        egui::Slider::new(&mut pct, 0.0..=200.0)
                                            .suffix("%")
                                            .fixed_decimals(0),
                                    )
                                    .changed()
                                {
                                    **val = pct / 100.0;
                                    changed = true;
                                }
                                ui.end_row();
                            }
                        });

                    ui.add_space(10.0);
                    ui.separator();
                    ui.label(
                        RichText::new(self.t("フォーマット別音量 (乗算)", "Per-Format Volume (Multiplier)"))
                            .strong()
                            .size(14.0),
                    );
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_format_vol_key)
                                .hint_text("SPC / NSF / MP3 ...")
                                .desired_width(140.0),
                        );
                        if ui.button(self.t("追加", "Add")).clicked() {
                            let key = self.new_format_vol_key.trim().to_ascii_uppercase();
                            if !key.is_empty() {
                                self.config
                                    .playback
                                    .decoder_settings
                                    .format_volumes
                                    .entry(key)
                                    .or_insert(1.0);
                                self.new_format_vol_key.clear();
                                changed = true;
                            }
                        }
                        if self.snapshot.loaded {
                            let cur_fmt = self.snapshot.metadata.format.to_ascii_uppercase();
                            if ui
                                .button(format!("+ {cur_fmt}"))
                                .clicked()
                            {
                                self.config
                                    .playback
                                    .decoder_settings
                                    .format_volumes
                                    .entry(cur_fmt)
                                    .or_insert(1.0);
                                changed = true;
                            }
                        }
                    });

                    let mut remove_key: Option<String> = None;
                    for (k, v) in &mut self.config.playback.decoder_settings.format_volumes {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(k.as_str()).monospace().strong());
                            let mut pct = (*v * 100.0).round();
                            if ui
                                .add(
                                    egui::Slider::new(&mut pct, 0.0..=200.0)
                                        .suffix("%")
                                        .fixed_decimals(0),
                                )
                                .changed()
                            {
                                *v = pct / 100.0;
                                changed = true;
                            }
                            if ui.small_button("×").clicked() {
                                remove_key = Some(k.clone());
                            }
                        });
                    }
                    if let Some(k) = remove_key {
                        self.config
                            .playback
                            .decoder_settings
                            .format_volumes
                            .remove(&k);
                        changed = true;
                    }
                });

            if changed {
                self.audio
                    .set_decoder_settings(self.config.playback.decoder_settings.clone());
                self.config.save();
            }
        });
    }

    fn ui_export_modal(&mut self, ctx: &egui::Context) {
        if !self.show_export_modal {
            return;
        }
        let mut open = self.show_export_modal;
        egui::Window::new(self.t("曲の変換 / 書き出し", "Export Track"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_width(360.0);
                ui.horizontal(|ui| {
                    ui.label(self.t("形式:", "Format:"));
                    for (fmt, label) in [
                        (ExportFormat::Mp3, "MP3"),
                        (ExportFormat::Wav, "WAV"),
                        (ExportFormat::Ogg, "OGG"),
                        (ExportFormat::Flac, "FLAC"),
                    ] {
                        ui.selectable_value(&mut self.export_format, fmt, label);
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(self.t("ループ回数:", "Loops:"));
                    ui.add(egui::Slider::new(&mut self.export_loop_count, 1..=10));
                });
                let fade_label = self.t("フェードアウト有効", "Enable Fade-out");
                ui.checkbox(&mut self.export_fade_out, fade_label);
                if self.export_fade_out {
                    ui.horizontal(|ui| {
                        ui.label(self.t("フェード秒数:", "Fade seconds:"));
                        ui.add(egui::Slider::new(&mut self.export_fade_secs, 1..=30).suffix("s"));
                    });
                }

                ui.add_space(10.0);
                if self.export_job.running {
                    let p = self.export_job.progress_per_mille.load(Ordering::Relaxed) as f32 / 1000.0;
                    ui.add(egui::ProgressBar::new(p).show_percentage());
                    ui.add_space(6.0);
                    if ui.button(self.t("キャンセル", "Cancel")).clicked() {
                        self.export_job.cancelled.store(true, Ordering::Release);
                    }
                } else {
                    ui.horizontal(|ui| {
                        let start_btn = egui::Button::new(
                            RichText::new(self.t("保存先を選んで変換", "Choose Destination & Export"))
                                .strong(),
                        )
                        .fill(ACCENT_COBALT);
                        if ui.add(start_btn).clicked() {
                            let ext = self.export_format.extension();
                            let stem = Path::new(&self.snapshot.file_name)
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("export");
                            let default_name = format!("{stem}.{ext}");
                            if let Some(save_path) = rfd::FileDialog::new()
                                .set_file_name(&default_name)
                                .add_filter(ext.to_ascii_uppercase(), &[ext])
                                .save_file()
                            {
                                self.start_export(save_path);
                            }
                        }
                    });
                }
            });
        self.show_export_modal = open;
    }
}

impl eframe::App for FormatuneApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_dropped_files(ctx);
        self.handle_shortcuts(ctx);
        self.poll_export_job();

        if self.audio.take_track_ended() {
            self.play_next();
        }

        let viz = self.audio.viz_snapshot();
        self.snapshot.position_ms = viz.position_ms;
        self.snapshot.is_playing = viz.is_playing;
        self.snapshot.is_fading = viz.is_fading;

        let sig = format!(
            "{}#{}",
            self.snapshot.file_name, self.snapshot.metadata.track_index
        );
        self.viz_state.reset_if_track_changed(&sig);
        self.viz_state.push_realtime_notes(&viz);

        self.ui_top_bar(ctx);
        self.ui_bottom_transport(ctx, &viz);
        self.ui_left_sidebar(ctx);
        self.ui_center_panel(ctx, &viz);
        self.ui_export_modal(ctx);

        // Request 60fps repaint while playing or exporting
        if viz.is_playing || self.export_job.running {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}

fn collect_folder_files(dir: &Path, out: &mut Vec<LibraryEntry>, depth: usize) {
    if depth > 4 || out.len() >= 2000 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_folder_files(&path, out, depth + 1);
        } else if path.is_file() && is_desktop_supported_file(&path) {
            let display_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("unknown")
                .to_string();
            let ext_upper = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_uppercase();
            out.push(LibraryEntry {
                path,
                display_name,
                ext_upper,
            });
        }
    }
}

fn format_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins:02}:{secs:02}")
}
