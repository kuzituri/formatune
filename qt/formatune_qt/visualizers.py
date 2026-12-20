"""60fps QPainter audio visualizers for Formatune Qt."""

from __future__ import annotations

from collections import deque
from typing import Callable

from PySide6.QtCore import QPointF, QRectF, Qt, Signal
from PySide6.QtGui import QColor, QFont, QLinearGradient, QPainter, QPainterPath, QPen
from PySide6.QtWidgets import (
    QFrame,
    QGridLayout,
    QHBoxLayout,
    QLabel,
    QPushButton,
    QScrollArea,
    QVBoxLayout,
    QWidget,
)

from .ffi import CHANNEL_WAVE_SAMPLES, VizFrame
from .themes import THEMES, ThemePalette


def _lerp_color(c1: QColor, c2: QColor, t: float) -> QColor:
    t = max(0.0, min(1.0, t))
    return QColor(
        int(c1.red() + (c2.red() - c1.red()) * t),
        int(c1.green() + (c2.green() - c1.green()) * t),
        int(c1.blue() + (c2.blue() - c1.blue()) * t),
        int(c1.alpha() + (c2.alpha() - c1.alpha()) * t),
    )


class MasterScopeWidget(QWidget):
    """Master stereo-mix waveform oscilloscope."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setMinimumHeight(110)
        self._samples: list[float] = []
        self._palette: ThemePalette = THEMES["formatune_dark"]

    def set_theme(self, palette: ThemePalette) -> None:
        self._palette = palette
        self.update()

    def set_samples(self, samples: list[float]) -> None:
        self._samples = samples
        self.update()

    def paintEvent(self, event) -> None:  # noqa: N802
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        rect = QRectF(self.rect()).adjusted(0.5, 0.5, -0.5, -0.5)
        t = self._palette

        # Background + subtle border
        p.setBrush(QColor(t.viz_bg))
        p.setPen(QPen(QColor(t.border), 1.0))
        p.drawRoundedRect(rect, 6.0, 6.0)

        inner = rect.adjusted(6.0, 6.0, -6.0, -6.0)
        w = inner.width()
        h = inner.height()
        if w <= 4 or h <= 4:
            return
        mid_y = inner.center().y()

        # Subtle grid lines
        grid_pen = QPen(QColor(t.viz_grid), 1.0)
        p.setPen(grid_pen)
        p.drawLine(QPointF(inner.left(), mid_y), QPointF(inner.right(), mid_y))
        p.drawLine(
            QPointF(inner.left(), inner.top() + h * 0.25),
            QPointF(inner.right(), inner.top() + h * 0.25),
        )
        p.drawLine(
            QPointF(inner.left(), inner.top() + h * 0.75),
            QPointF(inner.right(), inner.top() + h * 0.75),
        )

        n = len(self._samples)
        if n < 2:
            return

        path = QPainterPath()
        amp = h * 0.44
        step_x = w / (n - 1)
        for i, s in enumerate(self._samples):
            x = inner.left() + i * step_x
            y = mid_y - max(-1.0, min(1.0, s)) * amp
            if i == 0:
                path.moveTo(x, y)
            else:
                path.lineTo(x, y)

        # Glow pass
        glow = QColor(t.accent)
        glow.setAlpha(65)
        p.setPen(QPen(glow, 4.5, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap, Qt.PenJoinStyle.RoundJoin))
        p.drawPath(path)

        # Crisp core line
        p.setPen(QPen(QColor(t.accent), 1.8, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap, Qt.PenJoinStyle.RoundJoin))
        p.drawPath(path)


class SpectrumWidget(QWidget):
    """24-band spectrum analyzer with peak-hold indicators."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setMinimumHeight(110)
        self._bands: list[float] = []
        self._peaks: list[float] = []
        self._palette: ThemePalette = THEMES["formatune_dark"]

    def set_theme(self, palette: ThemePalette) -> None:
        self._palette = palette
        self.update()

    def set_bands(self, bands: list[float]) -> None:
        self._bands = bands
        n = len(bands)
        if len(self._peaks) != n:
            self._peaks = [0.0] * n
        for i, val in enumerate(bands):
            v = max(0.0, min(1.0, val))
            if v >= self._peaks[i]:
                self._peaks[i] = v
            else:
                self._peaks[i] = max(0.0, self._peaks[i] - 0.015)
        self.update()

    def paintEvent(self, event) -> None:  # noqa: N802
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        rect = QRectF(self.rect()).adjusted(0.5, 0.5, -0.5, -0.5)
        t = self._palette

        p.setBrush(QColor(t.viz_bg))
        p.setPen(QPen(QColor(t.border), 1.0))
        p.drawRoundedRect(rect, 6.0, 6.0)

        inner = rect.adjusted(8.0, 8.0, -8.0, -8.0)
        w = inner.width()
        h = inner.height()
        if w <= 4 or h <= 4:
            return

        # Horizontal grid
        p.setPen(QPen(QColor(t.viz_grid), 1.0))
        for frac in (0.25, 0.5, 0.75):
            y = inner.top() + h * frac
            p.drawLine(QPointF(inner.left(), y), QPointF(inner.right(), y))

        n = len(self._bands)
        if n == 0:
            return

        gap = 4.0
        bar_w = max(3.0, (w - gap * (n - 1)) / n)
        c_low = QColor(t.accent)
        c_high = QColor(t.accent_2)
        cap_color = QColor(t.text)
        cap_color.setAlpha(210)

        p.setPen(Qt.PenStyle.NoPen)
        for i, raw in enumerate(self._bands):
            val = max(0.0, min(1.0, raw))
            x = inner.left() + i * (bar_w + gap)
            bar_h = max(2.0, val * h)
            y = inner.bottom() - bar_h

            base_col = _lerp_color(c_low, c_high, i / max(1, n - 1))
            grad = QLinearGradient(x, inner.bottom(), x, y)
            dim_col = QColor(base_col)
            dim_col.setAlpha(155)
            grad.setColorAt(0.0, dim_col)
            grad.setColorAt(1.0, base_col)

            p.setBrush(grad)
            p.drawRoundedRect(QRectF(x, y, bar_w, bar_h), 2.0, 2.0)

            peak = self._peaks[i] if i < len(self._peaks) else val
            if peak > 0.02:
                py = inner.bottom() - peak * h
                p.setBrush(cap_color)
                p.drawRect(QRectF(x, py - 2.0, bar_w, 2.0))


