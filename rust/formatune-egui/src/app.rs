use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, CornerRadius, Key, Modifiers, RichText, Stroke, Vec2};
use egui_dock::{DockArea, DockState, NodeIndex, TabViewer};
use egui_extras::{Column, TableBuilder};
use formatune_core::{
    export_track_to_file, has_psf_bios, has_soundfont, set_psf_bios, set_soundfont, soundfont_name,
    EngineSnapshot, ExportError, ExportFormat, ExportOptions, LoopMode, EQ_BAND_COUNT,
    EQ_FREQUENCIES_HZ, EQ_MAX_DB, EQ_MIN_DB,
};

use crate::audio::{is_desktop_supported_file, AudioBackend, VizState};
use crate::config::{AppConfig, UiLanguage, WorkspacePreset};
use crate::theme::{
    apply_theme, channel_color, dock_style, ThemePalette, ThemePreset,
};
use crate::visualizers::VisualizerState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DockPane {
    Folders,
    TrackList,
    Subtracks,
    NowPlaying,
    Oscilloscope,
    PianoRoll,
    Mixer,
    DspEq,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortColumn {
    Name,
    Format,
    Folder,
    Size,
}

#[derive(Clone)]
struct LibraryEntry {
    path: PathBuf,
    display_name: String,
    ext_upper: String,
    rel_folder: String,
    size_bytes: u64,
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

fn build_dock_state(preset: WorkspacePreset) -> DockState<DockPane> {
    match preset {
        WorkspacePreset::Standard => {
            let mut state = DockState::new(vec![DockPane::TrackList]);
            let surface = state.main_surface_mut();
            let [left, center] = surface.split_left(NodeIndex::root(), 0.21, vec![DockPane::Folders]);
            let [_folders, _subs] = surface.split_below(left, 0.65, vec![DockPane::Subtracks]);
            let [main_col, _right] = surface.split_right(
                center,
                0.72,
                vec![DockPane::Mixer, DockPane::DspEq, DockPane::Settings],
            );
            let [_tracks, _viz] = surface.split_below(
                main_col,
                0.56,
                vec![
                    DockPane::NowPlaying,
                    DockPane::Oscilloscope,
                    DockPane::PianoRoll,
                ],
            );
            state
        }
        WorkspacePreset::Visualizer => {
            let mut state = DockState::new(vec![DockPane::Oscilloscope]);
            let surface = state.main_surface_mut();
            let [_left, center] = surface.split_left(
                NodeIndex::root(),
                0.22,
                vec![DockPane::TrackList, DockPane::Folders, DockPane::Subtracks],
            );
            let [viz_col, _right] = surface.split_right(
                center,
                0.76,
                vec![
                    DockPane::Mixer,
                    DockPane::NowPlaying,
                    DockPane::DspEq,
                    DockPane::Settings,
                ],
            );
            let [_osc, _piano] = surface.split_below(viz_col, 0.54, vec![DockPane::PianoRoll]);
            state
        }
        WorkspacePreset::Compact => {
            let mut state = DockState::new(vec![
                DockPane::NowPlaying,
                DockPane::Oscilloscope,
                DockPane::PianoRoll,
                DockPane::Mixer,
                DockPane::DspEq,
                DockPane::Settings,
            ]);
            let surface = state.main_surface_mut();
            let [_top, _bottom] = surface.split_below(
                NodeIndex::root(),
                0.52,
                vec![DockPane::TrackList, DockPane::Folders, DockPane::Subtracks],
            );
            state
        }
    }
}

pub struct FormatuneApp {
    config: AppConfig,
    audio: AudioBackend,
    snapshot: EngineSnapshot,
    viz_state: VisualizerState,
    dock_state: DockState<DockPane>,

    library_entries: Vec<LibraryEntry>,
    folder_counts: BTreeMap<String, usize>,
    selected_folder_filter: Option<String>, // None = all folders
    library_filter: String,
    focus_search_requested: bool,

    sort_col: SortColumn,
    sort_asc: bool,
    selected_path: Option<PathBuf>,
    playing_path: Option<PathBuf>,
    current_source: Option<LoadedTrackSource>,

    status_banner: Option<(String, bool)>,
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
    pub fn new(ctx: &egui::Context) -> Self {
        let config = AppConfig::load();
        apply_theme(ctx, config.theme);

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
        let dock_state = build_dock_state(config.workspace);

        let mut app = Self {
            snapshot: audio.snapshot(),
            audio,
            viz_state: VisualizerState::default(),
            dock_state,
            library_entries: Vec::new(),
            folder_counts: BTreeMap::new(),
            selected_folder_filter: None,
            library_filter: String::new(),
            focus_search_requested: false,
            sort_col: SortColumn::Name,
            sort_asc: true,
            selected_path: None,
            playing_path: None,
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

    fn palette(&self) -> ThemePalette {
        self.config.theme.palette()
    }

    fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_banner = Some((msg.into(), is_error));
    }

    fn apply_workspace_preset(&mut self, preset: WorkspacePreset) {
        self.config.workspace = preset;
        self.dock_state = build_dock_state(preset);
        self.config.save();
    }

    fn scan_folder(&mut self, folder: &Path) {
        let mut entries = Vec::new();
        collect_folder_files(folder, folder, &mut entries, 0);
        self.folder_counts.clear();
        for e in &entries {
            *self.folder_counts.entry(e.rel_folder.clone()).or_insert(0) += 1;
        }
        self.library_entries = entries;
        self.selected_folder_filter = None;
        self.sort_library();
        self.config.last_folder = Some(folder.to_path_buf());
        self.config.save();
    }

    fn sort_library(&mut self) {
        let asc = self.sort_asc;
        match self.sort_col {
            SortColumn::Name => self.library_entries.sort_by(|a, b| {
                let ord = a
                    .display_name
                    .to_ascii_lowercase()
                    .cmp(&b.display_name.to_ascii_lowercase());
                if asc { ord } else { ord.reverse() }
            }),
            SortColumn::Format => self.library_entries.sort_by(|a, b| {
                let ord = a
                    .ext_upper
                    .cmp(&b.ext_upper)
                    .then_with(|| a.display_name.to_ascii_lowercase().cmp(&b.display_name.to_ascii_lowercase()));
                if asc { ord } else { ord.reverse() }
            }),
            SortColumn::Folder => self.library_entries.sort_by(|a, b| {
                let ord = a
                    .rel_folder
                    .to_ascii_lowercase()
                    .cmp(&b.rel_folder.to_ascii_lowercase())
                    .then_with(|| a.display_name.to_ascii_lowercase().cmp(&b.display_name.to_ascii_lowercase()));
                if asc { ord } else { ord.reverse() }
            }),
            SortColumn::Size => self.library_entries.sort_by(|a, b| {
                let ord = a.size_bytes.cmp(&b.size_bytes);
                if asc { ord } else { ord.reverse() }
            }),
        }
    }

    fn filtered_indices(&self) -> Vec<usize> {
        let q = self.library_filter.trim().to_ascii_lowercase();
        let folder_f = self.selected_folder_filter.as_deref();
        self.library_entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if let Some(f) = folder_f {
                    if e.rel_folder != f {
                        return false;
                    }
                }
                if !q.is_empty()
                    && !e.display_name.to_ascii_lowercase().contains(&q)
                    && !e.ext_upper.to_ascii_lowercase().contains(&q)
                    && !e.rel_folder.to_ascii_lowercase().contains(&q)
                {
                    return false;
                }
                true
            })
            .map(|(idx, _)| idx)
            .collect()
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

        if let Some(parent) = path.parent() {
            let need_scan = self
                .config
                .last_folder
                .as_deref()
                .map(|root| !path.starts_with(root))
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
                self.playing_path = Some(path.to_path_buf());
                self.selected_path = Some(path.to_path_buf());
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
                self.playing_path = None;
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
        let visible = self.filtered_indices();
        if visible.is_empty() {
            return;
        }
        let cur_pos = self.playing_path.as_ref().and_then(|p| {
            visible
                .iter()
                .position(|&idx| &self.library_entries[idx].path == p)
        });
        let next_pos = match cur_pos {
            Some(i) => (i + 1) % visible.len(),
            None => 0,
        };
        let path = self.library_entries[visible[next_pos]].path.clone();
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
        let visible = self.filtered_indices();
        if visible.is_empty() {
            return;
        }
        let cur_pos = self.playing_path.as_ref().and_then(|p| {
            visible
                .iter()
                .position(|&idx| &self.library_entries[idx].path == p)
        });
        let prev_pos = match cur_pos {
            Some(0) | None => visible.len() - 1,
            Some(i) => i - 1,
        };
        let path = self.library_entries[visible[prev_pos]].path.clone();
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
        let ctrl_f = ctx.input(|i| i.modifiers.matches_logically(Modifiers::COMMAND) && i.key_pressed(Key::F));
        if ctrl_f {
            self.focus_search_requested = true;
            return;
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        let (space, left, right, up, down, enter) = ctx.input(|i| {
            (
                i.key_pressed(Key::Space),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::Enter),
            )
        });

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
        if up || down {
            let visible = self.filtered_indices();
            if !visible.is_empty() {
                let cur = self.selected_path.as_ref().and_then(|p| {
                    visible
                        .iter()
                        .position(|&idx| &self.library_entries[idx].path == p)
                });
                let next = match (cur, up) {
                    (None, _) => 0,
                    (Some(i), true) => i.saturating_sub(1),
                    (Some(i), false) => (i + 1).min(visible.len() - 1),
                };
                self.selected_path = Some(self.library_entries[visible[next]].path.clone());
            }
        }
        if enter {
            if let Some(sel) = self.selected_path.clone() {
                self.open_file_path(&sel);
            }
        }
    }

    fn ui_top_bar(&mut self, ctx: &egui::Context) {
        let p = self.palette();
        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::new()
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .inner_margin(egui::Margin::symmetric(12, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("FORMATUNE")
                            .strong()
                            .size(16.0)
                            .color(p.text_primary),
                    );
                    if self.snapshot.loaded {
                        egui::Frame::new()
                            .fill(p.accent)
                            .corner_radius(CornerRadius::same(5))
                            .inner_margin(egui::Margin::symmetric(7, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&self.snapshot.metadata.format)
                                        .strong()
                                        .size(10.5)
                                        .color(p.on_accent()),
                                );
                            });
                    }

                    ui.separator();

                    if ui.button(self.t("ファイル", "Open File")).clicked() {
                        if let Some(path) = rfd::FileDialog::new().pick_file() {
                            self.open_file_path(&path);
                        }
                    }
                    if ui.button(self.t("フォルダ", "Open Folder")).clicked() {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            self.scan_folder(&folder);
                        }
                    }
                    if ui.button(self.t("デモ曲", "Demo")).clicked() {
                        self.load_demo();
                    }
                    ui.add_enabled_ui(self.snapshot.loaded, |ui| {
                        if ui.button(self.t("変換", "Export")).clicked() {
                            self.show_export_modal = true;
                        }
                    });

                    ui.separator();

                    // Workspace layout preset switcher
                    ui.label(RichText::new(self.t("レイアウト:", "Layout:")).size(11.5).color(p.text_muted));
                    for (preset, ja, en) in [
                        (WorkspacePreset::Standard, "標準", "Standard"),
                        (WorkspacePreset::Visualizer, "解析", "Visualizer"),
                        (WorkspacePreset::Compact, "ミニ", "Compact"),
                    ] {
                        let active = self.config.workspace == preset;
                        let btn = egui::Button::new(
                            RichText::new(self.t(ja, en))
                                .size(11.5)
                                .strong()
                                .color(if active { p.on_accent() } else { p.text_muted }),
                        )
                        .fill(if active { p.accent } else { p.bg_card });
                        if ui.add(btn).clicked() {
                            self.apply_workspace_preset(preset);
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let lang_btn = match self.config.language {
                            UiLanguage::Ja => "JA",
                            UiLanguage::En => "EN",
                        };
                        if ui.button(lang_btn).clicked() {
                            self.config.language = match self.config.language {
                                UiLanguage::Ja => UiLanguage::En,
                                UiLanguage::En => UiLanguage::Ja,
                            };
                            self.config.save();
                        }

                        // Theme preset selector
                        let mut selected_theme = self.config.theme;
                        egui::ComboBox::from_id_salt("theme_preset_combo")
                            .selected_text(selected_theme.label())
                            .width(155.0)
                            .show_ui(ui, |ui| {
                                for preset in ThemePreset::ALL {
                                    ui.selectable_value(&mut selected_theme, preset, preset.label());
                                }
                            });
                        if selected_theme != self.config.theme {
                            self.config.theme = selected_theme;
                            apply_theme(ctx, selected_theme);
                            self.config.save();
                        }

                        ui.label(
                            RichText::new(format!("{} Hz", self.audio.sample_rate()))
                                .size(11.0)
                                .color(p.text_muted),
                        );
                    });
                });

                if let Some((msg, is_err)) = self.status_banner.clone() {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let col = if is_err { p.secondary } else { p.accent_soft };
                        ui.label(RichText::new(msg).size(11.5).color(col));
                        if ui.small_button("×").clicked() {
                            self.status_banner = None;
                        }
                    });
                }
            });
    }

    fn ui_bottom_transport(&mut self, ctx: &egui::Context, viz: &VizState) {
        let p = self.palette();
        egui::TopBottomPanel::bottom("transport_bar")
            .frame(
                egui::Frame::new()
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .inner_margin(egui::Margin::symmetric(14, 8)),
            )
            .show(ctx, |ui| {
                let pos_ms = viz.position_ms;
                let dur_ms = self.snapshot.effective_duration_ms.max(1);
                let is_infinite = self.config.playback.loop_mode == LoopMode::Infinite;

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format_ms(pos_ms))
                            .monospace()
                            .size(11.5)
                            .color(p.text_primary),
                    );

                    let mut slider_val = (pos_ms as f64).min(dur_ms as f64);
                    ui.style_mut().spacing.slider_width = (ui.available_width() - 80.0).max(120.0);
                    let resp = ui.add_enabled(
                        self.snapshot.loaded,
                        egui::Slider::new(&mut slider_val, 0.0..=(dur_ms as f64))
                            .show_value(false)
                            .trailing_fill(true),
                    );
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
                            .size(11.5)
                            .color(if viz.is_fading { p.secondary } else { p.text_muted }),
                    );
                });

                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("⏮").color(p.text_primary))
                                .min_size(Vec2::new(34.0, 28.0)),
                        )
                        .clicked()
                    {
                        self.play_prev();
                    }

                    let play_label = if viz.is_playing { "⏸" } else { "▶" };
                    let play_btn = egui::Button::new(
                        RichText::new(play_label)
                            .size(14.5)
                            .strong()
                            .color(p.on_accent()),
                    )
                    .fill(p.accent)
                    .corner_radius(CornerRadius::same(7))
                    .min_size(Vec2::new(46.0, 28.0));
                    if ui.add_enabled(self.snapshot.loaded, play_btn).clicked() {
                        self.snapshot.is_playing = self.audio.toggle_play_pause();
                    }

                    if ui
                        .add(
                            egui::Button::new(RichText::new("⏭").color(p.text_primary))
                                .min_size(Vec2::new(34.0, 28.0)),
                        )
                        .clicked()
                    {
                        self.play_next();
                    }

                    ui.add_space(6.0);
                    let loop_text = if is_infinite {
                        self.t("∞ 無限", "∞ Loop")
                    } else {
                        self.t("🔁 有限", "🔁 Finite")
                    };
                    let loop_btn = egui::Button::new(
                        RichText::new(loop_text)
                            .size(11.5)
                            .color(if is_infinite { p.on_accent() } else { p.text_muted }),
                    )
                    .fill(if is_infinite { p.secondary } else { p.bg_card })
                    .min_size(Vec2::new(0.0, 28.0));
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

                    ui.add_space(10.0);
                    if self.snapshot.loaded {
                        let m = &self.snapshot.metadata;
                        let title = if !m.song.is_empty() {
                            m.song.as_str()
                        } else {
                            self.snapshot.file_name.as_str()
                        };
                        let sub = if !m.game.is_empty() {
                            format!("{title}  —  {}", m.game)
                        } else {
                            title.to_string()
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(sub).strong().size(12.5).color(p.text_primary),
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
                                .color(p.text_muted),
                        );
                        ui.style_mut().spacing.slider_width = 105.0;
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
                        ui.label(RichText::new("🔊").size(12.5).color(p.text_muted));
                    });
                });
            });
    }

    // ---- Individual Dockable Panes ----

    fn ui_pane_folders(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        ui.horizontal(|ui| {
            if let Some(root) = &self.config.last_folder {
                let name = root.file_name().and_then(|s| s.to_str()).unwrap_or("Root");
                ui.add(
                    egui::Label::new(RichText::new(name).strong().size(12.5).color(p.accent_soft))
                        .truncate(),
                );
            } else {
                ui.label(RichText::new(self.t("フォルダ未選択", "No folder")).color(p.text_muted));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(self.t("変更", "Open")).clicked() {
                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                        self.scan_folder(&folder);
                    }
                }
            });
        });
        ui.separator();

        egui::ScrollArea::vertical().id_salt("folders_scroll").show(ui, |ui| {
            let all_label = format!(
                "{} ({})",
                self.t("すべての曲", "All Tracks"),
                self.library_entries.len()
            );
            if ui
                .selectable_label(self.selected_folder_filter.is_none(), all_label)
                .clicked()
            {
                self.selected_folder_filter = None;
            }

            let folders: Vec<(String, usize)> = self
                .folder_counts
                .iter()
                .map(|(k, &v)| (k.clone(), v))
                .collect();
            for (rel, count) in folders {
                let display = if rel.is_empty() {
                    format!("./ ({count})")
                } else {
                    format!("📁 {rel} ({count})")
                };
                let selected = self.selected_folder_filter.as_deref() == Some(rel.as_str());
                if ui.selectable_label(selected, display).clicked() {
                    self.selected_folder_filter = Some(rel);
                }
            }
        });
    }

    fn ui_pane_track_list(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        // Search & quick option bar
        ui.horizontal(|ui| {
            let hint = self.t("検索 (Ctrl+F)...", "Search (Ctrl+F)...");
            let w = (ui.available_width() - 165.0).max(120.0);
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.library_filter)
                    .hint_text(hint)
                    .desired_width(w),
            );
            if self.focus_search_requested {
                resp.request_focus();
                self.focus_search_requested = false;
            }
            if !self.library_filter.is_empty() && ui.small_button("×").clicked() {
                self.library_filter.clear();
            }
            let sc_label = self.t("1クリック再生", "1-Click Play");
            if ui
                .checkbox(&mut self.config.single_click_play, sc_label)
                .changed()
            {
                self.config.save();
            }
        });

        ui.add_space(4.0);
        let visible = self.filtered_indices();
        if visible.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new(self.t(
                        "フォルダを開くか、音声ファイルをドラッグ＆ドロップしてください",
                        "Open a folder or drag & drop audio files here",
                    ))
                    .color(p.text_muted),
                );
            });
            return;
        }

        let mut sort_clicked: Option<SortColumn> = None;
        let mut play_target: Option<PathBuf> = None;
        let mut export_target: Option<PathBuf> = None;
        let mut reveal_target: Option<PathBuf> = None;
        let mut select_target: Option<PathBuf> = None;
        let single_click = self.config.single_click_play;
        let sort_col = self.sort_col;
        let sort_asc = self.sort_asc;
        let playing_path = self.playing_path.clone();
        let selected_path = self.selected_path.clone();
        let lbl_title = self.t("曲名 / ファイル", "Title / File").to_string();
        let lbl_fmt = self.t("形式", "Fmt").to_string();
        let lbl_folder = self.t("フォルダ", "Folder").to_string();
        let lbl_size = self.t("サイズ", "Size").to_string();
        let ctx_play = self.t("再生", "Play").to_string();
        let ctx_export = self.t("変換 / 書き出し...", "Export...").to_string();
        let ctx_reveal = self.t("エクスプローラーで開く", "Reveal in Explorer").to_string();

        let sort_arrow = |col: SortColumn| -> &'static str {
            if sort_col == col {
                if sort_asc { " ▲" } else { " ▼" }
            } else {
                ""
            }
        };

        TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::exact(34.0))
            .column(Column::exact(54.0))
            .column(Column::remainder().at_least(140.0))
            .column(Column::initial(120.0).at_least(60.0))
            .column(Column::exact(68.0))
            .sense(egui::Sense::click())
            .header(22.0, |mut header| {
                header.col(|ui| {
                    ui.label(RichText::new("#").size(11.0).color(p.text_muted));
                });
                header.col(|ui| {
                    if ui
                        .button(RichText::new(format!("{lbl_fmt}{}", sort_arrow(SortColumn::Format))).size(11.0))
                        .clicked()
                    {
                        sort_clicked = Some(SortColumn::Format);
                    }
                });
                header.col(|ui| {
                    if ui
                        .button(RichText::new(format!("{lbl_title}{}", sort_arrow(SortColumn::Name))).size(11.0))
                        .clicked()
                    {
                        sort_clicked = Some(SortColumn::Name);
                    }
                });
                header.col(|ui| {
                    if ui
                        .button(RichText::new(format!("{lbl_folder}{}", sort_arrow(SortColumn::Folder))).size(11.0))
                        .clicked()
                    {
                        sort_clicked = Some(SortColumn::Folder);
                    }
                });
                header.col(|ui| {
                    if ui
                        .button(RichText::new(format!("{lbl_size}{}", sort_arrow(SortColumn::Size))).size(11.0))
                        .clicked()
                    {
                        sort_clicked = Some(SortColumn::Size);
                    }
                });
            })
            .body(|body| {
                body.rows(23.0, visible.len(), |mut row| {
                    let row_i = row.index();
                    let entry = &self.library_entries[visible[row_i]];
                    let is_playing = playing_path.as_ref() == Some(&entry.path);
                    let is_selected = selected_path.as_ref() == Some(&entry.path);
                    row.set_selected(is_selected || is_playing);

                    row.col(|ui| {
                        let txt = if is_playing {
                            "▶".to_string()
                        } else {
                            format!("{}", row_i + 1)
                        };
                        ui.label(
                            RichText::new(txt)
                                .monospace()
                                .size(11.0)
                                .color(if is_playing { p.secondary } else { p.text_muted }),
                        );
                    });
                    row.col(|ui| {
                        ui.label(
                            RichText::new(&entry.ext_upper)
                                .monospace()
                                .strong()
                                .size(10.5)
                                .color(if is_playing { p.secondary } else { p.accent_soft }),
                        );
                    });
                    row.col(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&entry.display_name)
                                    .size(12.0)
                                    .color(if is_playing { p.accent_soft } else { p.text_primary }),
                            )
                            .truncate(),
                        );
                    });
                    row.col(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(if entry.rel_folder.is_empty() {
                                    "-"
                                } else {
                                    entry.rel_folder.as_str()
                                })
                                .size(11.0)
                                .color(p.text_muted),
                            )
                            .truncate(),
                        );
                    });
                    row.col(|ui| {
                        ui.label(
                            RichText::new(format_bytes(entry.size_bytes))
                                .monospace()
                                .size(10.5)
                                .color(p.text_muted),
                        );
                    });

                    let resp = row.response();
                    if resp.double_clicked() {
                        play_target = Some(entry.path.clone());
                    } else if resp.clicked() {
                        select_target = Some(entry.path.clone());
                        if single_click {
                            play_target = Some(entry.path.clone());
                        }
                    }
                    resp.context_menu(|ui| {
                        if ui.button(&ctx_play).clicked() {
                            play_target = Some(entry.path.clone());
                            ui.close_menu();
                        }
                        if ui.button(&ctx_export).clicked() {
                            export_target = Some(entry.path.clone());
                            ui.close_menu();
                        }
                        if ui.button(&ctx_reveal).clicked() {
                            reveal_target = Some(entry.path.clone());
                            ui.close_menu();
                        }
                    });
                });
            });

        if let Some(col) = sort_clicked {
            if self.sort_col == col {
                self.sort_asc = !self.sort_asc;
            } else {
                self.sort_col = col;
                self.sort_asc = true;
            }
            self.sort_library();
        }
        if let Some(sel) = select_target {
            self.selected_path = Some(sel);
        }
        if let Some(path) = play_target {
            self.open_file_path(&path);
        }
        if let Some(path) = export_target {
            self.open_file_path(&path);
            self.show_export_modal = true;
        }
        if let Some(path) = reveal_target {
            let _ = Command::new("explorer")
                .arg(format!("/select,{}", path.display()))
                .spawn();
        }
    }

    fn ui_pane_subtracks(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        if !self.snapshot.loaded || self.snapshot.subtracks.len() <= 1 {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new(self.t("サブトラックなし", "No subtracks"))
                        .size(12.0)
                        .color(p.text_muted),
                );
            });
            return;
        }
        let mut clicked: Option<usize> = None;
        egui::ScrollArea::vertical().id_salt("subtracks_pane_scroll").show(ui, |ui| {
            for sub in &self.snapshot.subtracks {
                let is_cur = sub.index == self.snapshot.metadata.track_index;
                let label = format!(
                    "{:02}. {}  ({})",
                    sub.index + 1,
                    sub.title,
                    format_ms(sub.duration_ms)
                );
                if ui.selectable_label(is_cur, label).clicked() {
                    clicked = Some(sub.index);
                }
            }
        });
        if let Some(idx) = clicked {
            match self.audio.select_track(idx) {
                Ok(snap) => self.snapshot = snap,
                Err(e) => self.set_status(e, true),
            }
        }
    }

    fn ui_pane_now_playing(&mut self, ui: &mut egui::Ui, viz: &VizState) {
        let p = self.palette();
        if self.snapshot.loaded {
            let m = &self.snapshot.metadata;
            let title = if m.song.is_empty() {
                &self.snapshot.file_name
            } else {
                &m.song
            };
            ui.horizontal(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(title).size(17.0).strong().color(p.text_primary))
                        .truncate(),
                );
                if !m.game.is_empty() {
                    ui.label(RichText::new("—").color(p.text_muted));
                    ui.add(
                        egui::Label::new(RichText::new(&m.game).size(13.5).color(p.accent_soft))
                            .truncate(),
                    );
                }
            });
            ui.horizontal_wrapped(|ui| {
                if !m.author.is_empty() {
                    ui.label(RichText::new(format!("{}: {}", self.t("作曲", "Author"), m.author)).size(11.5).color(p.text_muted));
                    ui.separator();
                }
                if !m.system.is_empty() {
                    ui.label(RichText::new(format!("{}: {}", self.t("システム", "System"), m.system)).size(11.5).color(p.text_muted));
                    ui.separator();
                }
                if !m.copyright.is_empty() {
                    ui.label(RichText::new(&m.copyright).size(11.0).color(p.text_muted));
                }
            });
        } else {
            ui.label(
                RichText::new(self.t("再生中の曲はありません", "No track loaded"))
                    .strong()
                    .color(p.text_muted),
            );
        }

        ui.add_space(6.0);
        let avail = ui.available_height().max(150.0);
        let scope_h = (avail * 0.45).clamp(64.0, 180.0);
        let spec_h = (avail - scope_h - 10.0).clamp(72.0, 220.0);

        self.viz_state.draw_master_scope(ui, viz, &p, scope_h);
        ui.add_space(6.0);
        self.viz_state.draw_spectrum(ui, viz, &p, spec_h);
    }

    fn ui_pane_oscilloscope(&mut self, ui: &mut egui::Ui, viz: &VizState) {
        let p = self.palette();
        ui.horizontal(|ui| {
            ui.label(RichText::new(self.t("列:", "Cols:")).size(11.5).color(p.text_muted));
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
            if ui.small_button(self.t("全解除", "Reset")).clicked() {
                self.snapshot = self.audio.reset_mixer();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} ch",
                        viz.channel_count.max(self.snapshot.voices.len())
                    ))
                    .size(11.5)
                    .color(p.text_muted),
                );
            });
        });

        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt("osc_pane_scroll").show(ui, |ui| {
            let (mute_idx, solo_idx) = self.viz_state.draw_channel_scopes(
                ui,
                viz,
                &self.snapshot.voices,
                &p,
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

    fn ui_pane_piano_roll(&mut self, ui: &mut egui::Ui, viz: &VizState) {
        let p = self.palette();
        ui.horizontal(|ui| {
            ui.label(RichText::new(self.t("音域:", "Range:")).size(11.5).color(p.text_muted));
            for (label, lo, hi) in [
                ("C0–C9", 12u8, 120u8),
                ("C1–C7", 24u8, 96u8),
                ("C2–C6", 36u8, 84u8),
            ] {
                let active = self.config.piano_min_midi == lo && self.config.piano_max_midi == hi;
                if ui.selectable_label(active, label).clicked() {
                    self.config.piano_min_midi = lo;
                    self.config.piano_max_midi = hi;
                    self.config.save();
                }
            }
        });
        ui.add_space(4.0);
        self.viz_state.draw_piano_roll(
            ui,
            viz,
            &p,
            self.config.piano_min_midi,
            self.config.piano_max_midi,
        );
    }

    fn ui_pane_mixer(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("{} ch", self.snapshot.voices.len()))
                    .size(11.5)
                    .color(p.text_muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(self.t("全解除", "Reset")).clicked() {
                    self.snapshot = self.audio.reset_mixer();
                }
            });
        });
        ui.separator();

        if self.snapshot.voices.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new(self.t("チャンネル情報なし", "No channels"))
                        .color(p.text_muted),
                );
            });
            return;
        }

        let mut mute_hit = None;
        let mut solo_hit = None;
        egui::ScrollArea::vertical().id_salt("mixer_pane_scroll").show(ui, |ui| {
            for (idx, v) in self.snapshot.voices.iter().enumerate() {
                ui.horizontal(|ui| {
                    let col = channel_color(idx);
                    ui.label(RichText::new(format!("{:02}", idx + 1)).monospace().color(col));
                    ui.add(
                        egui::Label::new(
                            RichText::new(&v.name)
                                .size(12.0)
                                .color(if v.muted { p.text_muted } else { p.text_primary }),
                        )
                        .truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("S")
                                        .size(10.5)
                                        .strong()
                                        .color(if v.solo { p.on_accent() } else { p.text_primary }),
                                )
                                .fill(if v.solo { p.secondary } else { p.bg_surface })
                                .min_size(Vec2::new(22.0, 20.0)),
                            )
                            .clicked()
                        {
                            solo_hit = Some(idx);
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("M")
                                        .size(10.5)
                                        .strong()
                                        .color(if v.muted { p.on_accent() } else { p.text_primary }),
                                )
                                .fill(if v.muted { p.accent } else { p.bg_surface })
                                .min_size(Vec2::new(22.0, 20.0)),
                            )
                            .clicked()
                        {
                            mute_hit = Some(idx);
                        }
                    });
                });
            }
        });
        if let Some(i) = mute_hit {
            self.snapshot = self.audio.toggle_voice_mute(i);
        }
        if let Some(i) = solo_hit {
            self.snapshot = self.audio.toggle_voice_solo(i);
        }
    }

    fn ui_pane_dsp_eq(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        egui::ScrollArea::vertical().id_salt("dsp_eq_scroll").show(ui, |ui| {
            // Tempo / Pitch / Loop
            ui.horizontal(|ui| {
                ui.label(RichText::new(self.t("テンポ / ピッチ", "Tempo / Pitch")).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(self.t("リセット", "Reset")).clicked() {
                        self.audio.reset_tempo_pitch();
                        self.config.playback.tempo = 1.0;
                        self.config.playback.pitch_semitones = 0.0;
                        self.snapshot = self.audio.snapshot();
                        self.config.save();
                    }
                });
            });

            let mut tempo = self.config.playback.tempo;
            ui.horizontal(|ui| {
                ui.label(self.t("テンポ:", "Tempo:"));
                if ui
                    .add(egui::Slider::new(&mut tempo, 0.25..=2.0).suffix("x").fixed_decimals(2))
                    .changed()
                {
                    self.config.playback.tempo = tempo;
                    self.audio.set_tempo(tempo);
                    self.config.save();
                }
            });

            let mut pitch = self.config.playback.pitch_semitones;
            ui.horizontal(|ui| {
                ui.label(self.t("ピッチ:", "Pitch:"));
                if ui
                    .add(egui::Slider::new(&mut pitch, -12.0..=12.0).suffix(" st").fixed_decimals(1))
                    .changed()
                {
                    self.config.playback.pitch_semitones = pitch;
                    self.audio.set_pitch_semitones(pitch);
                    self.config.save();
                }
            });

            let link_label = self.t("連動 (テープ速度)", "Link (Tape)");
            if ui
                .checkbox(&mut self.config.playback.link_tempo_pitch, link_label)
                .changed()
            {
                self.audio
                    .set_link_tempo_pitch(self.config.playback.link_tempo_pitch);
                self.config.save();
            }

            ui.horizontal(|ui| {
                ui.label(self.t("ループ回数:", "Loops:"));
                if ui
                    .add(egui::Slider::new(&mut self.config.playback.loop_count, 1..=10))
                    .changed()
                {
                    self.audio.set_loop_count(self.config.playback.loop_count);
                    self.snapshot = self.audio.snapshot();
                    self.config.save();
                }
            });

            ui.horizontal(|ui| {
                ui.label(self.t("フェード:", "Fade:"));
                if ui
                    .add(egui::Slider::new(&mut self.config.playback.fade_secs, 0..=30).suffix("s"))
                    .changed()
                {
                    self.audio.set_fade_secs(self.config.playback.fade_secs);
                    self.snapshot = self.audio.snapshot();
                    self.config.save();
                }
            });

            ui.horizontal(|ui| {
                ui.label(self.t("ステレオ:", "Stereo:"));
                if ui
                    .add(egui::Slider::new(&mut self.config.playback.stereo_depth, 0.0..=1.0).fixed_decimals(2))
                    .changed()
                {
                    self.audio.set_stereo_depth(self.config.playback.stereo_depth);
                    self.config.save();
                }
            });

            let echo_label = self.t("HW エコー / リバーブ", "HW Echo / Reverb");
            if ui
                .checkbox(&mut self.config.playback.echo_enabled, echo_label)
                .changed()
            {
                self.audio.set_echo_enabled(self.config.playback.echo_enabled);
                self.config.save();
            }

            ui.separator();

            // 10-Band EQ
            let mut eq_changed = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new("10-Band EQ").strong());
                let eq_en = self.t("有効", "On");
                if ui.checkbox(&mut self.config.playback.eq.enabled, eq_en).changed() {
                    eq_changed = true;
                }
            });
            ui.horizontal_wrapped(|ui| {
                let presets: [(&str, [f32; EQ_BAND_COUNT]); 5] = [
                    ("Flat", [0.0; EQ_BAND_COUNT]),
                    ("Bass", [6.0, 5.0, 3.5, 1.5, 0.0, 0.0, 0.0, 0.0, 0.5, 1.0]),
                    ("Vocal", [-2.0, -1.5, 0.0, 2.0, 3.5, 4.0, 3.0, 1.5, 0.0, -1.0]),
                    ("Treble", [0.0, 0.0, 0.0, 0.0, 0.5, 1.5, 3.0, 4.5, 5.5, 6.0]),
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

            ui.add_space(6.0);
            egui::ScrollArea::horizontal().id_salt("eq_hscroll").show(ui, |ui| {
                ui.horizontal(|ui| {
                    for i in 0..EQ_BAND_COUNT {
                        ui.vertical(|ui| {
                            ui.set_width(34.0);
                            let gain = &mut self.config.playback.eq.gains_db[i];
                            ui.label(
                                RichText::new(format!("{:+.0}", *gain))
                                    .monospace()
                                    .size(9.5)
                                    .color(if gain.abs() > 0.05 { p.accent_soft } else { p.text_muted }),
                            );
                            let slider = egui::Slider::new(gain, EQ_MIN_DB..=EQ_MAX_DB)
                                .vertical()
                                .show_value(false);
                            if ui.add_sized([22.0, 96.0], slider).changed() {
                                eq_changed = true;
                            }
                            let hz = EQ_FREQUENCIES_HZ[i];
                            let label = if hz >= 1000.0 {
                                format!("{}k", (hz / 1000.0) as u32)
                            } else {
                                format!("{}", hz as u32)
                            };
                            ui.label(RichText::new(label).size(9.5).color(p.text_muted));
                        });
                    }
                });
            });

            if eq_changed {
                self.audio.set_eq_config(self.config.playback.eq);
                self.config.save();
            }
        });
    }

    fn ui_pane_settings(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        egui::ScrollArea::vertical().id_salt("settings_pane_scroll").show(ui, |ui| {
            ui.label(RichText::new("SoundFont / PSF BIOS").strong());
            ui.horizontal(|ui| {
                ui.label("SF2:");
                let sf = if has_soundfont() {
                    soundfont_name()
                } else {
                    self.t("未設定", "None").to_string()
                };
                ui.add(egui::Label::new(RichText::new(sf).color(p.accent_soft)).truncate());
                if ui.small_button(self.t("選択", "Pick")).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("SoundFont", &["sf2", "SF2"])
                        .pick_file()
                    {
                        if let Ok(bytes) = fs::read(&path) {
                            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("sf2");
                            if set_soundfont(&bytes, name).is_ok() {
                                self.config.soundfont_path = Some(path);
                                self.config.save();
                            }
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("BIOS:");
                let bios = if has_psf_bios() {
                    self.t("読込済", "Loaded")
                } else {
                    self.t("内蔵HLE", "HLE")
                };
                ui.label(RichText::new(bios).color(p.accent_soft));
                if ui.small_button(self.t("選択", "Pick")).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("BIOS", &["bin", "BIN"])
                        .pick_file()
                    {
                        if let Ok(bytes) = fs::read(&path) {
                            if set_psf_bios(&bytes).is_ok() {
                                self.config.psf_bios_path = Some(path);
                                self.config.save();
                            }
                        }
                    }
                }
            });

            ui.separator();
            let mut changed = false;
            ui.label(RichText::new(self.t("プラグイン詳細", "Plugin Options")).strong());
            {
                let ds = &mut self.config.playback.decoder_settings;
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
            }

            ui.separator();
            ui.label(RichText::new(self.t("プラグイン別音量", "Plugin Volumes")).strong());
            {
                let ds = &mut self.config.playback.decoder_settings;
                let mut sliders: [(&str, &mut f32); 11] = [
                    ("GME", &mut ds.gme_volume),
                    ("vgmstream", &mut ds.vgmstream_volume),
                    ("FFmpeg", &mut ds.ffmpeg_volume),
                    ("libxmp", &mut ds.xmp_volume),
                    ("OpenMPT", &mut ds.openmpt_volume),
                    ("FTM", &mut ds.ftm_volume),
                    ("GSF", &mut ds.gsf_volume),
                    ("2SF", &mut ds.twosf_volume),
                    ("USF", &mut ds.usf_volume),
                    ("PSF", &mut ds.psf_volume),
                    ("MIDI", &mut ds.midi_volume),
                ];
                for (label, val) in &mut sliders {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(*label).size(11.5));
                        let mut pct = (**val * 100.0).round();
                        ui.style_mut().spacing.slider_width = 100.0;
                        if ui
                            .add(egui::Slider::new(&mut pct, 0.0..=200.0).suffix("%").fixed_decimals(0))
                            .changed()
                        {
                            **val = pct / 100.0;
                            changed = true;
                        }
                    });
                }
            }

            ui.separator();
            ui.label(RichText::new(self.t("フォーマット別音量", "Format Volumes")).strong());
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_format_vol_key)
                        .hint_text("SPC / MP3...")
                        .desired_width(90.0),
                );
                if ui.small_button("+").clicked() {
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
                    if ui.small_button(format!("+{cur_fmt}")).clicked() {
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
                    ui.style_mut().spacing.slider_width = 90.0;
                    if ui
                        .add(egui::Slider::new(&mut pct, 0.0..=200.0).suffix("%").fixed_decimals(0))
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
        let p = self.palette();
        let mut open = self.show_export_modal;
        egui::Window::new(self.t("曲の変換 / 書き出し", "Export Track"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_width(340.0);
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
                    let prog = self.export_job.progress_per_mille.load(Ordering::Relaxed) as f32 / 1000.0;
                    ui.add(egui::ProgressBar::new(prog).show_percentage());
                    ui.add_space(6.0);
                    if ui.button(self.t("キャンセル", "Cancel")).clicked() {
                        self.export_job.cancelled.store(true, Ordering::Release);
                    }
                } else {
                    let start_btn = egui::Button::new(
                        RichText::new(self.t("保存先を選んで変換", "Choose Destination & Export"))
                            .strong()
                            .color(p.on_accent()),
                    )
                    .fill(p.accent);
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
                }
            });
        self.show_export_modal = open;
    }
}

