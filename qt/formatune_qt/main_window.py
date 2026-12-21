"""Main QMainWindow and dockable desktop workspace for Formatune Qt."""

from __future__ import annotations

import json
import os
import subprocess
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from PySide6.QtCore import QByteArray, QSettings, Qt, QThread, QTimer, Signal
from PySide6.QtGui import QAction, QActionGroup, QDragEnterEvent, QDropEvent, QKeySequence, QShortcut
from PySide6.QtWidgets import (
    QAbstractItemView,
    QCheckBox,
    QComboBox,
    QDockWidget,
    QFileDialog,
    QFormLayout,
    QFrame,
    QGridLayout,
    QGroupBox,
    QHBoxLayout,
    QHeaderView,
    QLabel,
    QLineEdit,
    QMainWindow,
    QMenu,
    QMessageBox,
    QPushButton,
    QScrollArea,
    QSizePolicy,
    QSlider,
    QSpinBox,
    QStyle,
    QTabWidget,
    QToolBar,
    QTreeWidget,
    QTreeWidgetItem,
    QVBoxLayout,
    QWidget,
)

from .export_dialog import ExportDialog, cleanup_clipboard_cache
from .ffi import (
    EQ_BAND_COUNT,
    EQ_FREQUENCIES_HZ,
    FormatuneEngineFFI,
    format_badge,
    is_supported_audio,
)
from .settings_panel import SettingsPanel, default_decoder_settings
from .themes import THEMES, ThemePalette, build_stylesheet
from .visualizers import (
    ChannelScopesWidget,
    MasterScopeWidget,
    PianoRollWidget,
    SpectrumWidget,
)

EQ_PRESETS: dict[str, list[float]] = {
    "Flat": [0.0] * 10,
    "Bass Boost": [5.5, 4.5, 3.0, 1.5, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0],
    "Treble": [0.0, 0.0, 0.0, 0.5, 1.0, 2.0, 3.5, 4.5, 5.0, 5.5],
    "V-Shape": [4.5, 3.5, 1.5, -1.0, -2.0, -1.5, 1.0, 2.5, 4.0, 4.5],
    "Chiptune Warm": [3.0, 2.5, 1.5, 1.0, 0.5, -0.5, -1.5, -2.5, -3.5, -4.0],
}


