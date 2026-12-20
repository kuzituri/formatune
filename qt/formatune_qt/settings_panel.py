"""Comprehensive Settings panel for Formatune Qt covering all formatune-core options."""

from __future__ import annotations

from pathlib import Path
from typing import Any

from PySide6.QtCore import Qt, Signal
from PySide6.QtWidgets import (
    QCheckBox,
    QComboBox,
    QFormLayout,
    QGroupBox,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QPushButton,
    QScrollArea,
    QSlider,
    QSpinBox,
    QTabWidget,
    QVBoxLayout,
    QWidget,
)

from .themes import THEMES

PLUGIN_VOLUME_SPECS: list[tuple[str, str]] = [
    ("gmeVolume", "libgme (SPC / NSF / GBS / VGM / HES)"),
    ("psfVolume", "PSF / PSF2 (PlayStation 1 / 2)"),
    ("gsfVolume", "viogsf (Game Boy Advance GSF)"),
    ("twosfVolume", "vio2sf (Nintendo DS 2SF)"),
    ("usfVolume", "lazyusf2 (Nintendo 64 USF)"),
    ("ftmVolume", "FamiTracker (FTM / 0CC / DNM)"),
    ("vgmstreamVolume", "vgmstream (BRSTM / ADX / HCA / FSB)"),
    ("xmpVolume", "libxmp (MOD / XM / IT / S3M)"),
    ("openmptVolume", "libopenmpt (MPTM / Tracker)"),
    ("midiVolume", "RustySynth (MIDI / SoundFont)"),
    ("ffmpegVolume", "FFmpeg (MP3 / FLAC / OGG / M4A / WAV)"),
]

DEFAULT_FORMAT_KEYS: list[str] = [
    "SPC", "NSF", "GBS", "VGM", "PSF", "PSF2", "2SF", "GSF", "USF",
    "FTM", "MID", "MOD", "XM", "IT", "S3M", "MP3", "FLAC", "OGG", "WAV",
]


def default_decoder_settings() -> dict[str, Any]:
    return {
        "gmeAccuracy": True,
        "gmeEchoEnabled": True,
        "psfPreferHle": False,
        "psfReverbEnabled": True,
        "xmpInterp": 2,
        "xmpDspLowpass": True,
        "xmpStereoMix": 70,
        "vgmstreamIgnoreLoop": False,
        "vgmstreamForceLoop": False,
        "gsfInterpolation": True,
        "gsfDeclicking": True,
        "gsfFiltering": 0.5,
        "twosfInterp": 2,
        "usfHleAudio": True,
        "gmeVolume": 1.0,
        "vgmstreamVolume": 1.0,
        "xmpVolume": 1.0,
        "openmptVolume": 1.0,
        "ftmVolume": 1.0,
        "gsfVolume": 1.0,
        "twosfVolume": 1.0,
        "usfVolume": 1.0,
        "psfVolume": 1.0,
        "midiVolume": 1.0,
        "ffmpegVolume": 1.0,
        "formatVolumes": {},
    }