struct FormatuneTabViewer<'a> {
    app: &'a mut FormatuneApp,
    viz: &'a VizState,
}

impl TabViewer for FormatuneTabViewer<'_> {
    type Tab = DockPane;

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        let label = match tab {
            DockPane::Folders => self.app.t("フォルダ", "Folders"),
            DockPane::TrackList => self.app.t("曲リスト", "Tracks"),
            DockPane::Subtracks => self.app.t("サブトラック", "Subtracks"),
            DockPane::NowPlaying => self.app.t("再生中 / 波形", "Now Playing"),
            DockPane::Oscilloscope => self.app.t("オシロスコープ", "Oscilloscope"),
            DockPane::PianoRoll => self.app.t("ピアノロール", "Piano Roll"),
            DockPane::Mixer => self.app.t("ミキサー", "Mixer"),
            DockPane::DspEq => self.app.t("DSP / EQ", "DSP / EQ"),
            DockPane::Settings => self.app.t("設定", "Settings"),
        };
        label.into()
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        match tab {
            DockPane::Folders => self.app.ui_pane_folders(ui),
            DockPane::TrackList => self.app.ui_pane_track_list(ui),
            DockPane::Subtracks => self.app.ui_pane_subtracks(ui),
            DockPane::NowPlaying => self.app.ui_pane_now_playing(ui, self.viz),
            DockPane::Oscilloscope => self.app.ui_pane_oscilloscope(ui, self.viz),
            DockPane::PianoRoll => self.app.ui_pane_piano_roll(ui, self.viz),
            DockPane::Mixer => self.app.ui_pane_mixer(ui),
            DockPane::DspEq => self.app.ui_pane_dsp_eq(ui),
            DockPane::Settings => self.app.ui_pane_settings(ui),
        }
    }

    fn closeable(&mut self, _tab: &mut Self::Tab) -> bool {
        false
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

        let d_style = dock_style(ctx, self.config.theme);
        let mut dock_state = std::mem::replace(
            &mut self.dock_state,
            DockState::new(Vec::new()),
        );
        let mut viewer = FormatuneTabViewer {
            app: self,
            viz: &viz,
        };
        DockArea::new(&mut dock_state)
            .style(d_style)
            .show_close_buttons(false)
            .show(ctx, &mut viewer);
        self.dock_state = dock_state;

        self.ui_export_modal(ctx);

        if viz.is_playing || self.export_job.running {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}

fn collect_folder_files(root: &Path, dir: &Path, out: &mut Vec<LibraryEntry>, depth: usize) {
    if depth > 5 || out.len() >= 5000 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_folder_files(root, &path, out, depth + 1);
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
            let rel_folder = path
                .parent()
                .and_then(|p| p.strip_prefix(root).ok())
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            let size_bytes = path.metadata().map(|m| m.len()).unwrap_or(0);
            out.push(LibraryEntry {
                path,
                display_name,
                ext_upper,
                rel_folder,
                size_bytes,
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

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}
