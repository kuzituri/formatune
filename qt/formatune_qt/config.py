"""Configuration persistence and reusable playback widgets for Formatune Qt."""

from __future__ import annotations

import json
import os
from pathlib import Path
from typing import Any

from PySide6.QtCore import Qt, Signal
from PySide6.QtWidgets import QSlider, QStyle, QWidget


def config_path() -> Path:
    """Return the path to Formatune Qt's persistent JSON configuration file."""
    base = Path(os.environ.get("APPDATA") or Path.home()) / "Formatune"
    base.mkdir(parents=True, exist_ok=True)
    return base / "qt_config.json"


def load_config() -> dict[str, Any]:
    """Load persisted Qt configuration from disk, returning an empty dict on failure."""
    path = config_path()
    if path.is_file():
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
            return data if isinstance(data, dict) else {}
        except Exception:
            return {}
    return {}


def save_config(data: dict[str, Any]) -> None:
    """Persist Qt configuration to disk as formatted UTF-8 JSON."""
    try:
        config_path().write_text(
            json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8"
        )
    except Exception:
        pass


def compute_seek_timeline(
    raw_pos_ms: int,
    effective_duration_ms: int,
    intro_ms: int,
    loop_len_ms: int | None,
    is_infinite: bool,
) -> tuple[int, int]:
    """Return ``(position_ms, duration_ms)`` for the seek bar.

    Matches Android's ``computeSeekTimelineState``: in Infinite Loop mode,
    wraps playback position around ``intro_ms .. intro_ms + loop_len_ms`` when
    loop metadata is present, or ``0 .. duration_ms`` otherwise.
    """
    safe_intro = max(0, int(intro_ms))
    safe_loop = int(loop_len_ms) if loop_len_ms is not None and int(loop_len_ms) > 0 else None
    safe_eff = max(0, int(effective_duration_ms))

    if is_infinite and safe_loop is not None:
        duration_ms = max(1000, safe_intro + safe_loop)
    elif safe_eff > 0:
        duration_ms = max(1000, safe_eff)
    else:
        return max(0, int(raw_pos_ms)), 0

    raw = max(0, int(raw_pos_ms))
    if is_infinite:
        if safe_loop is not None:
            if raw < safe_intro:
                pos_ms = raw
            else:
                pos_ms = safe_intro + ((raw - safe_intro) % safe_loop)
        else:
            pos_ms = raw % duration_ms
    else:
        pos_ms = min(raw, duration_ms)

    return pos_ms, duration_ms


class SeekSlider(QSlider):
    """Horizontal QSlider that jumps directly to the clicked position."""

    seek_committed = Signal(int)

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(Qt.Orientation.Horizontal, parent)
        self._dragging = False

    @property
    def is_dragging(self) -> bool:
        return self._dragging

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