def _fmt_ms(ms: int) -> str:
    if ms <= 0:
        return ""
    total_sec = max(0, int(ms) // 1000)
    m, s = divmod(total_sec, 60)
    h, m = divmod(m, 60)
    if h > 0:
        return f"{h}:{m:02d}:{s:02d}"
    return f"{m:02d}:{s:02d}"


def _fmt_ms_zero(ms: int) -> str:
    total_sec = max(0, int(ms) // 1000)
    m, s = divmod(total_sec, 60)
    h, m = divmod(m, 60)
    if h > 0:
        return f"{h}:{m:02d}:{s:02d}"
    return f"{m:02d}:{s:02d}"


def _config_path() -> Path:
    base = Path(os.environ.get("APPDATA") or Path.home()) / "Formatune"
    base.mkdir(parents=True, exist_ok=True)
    return base / "qt_config.json"


def _clean_tag_title(raw: str, file_name: str) -> str:
    t = (raw or "").strip()
    if not t or t.lower() == "untitled":
        return ""
    stem = Path(file_name).stem.strip()
    if t.lower() == stem.lower():
        return ""
    return t


class SeekSlider(QSlider):
    """QSlider that jumps directly to the clicked position."""

    seek_committed = Signal(int)

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(Qt.Orientation.Horizontal, parent)
        self._dragging = False

    def mousePressEvent(self, event) -> None:  # noqa: N802
        if event.button() == Qt.MouseButton.LeftButton:
            self._dragging = True
            val = QStyle.sliderValueFromPosition(
                self.minimum(), self.maximum(), int(event.position().x()), self.width()
            )
            self.setValue(val)
            self.seek_committed.emit(val)
            event.accept()
            return
        super().mousePressEvent(event)

    def mouseMoveEvent(self, event) -> None:  # noqa: N802
        if self._dragging:
            val = QStyle.sliderValueFromPosition(
                self.minimum(), self.maximum(), int(event.position().x()), self.width()
            )
            self.setValue(val)
            event.accept()
            return
        super().mouseMoveEvent(event)

    def mouseReleaseEvent(self, event) -> None:  # noqa: N802
        if self._dragging and event.button() == Qt.MouseButton.LeftButton:
            self._dragging = False
            self.seek_committed.emit(self.value())
            event.accept()
            return
        super().mouseReleaseEvent(event)


@dataclass
class SubtrackEntry:
    index: int
    title: str
    duration_ms: int


@dataclass
class LibraryEntry:
    path: Path
    name: str
    ext: str
    rel_folder: str
    title: str = ""
    duration_ms: int = 0
    subtracks: list[SubtrackEntry] = field(default_factory=list)


class _MetaScanWorker(QThread):
    """Background worker that inspects song title tags, durations, and subtracks."""

    batch_ready = Signal(int, list)  # (generation, list[(idx, title, duration_ms, subtracks)])

    def __init__(
        self,
        engine: FormatuneEngineFFI,
        generation: int,
        items: list[tuple[int, Path]],
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self._engine = engine
        self._gen = generation
        self._items = items
        self._cancelled = False

    def cancel(self) -> None:
        self._cancelled = True

    def run(self) -> None:
        batch: list[tuple[int, str, int, list[SubtrackEntry]]] = []
        for idx, path in self._items:
            if self._cancelled:
                return
            try:
                info = self._engine.inspect_file_meta(path)
                raw_title = str(info.get("title") or "")
                title = _clean_tag_title(raw_title, path.name)
                dur_ms = int(info.get("durationMs") or 0)
                raw_subs = info.get("subtracks") or []
                subs: list[SubtrackEntry] = []
                if isinstance(raw_subs, list) and len(raw_subs) > 1:
                    subs = [
                        SubtrackEntry(
                            index=int(st.get("index", i)),
                            title=str(st.get("title") or "").strip(),
                            duration_ms=int(st.get("durationMs") or 0),
                        )
                        for i, st in enumerate(raw_subs)
                    ]
                batch.append((idx, title, dur_ms, subs))
            except Exception:
                continue
            if len(batch) >= 12:
                self.batch_ready.emit(self._gen, batch)
                batch = []
        if batch and not self._cancelled:
            self.batch_ready.emit(self._gen, batch)


class FormatuneMainWindow(QMainWindow):
    """Native Qt 6 dockable desktop player backed by formatune-core via FFI."""

    def __init__(self) -> None:
        super().__init__()
        self.setWindowTitle("Formatune")
        self.resize(1360, 860)
        self.setAcceptDrops(True)
        self.setDockNestingEnabled(True)
        self.setTabPosition(Qt.DockWidgetArea.AllDockWidgetAreas, QTabWidget.TabPosition.North)
        cleanup_clipboard_cache()

        self.engine = FormatuneEngineFFI()
        self._config: dict[str, Any] = self._load_config()
        self._ja: bool = self._config.get("lang", "ja") == "ja"
        self._theme_key: str = self._config.get("theme", "formatune_dark")
        if self._theme_key not in THEMES:
            self._theme_key = "formatune_dark"

        self._snapshot: dict[str, Any] = {}
        self._library_root: Path | None = None
        self._library_entries: list[LibraryEntry] = []
        self._play_queue: list[tuple[int, int]] = []
        self._item_by_key: dict[tuple[int, int], QTreeWidgetItem] = {}
        self._folder_item_by_key: dict[str, QTreeWidgetItem] = {}
        self._selected_folder_filter: str = "."
        self._current_entry_idx: int = -1
        self._current_track_index: int = 0
        self._duration_ms: int = 0
        self._scan_gen: int = 0
        self._scan_worker: _MetaScanWorker | None = None

        self._eq_enabled: bool = bool(self._config.get("eqEnabled", False))
        self._eq_gains: list[float] = list(self._config.get("eqGains", [0.0] * EQ_BAND_COUNT))
        if len(self._eq_gains) != EQ_BAND_COUNT:
            self._eq_gains = [0.0] * EQ_BAND_COUNT
        self._decoder_settings: dict[str, Any] = {
            **default_decoder_settings(),
            **dict(self._config.get("decoderSettings", {})),
        }
        self._default_length_secs: int = int(self._config.get("defaultLengthSecs", 150))
        self._infinite_loop: bool = bool(self._config.get("infiniteLoop", False))

        # Apply saved volume / loop mode / SoundFont / BIOS / EQ / Decoder settings
        vol = float(self._config.get("volume", 0.85))
        self.engine.set_master_volume(vol)
        self.engine.set_loop_mode(self._infinite_loop)
        self.engine.set_default_length_secs(self._default_length_secs)
        if sf := self._config.get("soundfontPath"):
            if Path(sf).is_file():
                self.engine.set_soundfont_file(sf)
        if bios := self._config.get("psfBiosPath"):
            if Path(bios).is_file():
                self.engine.set_psf_bios_file(bios)
        self.engine.set_eq(self._eq_enabled, self._eq_gains)
        self.engine.set_decoder_settings(self._decoder_settings)

        self._build_central_tracks()
        self._build_docks()
        self._build_transport_bar()
        self._build_menus_and_toolbar()
        self._build_shortcuts()

        self._apply_theme(self._theme_key)
        self._apply_language()
        if not self._restore_window_state():
            self.apply_layout_preset("standard")

        if last_folder := self._config.get("lastFolder"):
            p = Path(last_folder)
            if p.is_dir():
                self.load_folder(p, auto_play=False)

        self._restore_last_track()
        self._sync_snapshot(self.engine.snapshot())

        self._viz_timer = QTimer(self)
        self._viz_timer.setInterval(16)
        self._viz_timer.timeout.connect(self._on_viz_tick)
        self._viz_timer.start()

    # ------------------------------------------------------------------ UI setup

    def _build_central_tracks(self) -> None:
        container = QWidget(self)
        layout = QVBoxLayout(container)
        layout.setContentsMargins(6, 6, 6, 4)
        layout.setSpacing(6)

        filter_row = QHBoxLayout()
        filter_row.setSpacing(6)
        self.search_edit = QLineEdit()
        self.search_edit.setClearButtonEnabled(True)
        self.search_edit.textChanged.connect(self._refresh_track_list)
        filter_row.addWidget(self.search_edit, 1)

        self.track_count_lbl = QLabel("0")
        self.track_count_lbl.setObjectName("MutedLabel")
        filter_row.addWidget(self.track_count_lbl)
        layout.addLayout(filter_row)

        self.tracks_tree = QTreeWidget()
        self.tracks_tree.setColumnCount(5)
        self.tracks_tree.setSelectionMode(QAbstractItemView.SelectionMode.SingleSelection)
        self.tracks_tree.setSelectionBehavior(QAbstractItemView.SelectionBehavior.SelectRows)
        self.tracks_tree.setEditTriggers(QAbstractItemView.EditTrigger.NoEditTriggers)
        self.tracks_tree.setAlternatingRowColors(True)
        self.tracks_tree.setRootIsDecorated(True)
        self.tracks_tree.setExpandsOnDoubleClick(False)
        self.tracks_tree.setUniformRowHeights(True)
        self.tracks_tree.setAllColumnsShowFocus(True)
        self.tracks_tree.setSortingEnabled(False)
        hdr = self.tracks_tree.header()
        hdr.setStretchLastSection(False)
        hdr.setSectionResizeMode(0, QHeaderView.ResizeMode.ResizeToContents)
        hdr.setSectionResizeMode(1, QHeaderView.ResizeMode.ResizeToContents)
        hdr.setSectionResizeMode(2, QHeaderView.ResizeMode.Stretch)
        hdr.setSectionResizeMode(3, QHeaderView.ResizeMode.ResizeToContents)
        hdr.setSectionResizeMode(4, QHeaderView.ResizeMode.Interactive)
        self.tracks_tree.setContextMenuPolicy(Qt.ContextMenuPolicy.CustomContextMenu)
        self.tracks_tree.customContextMenuRequested.connect(self._on_track_context_menu)
        self.tracks_tree.itemDoubleClicked.connect(self._on_track_item_activated)
        self.tracks_tree.itemExpanded.connect(self._on_parent_expand_changed)
        self.tracks_tree.itemCollapsed.connect(self._on_parent_expand_changed)
        layout.addWidget(self.tracks_tree, 1)

        self.setCentralWidget(container)

    def _build_docks(self) -> None:
        # 1. Folders dock
        self.folders_dock = QDockWidget(self)
        self.folders_dock.setObjectName("DockFolders")
        self.folder_tree = QTreeWidget()
        self.folder_tree.setHeaderHidden(True)
        self.folder_tree.itemClicked.connect(self._on_folder_selected)
        self.folders_dock.setWidget(self.folder_tree)
        self.addDockWidget(Qt.DockWidgetArea.LeftDockWidgetArea, self.folders_dock)

        # 2. Now Playing dock
        self.now_playing_dock = QDockWidget(self)
        self.now_playing_dock.setObjectName("DockNowPlaying")
        np_w = QWidget()
        np_lay = QVBoxLayout(np_w)
        np_lay.setContentsMargins(8, 8, 8, 8)
        np_lay.setSpacing(8)

        card = QFrame()
        card.setObjectName("NowPlayingCard")
        card_lay = QVBoxLayout(card)
        card_lay.setContentsMargins(12, 10, 12, 10)
        card_lay.setSpacing(4)

        title_row = QHBoxLayout()
        self.np_title = QLabel("Formatune")
        self.np_title.setStyleSheet("font-size: 14pt; font-weight: 700;")
        self.np_title.setWordWrap(True)
        title_row.addWidget(self.np_title, 1)
        self.np_badge = QLabel("READY")
        self.np_badge.setObjectName("BadgeLabel")
        title_row.addWidget(self.np_badge, 0, Qt.AlignmentFlag.AlignTop)
        card_lay.addLayout(title_row)

        self.np_game = QLabel("")
        self.np_game.setStyleSheet("font-size: 10.5pt; font-weight: 600;")
        card_lay.addWidget(self.np_game)

        self.np_meta = QLabel("")
        self.np_meta.setObjectName("MutedLabel")
        self.np_meta.setWordWrap(True)
        card_lay.addWidget(self.np_meta)

        self.np_comment = QLabel("")
        self.np_comment.setObjectName("MutedLabel")
        self.np_comment.setWordWrap(True)
        card_lay.addWidget(self.np_comment)
        np_lay.addWidget(card)

        self.lbl_master_scope = QLabel()
        self.lbl_master_scope.setObjectName("MutedLabel")
        np_lay.addWidget(self.lbl_master_scope)
        self.master_scope = MasterScopeWidget()
        np_lay.addWidget(self.master_scope, 1)

        self.lbl_spectrum = QLabel()
        self.lbl_spectrum.setObjectName("MutedLabel")
        np_lay.addWidget(self.lbl_spectrum)
        self.spectrum = SpectrumWidget()
        np_lay.addWidget(self.spectrum, 1)

        self.now_playing_dock.setWidget(np_w)
        self.addDockWidget(Qt.DockWidgetArea.RightDockWidgetArea, self.now_playing_dock)

        # 3. Per-Channel Oscilloscope dock (with M/S & Reset)
        self.scopes_dock = QDockWidget(self)
        self.scopes_dock.setObjectName("DockScopes")
        self.channel_scopes = ChannelScopesWidget()
        self.channel_scopes.mute_requested.connect(self._on_voice_mute)
        self.channel_scopes.solo_requested.connect(self._on_voice_solo)
        self.channel_scopes.reset_requested.connect(self._on_reset_mixer)
        self.scopes_dock.setWidget(self.channel_scopes)
        self.addDockWidget(Qt.DockWidgetArea.RightDockWidgetArea, self.scopes_dock)

        # 4. Piano Roll dock
        self.piano_dock = QDockWidget(self)
        self.piano_dock.setObjectName("DockPianoRoll")
        self.piano_roll = PianoRollWidget()
        self.piano_dock.setWidget(self.piano_roll)
        self.addDockWidget(Qt.DockWidgetArea.RightDockWidgetArea, self.piano_dock)

        # 5. DSP & 10-Band EQ dock
        self.dsp_dock = QDockWidget(self)
        self.dsp_dock.setObjectName("DockDspEq")
        self.dsp_dock.setWidget(self._build_dsp_eq_widget())
        self.addDockWidget(Qt.DockWidgetArea.RightDockWidgetArea, self.dsp_dock)

        # 6. Comprehensive Settings dock
        self.settings_dock = QDockWidget(self)
        self.settings_dock.setObjectName("DockSettings")
        sf_name = Path(self._config["soundfontPath"]).name if self._config.get("soundfontPath") else "-"
        bios_name = Path(self._config["psfBiosPath"]).name if self._config.get("psfBiosPath") else "-"
        self.settings_panel = SettingsPanel(
            decoder_settings=self._decoder_settings,
            theme_key=self._theme_key,
            ja=self._ja,
            default_length_secs=self._default_length_secs,
            soundfont_name=sf_name,
            bios_name=bios_name,
            parent=self,
        )
        self.settings_panel.decoder_settings_changed.connect(self._on_decoder_settings_changed)
        self.settings_panel.default_length_changed.connect(self._on_default_length_changed)
        self.settings_panel.loop_count_changed.connect(self._on_loop_count_changed)
        self.settings_panel.fade_secs_changed.connect(self._on_fade_secs_changed)
        self.settings_panel.theme_changed.connect(self._apply_theme)
        self.settings_panel.language_changed.connect(self._set_lang)
        self.settings_panel.layout_preset_requested.connect(self.apply_layout_preset)
        self.settings_panel.pick_soundfont_requested.connect(self._pick_soundfont)
        self.settings_panel.pick_psf_bios_requested.connect(self._pick_psf_bios)
        self.settings_dock.setWidget(self.settings_panel)
        self.addDockWidget(Qt.DockWidgetArea.RightDockWidgetArea, self.settings_dock)

    def _build_dsp_eq_widget(self) -> QWidget:
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        root = QWidget()
        lay = QVBoxLayout(root)
        lay.setContentsMargins(8, 8, 8, 8)
        lay.setSpacing(10)

        self.grp_tp = QGroupBox()
        tp_form = QFormLayout(self.grp_tp)
        self.tempo_slider = QSlider(Qt.Orientation.Horizontal)
        self.tempo_slider.setRange(50, 200)
        self.tempo_slider.setValue(100)
        self.tempo_val_lbl = QLabel("1.00x")
        self.tempo_slider.valueChanged.connect(self._on_tempo_changed)
        t_row = QHBoxLayout()
        t_row.addWidget(self.tempo_slider, 1)
        t_row.addWidget(self.tempo_val_lbl)
        self.lbl_tempo = QLabel()
        tp_form.addRow(self.lbl_tempo, t_row)

        self.pitch_slider = QSlider(Qt.Orientation.Horizontal)
        self.pitch_slider.setRange(-120, 120)
        self.pitch_slider.setValue(0)
        self.pitch_val_lbl = QLabel("0.0 st")
        self.pitch_slider.valueChanged.connect(self._on_pitch_changed)
        p_row = QHBoxLayout()
        p_row.addWidget(self.pitch_slider, 1)
        p_row.addWidget(self.pitch_val_lbl)
        self.lbl_pitch = QLabel()
        tp_form.addRow(self.lbl_pitch, p_row)

        opt_row = QHBoxLayout()
        self.link_tp_chk = QCheckBox()
        self.link_tp_chk.toggled.connect(lambda c: self.engine.set_link_tempo_pitch(c))
        opt_row.addWidget(self.link_tp_chk)
        self.reset_tp_btn = QPushButton()
        self.reset_tp_btn.clicked.connect(self._on_reset_tp)
        opt_row.addWidget(self.reset_tp_btn)
        tp_form.addRow("", opt_row)
        lay.addWidget(self.grp_tp)

        self.grp_dsp = QGroupBox()
        dsp_form = QFormLayout(self.grp_dsp)
        self.loop_count_spin = QSpinBox()
        self.loop_count_spin.setRange(1, 10)
        self.loop_count_spin.setValue(2)
        self.loop_count_spin.valueChanged.connect(self._on_loop_count_changed)
        self.lbl_loop_count = QLabel()
        dsp_form.addRow(self.lbl_loop_count, self.loop_count_spin)

        self.fade_secs_spin = QSpinBox()
        self.fade_secs_spin.setRange(0, 30)
        self.fade_secs_spin.setValue(8)
        self.fade_secs_spin.setSuffix(" s")
        self.fade_secs_spin.valueChanged.connect(self._on_fade_secs_changed)
        self.lbl_fade_secs = QLabel()
        dsp_form.addRow(self.lbl_fade_secs, self.fade_secs_spin)

        self.stereo_slider = QSlider(Qt.Orientation.Horizontal)
        self.stereo_slider.setRange(0, 100)
        self.stereo_slider.setValue(20)
        self.stereo_slider.valueChanged.connect(lambda v: self.engine.set_stereo_depth(v / 100.0))
        self.lbl_stereo = QLabel()
        dsp_form.addRow(self.lbl_stereo, self.stereo_slider)

        self.echo_chk = QCheckBox()
        self.echo_chk.setChecked(True)
        self.echo_chk.toggled.connect(lambda c: self.engine.set_echo_enabled(c))
        dsp_form.addRow("", self.echo_chk)
        lay.addWidget(self.grp_dsp)

        self.grp_eq = QGroupBox()
        eq_lay = QVBoxLayout(self.grp_eq)
        eq_top = QHBoxLayout()
        self.eq_enable_chk = QCheckBox()
        self.eq_enable_chk.setChecked(self._eq_enabled)
        self.eq_enable_chk.toggled.connect(self._on_eq_changed)
        eq_top.addWidget(self.eq_enable_chk)
        eq_top.addStretch(1)
        self.eq_preset_combo = QComboBox()
        self.eq_preset_combo.addItems(list(EQ_PRESETS.keys()))
        self.eq_preset_combo.currentTextChanged.connect(self._on_eq_preset)
        eq_top.addWidget(self.eq_preset_combo)
        eq_lay.addLayout(eq_top)

        bands_grid = QGridLayout()
        bands_grid.setSpacing(4)
        self.eq_sliders: list[QSlider] = []
        self.eq_val_labels: list[QLabel] = []
        for i, hz in enumerate(EQ_FREQUENCIES_HZ):
            val_lbl = QLabel(f"{self._eq_gains[i]:+.0f}")
            val_lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
            val_lbl.setObjectName("MutedLabel")
            bands_grid.addWidget(val_lbl, 0, i)
            self.eq_val_labels.append(val_lbl)

            sl = QSlider(Qt.Orientation.Vertical)
            sl.setRange(-120, 120)
            sl.setValue(int(round(self._eq_gains[i] * 10)))
            sl.setMinimumHeight(120)
            sl.valueChanged.connect(self._on_eq_changed)
            bands_grid.addWidget(sl, 1, i, Qt.AlignmentFlag.AlignHCenter)
            self.eq_sliders.append(sl)

            hz_text = f"{hz // 1000}k" if hz >= 1000 else str(hz)
            hz_lbl = QLabel(hz_text)
            hz_lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
            hz_lbl.setObjectName("MutedLabel")
            bands_grid.addWidget(hz_lbl, 2, i)

        eq_lay.addLayout(bands_grid)
        lay.addWidget(self.grp_eq)
        lay.addStretch(1)

        scroll.setWidget(root)
        return scroll

    def _build_transport_bar(self) -> None:
        tb = QToolBar("Transport", self)
        tb.setObjectName("TransportToolBar")
        tb.setMovable(False)
        tb.setFloatable(False)
        tb.setContextMenuPolicy(Qt.ContextMenuPolicy.PreventContextMenu)

        bar = QFrame()
        bar.setObjectName("TransportBar")
        lay = QVBoxLayout(bar)
        lay.setContentsMargins(10, 6, 10, 8)
        lay.setSpacing(6)

        seek_row = QHBoxLayout()
        seek_row.setSpacing(8)
        self.pos_lbl = QLabel("00:00")
        self.pos_lbl.setMinimumWidth(46)
        self.pos_lbl.setStyleSheet("font-family: Consolas, monospace;")
        seek_row.addWidget(self.pos_lbl)

        self.seek_slider = SeekSlider()
        self.seek_slider.setRange(0, 1000)
        self.seek_slider.seek_committed.connect(self._on_seek_committed)
        seek_row.addWidget(self.seek_slider, 1)

        self.dur_lbl = QLabel("00:00")
        self.dur_lbl.setMinimumWidth(46)
        self.dur_lbl.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
        self.dur_lbl.setStyleSheet("font-family: Consolas, monospace;")
        seek_row.addWidget(self.dur_lbl)
        lay.addLayout(seek_row)

        ctrl_row = QHBoxLayout()
        ctrl_row.setSpacing(8)

        self.prev_btn = QPushButton("⏮")
        self.prev_btn.setFixedWidth(38)
        self.prev_btn.clicked.connect(self.play_prev_track)
        ctrl_row.addWidget(self.prev_btn)

        self.play_btn = QPushButton("▶")
        self.play_btn.setProperty("primary", True)
        self.play_btn.setFixedWidth(48)
        self.play_btn.clicked.connect(self.toggle_play)
        ctrl_row.addWidget(self.play_btn)

        self.next_btn = QPushButton("⏭")
        self.next_btn.setFixedWidth(38)
        self.next_btn.clicked.connect(self.play_next_track)
        ctrl_row.addWidget(self.next_btn)

        self.loop_btn = QPushButton()
        self.loop_btn.setCheckable(True)
        self.loop_btn.setChecked(self._infinite_loop)
        self.loop_btn.toggled.connect(self._on_loop_toggled)
        ctrl_row.addWidget(self.loop_btn)

        self.transport_title = QLabel("")
        self.transport_title.setObjectName("MutedLabel")
        ctrl_row.addWidget(self.transport_title, 1)

        vol_lbl = QLabel("🔊")
        ctrl_row.addWidget(vol_lbl)

        self.vol_slider = QSlider(Qt.Orientation.Horizontal)
        self.vol_slider.setRange(0, 150)
        self.vol_slider.setFixedWidth(120)
        self.vol_slider.setValue(int(round(float(self._config.get("volume", 0.85)) * 100)))
        self.vol_slider.valueChanged.connect(self._on_volume_changed)
        ctrl_row.addWidget(self.vol_slider)

        self.vol_val_lbl = QLabel(f"{self.vol_slider.value()}%")
        self.vol_val_lbl.setMinimumWidth(40)
        self.vol_val_lbl.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
        ctrl_row.addWidget(self.vol_val_lbl)

        lay.addLayout(ctrl_row)
        tb.addWidget(bar)
        self.addToolBar(Qt.ToolBarArea.BottomToolBarArea, tb)

    def _build_menus_and_toolbar(self) -> None:
        mb = self.menuBar()

        self.menu_file = mb.addMenu("")
        self.act_open_file = QAction(self)
        self.act_open_file.setShortcut(QKeySequence.StandardKey.Open)
        self.act_open_file.triggered.connect(self.open_file_dialog)
        self.menu_file.addAction(self.act_open_file)

        self.act_open_folder = QAction(self)
        self.act_open_folder.setShortcut(QKeySequence("Ctrl+Shift+O"))
        self.act_open_folder.triggered.connect(self.open_folder_dialog)
        self.menu_file.addAction(self.act_open_folder)

        self.act_demo = QAction(self)
        self.act_demo.triggered.connect(self.load_demo)
        self.menu_file.addAction(self.act_demo)

        self.menu_file.addSeparator()
        self.act_export = QAction(self)
        self.act_export.setShortcut(QKeySequence("Ctrl+E"))
        self.act_export.triggered.connect(self.open_export_dialog)
        self.menu_file.addAction(self.act_export)

        self.menu_file.addSeparator()
        self.act_quit = QAction(self)
        self.act_quit.setShortcut(QKeySequence.StandardKey.Quit)
        self.act_quit.triggered.connect(self.close)
        self.menu_file.addAction(self.act_quit)

        self.menu_view = mb.addMenu("")
        self.act_preset_std = QAction(self)
        self.act_preset_std.triggered.connect(lambda: self.apply_layout_preset("standard"))
        self.act_preset_viz = QAction(self)
        self.act_preset_viz.triggered.connect(lambda: self.apply_layout_preset("visualizer"))
        self.act_preset_cmp = QAction(self)
        self.act_preset_cmp.triggered.connect(lambda: self.apply_layout_preset("compact"))
        self.menu_view.addAction(self.act_preset_std)
        self.menu_view.addAction(self.act_preset_viz)
        self.menu_view.addAction(self.act_preset_cmp)
        self.menu_view.addSeparator()
        for dock in (
            self.folders_dock,
            self.now_playing_dock,
            self.scopes_dock,
            self.piano_dock,
            self.dsp_dock,
            self.settings_dock,
        ):
            self.menu_view.addAction(dock.toggleViewAction())

        self.menu_theme = mb.addMenu("")
        theme_grp = QActionGroup(self)
        theme_grp.setExclusive(True)
        self._theme_actions: dict[str, QAction] = {}
        for key, pal in THEMES.items():
            act = QAction(pal.label, self, checkable=True)
            act.setChecked(key == self._theme_key)
            act.triggered.connect(lambda checked, k=key: self._apply_theme(k))
            theme_grp.addAction(act)
            self.menu_theme.addAction(act)
            self._theme_actions[key] = act

        # Top Toolbar
        top_tb = QToolBar("Main", self)
        top_tb.setObjectName("MainToolBar")
        top_tb.setMovable(False)

        self.tb_open_file = QPushButton()
        self.tb_open_file.clicked.connect(self.open_file_dialog)
        top_tb.addWidget(self.tb_open_file)

        self.tb_open_folder = QPushButton()
        self.tb_open_folder.clicked.connect(self.open_folder_dialog)
        top_tb.addWidget(self.tb_open_folder)

        self.tb_demo = QPushButton()
        self.tb_demo.clicked.connect(self.load_demo)
        top_tb.addWidget(self.tb_demo)

        self.tb_export = QPushButton()
        self.tb_export.clicked.connect(self.open_export_dialog)
        top_tb.addWidget(self.tb_export)

        top_tb.addSeparator()

        self.layout_combo = QComboBox()
        self.layout_combo.addItems(["Standard", "Visualizer", "Compact"])
        self.layout_combo.activated.connect(self._on_layout_combo)
        top_tb.addWidget(self.layout_combo)

        self.theme_combo = QComboBox()
        for key, pal in THEMES.items():
            self.theme_combo.addItem(pal.label, key)
        self.theme_combo.setCurrentIndex(list(THEMES.keys()).index(self._theme_key))
        self.theme_combo.currentIndexChanged.connect(self._on_theme_combo)
        top_tb.addWidget(self.theme_combo)

        self.lang_combo = QComboBox()
        self.lang_combo.addItem("日本語", True)
        self.lang_combo.addItem("English", False)
        self.lang_combo.setCurrentIndex(0 if self._ja else 1)
        self.lang_combo.currentIndexChanged.connect(self._on_lang_combo)
        top_tb.addWidget(self.lang_combo)

        spacer = QWidget()
        spacer.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Preferred)
        top_tb.addWidget(spacer)

        self.sr_lbl = QLabel(f"{self.engine.sample_rate} Hz")
        self.sr_lbl.setObjectName("MutedLabel")
        top_tb.addWidget(self.sr_lbl)

        self.addToolBar(Qt.ToolBarArea.TopToolBarArea, top_tb)

    def _build_shortcuts(self) -> None:
        QShortcut(QKeySequence(Qt.Key.Key_Space), self, activated=self._shortcut_space)
        QShortcut(QKeySequence("Ctrl+F"), self, activated=self._focus_search)
        QShortcut(QKeySequence(Qt.Key.Key_Left), self, activated=lambda: self._seek_relative(-5000))
        QShortcut(QKeySequence(Qt.Key.Key_Right), self, activated=lambda: self._seek_relative(5000))
        QShortcut(QKeySequence(Qt.Key.Key_Return), self.tracks_tree, activated=self._play_selected_item)
        QShortcut(QKeySequence(Qt.Key.Key_Enter), self.tracks_tree, activated=self._play_selected_item)

    def _shortcut_space(self) -> None:
        if self.search_edit.hasFocus():
            return
        self.toggle_play()

    def _focus_search(self) -> None:
        self.search_edit.setFocus()
        self.search_edit.selectAll()

    # ------------------------------------------------------------------ Presets & Theme

    def apply_layout_preset(self, preset: str) -> None:
        all_docks = (
            self.folders_dock,
            self.now_playing_dock,
            self.scopes_dock,
            self.piano_dock,
            self.dsp_dock,
            self.settings_dock,
        )
        for d in all_docks:
            d.setFloating(False)

        if preset == "standard":
            self.layout_combo.setCurrentIndex(0)
            self.addDockWidget(Qt.DockWidgetArea.LeftDockWidgetArea, self.folders_dock)
            self.addDockWidget(Qt.DockWidgetArea.RightDockWidgetArea, self.now_playing_dock)
            for d in (self.scopes_dock, self.piano_dock, self.dsp_dock, self.settings_dock):
                self.addDockWidget(Qt.DockWidgetArea.RightDockWidgetArea, d)
                self.tabifyDockWidget(self.now_playing_dock, d)
            for d in all_docks:
                d.show()
            self.now_playing_dock.raise_()
            self.resizeDocks([self.folders_dock, self.now_playing_dock], [220, 520], Qt.Orientation.Horizontal)

        elif preset == "visualizer":
            self.layout_combo.setCurrentIndex(1)
            self.folders_dock.hide()
            self.dsp_dock.hide()
            self.settings_dock.hide()

            self.addDockWidget(Qt.DockWidgetArea.RightDockWidgetArea, self.now_playing_dock)
            self.addDockWidget(Qt.DockWidgetArea.RightDockWidgetArea, self.scopes_dock)
            self.addDockWidget(Qt.DockWidgetArea.BottomDockWidgetArea, self.piano_dock)
            self.splitDockWidget(self.now_playing_dock, self.scopes_dock, Qt.Orientation.Vertical)
            self.now_playing_dock.show()
            self.scopes_dock.show()
            self.piano_dock.show()
            self.resizeDocks([self.now_playing_dock], [740], Qt.Orientation.Horizontal)

        elif preset == "compact":
            self.layout_combo.setCurrentIndex(2)
            for d in all_docks:
                d.hide()
            self.addDockWidget(Qt.DockWidgetArea.RightDockWidgetArea, self.now_playing_dock)
            self.now_playing_dock.show()
            self.resizeDocks([self.now_playing_dock], [420], Qt.Orientation.Horizontal)

    def _on_layout_combo(self, idx: int) -> None:
        self.apply_layout_preset(["standard", "visualizer", "compact"][idx])

    def _on_theme_combo(self, idx: int) -> None:
        key = self.theme_combo.itemData(idx)
        if key:
            self._apply_theme(key)

    def _apply_theme(self, key: str) -> None:
        if key not in THEMES:
            return
        self._theme_key = key
        pal: ThemePalette = THEMES[key]
        self.setStyleSheet(build_stylesheet(pal))
        self.master_scope.set_theme(pal)
        self.spectrum.set_theme(pal)
        self.channel_scopes.set_theme(pal)
        self.piano_roll.set_theme(pal)
        self.settings_panel.sync_theme_key(key)
        if key in self._theme_actions:
            self._theme_actions[key].setChecked(True)
        idx = self.theme_combo.findData(key)
        if idx >= 0 and self.theme_combo.currentIndex() != idx:
            self.theme_combo.blockSignals(True)
            self.theme_combo.setCurrentIndex(idx)
            self.theme_combo.blockSignals(False)

    def _on_lang_combo(self, idx: int) -> None:
        ja = bool(self.lang_combo.itemData(idx))
        if ja != self._ja:
            self._set_lang(ja)

    def _set_lang(self, ja: bool) -> None:
        self._ja = ja
        self._apply_language()
        self._refresh_track_list()

    def _apply_language(self) -> None:
        ja = self._ja
        lang_idx = 0 if ja else 1
        if self.lang_combo.currentIndex() != lang_idx:
            self.lang_combo.blockSignals(True)
            self.lang_combo.setCurrentIndex(lang_idx)
            self.lang_combo.blockSignals(False)
        self.menu_file.setTitle("ファイル" if ja else "File")
        self.act_open_file.setText("ファイルを開く..." if ja else "Open File...")
        self.act_open_folder.setText("フォルダを開く..." if ja else "Open Folder...")
        self.act_demo.setText("デモ曲を再生" if ja else "Play Built-in Demo")
        self.act_export.setText("書き出し / 変換..." if ja else "Export / Convert...")
        self.act_quit.setText("終了" if ja else "Quit")

        self.menu_view.setTitle("表示" if ja else "View")
        self.act_preset_std.setText("レイアウト: Standard" if ja else "Layout: Standard")
        self.act_preset_viz.setText("レイアウト: Visualizer" if ja else "Layout: Visualizer")
        self.act_preset_cmp.setText("レイアウト: Compact" if ja else "Layout: Compact")

        self.menu_theme.setTitle("テーマ" if ja else "Theme")

        self.tb_open_file.setText("ファイルを開く" if ja else "Open File")
        self.tb_open_folder.setText("フォルダを開く" if ja else "Open Folder")
        self.tb_demo.setText("デモ曲" if ja else "Demo")
        self.tb_export.setText("書き出し" if ja else "Export")

        self.folders_dock.setWindowTitle("フォルダ" if ja else "Folders")
        self.now_playing_dock.setWindowTitle("再生中" if ja else "Now Playing")
        self.scopes_dock.setWindowTitle("チャンネル波形" if ja else "Channel Oscilloscope")
        self.piano_dock.setWindowTitle("ピアノロール" if ja else "Piano Roll")
        self.dsp_dock.setWindowTitle("DSP & 10バンドEQ" if ja else "DSP & 10-Band EQ")
        self.settings_dock.setWindowTitle("設定" if ja else "Settings")

        self.search_edit.setPlaceholderText(
            "曲名・ファイル名・サブトラックを検索 (Ctrl+F)..."
            if ja
            else "Filter by title, filename, or subtrack (Ctrl+F)..."
        )
        self.tracks_tree.setHeaderLabels(
            ["#", "形式", "曲名", "時間", "フォルダ"]
            if ja
            else ["#", "Fmt", "Title", "Time", "Folder"]
        )
        self.lbl_master_scope.setText("マスター波形オシロスコープ" if ja else "Master Waveform Oscilloscope")
        self.lbl_spectrum.setText("24バンド・スペクトラムアナライザー" if ja else "24-Band Spectrum Analyzer")
        self.channel_scopes.set_empty_text(
            "チャンネル波形対応フォーマットを再生すると表示されます"
            if ja
            else "Play a multi-channel format (SPC/NSF/GBS/VGM/MIDI/Tracker) to view scopes"
        )
        self.channel_scopes.set_reset_text("ミュート / ソロ解除" if ja else "Reset Mute / Solo")

        self.grp_tp.setTitle("テンポ & ピッチ" if ja else "Tempo & Pitch")
        self.lbl_tempo.setText("テンポ" if ja else "Tempo")
        self.lbl_pitch.setText("ピッチ" if ja else "Pitch")
        self.link_tp_chk.setText("テンポとピッチを連動" if ja else "Link Tempo & Pitch")
        self.reset_tp_btn.setText("リセット" if ja else "Reset")

        self.grp_dsp.setTitle("ループ & エフェクト" if ja else "Loop & Effects")
        self.lbl_loop_count.setText("ループ回数" if ja else "Loop Count")
        self.lbl_fade_secs.setText("フェード秒数" if ja else "Fade Secs")
        self.lbl_stereo.setText("ステレオ広がり" if ja else "Stereo Depth")
        self.echo_chk.setText("エコーを有効にする" if ja else "Enable Echo")

        self.grp_eq.setTitle("10バンド・グラフィックEQ" if ja else "10-Band Graphic EQ")
        self.eq_enable_chk.setText("EQ 有効" if ja else "Enable EQ")

        self.settings_panel.apply_language(ja)
        self._update_loop_btn_text()

    # ------------------------------------------------------------------ Library & Async Tag Scan

    def _start_meta_scan(self) -> None:
        if self._scan_worker is not None:
            self._scan_worker.cancel()
            self._scan_worker.wait(500)
            self._scan_worker = None
        self._scan_gen += 1
        items = [(i, e.path) for i, e in enumerate(self._library_entries)]
        if not items:
            return
        worker = _MetaScanWorker(self.engine, self._scan_gen, items, self)
        worker.batch_ready.connect(self._on_meta_batch)
        self._scan_worker = worker
        worker.start()

    def _on_meta_batch(self, gen: int, batch: list) -> None:
        if gen != self._scan_gen:
            return
        needs_rebuild = False
        for idx, title, dur_ms, subs in batch:
            if not (0 <= idx < len(self._library_entries)):
                continue
            entry = self._library_entries[idx]
            if title:
                entry.title = title
            if dur_ms > 0:
                entry.duration_ms = dur_ms
            if subs and len(subs) != len(entry.subtracks):
                entry.subtracks = subs
                needs_rebuild = True
            elif not needs_rebuild:
                # Fast in-place update for single-track items
                item = self._item_by_key.get((idx, 0))
                if item is not None and item.parent() is None:
                    if entry.title:
                        item.setText(2, entry.title)
                    if entry.duration_ms > 0:
                        item.setText(3, _fmt_ms(entry.duration_ms))
        if needs_rebuild:
            self._refresh_track_list()

    def _build_entry(self, path: Path, rel_folder: str) -> LibraryEntry:
        return LibraryEntry(
            path=path,
            name=path.name,
            ext=format_badge(path.name),
            rel_folder=rel_folder,
        )

    def open_file_dialog(self) -> None:
        paths, _ = QFileDialog.getOpenFileNames(
            self,
            "音楽ファイルを開く" if self._ja else "Open Music Files",
            str(self._library_root or Path.home()),
            "Audio / Retro Music (*.*)",
        )
        if not paths:
            return
        files = [Path(p) for p in paths if is_supported_audio(Path(p))]
        if not files:
            files = [Path(paths[0])]
        self._library_root = files[0].parent
        self._library_entries = [self._build_entry(f, ".") for f in files]
        self._selected_folder_filter = "."
        self._current_entry_idx = -1
        self._current_track_index = 0
        self._rebuild_folder_tree()
        self._refresh_track_list()
        self._start_meta_scan()
        self.play_entry(0, 0)

    def open_folder_dialog(self) -> None:
        folder = QFileDialog.getExistingDirectory(
            self,
            "音楽フォルダを開く" if self._ja else "Open Music Folder",
            str(self._library_root or Path.home()),
        )
        if folder:
            self.load_folder(Path(folder), auto_play=False)

    def load_folder(self, root: Path, auto_play: bool = False) -> None:
        entries: list[LibraryEntry] = []
        for dirpath, _, filenames in os.walk(root):
            dp = Path(dirpath)
            rel = dp.relative_to(root).as_posix()
            rel_label = "." if rel == "." else rel
            for fn in sorted(filenames):
                p = dp / fn
                if is_supported_audio(p):
                    entries.append(self._build_entry(p, rel_label))
        self._library_root = root
        self._library_entries = entries
        self._selected_folder_filter = "."
        self._current_entry_idx = -1
        self._current_track_index = 0
        self._config["lastFolder"] = str(root)
        self._rebuild_folder_tree()
        self._refresh_track_list()
        self._start_meta_scan()
        if auto_play and entries:
            self.play_entry(0, 0)

    def _rebuild_folder_tree(self) -> None:
        self.folder_tree.clear()
        self._folder_item_by_key.clear()
        if not self._library_entries:
            return
        counts: dict[str, int] = {}
        for e in self._library_entries:
            counts[e.rel_folder] = counts.get(e.rel_folder, 0) + 1

        root_name = self._library_root.name if self._library_root else "Library"
        root_direct = counts.get(".", 0)
        all_item = QTreeWidgetItem([f"{root_name} ({root_direct})"])
        all_item.setData(0, Qt.ItemDataRole.UserRole, ".")
        self.folder_tree.addTopLevelItem(all_item)
        self._folder_item_by_key["."] = all_item

        for folder_key in sorted(k for k in counts if k != "."):
            item = QTreeWidgetItem([f"{folder_key} ({counts[folder_key]})"])
            item.setData(0, Qt.ItemDataRole.UserRole, folder_key)
            all_item.addChild(item)
            self._folder_item_by_key[folder_key] = item
        all_item.setExpanded(True)
        target_item = self._folder_item_by_key.get(self._selected_folder_filter, all_item)
        self.folder_tree.setCurrentItem(target_item)

    def _select_folder_in_tree(self, folder_key: str) -> None:
        key = folder_key or "."
        self._selected_folder_filter = key
        item = self._folder_item_by_key.get(key)
        if item is not None:
            self.folder_tree.setCurrentItem(item)

    def _on_folder_selected(self, item: QTreeWidgetItem) -> None:
        val = item.data(0, Qt.ItemDataRole.UserRole)
        self._selected_folder_filter = val if isinstance(val, str) and val else "."
        self._refresh_track_list()

    def _refresh_track_list(self) -> None:
        query = self.search_edit.text().strip().lower()
        folder_filter = self._selected_folder_filter or "."

        expanded_entries: set[int] = set()
        for i in range(self.tracks_tree.topLevelItemCount()):
            top = self.tracks_tree.topLevelItem(i)
            if top and top.isExpanded():
                meta = top.data(0, Qt.ItemDataRole.UserRole)
                if isinstance(meta, tuple) and meta[0] == "parent":
                    expanded_entries.add(int(meta[1]))

        self.tracks_tree.clear()
        self._play_queue.clear()
        self._item_by_key.clear()

        multitrack_count = sum(
            1 for e in self._library_entries
            if e.rel_folder == folder_filter and len(e.subtracks) > 1
        )
        auto_expand_multi = multitrack_count <= 20
        row_num = 0
        total_playable = 0

        for idx, e in enumerate(self._library_entries):
            if e.rel_folder != folder_filter:
                continue

            has_subs = len(e.subtracks) > 1
            display_title = e.title if e.title else e.name
            file_matches = (
                not query
                or query in display_title.lower()
                or query in e.name.lower()
                or query in e.ext.lower()
                or query in e.rel_folder.lower()
            )

            if not has_subs:
                if not file_matches:
                    continue
                row_num += 1
                total_playable += 1
                item = QTreeWidgetItem([str(row_num), e.ext, display_title, _fmt_ms(e.duration_ms), e.rel_folder])
                item.setToolTip(2, e.name)
                item.setTextAlignment(0, Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
                item.setTextAlignment(1, Qt.AlignmentFlag.AlignCenter)
                item.setTextAlignment(3, Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
                item.setData(0, Qt.ItemDataRole.UserRole, ("track", idx, 0))
                self.tracks_tree.addTopLevelItem(item)
                self._play_queue.append((idx, 0))
                self._item_by_key[(idx, 0)] = item
            else:
                matching_subs: list[SubtrackEntry] = []
                for st in e.subtracks:
                    st_label = st.title or f"Track {st.index + 1}"
                    if file_matches or (query and query in st_label.lower()):
                        matching_subs.append(st)
                if not matching_subs:
                    continue

                row_num += 1
                should_expand = (
                    auto_expand_multi
                    or bool(query)
                    or idx in expanded_entries
                    or idx == self._current_entry_idx
                )
                arrow = "▾ " if should_expand else "▸ "
                suffix = f" ({len(e.subtracks)}曲)" if self._ja else f" ({len(e.subtracks)} tracks)"
                parent = QTreeWidgetItem([str(row_num), e.ext, f"{arrow}{e.name}{suffix}", "", e.rel_folder])
                parent.setTextAlignment(0, Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
                parent.setTextAlignment(1, Qt.AlignmentFlag.AlignCenter)
                parent.setData(0, Qt.ItemDataRole.UserRole, ("parent", idx, 0))
                self.tracks_tree.addTopLevelItem(parent)

                for st in matching_subs:
                    total_playable += 1
                    st_title = st.title if st.title and st.title != "Untitled" else f"Track {st.index + 1:02d}"
                    child = QTreeWidgetItem([
                        f"{st.index + 1:02d}",
                        e.ext,
                        st_title,
                        _fmt_ms(st.duration_ms),
                        "",
                    ])
                    child.setTextAlignment(0, Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
                    child.setTextAlignment(1, Qt.AlignmentFlag.AlignCenter)
                    child.setTextAlignment(3, Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
                    child.setData(0, Qt.ItemDataRole.UserRole, ("track", idx, st.index))
                    parent.addChild(child)
                    self._play_queue.append((idx, st.index))
                    self._item_by_key[(idx, st.index)] = child

                parent.setExpanded(should_expand)

        unit = "曲" if self._ja else "tracks"
        self.track_count_lbl.setText(f"{total_playable} {unit}")
        self._highlight_current_item()

    def _on_parent_expand_changed(self, item: QTreeWidgetItem) -> None:
        data = item.data(0, Qt.ItemDataRole.UserRole)
        if not isinstance(data, tuple) or data[0] != "parent":
            return
        idx = int(data[1])
        if not (0 <= idx < len(self._library_entries)):
            return
        e = self._library_entries[idx]
        arrow = "▾ " if item.isExpanded() else "▸ "
        suffix = f" ({len(e.subtracks)}曲)" if self._ja else f" ({len(e.subtracks)} tracks)"
        item.setText(2, f"{arrow}{e.name}{suffix}")

    def _highlight_current_item(self) -> None:
        item = self._item_by_key.get((self._current_entry_idx, self._current_track_index))
        if item is not None:
            if item.parent() is not None:
                item.parent().setExpanded(True)
            self.tracks_tree.setCurrentItem(item)
            self.tracks_tree.scrollToItem(item)

    def _on_track_item_activated(self, item: QTreeWidgetItem, _col: int) -> None:
        data = item.data(0, Qt.ItemDataRole.UserRole)
        if not isinstance(data, tuple):
            return
        kind, entry_idx, track_idx = data
        if kind == "parent":
            item.setExpanded(True)
            self.play_entry(int(entry_idx), 0)
        else:
            self.play_entry(int(entry_idx), int(track_idx))

    def _play_selected_item(self) -> None:
        item = self.tracks_tree.currentItem()
        if item is not None:
            self._on_track_item_activated(item, 0)

    def _on_track_context_menu(self, pos) -> None:
        item = self.tracks_tree.itemAt(pos)
        if item is None:
            return
        data = item.data(0, Qt.ItemDataRole.UserRole)
        if not isinstance(data, tuple):
            return
        _kind, entry_idx, track_idx = data
        if not (0 <= entry_idx < len(self._library_entries)):
            return
        entry = self._library_entries[entry_idx]
        menu = QMenu(self)
        act_play = menu.addAction("再生" if self._ja else "Play")
        act_export = menu.addAction("書き出し..." if self._ja else "Export...")
        act_reveal = menu.addAction("エクスプローラーで表示" if self._ja else "Reveal in Explorer")
        chosen = menu.exec(self.tracks_tree.viewport().mapToGlobal(pos))
        if chosen == act_play:
            self.play_entry(int(entry_idx), int(track_idx))
        elif chosen == act_export:
            self.play_entry(int(entry_idx), int(track_idx))
            self.open_export_dialog()
        elif chosen == act_reveal:
            subprocess.Popen(["explorer", "/select,", str(entry.path)])

    def play_entry(
        self,
        entry_idx: int,
        track_index: int = 0,
        *,
        auto_play: bool = True,
        show_errors: bool = True,
    ) -> None:
        if not (0 <= entry_idx < len(self._library_entries)):
            return
        entry = self._library_entries[entry_idx]
        if entry_idx == self._current_entry_idx and self._snapshot.get("loaded"):
            snap = self.engine.select_track(track_index)
        else:
            snap = self.engine.load_file(entry.path, track_index)
        if "error" in snap:
            if show_errors:
                QMessageBox.warning(self, "Load Error", str(snap["error"]))
            return

        if not auto_play and snap.get("isPlaying"):
            self.engine.toggle_play()
            snap = self.engine.snapshot()

        self._current_entry_idx = entry_idx
        meta = snap.get("metadata") or {}
        self._current_track_index = int(meta.get("trackIndex", track_index))
        self._config["lastTrackPath"] = str(entry.path)
        self._config["lastTrackIndex"] = self._current_track_index
        self.piano_roll.clear_history()

        # Sync tag title / duration / subtracks back into library entry
        tag_title = _clean_tag_title(str(meta.get("song") or ""), entry.name)
        dur_ms = int(snap.get("effectiveDurationMs") or 0)
        if tag_title and len(entry.subtracks) <= 1:
            entry.title = tag_title
        if dur_ms > 0 and len(entry.subtracks) <= 1:
            entry.duration_ms = dur_ms

        snap_subs = snap.get("subtracks") or []
        if len(snap_subs) > 1 and len(entry.subtracks) != len(snap_subs):
            entry.subtracks = [
                SubtrackEntry(
                    index=int(st.get("index", i)),
                    title=str(st.get("title") or "").strip(),
                    duration_ms=int(st.get("durationMs") or 0),
                )
                for i, st in enumerate(snap_subs)
            ]
            self._refresh_track_list()
        else:
            item = self._item_by_key.get((entry_idx, 0))
            if item is not None and item.parent() is None:
                if entry.title:
                    item.setText(2, entry.title)
                if entry.duration_ms > 0:
                    item.setText(3, _fmt_ms(entry.duration_ms))
            self._highlight_current_item()

        self._sync_snapshot(snap)

    def play_next_track(self) -> None:
        if not self._play_queue:
            return
        cur = (self._current_entry_idx, self._current_track_index)
        if cur in self._play_queue:
            pos = self._play_queue.index(cur)
            nxt = self._play_queue[(pos + 1) % len(self._play_queue)]
        else:
            nxt = self._play_queue[0]
        self.play_entry(nxt[0], nxt[1])

    def play_prev_track(self) -> None:
        if not self._play_queue:
            return
        cur = (self._current_entry_idx, self._current_track_index)
        if cur in self._play_queue:
            pos = self._play_queue.index(cur)
            prv = self._play_queue[(pos - 1) % len(self._play_queue)]
        else:
            prv = self._play_queue[0]
        self.play_entry(prv[0], prv[1])

    def load_demo(self) -> None:
        snap = self.engine.load_demo()
        if "error" in snap:
            QMessageBox.warning(self, "Demo Error", str(snap["error"]))
            return
        self._current_entry_idx = -1
        self._current_track_index = 0
        self._config.pop("lastTrackPath", None)
        self._config["lastTrackIndex"] = 0
        self.piano_roll.clear_history()
        self._sync_snapshot(snap)

    def toggle_play(self) -> None:
        playing = self.engine.toggle_play()
        self.play_btn.setText("⏸" if playing else "▶")

    def _seek_relative(self, delta_ms: int) -> None:
        if self._duration_ms <= 0:
            return
        cur = int(self.seek_slider.value() / 1000.0 * self._duration_ms)
        target = max(0, min(self._duration_ms, cur + delta_ms))
        self.engine.seek_ms(target)

    def _on_seek_committed(self, slider_val: int) -> None:
        if self._duration_ms <= 0:
            return
        target_ms = int(slider_val / 1000.0 * self._duration_ms)
        self.engine.seek_ms(target_ms)
        self.pos_lbl.setText(_fmt_ms_zero(target_ms))

    def _on_volume_changed(self, val: int) -> None:
        self.engine.set_master_volume(val / 100.0)
        self.vol_val_lbl.setText(f"{val}%")
        self._config["volume"] = val / 100.0

    def _on_loop_toggled(self, infinite: bool) -> None:
        self._infinite_loop = bool(infinite)
        self._config["infiniteLoop"] = self._infinite_loop
        self.engine.set_loop_mode(self._infinite_loop)
        self._update_loop_btn_text()

    def _update_loop_btn_text(self) -> None:
        inf = self.loop_btn.isChecked()
        if self._ja:
            self.loop_btn.setText("∞ 無限ループ" if inf else "↻ 有限ループ")
        else:
            self.loop_btn.setText("∞ Infinite" if inf else "↻ Finite")

    # ------------------------------------------------------------------ Voice M/S, DSP/EQ & Settings

    def _on_voice_mute(self, idx: int) -> None:
        self.engine.toggle_voice_mute(idx)
        self._sync_snapshot(self.engine.snapshot())

    def _on_voice_solo(self, idx: int) -> None:
        self.engine.toggle_voice_solo(idx)
        self._sync_snapshot(self.engine.snapshot())

    def _on_reset_mixer(self) -> None:
        self.engine.reset_mixer()
        self._sync_snapshot(self.engine.snapshot())

    def _on_tempo_changed(self, v: int) -> None:
        tempo = v / 100.0
        self.tempo_val_lbl.setText(f"{tempo:.2f}x")
        self.engine.set_tempo(tempo)

    def _on_pitch_changed(self, v: int) -> None:
        st = v / 10.0
        self.pitch_val_lbl.setText(f"{st:+.1f} st")
        self.engine.set_pitch(st)

    def _on_reset_tp(self) -> None:
        self.engine.reset_tempo_pitch()
        self.tempo_slider.setValue(100)
        self.pitch_slider.setValue(0)

    def _on_loop_count_changed(self, v: int) -> None:
        self.engine.set_loop_count(v)
        for spin in (self.loop_count_spin, self.settings_panel.loop_count_spin):
            if spin.value() != v:
                spin.blockSignals(True)
                spin.setValue(v)
                spin.blockSignals(False)

    def _on_fade_secs_changed(self, v: int) -> None:
        self.engine.set_fade_secs(v)
        for spin in (self.fade_secs_spin, self.settings_panel.fade_spin):
            if spin.value() != v:
                spin.blockSignals(True)
                spin.setValue(v)
                spin.blockSignals(False)

    def _on_default_length_changed(self, secs: int) -> None:
        self._default_length_secs = secs
        self.engine.set_default_length_secs(secs)
        self._config["defaultLengthSecs"] = secs

    def _on_decoder_settings_changed(self, ds: dict[str, Any]) -> None:
        self._decoder_settings = dict(ds)
        self.engine.set_decoder_settings(self._decoder_settings)
        self._config["decoderSettings"] = self._decoder_settings

    def _on_eq_preset(self, name: str) -> None:
        gains = EQ_PRESETS.get(name)
        if not gains:
            return
        for sl, g in zip(self.eq_sliders, gains):
            sl.blockSignals(True)
            sl.setValue(int(round(g * 10)))
            sl.blockSignals(False)
        self._on_eq_changed()

    def _on_eq_changed(self) -> None:
        self._eq_enabled = self.eq_enable_chk.isChecked()
        self._eq_gains = [sl.value() / 10.0 for sl in self.eq_sliders]
        for lbl, g in zip(self.eq_val_labels, self._eq_gains):
            lbl.setText(f"{g:+.0f}")
        self.engine.set_eq(self._eq_enabled, self._eq_gains)
        self._config["eqEnabled"] = self._eq_enabled
        self._config["eqGains"] = self._eq_gains

    def _pick_soundfont(self) -> None:
        path, _ = QFileDialog.getOpenFileName(
            self, "SoundFont (.sf2)", str(Path.home()), "SoundFont (*.sf2 *.sf3);;All (*.*)"
        )
        if not path:
            return
        res = self.engine.set_soundfont_file(path)
        if "error" in res:
            QMessageBox.warning(self, "SoundFont Error", str(res["error"]))
        else:
            self.settings_panel.set_soundfont_name(Path(path).name)
            self._config["soundfontPath"] = path

    def _pick_psf_bios(self) -> None:
        path, _ = QFileDialog.getOpenFileName(
            self, "PSF BIOS (hebios.bin)", str(Path.home()), "BIOS (*.bin);;All (*.*)"
        )
        if not path:
            return
        res = self.engine.set_psf_bios_file(path)
        if "error" in res:
            QMessageBox.warning(self, "BIOS Error", str(res["error"]))
        else:
            self.settings_panel.set_bios_name(Path(path).name)
            self._config["psfBiosPath"] = path

    def open_export_dialog(self) -> None:
        if not self._snapshot.get("loaded"):
            QMessageBox.information(
                self,
                "Formatune",
                "先に書き出したい曲を読み込んでください。" if self._ja else "Load a track before exporting.",
            )
            return
        dlg = ExportDialog(self.engine, self._snapshot, self._decoder_settings, ja=self._ja, parent=self)
        dlg.exec()

    # ------------------------------------------------------------------ Snapshot & 60fps Tick

    def _sync_snapshot(self, snap: dict[str, Any]) -> None:
        if not snap:
            return
        self._snapshot = snap
        meta = snap.get("metadata") or {}
        file_name = snap.get("fileName") or ""
        raw_song = (meta.get("song") or "").strip()
        track_idx = int(meta.get("trackIndex") or 0)
        track_cnt = int(meta.get("trackCount") or 1)
        if raw_song and raw_song != "Untitled":
            title = raw_song
        elif file_name:
            stem = Path(file_name).stem
            title = f"{stem} — Track {track_idx + 1}" if track_cnt > 1 else stem
        else:
            title = "Formatune"

        game = (meta.get("game") or "").strip()
        author = (meta.get("author") or "").strip()
        system = (meta.get("system") or "").strip()
        copyright_str = (meta.get("copyright") or "").strip()
        comment = (meta.get("comment") or "").strip()

        self.np_title.setText(title)
        fmt_text = (meta.get("format") or "").strip() or (format_badge(file_name) if file_name else "READY")
        badge = fmt_text if fmt_text != "UNKNOWN" else "READY"
        self.np_badge.setText(badge)
        self.settings_panel.set_active_format(badge)
        self.np_game.setText(game)
        self.np_game.setVisible(bool(game))

        parts = []
        if author:
            parts.append(f"{'作曲' if self._ja else 'Author'}: {author}")
        if system:
            parts.append(f"{'システム' if self._ja else 'System'}: {system}")
        if track_cnt > 1:
            parts.append(f"Track {track_idx + 1}/{track_cnt}")
        if file_name:
            parts.append(f"{'ファイル' if self._ja else 'File'}: {file_name}")
        self.np_meta.setText("  |  ".join(parts))

        extra_lines = [s for s in (copyright_str, comment) if s]
        self.np_comment.setText("\n".join(extra_lines))
        self.np_comment.setVisible(bool(extra_lines))

        self.transport_title.setText(f"{title} — {game}" if game else title)
        self.play_btn.setText("⏸" if snap.get("isPlaying") else "▶")

        self._duration_ms = int(snap.get("effectiveDurationMs") or 0)
        self.dur_lbl.setText(_fmt_ms_zero(self._duration_ms))

        cfg = snap.get("config") or {}
        is_inf = str(cfg.get("loopMode", "")).lower() == "infinite"
        self._infinite_loop = is_inf
        if self.loop_btn.isChecked() != is_inf:
            self.loop_btn.blockSignals(True)
            self.loop_btn.setChecked(is_inf)
            self.loop_btn.blockSignals(False)
            self._update_loop_btn_text()

    def _on_viz_tick(self) -> None:
        if self.engine.take_track_ended():
            self.play_next_track()
            return

        viz = self.engine.poll_viz()
        self.pos_lbl.setText(_fmt_ms_zero(viz.position_ms))
        if self._duration_ms > 0 and not self.seek_slider._dragging:
            ratio = max(0.0, min(1.0, viz.position_ms / self._duration_ms))
            self.seek_slider.blockSignals(True)
            self.seek_slider.setValue(int(ratio * 1000))
            self.seek_slider.blockSignals(False)

        if self.now_playing_dock.isVisible():
            self.master_scope.set_samples(viz.waveform)
            self.spectrum.set_bands(viz.spectrum)

        voices = self._snapshot.get("voices") or []
        if self.scopes_dock.isVisible():
            self.channel_scopes.update_scopes(viz, voices)
        if self.piano_dock.isVisible():
            self.piano_roll.update_notes(viz, voices)

    # ------------------------------------------------------------------ Drag & Drop

    def dragEnterEvent(self, event: QDragEnterEvent) -> None:  # noqa: N802
        if event.mimeData().hasUrls():
            event.acceptProposedAction()

    def dropEvent(self, event: QDropEvent) -> None:  # noqa: N802
        urls = event.mimeData().urls()
        if not urls:
            return
        paths = [Path(u.toLocalFile()) for u in urls if u.isLocalFile()]
        if not paths:
            return
        if len(paths) == 1 and paths[0].is_dir():
            self.load_folder(paths[0], auto_play=True)
            return
        files = [p for p in paths if p.is_file() and is_supported_audio(p)]
        if not files:
            files = [p for p in paths if p.is_file()]
        if files:
            self._library_root = files[0].parent
            self._library_entries = [self._build_entry(f, ".") for f in files]
            self._selected_folder_filter = "."
            self._current_entry_idx = -1
            self._current_track_index = 0
            self._rebuild_folder_tree()
            self._refresh_track_list()
            self._start_meta_scan()
            self.play_entry(0, 0)

    # ------------------------------------------------------------------ Persistence

    def _restore_last_track(self) -> None:
        raw_path = self._config.get("lastTrackPath")
        if not raw_path or not isinstance(raw_path, str):
            return
        target = Path(raw_path)
        if not target.is_file():
            return
        try:
            track_idx = max(0, int(self._config.get("lastTrackIndex", 0)))
        except (TypeError, ValueError):
            track_idx = 0
        norm_target = os.path.normcase(os.path.abspath(str(target)))

        matched_idx = -1
        for i, e in enumerate(self._library_entries):
            if os.path.normcase(os.path.abspath(str(e.path))) == norm_target:
                matched_idx = i
                break

        if matched_idx >= 0:
            entry = self._library_entries[matched_idx]
            if entry.rel_folder != self._selected_folder_filter:
                self._select_folder_in_tree(entry.rel_folder)
                self._refresh_track_list()
            self.play_entry(matched_idx, track_idx, auto_play=False, show_errors=False)
            return

        if not self._library_entries:
            self._library_root = target.parent
            self._library_entries = [self._build_entry(target, ".")]
            self._selected_folder_filter = "."
            self._rebuild_folder_tree()
            self._refresh_track_list()
            self._start_meta_scan()
            self.play_entry(0, track_idx, auto_play=False, show_errors=False)
            return

        snap = self.engine.load_file(target, track_idx)
        if "error" in snap:
            return
        if snap.get("isPlaying"):
            self.engine.toggle_play()
            snap = self.engine.snapshot()
        meta = snap.get("metadata") or {}
        self._current_entry_idx = -1
        self._current_track_index = int(meta.get("trackIndex", track_idx))
        self._sync_snapshot(snap)

    def _load_config(self) -> dict[str, Any]:
        p = _config_path()
        if p.is_file():
            try:
                return json.loads(p.read_text(encoding="utf-8"))
            except Exception:
                return {}
        return {}

    def _save_config(self) -> None:
        self._config["lang"] = "ja" if self._ja else "en"
        self._config["theme"] = self._theme_key
        self._config["infiniteLoop"] = bool(self._infinite_loop)
        if 0 <= self._current_entry_idx < len(self._library_entries):
            self._config["lastTrackPath"] = str(self._library_entries[self._current_entry_idx].path)
            self._config["lastTrackIndex"] = int(self._current_track_index)
        try:
            _config_path().write_text(
                json.dumps(self._config, ensure_ascii=False, indent=2), encoding="utf-8"
            )
        except Exception:
            pass
        settings = QSettings("Formatune", "FormatuneQt")
        settings.setValue("geometry", self.saveGeometry())
        settings.setValue("windowState_v4", self.saveState())

    def _restore_window_state(self) -> bool:
        settings = QSettings("Formatune", "FormatuneQt")
        geom = settings.value("geometry")
        state = settings.value("windowState_v4")
        if isinstance(geom, QByteArray) and not geom.isEmpty():
            self.restoreGeometry(geom)
        if isinstance(state, QByteArray) and not state.isEmpty():
            return bool(self.restoreState(state))
        return False

    def closeEvent(self, event) -> None:  # noqa: N802
        self._viz_timer.stop()
        if self._scan_worker is not None:
            self._scan_worker.cancel()
            self._scan_worker.wait(500)
        self._save_config()
        cleanup_clipboard_cache()
        self.engine.close()
        super().closeEvent(event)
