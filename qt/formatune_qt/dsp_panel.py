"""DSP & 10-Band Graphic EQ dock panel for Formatune Qt."""

from __future__ import annotations

from PySide6.QtCore import Qt, Signal
from PySide6.QtWidgets import (
    QCheckBox,
    QComboBox,
    QFormLayout,
    QGridLayout,
    QGroupBox,
    QHBoxLayout,
    QLabel,
    QPushButton,
    QScrollArea,
    QSlider,
    QSpinBox,
    QVBoxLayout,
    QWidget,
)

from .ffi import EQ_BAND_COUNT, EQ_FREQUENCIES_HZ

EQ_PRESETS: dict[str, list[float]] = {
    "Flat": [0.0] * EQ_BAND_COUNT,
    "Bass Boost": [5.5, 4.5, 3.0, 1.5, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0],
    "Treble": [0.0, 0.0, 0.0, 0.5, 1.0, 2.0, 3.5, 4.5, 5.0, 5.5],
    "V-Shape": [4.5, 3.5, 1.5, -1.0, -2.0, -1.5, 1.0, 2.5, 4.0, 4.5],
    "Chiptune Warm": [3.0, 2.5, 1.5, 1.0, 0.5, -0.5, -1.5, -2.5, -3.5, -4.0],
}