class SettingsPanel(QWidget):
    """Tabbed Settings panel exposing all Formatune appearance, playback, decoder, and volume settings."""

    decoder_settings_changed = Signal(dict)
    default_length_changed = Signal(int)
    loop_count_changed = Signal(int)
    fade_secs_changed = Signal(int)
    theme_changed = Signal(str)
    language_changed = Signal(bool)  # True = ja
    layout_preset_requested = Signal(str)
    pick_soundfont_requested = Signal()
    pick_psf_bios_requested = Signal()

    def __init__(
        self,
        decoder_settings: dict[str, Any],
        theme_key: str,
        ja: bool,
        default_length_secs: int = 150,
        soundfont_name: str = "-",
        bios_name: str = "-",
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self._ja = ja
        self._ds: dict[str, Any] = {**default_decoder_settings(), **decoder_settings}
        if not isinstance(self._ds.get("formatVolumes"), dict):
            self._ds["formatVolumes"] = {}
        self._active_format = ""

        root = QVBoxLayout(self)
        root.setContentsMargins(4, 4, 4, 4)
        root.setSpacing(4)

        self.tabs = QTabWidget(self)
        root.addWidget(self.tabs, 1)

        self._build_general_tab(theme_key, default_length_secs, soundfont_name, bios_name)
        self._build_decoders_tab()
        self._build_plugin_volumes_tab()
        self._build_format_volumes_tab()

        self.apply_language(ja)

    def _wrap_scroll(self, content: QWidget) -> QScrollArea:
        sc = QScrollArea()
        sc.setWidgetResizable(True)
        sc.setWidget(content)
        return sc

    # ------------------------------------------------------------------ Tab 1: General & Assets

    def _build_general_tab(
        self,
        theme_key: str,
        default_length_secs: int,
        soundfont_name: str,
        bios_name: str,
    ) -> None:
        w = QWidget()
        lay = QVBoxLayout(w)
        lay.setContentsMargins(8, 8, 8, 8)
        lay.setSpacing(10)

        # Appearance & Language
        self.grp_ui = QGroupBox()
        ui_form = QFormLayout(self.grp_ui)

        self.theme_combo = QComboBox()
        for k, pal in THEMES.items():
            self.theme_combo.addItem(pal.label, k)
        idx = self.theme_combo.findData(theme_key)
        if idx >= 0:
            self.theme_combo.setCurrentIndex(idx)
        self.theme_combo.currentIndexChanged.connect(
            lambda i: self.theme_changed.emit(str(self.theme_combo.itemData(i)))
        )
        self.lbl_theme = QLabel()
        ui_form.addRow(self.lbl_theme, self.theme_combo)

        self.lang_combo = QComboBox()
        self.lang_combo.addItem("日本語", True)
        self.lang_combo.addItem("English", False)
        self.lang_combo.setCurrentIndex(0 if self._ja else 1)
        self.lang_combo.currentIndexChanged.connect(
            lambda i: self.language_changed.emit(bool(self.lang_combo.itemData(i)))
        )
        self.lbl_lang = QLabel()
        ui_form.addRow(self.lbl_lang, self.lang_combo)

        layout_row = QHBoxLayout()
        for preset_key, label in (("standard", "Standard"), ("visualizer", "Visualizer"), ("compact", "Compact")):
            btn = QPushButton(label)
            btn.clicked.connect(lambda _c, pk=preset_key: self.layout_preset_requested.emit(pk))
            layout_row.addWidget(btn)
        self.lbl_layout = QLabel()
        ui_form.addRow(self.lbl_layout, layout_row)
        lay.addWidget(self.grp_ui)

        # External Assets
        self.grp_assets = QGroupBox()
        a_form = QFormLayout(self.grp_assets)

        sf_row = QHBoxLayout()
        self.sf_lbl = QLabel(soundfont_name or "-")
        self.sf_lbl.setObjectName("MutedLabel")
        self.sf_lbl.setWordWrap(True)
        self.sf_btn = QPushButton()
        self.sf_btn.clicked.connect(self.pick_soundfont_requested.emit)
        sf_row.addWidget(self.sf_lbl, 1)
        sf_row.addWidget(self.sf_btn)
        a_form.addRow("SoundFont (.sf2)", sf_row)

        bios_row = QHBoxLayout()
        self.bios_lbl = QLabel(bios_name or "-")
        self.bios_lbl.setObjectName("MutedLabel")
        self.bios_lbl.setWordWrap(True)
        self.bios_btn = QPushButton()
        self.bios_btn.clicked.connect(self.pick_psf_bios_requested.emit)
        bios_row.addWidget(self.bios_lbl, 1)
        bios_row.addWidget(self.bios_btn)
        a_form.addRow("PSF BIOS (hebios.bin)", bios_row)
        lay.addWidget(self.grp_assets)

        # Playback defaults
        self.grp_pb = QGroupBox()
        pb_form = QFormLayout(self.grp_pb)
        self.default_len_spin = QSpinBox()
        self.default_len_spin.setRange(10, 600)
        self.default_len_spin.setValue(int(default_length_secs))
        self.default_len_spin.setSuffix(" s")
        self.default_len_spin.valueChanged.connect(self.default_length_changed.emit)
        self.lbl_default_len = QLabel()
        pb_form.addRow(self.lbl_default_len, self.default_len_spin)

        self.loop_count_spin = QSpinBox()
        self.loop_count_spin.setRange(1, 10)
        self.loop_count_spin.setValue(2)
        self.loop_count_spin.valueChanged.connect(self.loop_count_changed.emit)
        self.lbl_loop_cnt = QLabel()
        pb_form.addRow(self.lbl_loop_cnt, self.loop_count_spin)

        self.fade_spin = QSpinBox()
        self.fade_spin.setRange(0, 30)
        self.fade_spin.setValue(8)
        self.fade_spin.setSuffix(" s")
        self.fade_spin.valueChanged.connect(self.fade_secs_changed.emit)
        self.lbl_fade = QLabel()
        pb_form.addRow(self.lbl_fade, self.fade_spin)
        lay.addWidget(self.grp_pb)

        lay.addStretch(1)
        self.tabs.addTab(self._wrap_scroll(w), "")

    # ------------------------------------------------------------------ Tab 2: Decoders

    def _build_decoders_tab(self) -> None:
        w = QWidget()
        lay = QVBoxLayout(w)
        lay.setContentsMargins(8, 8, 8, 8)
        lay.setSpacing(8)

        # GME
        self.grp_gme = QGroupBox("libgme (SPC / NSF / GBS / VGM)")
        gme_f = QFormLayout(self.grp_gme)
        self.gme_acc_chk = QCheckBox()
        self.gme_acc_chk.setChecked(bool(self._ds.get("gmeAccuracy", True)))
        self.gme_acc_chk.toggled.connect(self._emit_decoder_settings)
        gme_f.addRow(self.gme_acc_chk)
        self.gme_echo_chk = QCheckBox()
        self.gme_echo_chk.setChecked(bool(self._ds.get("gmeEchoEnabled", True)))
        self.gme_echo_chk.toggled.connect(self._emit_decoder_settings)
        gme_f.addRow(self.gme_echo_chk)
        lay.addWidget(self.grp_gme)

        # PSF / PSF2
        self.grp_psf = QGroupBox("PSF / PSF2 (PlayStation)")
        psf_f = QFormLayout(self.grp_psf)
        self.psf_hle_chk = QCheckBox()
        self.psf_hle_chk.setChecked(bool(self._ds.get("psfPreferHle", False)))
        self.psf_hle_chk.toggled.connect(self._emit_decoder_settings)
        psf_f.addRow(self.psf_hle_chk)
        self.psf_rev_chk = QCheckBox()
        self.psf_rev_chk.setChecked(bool(self._ds.get("psfReverbEnabled", True)))
        self.psf_rev_chk.toggled.connect(self._emit_decoder_settings)
        psf_f.addRow(self.psf_rev_chk)
        lay.addWidget(self.grp_psf)

        # viogsf (GBA)
        self.grp_gsf = QGroupBox("viogsf (GBA GSF)")
        gsf_f = QFormLayout(self.grp_gsf)
        self.gsf_interp_chk = QCheckBox()
        self.gsf_interp_chk.setChecked(bool(self._ds.get("gsfInterpolation", True)))
        self.gsf_interp_chk.toggled.connect(self._emit_decoder_settings)
        gsf_f.addRow(self.gsf_interp_chk)
        self.gsf_declick_chk = QCheckBox()
        self.gsf_declick_chk.setChecked(bool(self._ds.get("gsfDeclicking", True)))
        self.gsf_declick_chk.toggled.connect(self._emit_decoder_settings)
        gsf_f.addRow(self.gsf_declick_chk)
        gsf_row = QHBoxLayout()
        self.gsf_lpf_slider = QSlider(Qt.Orientation.Horizontal)
        self.gsf_lpf_slider.setRange(0, 100)
        self.gsf_lpf_slider.setValue(int(round(float(self._ds.get("gsfFiltering", 0.5)) * 100)))
        self.gsf_lpf_lbl = QLabel(f"{self.gsf_lpf_slider.value()}%")
        self.gsf_lpf_slider.valueChanged.connect(self._on_gsf_lpf_changed)
        gsf_row.addWidget(self.gsf_lpf_slider, 1)
        gsf_row.addWidget(self.gsf_lpf_lbl)
        self.lbl_gsf_lpf = QLabel()
        gsf_f.addRow(self.lbl_gsf_lpf, gsf_row)
        lay.addWidget(self.grp_gsf)

        # vio2sf (NDS) & lazyusf2 (N64)
        self.grp_ds_n64 = QGroupBox("vio2sf (NDS) / lazyusf2 (N64)")
        dn_f = QFormLayout(self.grp_ds_n64)
        self.twosf_interp_combo = QComboBox()
        self.twosf_interp_combo.addItems(["None (0)", "Linear (1)", "Cosine (2)"])
        self.twosf_interp_combo.setCurrentIndex(max(0, min(2, int(self._ds.get("twosfInterp", 2)))))
        self.twosf_interp_combo.currentIndexChanged.connect(self._emit_decoder_settings)
        self.lbl_2sf_interp = QLabel()
        dn_f.addRow(self.lbl_2sf_interp, self.twosf_interp_combo)
        self.usf_hle_chk = QCheckBox()
        self.usf_hle_chk.setChecked(bool(self._ds.get("usfHleAudio", True)))
        self.usf_hle_chk.toggled.connect(self._emit_decoder_settings)
        dn_f.addRow(self.usf_hle_chk)
        lay.addWidget(self.grp_ds_n64)

        # libxmp (Tracker)
        self.grp_xmp = QGroupBox("libxmp (MOD / XM / IT / S3M)")
        xmp_f = QFormLayout(self.grp_xmp)
        self.xmp_interp_combo = QComboBox()
        self.xmp_interp_combo.addItems(["Nearest (0)", "Linear (1)", "Cubic Spline (2)"])
        self.xmp_interp_combo.setCurrentIndex(max(0, min(2, int(self._ds.get("xmpInterp", 2)))))
        self.xmp_interp_combo.currentIndexChanged.connect(self._emit_decoder_settings)
        self.lbl_xmp_interp = QLabel()
        xmp_f.addRow(self.lbl_xmp_interp, self.xmp_interp_combo)
        self.xmp_lpf_chk = QCheckBox()
        self.xmp_lpf_chk.setChecked(bool(self._ds.get("xmpDspLowpass", True)))
        self.xmp_lpf_chk.toggled.connect(self._emit_decoder_settings)
        xmp_f.addRow(self.xmp_lpf_chk)
        xmp_mix_row = QHBoxLayout()
        self.xmp_mix_slider = QSlider(Qt.Orientation.Horizontal)
        self.xmp_mix_slider.setRange(0, 100)
        self.xmp_mix_slider.setValue(int(self._ds.get("xmpStereoMix", 70)))
        self.xmp_mix_lbl = QLabel(f"{self.xmp_mix_slider.value()}%")
        self.xmp_mix_slider.valueChanged.connect(self._on_xmp_mix_changed)
        xmp_mix_row.addWidget(self.xmp_mix_slider, 1)
        xmp_mix_row.addWidget(self.xmp_mix_lbl)
        self.lbl_xmp_mix = QLabel()
        xmp_f.addRow(self.lbl_xmp_mix, xmp_mix_row)
        lay.addWidget(self.grp_xmp)

        # vgmstream
        self.grp_vgm = QGroupBox("vgmstream (BRSTM / ADX / HCA / FSB)")
        vgm_f = QFormLayout(self.grp_vgm)
        self.vgm_ignore_chk = QCheckBox()
        self.vgm_ignore_chk.setChecked(bool(self._ds.get("vgmstreamIgnoreLoop", False)))
        self.vgm_ignore_chk.toggled.connect(self._emit_decoder_settings)
        vgm_f.addRow(self.vgm_ignore_chk)
        self.vgm_force_chk = QCheckBox()
        self.vgm_force_chk.setChecked(bool(self._ds.get("vgmstreamForceLoop", False)))
        self.vgm_force_chk.toggled.connect(self._emit_decoder_settings)
        vgm_f.addRow(self.vgm_force_chk)
        lay.addWidget(self.grp_vgm)

        lay.addStretch(1)
        self.tabs.addTab(self._wrap_scroll(w), "")

    # ------------------------------------------------------------------ Tab 3: Plugin Volumes

    def _build_plugin_volumes_tab(self) -> None:
        w = QWidget()
        lay = QVBoxLayout(w)
        lay.setContentsMargins(8, 8, 8, 8)
        lay.setSpacing(6)

        self.btn_reset_pvol = QPushButton()
        self.btn_reset_pvol.clicked.connect(self._reset_plugin_volumes)
        lay.addWidget(self.btn_reset_pvol)

        form = QFormLayout()
        form.setSpacing(6)
        self._plugin_vol_sliders: dict[str, tuple[QSlider, QLabel]] = {}
        for key, title in PLUGIN_VOLUME_SPECS:
            val_pct = int(round(float(self._ds.get(key, 1.0)) * 100))
            row = QHBoxLayout()
            sl = QSlider(Qt.Orientation.Horizontal)
            sl.setRange(0, 200)
            sl.setValue(val_pct)
            lbl = QLabel(f"{val_pct}%")
            lbl.setMinimumWidth(42)
            lbl.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
            sl.valueChanged.connect(lambda v, k=key, l=lbl: self._on_plugin_vol_changed(k, v, l))
            row.addWidget(sl, 1)
            row.addWidget(lbl)
            form.addRow(title, row)
            self._plugin_vol_sliders[key] = (sl, lbl)

        lay.addLayout(form)
        lay.addStretch(1)
        self.tabs.addTab(self._wrap_scroll(w), "")

    # ------------------------------------------------------------------ Tab 4: Format Volumes

    def _build_format_volumes_tab(self) -> None:
        w = QWidget()
        lay = QVBoxLayout(w)
        lay.setContentsMargins(8, 8, 8, 8)
        lay.setSpacing(8)

        # Add custom extension + Reset all
        top_row = QHBoxLayout()
        self.fmt_add_edit = QLineEdit()
        self.fmt_add_edit.setPlaceholderText("SPC, NSF, MP3...")
        top_row.addWidget(self.fmt_add_edit, 1)
        self.fmt_add_btn = QPushButton()
        self.fmt_add_btn.clicked.connect(self._on_add_custom_format)
        top_row.addWidget(self.fmt_add_btn)
        self.fmt_reset_btn = QPushButton()
        self.fmt_reset_btn.clicked.connect(self._reset_format_volumes)
        top_row.addWidget(self.fmt_reset_btn)
        lay.addLayout(top_row)

        self._fmt_form = QFormLayout()
        self._fmt_form.setSpacing(6)
        self._fmt_sliders: dict[str, tuple[QSlider, QLabel]] = {}
        lay.addLayout(self._fmt_form)
        lay.addStretch(1)

        self._rebuild_format_volume_rows()
        self.tabs.addTab(self._wrap_scroll(w), "")

    def _rebuild_format_volume_rows(self) -> None:
        while self._fmt_form.rowCount() > 0:
            self._fmt_form.removeRow(0)
        self._fmt_sliders.clear()

        fvols: dict[str, float] = self._ds.get("formatVolumes") or {}
        keys = list(DEFAULT_FORMAT_KEYS)
        for k in sorted(fvols.keys()):
            ku = k.upper()
            if ku not in keys:
                keys.insert(0, ku)
        if self._active_format and self._active_format not in keys:
            keys.insert(0, self._active_format)

        for fmt in keys:
            pct = int(round(float(fvols.get(fmt, 1.0)) * 100))
            row = QHBoxLayout()
            sl = QSlider(Qt.Orientation.Horizontal)
            sl.setRange(0, 200)
            sl.setValue(pct)
            lbl = QLabel(f"{pct}%")
            lbl.setMinimumWidth(42)
            lbl.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
            sl.valueChanged.connect(lambda v, f=fmt, l=lbl: self._on_format_vol_changed(f, v, l))
            row.addWidget(sl, 1)
            row.addWidget(lbl)
            tag = f"★ {fmt}" if fmt == self._active_format else fmt
            self._fmt_form.addRow(tag, row)
            self._fmt_sliders[fmt] = (sl, lbl)

    # ------------------------------------------------------------------ Handlers & Sync

    def set_active_format(self, fmt: str) -> None:
        clean = fmt.strip().upper()
        if clean and clean != "READY" and clean != self._active_format:
            self._active_format = clean
            self._rebuild_format_volume_rows()

    def set_soundfont_name(self, name: str) -> None:
        self.sf_lbl.setText(name or "-")

    def set_bios_name(self, name: str) -> None:
        self.bios_lbl.setText(name or "-")

    def sync_theme_key(self, key: str) -> None:
        idx = self.theme_combo.findData(key)
        if idx >= 0 and self.theme_combo.currentIndex() != idx:
            self.theme_combo.blockSignals(True)
            self.theme_combo.setCurrentIndex(idx)
            self.theme_combo.blockSignals(False)

    def _on_gsf_lpf_changed(self, v: int) -> None:
        self.gsf_lpf_lbl.setText(f"{v}%")
        self._emit_decoder_settings()

    def _on_xmp_mix_changed(self, v: int) -> None:
        self.xmp_mix_lbl.setText(f"{v}%")
        self._emit_decoder_settings()

    def _on_plugin_vol_changed(self, key: str, v: int, lbl: QLabel) -> None:
        lbl.setText(f"{v}%")
        self._ds[key] = round(v / 100.0, 3)
        self.decoder_settings_changed.emit(dict(self._ds))

    def _reset_plugin_volumes(self) -> None:
        for key, (sl, lbl) in self._plugin_vol_sliders.items():
            sl.blockSignals(True)
            sl.setValue(100)
            sl.blockSignals(False)
            lbl.setText("100%")
            self._ds[key] = 1.0
        self.decoder_settings_changed.emit(dict(self._ds))

    def _on_format_vol_changed(self, fmt: str, v: int, lbl: QLabel) -> None:
        lbl.setText(f"{v}%")
        fvols = dict(self._ds.get("formatVolumes") or {})
        if v == 100:
            fvols.pop(fmt, None)
        else:
            fvols[fmt] = round(v / 100.0, 3)
        self._ds["formatVolumes"] = fvols
        self.decoder_settings_changed.emit(dict(self._ds))

    def _on_add_custom_format(self) -> None:
        ext = self.fmt_add_edit.text().strip().lstrip(".").upper()
        if not ext:
            return
        fvols = dict(self._ds.get("formatVolumes") or {})
        fvols.setdefault(ext, 1.0)
        self._ds["formatVolumes"] = fvols
        self.fmt_add_edit.clear()
        self._rebuild_format_volume_rows()

    def _reset_format_volumes(self) -> None:
        self._ds["formatVolumes"] = {}
        self._rebuild_format_volume_rows()
        self.decoder_settings_changed.emit(dict(self._ds))

    def _emit_decoder_settings(self) -> None:
        self._ds["gmeAccuracy"] = self.gme_acc_chk.isChecked()
        self._ds["gmeEchoEnabled"] = self.gme_echo_chk.isChecked()
        self._ds["psfPreferHle"] = self.psf_hle_chk.isChecked()
        self._ds["psfReverbEnabled"] = self.psf_rev_chk.isChecked()
        self._ds["gsfInterpolation"] = self.gsf_interp_chk.isChecked()
        self._ds["gsfDeclicking"] = self.gsf_declick_chk.isChecked()
        self._ds["gsfFiltering"] = round(self.gsf_lpf_slider.value() / 100.0, 3)
        self._ds["twosfInterp"] = int(self.twosf_interp_combo.currentIndex())
        self._ds["usfHleAudio"] = self.usf_hle_chk.isChecked()
        self._ds["xmpInterp"] = int(self.xmp_interp_combo.currentIndex())
        self._ds["xmpDspLowpass"] = self.xmp_lpf_chk.isChecked()
        self._ds["xmpStereoMix"] = int(self.xmp_mix_slider.value())
        self._ds["vgmstreamIgnoreLoop"] = self.vgm_ignore_chk.isChecked()
        self._ds["vgmstreamForceLoop"] = self.vgm_force_chk.isChecked()
        self.decoder_settings_changed.emit(dict(self._ds))

    def get_decoder_settings(self) -> dict[str, Any]:
        return dict(self._ds)

    def apply_language(self, ja: bool) -> None:
        self._ja = ja
        self.lang_combo.blockSignals(True)
        self.lang_combo.setCurrentIndex(0 if ja else 1)
        self.lang_combo.blockSignals(False)

        self.tabs.setTabText(0, "一般" if ja else "General")
        self.tabs.setTabText(1, "デコーダー" if ja else "Decoders")
        self.tabs.setTabText(2, "プラグイン音量" if ja else "Plugin Vol")
        self.tabs.setTabText(3, "形式別音量" if ja else "Format Vol")

        self.grp_ui.setTitle("外観・言語・レイアウト" if ja else "Appearance, Language & Layout")
        self.lbl_theme.setText("テーマ" if ja else "Theme")
        self.lbl_lang.setText("言語 / Language" if ja else "Language")
        self.lbl_layout.setText("レイアウト" if ja else "Layout")

        self.grp_assets.setTitle("外部音源 / BIOS" if ja else "External Assets / BIOS")
        self.sf_btn.setText("選択..." if ja else "Browse...")
        self.bios_btn.setText("選択..." if ja else "Browse...")

        self.grp_pb.setTitle("再生の既定値" if ja else "Playback Defaults")
        self.lbl_default_len.setText("既定の再生時間" if ja else "Default Length")
        self.lbl_loop_cnt.setText("ループ回数" if ja else "Loop Count")
        self.lbl_fade.setText("フェードアウト秒数" if ja else "Fade-Out Secs")

        self.gme_acc_chk.setText("高精度シンセシス (SPC700 / NES 等)" if ja else "High-Accuracy Synthesis")
        self.gme_echo_chk.setText("SPC700 ハードウェアエコー" if ja else "SPC700 Hardware Echo")
        self.psf_hle_chk.setText("内蔵 HLE BIOS (sexypsf) を優先" if ja else "Prefer Built-in HLE BIOS")
        self.psf_rev_chk.setText("SPU ハードウェアリバーブ" if ja else "SPU Hardware Reverb")
        self.gsf_interp_chk.setText("DirectSound FIFO 補間フィルタ" if ja else "DirectSound FIFO Interpolation")
        self.gsf_declick_chk.setText("GB APU デクリック (ポップノイズ低減)" if ja else "GB APU Declicking")
        self.lbl_gsf_lpf.setText("ローパスフィルタ強度" if ja else "Low-Pass Filter")
        self.lbl_2sf_interp.setText("2SF 補間方式" if ja else "2SF Interpolation")
        self.usf_hle_chk.setText("高速 HLE RSP オーディオ (OFF で高精度 LLE)" if ja else "Fast HLE RSP Audio (OFF = LLE)")
        self.lbl_xmp_interp.setText("補間方式" if ja else "Interpolation")
        self.xmp_lpf_chk.setText("Amiga / DSP ローパスフィルタ" if ja else "Amiga / DSP Low-Pass Filter")
        self.lbl_xmp_mix.setText("ステレオ分離度" if ja else "Stereo Separation")
        self.vgm_ignore_chk.setText("埋め込みループ点を無視 (1回再生)" if ja else "Ignore Embedded Loop Points")
        self.vgm_force_chk.setText("ループ点がない曲も強制ループ" if ja else "Force Loop Non-Looping Streams")

        self.btn_reset_pvol.setText("プラグイン音量をすべて 100% にリセット" if ja else "Reset All Plugin Volumes to 100%")
        self.fmt_add_btn.setText("追加" if ja else "Add")
        self.fmt_reset_btn.setText("すべてリセット" if ja else "Reset All")
