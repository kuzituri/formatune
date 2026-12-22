"""Library data models, formatting helpers, and background metadata scanner."""

from __future__ import annotations

from dataclasses import dataclass, field
from pathlib import Path

from PySide6.QtCore import QThread, Signal
from PySide6.QtWidgets import QWidget

from .ffi import FormatuneEngineFFI


def fmt_ms(ms: int) -> str:
    """Format milliseconds as MM:SS (or H:MM:SS), returning empty string for <= 0."""
    if ms <= 0:
        return ""
    return fmt_ms_zero(ms)


def fmt_ms_zero(ms: int) -> str:
    """Format milliseconds as MM:SS (or H:MM:SS), clamping negative values to 00:00."""
    total_sec = max(0, int(ms) // 1000)
    m, s = divmod(total_sec, 60)
    h, m = divmod(m, 60)
    if h > 0:
        return f"{h}:{m:02d}:{s:02d}"
    return f"{m:02d}:{s:02d}"


def clean_tag_title(raw: str, file_name: str) -> str:
    """Return a displayable tag title, or empty string if redundant/untitled."""
    t = (raw or "").strip()
    if not t or t.lower() == "untitled":
        return ""
    stem = Path(file_name).stem.strip()
    if t.lower() == stem.lower():
        return ""
    return t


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


class MetaScanWorker(QThread):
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
                title = clean_tag_title(raw_title, path.name)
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