class DspEqPanel(QScrollArea):
    """Scrollable DSP (tempo/pitch/loop/fade/stereo/echo) and 10-Band EQ panel."""

    tempo_changed = Signal(float)
    pitch_changed = Signal(float)
    link_tempo_pitch_changed = Signal(bool)
    reset_tempo_pitch_requested = Signal()
    loop_count_changed = Signal(int)
    fade_secs_changed = Signal(int)
    stereo_depth_changed = Signal(float)
    echo_enabled_changed = Signal(bool)
    eq_changed = Signal(bool, list)

    def __init__(
        self,
        eq_enabled: bool,
        eq_gains: list[float],
        ja: bool = True,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self.setWidgetResizable(True)

        gains = list(eq_gains) if len(eq_gains) == EQ_BAND_COUNT else [0.0] * EQ_BAND_COUNT

        root = QWidget()
        lay = QVBoxLayout(root)
        lay.setContentsMargins(8, 8, 8, 8)
        lay.setSpacing(10)

        # Tempo & Pitch
        self.grp_tp = QGroupBox()
        tp_form = QFormLayout(self.grp_tp)
        self.tempo_slider = QSlider(Qt.Orientation.Horizontal)
        self.tempo_slider.setRange(50, 200)
        self.tempo_slider.setValue(100)
        self.tempo_val_lbl = QLabel("1.00x")
        self.tempo_slider.valueChanged.connect(self._on_tempo_slider)
        t_row = QHBoxLayout()
        t_row.addWidget(self.tempo_slider, 1)
        t_row.addWidget(self.tempo_val_lbl)
        self.lbl_tempo = QLabel()
        tp_form.addRow(self.lbl_tempo, t_row)

        self.pitch_slider = QSlider(Qt.Orientation.Horizontal)
        self.pitch_slider.setRange(-120, 120)
        self.pitch_slider.setValue(0)
        self.pitch_val_lbl = QLabel("0.0 st")
        self.pitch_slider.valueChanged.connect(self._on_pitch_slider)
        p_row = QHBoxLayout()
        p_row.addWidget(self.pitch_slider, 1)
        p_row.addWidget(self.pitch_val_lbl)
        self.lbl_pitch = QLabel()
        tp_form.addRow(self.lbl_pitch, p_row)

        opt_row = QHBoxLayout()
        self.link_tp_chk = QCheckBox()
        self.link_tp_chk.toggled.connect(self.link_tempo_pitch_changed.emit)
        opt_row.addWidget(self.link_tp_chk)
        self.reset_tp_btn = QPushButton()
        self.reset_tp_btn.clicked.connect(self._on_reset_tp)
        opt_row.addWidget(self.reset_tp_btn)
        tp_form.addRow("", opt_row)
        lay.addWidget(self.grp_tp)

        # Loop & Effects
        self.grp_dsp = QGroupBox()
        dsp_form = QFormLayout(self.grp_dsp)
        self.loop_count_spin = QSpinBox()
        self.loop_count_spin.setRange(1, 10)
        self.loop_count_spin.setValue(2)
        self.loop_count_spin.valueChanged.connect(self.loop_count_changed.emit)
        self.lbl_loop_count = QLabel()
        dsp_form.addRow(self.lbl_loop_count, self.loop_count_spin)

        self.fade_secs_spin = QSpinBox()
        self.fade_secs_spin.setRange(0, 30)
        self.fade_secs_spin.setValue(8)
        self.fade_secs_spin.setSuffix(" s")
        self.fade_secs_spin.valueChanged.connect(self.fade_secs_changed.emit)
        self.lbl_fade_secs = QLabel()
        dsp_form.addRow(self.lbl_fade_secs, self.fade_secs_spin)

        self.stereo_slider = QSlider(Qt.Orientation.Horizontal)
        self.stereo_slider.setRange(0, 100)
        self.stereo_slider.setValue(20)
        self.stereo_slider.valueChanged.connect(lambda v: self.stereo_depth_changed.emit(v / 100.0))
        self.lbl_stereo = QLabel()
        dsp_form.addRow(self.lbl_stereo, self.stereo_slider)

        self.echo_chk = QCheckBox()
        self.echo_chk.setChecked(True)
        self.echo_chk.toggled.connect(self.echo_enabled_changed.emit)
        dsp_form.addRow("", self.echo_chk)
        lay.addWidget(self.grp_dsp)

        # 10-Band Graphic EQ
        self.grp_eq = QGroupBox()
        eq_lay = QVBoxLayout(self.grp_eq)
        eq_top = QHBoxLayout()
        self.eq_enable_chk = QCheckBox()
        self.eq_enable_chk.setChecked(eq_enabled)
        self.eq_enable_chk.toggled.connect(self._emit_eq)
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
            val_lbl = QLabel(f"{gains[i]:+.0f}")
            val_lbl.setAlignment(Qt.AlignmentFlag.AlignCenter)
            val_lbl.setObjectName("MutedLabel")
            bands_grid.addWidget(val_lbl, 0, i)
            self.eq_val_labels.append(val_lbl)

            sl = QSlider(Qt.Orientation.Vertical)
            sl.setRange(-120, 120)
            sl.setValue(int(round(gains[i] * 10)))
            sl.setMinimumHeight(120)
            sl.valueChanged.connect(self._emit_eq)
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

        self.setWidget(root)
        self.apply_language(ja)

    def _on_tempo_slider(self, v: int) -> None:
        tempo = v / 100.0
        self.tempo_val_lbl.setText(f"{tempo:.2f}x")
        self.tempo_changed.emit(tempo)

    def _on_pitch_slider(self, v: int) -> None:
        st = v / 10.0
        self.pitch_val_lbl.setText(f"{st:+.1f} st")
        self.pitch_changed.emit(st)

    def _on_reset_tp(self) -> None:
        self.reset_tempo_pitch_requested.emit()
        self.tempo_slider.setValue(100)
        self.pitch_slider.setValue(0)

    def _on_eq_preset(self, name: str) -> None:
        gains = EQ_PRESETS.get(name)
        if not gains:
            return
        for sl, g in zip(self.eq_sliders, gains):
            sl.blockSignals(True)
            sl.setValue(int(round(g * 10)))
            sl.blockSignals(False)
        self._emit_eq()

    def _emit_eq(self) -> None:
        enabled = self.eq_enable_chk.isChecked()
        gains = [sl.value() / 10.0 for sl in self.eq_sliders]
        for lbl, g in zip(self.eq_val_labels, gains):
            lbl.setText(f"{g:+.0f}")
        self.eq_changed.emit(enabled, gains)

    def sync_loop_count(self, v: int) -> None:
        if self.loop_count_spin.value() != v:
            self.loop_count_spin.blockSignals(True)
            self.loop_count_spin.setValue(v)
            self.loop_count_spin.blockSignals(False)

    def sync_fade_secs(self, v: int) -> None:
        if self.fade_secs_spin.value() != v:
            self.fade_secs_spin.blockSignals(True)
            self.fade_secs_spin.setValue(v)
            self.fade_secs_spin.blockSignals(False)

    def apply_language(self, ja: bool) -> None:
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