class _ChannelWaveCanvas(QWidget):
    clicked = Signal()

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setMinimumHeight(56)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self._samples: list[float] = []
        self._color = QColor("#3B7BFF")
        self._palette = THEMES["formatune_dark"]
        self._muted = False
        self._peak_env = 0.25

    def set_state(
        self,
        samples: list[float],
        color: QColor,
        palette: ThemePalette,
        muted: bool,
    ) -> None:
        self._samples = samples
        self._color = color
        self._palette = palette
        self._muted = muted
        if samples:
            peak = max(abs(s) for s in samples)
            self._peak_env = max(peak, self._peak_env * 0.94, 0.22)
        self.update()

    def mousePressEvent(self, event) -> None:  # noqa: N802
        if event.button() == Qt.MouseButton.LeftButton:
            self.clicked.emit()
        super().mousePressEvent(event)

    def paintEvent(self, event) -> None:  # noqa: N802
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        rect = QRectF(self.rect()).adjusted(0.5, 0.5, -0.5, -0.5)
        t = self._palette

        p.setBrush(QColor(t.viz_bg))
        p.setPen(QPen(QColor(t.border), 1.0))
        p.drawRoundedRect(rect, 4.0, 4.0)

        inner = rect.adjusted(4.0, 4.0, -4.0, -4.0)
        mid_y = inner.center().y()
        p.setPen(QPen(QColor(t.viz_grid), 1.0))
        p.drawLine(QPointF(inner.left(), mid_y), QPointF(inner.right(), mid_y))

        n = len(self._samples)
        if n < 2:
            return

        w = inner.width()
        h = inner.height()
        gain = 1.0 / max(0.22, self._peak_env)
        amp = h * 0.42
        step_x = w / (n - 1)

        path = QPainterPath()
        for i, s in enumerate(self._samples):
            x = inner.left() + i * step_x
            v = max(-1.0, min(1.0, s * gain))
            y = mid_y - v * amp
            if i == 0:
                path.moveTo(x, y)
            else:
                path.lineTo(x, y)

        col = QColor(t.text_muted if self._muted else self._color)
        if self._muted:
            col.setAlpha(90)
        else:
            glow = QColor(col)
            glow.setAlpha(55)
            p.setPen(QPen(glow, 3.6, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
            p.drawPath(path)

        p.setPen(QPen(col, 1.5, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
        p.drawPath(path)


class _ChannelScopeCard(QFrame):
    def __init__(
        self,
        index: int,
        on_mute: Callable[[int], None],
        on_solo: Callable[[int], None],
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self.index = index
        self.setFrameShape(QFrame.Shape.StyledPanel)
        self.setObjectName("NowPlayingCard")

        layout = QVBoxLayout(self)
        layout.setContentsMargins(6, 5, 6, 6)
        layout.setSpacing(4)

        header = QHBoxLayout()
        header.setContentsMargins(0, 0, 0, 0)
        header.setSpacing(4)

        self.title_lbl = QLabel(f"Ch {index + 1}")
        self.title_lbl.setStyleSheet("font-weight: 600; font-size: 8.5pt;")
        header.addWidget(self.title_lbl, 1)

        self.mute_btn = QPushButton("M")
        self.mute_btn.setCheckable(True)
        self.mute_btn.setProperty("danger", True)
        self.mute_btn.setFixedSize(22, 20)
        self.mute_btn.setStyleSheet("padding: 0; font-size: 8pt;")
        self.mute_btn.clicked.connect(lambda: on_mute(self.index))
        header.addWidget(self.mute_btn)

        self.solo_btn = QPushButton("S")
        self.solo_btn.setCheckable(True)
        self.solo_btn.setFixedSize(22, 20)
        self.solo_btn.setStyleSheet("padding: 0; font-size: 8pt;")
        self.solo_btn.clicked.connect(lambda: on_solo(self.index))
        header.addWidget(self.solo_btn)

        layout.addLayout(header)

        self.canvas = _ChannelWaveCanvas(self)
        self.canvas.clicked.connect(lambda: on_mute(self.index))
        layout.addWidget(self.canvas)


class ChannelScopesWidget(QWidget):
    """Scrollable responsive grid of per-channel oscilloscope cards (up to 48ch)."""

    mute_requested = Signal(int)
    solo_requested = Signal(int)
    reset_requested = Signal()

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._palette: ThemePalette = THEMES["formatune_dark"]
        self._cards: list[_ChannelScopeCard] = []
        self._cols = 4

        root = QVBoxLayout(self)
        root.setContentsMargins(4, 4, 4, 4)
        root.setSpacing(4)

        top_bar = QHBoxLayout()
        top_bar.setContentsMargins(2, 0, 2, 2)
        top_bar.addStretch(1)
        self._reset_btn = QPushButton("ミュート / ソロ解除")
        self._reset_btn.clicked.connect(self.reset_requested.emit)
        top_bar.addWidget(self._reset_btn)
        root.addLayout(top_bar)

        self._empty_label = QLabel("チャンネル波形データ待機中 / Waiting for per-channel audio...")
        self._empty_label.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self._empty_label.setObjectName("MutedLabel")
        root.addWidget(self._empty_label)

        self._scroll = QScrollArea(self)
        self._scroll.setWidgetResizable(True)
        self._container = QWidget()
        self._grid = QGridLayout(self._container)
        self._grid.setContentsMargins(2, 2, 2, 2)
        self._grid.setSpacing(6)
        self._scroll.setWidget(self._container)
        self._scroll.hide()
        root.addWidget(self._scroll, 1)

    def set_theme(self, palette: ThemePalette) -> None:
        self._palette = palette
        for card in self._cards:
            card.canvas.update()

    def set_empty_text(self, text: str) -> None:
        self._empty_label.setText(text)

    def set_reset_text(self, text: str) -> None:
        self._reset_btn.setText(text)

    def _rebuild_cards(self, count: int) -> None:
        for card in self._cards:
            self._grid.removeWidget(card)
            card.deleteLater()
        self._cards.clear()

        if count <= 0:
            self._scroll.hide()
            self._empty_label.show()
            return

        self._empty_label.hide()
        self._scroll.show()
        self._cols = max(2, min(4, self.width() // 210 or 4))
        for i in range(count):
            card = _ChannelScopeCard(
                i,
                on_mute=lambda idx: self.mute_requested.emit(idx),
                on_solo=lambda idx: self.solo_requested.emit(idx),
                parent=self._container,
            )
            self._cards.append(card)
            self._grid.addWidget(card, i // self._cols, i % self._cols)

    def resizeEvent(self, event) -> None:  # noqa: N802
        super().resizeEvent(event)
        if not self._cards:
            return
        new_cols = max(2, min(6, self.width() // 210 or 2))
        if new_cols != self._cols:
            self._cols = new_cols
            for i, card in enumerate(self._cards):
                self._grid.addWidget(card, i // self._cols, i % self._cols)

    def update_scopes(self, viz: VizFrame, voices: list[dict]) -> None:
        ch_count = viz.channel_count
        if ch_count != len(self._cards):
            self._rebuild_cards(ch_count)
        if ch_count == 0:
            return

        any_solo = any(v.get("solo", False) for v in voices)
        palette = self._palette
        colors = palette.channel_colors
        raw = viz.channel_waveforms

        for i, card in enumerate(self._cards):
            start = i * CHANNEL_WAVE_SAMPLES
            end = start + CHANNEL_WAVE_SAMPLES
            seg = raw[start:end] if end <= len(raw) else []

            v = voices[i] if i < len(voices) else {}
            name = v.get("name") or f"Ch {i + 1}"
            muted = bool(v.get("muted", False))
            solo = bool(v.get("solo", False))
            effective_muted = muted or (any_solo and not solo)

            if card.title_lbl.text() != name:
                card.title_lbl.setText(name)
            if card.mute_btn.isChecked() != muted:
                card.mute_btn.setChecked(muted)
            if card.solo_btn.isChecked() != solo:
                card.solo_btn.setChecked(solo)

            col = QColor(colors[i % len(colors)])
            card.canvas.set_state(seg, col, palette, effective_muted)


class PianoRollWidget(QWidget):
    """Piano roll supporting Falling Lookahead (MIDI/2SF/FTM) and Realtime Pitch History."""

    MIN_NOTE = 12  # C0
    MAX_NOTE = 119  # B8 (108 keys)
    BLACK_OFFSETS = {1, 3, 6, 8, 10}

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setMinimumHeight(180)
        self._palette: ThemePalette = THEMES["formatune_dark"]
        self._falling_supported = False
        self._falling_notes: list[float] = []
        self._history: deque[list[tuple[int, int, float]]] = deque(maxlen=150)
        self._active_notes: dict[int, int] = {}  # midi_note -> channel_idx
        self._voices: list[dict] = []

    def set_theme(self, palette: ThemePalette) -> None:
        self._palette = palette
        self.update()

    def clear_history(self) -> None:
        self._history.clear()
        self._active_notes.clear()
        self.update()

    def update_notes(self, viz: VizFrame, voices: list[dict]) -> None:
        self._voices = voices
        self._falling_supported = viz.falling_supported
        self._falling_notes = viz.falling_notes

        active: dict[int, int] = {}
        frame_notes: list[tuple[int, int, float]] = []

        if viz.falling_supported and viz.falling_notes:
            data = viz.falling_notes
            for i in range(0, len(data) - 4, 5):
                ch = int(data[i])
                note = int(round(data[i + 1]))
                start_ms = data[i + 3]
                end_ms = data[i + 4]
                if start_ms <= 0.0 <= end_ms and self.MIN_NOTE <= note <= self.MAX_NOTE:
                    active[note] = ch
        else:
            data = viz.channel_notes
            for ch in range(viz.note_channel_count):
                base = ch * 3
                if base + 1 >= len(data):
                    break
                note_f = data[base]
                vel = data[base + 1]
                if note_f > 0.5 and vel > 0.01:
                    note = int(round(note_f))
                    if self.MIN_NOTE <= note <= self.MAX_NOTE:
                        active[note] = ch
                        frame_notes.append((ch, note, vel))
            if viz.is_playing:
                self._history.append(frame_notes)

        self._active_notes = active
        self.update()

    def paintEvent(self, event) -> None:  # noqa: N802
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        rect = QRectF(self.rect()).adjusted(0.5, 0.5, -0.5, -0.5)
        t = self._palette

        p.setBrush(QColor(t.viz_bg))
        p.setPen(QPen(QColor(t.border), 1.0))
        p.drawRoundedRect(rect, 6.0, 6.0)

        inner = rect.adjusted(4.0, 4.0, -4.0, -4.0)
        kb_h = min(56.0, max(34.0, inner.height() * 0.22))
        roll_rect = QRectF(inner.left(), inner.top(), inner.width(), inner.height() - kb_h - 2.0)
        kb_rect = QRectF(inner.left(), roll_rect.bottom() + 2.0, inner.width(), kb_h)

        num_keys = self.MAX_NOTE - self.MIN_NOTE + 1
        key_w = roll_rect.width() / num_keys

        # Vertical octave grid lines on roll
        grid_pen = QPen(QColor(t.viz_grid), 1.0)
        p.setPen(grid_pen)
        for n in range(self.MIN_NOTE, self.MAX_NOTE + 1):
            if n % 12 == 0:
                x = roll_rect.left() + (n - self.MIN_NOTE) * key_w
                p.drawLine(QPointF(x, roll_rect.top()), QPointF(x, roll_rect.bottom()))

        colors = t.channel_colors
        p.setPen(Qt.PenStyle.NoPen)

        if self._falling_supported and self._falling_notes:
            # Falling lookahead: 0ms at bottom (keyboard), +3000ms at top
            window_ms = 3000.0
            data = self._falling_notes
            for i in range(0, len(data) - 4, 5):
                ch = int(data[i])
                note = int(round(data[i + 1]))
                if not (self.MIN_NOTE <= note <= self.MAX_NOTE):
                    continue
                start_ms = data[i + 3]
                end_ms = data[i + 4]
                if end_ms < 0.0 or start_ms > window_ms:
                    continue
                y_bot = roll_rect.bottom() - (max(0.0, start_ms) / window_ms) * roll_rect.height()
                y_top = roll_rect.bottom() - (min(window_ms, end_ms) / window_ms) * roll_rect.height()
                bar_h = max(3.0, y_bot - y_top)
                x = roll_rect.left() + (note - self.MIN_NOTE) * key_w
                col = QColor(colors[ch % len(colors)])
                p.setBrush(col)
                p.drawRoundedRect(QRectF(x + 0.5, y_top, max(2.0, key_w - 1.0), bar_h), 2.0, 2.0)
        else:
            # Realtime history scrolling upward from bottom (keyboard)
            hist_len = len(self._history)
            if hist_len > 0:
                row_h = roll_rect.height() / max(1, self._history.maxlen or 150)
                for age, frame in enumerate(reversed(self._history)):
                    y = roll_rect.bottom() - (age + 1) * row_h
                    if y + row_h < roll_rect.top():
                        break
                    for ch, note, vel in frame:
                        x = roll_rect.left() + (note - self.MIN_NOTE) * key_w
                        col = QColor(colors[ch % len(colors)])
                        col.setAlpha(int(120 + 135 * min(1.0, vel)))
                        p.setBrush(col)
                        p.drawRect(QRectF(x, y, max(2.0, key_w), max(2.0, row_h + 0.6)))

        # Mode badge in top-left corner
        mode_text = "Falling Lookahead" if self._falling_supported else "Realtime Pitch History"
        p.setPen(QColor(t.text_muted))
        font = QFont("Segoe UI", 8)
        p.setFont(font)
        p.drawText(roll_rect.adjusted(6, 4, -6, -4), Qt.AlignmentFlag.AlignTop | Qt.AlignmentFlag.AlignLeft, mode_text)

        # Draw Piano Keyboard (white keys first, then black keys)
        white_bg = QColor("#E8ECF4") if not t.is_light else QColor("#FFFFFF")
        black_bg = QColor("#1A1F2E")
        border_pen = QPen(QColor(t.border), 0.7)

        for n in range(self.MIN_NOTE, self.MAX_NOTE + 1):
            if (n % 12) in self.BLACK_OFFSETS:
                continue
            x = kb_rect.left() + (n - self.MIN_NOTE) * key_w
            is_active = n in self._active_notes
            fill = QColor(colors[self._active_notes[n] % len(colors)]) if is_active else white_bg
            p.setBrush(fill)
            p.setPen(border_pen)
            p.drawRect(QRectF(x, kb_rect.top(), max(2.0, key_w * 1.45), kb_rect.height()))

            if n % 12 == 0 and key_w >= 4.5:
                octave = (n // 12) - 1
                p.setPen(QColor("#202636") if not is_active else QColor("#FFFFFF"))
                p.drawText(
                    QRectF(x, kb_rect.bottom() - 14, 22, 13),
                    Qt.AlignmentFlag.AlignLeft | Qt.AlignmentFlag.AlignVCenter,
                    f"C{octave}",
                )

        for n in range(self.MIN_NOTE, self.MAX_NOTE + 1):
            if (n % 12) not in self.BLACK_OFFSETS:
                continue
            x = kb_rect.left() + (n - self.MIN_NOTE) * key_w
            is_active = n in self._active_notes
            fill = QColor(colors[self._active_notes[n] % len(colors)]) if is_active else black_bg
            p.setBrush(fill)
            p.setPen(Qt.PenStyle.NoPen)
            p.drawRect(QRectF(x, kb_rect.top(), max(2.0, key_w * 0.95), kb_rect.height() * 0.62))
