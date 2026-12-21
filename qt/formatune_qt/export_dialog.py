"""Offline audio export dialog (MP3 / WAV / OGG / FLAC) for Formatune Qt."""

from __future__ import annotations

import re
import shutil
import tempfile
from pathlib import Path
from typing import Any

from PySide6.QtCore import QMimeData, QTimer, QUrl
from PySide6.QtWidgets import (
    QApplication,
    QCheckBox,
    QComboBox,
    QDialog,
    QFileDialog,
    QFormLayout,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMessageBox,
    QProgressBar,
    QPushButton,
    QSpinBox,
    QVBoxLayout,
    QWidget,
)

from .ffi import FormatuneEngineFFI

_INVALID_FILENAME_RE = re.compile(r'[<>:"/\\|?*\x00-\x1f]+')


def clipboard_cache_dir() -> Path:
    """Return the dedicated temporary cache directory for clipboard-only exports."""
    return Path(tempfile.gettempdir()) / "formatune_clipboard_cache"


def cleanup_clipboard_cache() -> None:
    """Remove all temporary files created for clipboard-only exports."""
    cache_dir = clipboard_cache_dir()
    if cache_dir.is_dir():
        shutil.rmtree(cache_dir, ignore_errors=True)


def _sanitize_filename(name: str, fallback: str = "formatune_export") -> str:
    cleaned = _INVALID_FILENAME_RE.sub("_", (name or "").strip()).strip(". ")
    return cleaned if cleaned else fallback


def copy_file_to_clipboard(path: Path) -> bool:
    """Place a local file on the OS clipboard (CF_HDROP on Windows) for Ctrl+V pasting."""
    cb = QApplication.clipboard()
    if cb is None or not path.is_file():
        return False
    mime = QMimeData()
    mime.setUrls([QUrl.fromLocalFile(str(path.resolve()))])
    cb.setMimeData(mime)
    return True


class ExportDialog(QDialog):
    """Modal dialog for exporting the currently loaded track to MP3/WAV/OGG/FLAC."""

    def __init__(
        self,
        engine: FormatuneEngineFFI,
        snapshot: dict[str, Any],
        decoder_settings: dict[str, Any],
        ja: bool = True,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self._engine = engine
        self._snapshot = snapshot
        self._decoder_settings = decoder_settings
        self._ja = ja
        self._running = False
        self._active_clipboard_mode = False
        self._active_out_path: Path | None = None

        self.setWindowTitle("書き出し / 変換" if ja else "Export / Convert Audio")
        self.setMinimumWidth(460)

        layout = QVBoxLayout(self)
        layout.setSpacing(10)

        form = QFormLayout()
        form.setSpacing(8)

        # Format selector
        self.fmt_combo = QComboBox()
        self.fmt_combo.addItems(["wav", "mp3", "ogg", "flac"])
        self.fmt_combo.currentTextChanged.connect(self._on_format_changed)
        form.addRow("フォーマット" if ja else "Format", self.fmt_combo)

        # Clipboard-only mode (no persistent file saved on disk)
        self.clipboard_check = QCheckBox(
            "ファイルを残さずクリップボードにコピー" if ja else "Copy to clipboard without saving"
        )
        self.clipboard_check.setChecked(False)
        self.clipboard_check.toggled.connect(self._on_clipboard_mode_toggled)
        form.addRow("", self.clipboard_check)

        # Output path picker
        meta = snapshot.get("metadata") or {}
        raw_song = str(meta.get("song") or "").strip()
        file_stem = Path(snapshot.get("fileName") or "formatune_export").stem
        default_stem = _sanitize_filename(
            raw_song if raw_song and raw_song.lower() != "untitled" else file_stem,
            fallback="formatune_export",
        )
        self._default_stem = default_stem

        out_row = QHBoxLayout()
        self.path_edit = QLineEdit(str(Path.home() / "Music" / f"{default_stem}.wav"))
        self.browse_btn = QPushButton("参照..." if ja else "Browse...")
        self.browse_btn.clicked.connect(self._browse_output)
        out_row.addWidget(self.path_edit, 1)
        out_row.addWidget(self.browse_btn)
        form.addRow("保存先" if ja else "Output File", out_row)

        # Loop count & Fade
        self.loop_spin = QSpinBox()
        self.loop_spin.setRange(1, 10)
        self.loop_spin.setValue(int(snapshot.get("config", {}).get("loopCount", 2)))
        form.addRow("ループ回数" if ja else "Loop Count", self.loop_spin)

        self.fade_check = QCheckBox("フェードアウトを有効にする" if ja else "Enable Fade Out")
        self.fade_check.setChecked(True)
        form.addRow("", self.fade_check)

        self.fade_spin = QSpinBox()
        self.fade_spin.setRange(1, 30)
        self.fade_spin.setValue(int(snapshot.get("config", {}).get("fadeSecs", 5)))
        self.fade_spin.setSuffix(" s")
        form.addRow("フェード秒数" if ja else "Fade Duration", self.fade_spin)

        # Sample rate
        self.sr_combo = QComboBox()
        self.sr_combo.addItems(["44100", "48000", "96000"])
        self.sr_combo.setCurrentText(str(engine.sample_rate if engine.sample_rate in (44100, 48000, 96000) else 44100))
        form.addRow("サンプルレート" if ja else "Sample Rate", self.sr_combo)

        # MP3 bitrate
        self.bitrate_combo = QComboBox()
        self.bitrate_combo.addItems(["128", "192", "256", "320"])
        self.bitrate_combo.setCurrentText("192")
        self.bitrate_combo.setEnabled(False)
        form.addRow("MP3 ビットレート (kbps)" if ja else "MP3 Bitrate (kbps)", self.bitrate_combo)

        layout.addLayout(form)

        # Progress bar + status
        self.progress = QProgressBar()
        self.progress.setRange(0, 1000)
        self.progress.setValue(0)
        layout.addWidget(self.progress)

        self.status_lbl = QLabel("")
        self.status_lbl.setObjectName("MutedLabel")
        self.status_lbl.setWordWrap(True)
        layout.addWidget(self.status_lbl)

        # Buttons
        btns = QHBoxLayout()
        btns.addStretch(1)
        self.cancel_btn = QPushButton("キャンセル" if ja else "Cancel")
        self.cancel_btn.clicked.connect(self._on_cancel)
        btns.addWidget(self.cancel_btn)

        self.start_btn = QPushButton("書き出し開始" if ja else "Start Export")
        self.start_btn.setProperty("primary", True)
        self.start_btn.clicked.connect(self._on_start)
        btns.addWidget(self.start_btn)
        layout.addLayout(btns)

        self._poll_timer = QTimer(self)
        self._poll_timer.setInterval(80)
        self._poll_timer.timeout.connect(self._poll)

    def _on_clipboard_mode_toggled(self, checked: bool) -> None:
        self.path_edit.setEnabled(not checked)
        self.browse_btn.setEnabled(not checked)
        if checked:
            self.start_btn.setText("変換してコピー" if self._ja else "Convert & Copy")
        else:
            self.start_btn.setText("書き出し開始" if self._ja else "Start Export")

    def _on_format_changed(self, fmt: str) -> None:
        self.bitrate_combo.setEnabled(fmt == "mp3")
        cur = Path(self.path_edit.text().strip() or "export.wav")
        self.path_edit.setText(str(cur.with_suffix(f".{fmt}")))

    def _browse_output(self) -> None:
        fmt = self.fmt_combo.currentText()
        path, _ = QFileDialog.getSaveFileName(
            self,
            "保存先を選択" if self._ja else "Select Output File",
            self.path_edit.text(),
            f"{fmt.upper()} Audio (*.{fmt});;All Files (*.*)",
        )
        if path:
            self.path_edit.setText(path)

    def _on_start(self) -> None:
        fmt = self.fmt_combo.currentText()
        clipboard_mode = self.clipboard_check.isChecked()
        if clipboard_mode:
            cleanup_clipboard_cache()
            cache_dir = clipboard_cache_dir()
            cache_dir.mkdir(parents=True, exist_ok=True)
            out_path = str(cache_dir / f"{self._default_stem}.{fmt}")
        else:
            out_path = self.path_edit.text().strip()
            if not out_path:
                return
            Path(out_path).parent.mkdir(parents=True, exist_ok=True)

        cfg = self._snapshot.get("config", {})
        opts = {
            "format": fmt,
            "loopCount": self.loop_spin.value(),
            "fadeOut": self.fade_check.isChecked(),
            "fadeSecs": self.fade_spin.value(),
            "defaultLengthSecs": 150,
            "sampleRate": int(self.sr_combo.currentText()),
            "trackIndex": int(self._snapshot.get("metadata", {}).get("trackIndex", 0)),
            "mp3BitrateKbps": int(self.bitrate_combo.currentText()),
            "oggQuality": 0.5,
            "echoEnabled": bool(cfg.get("echoEnabled", True)),
            "stereoDepth": float(cfg.get("stereoDepth", 0.2)),
            "decoderSettings": self._decoder_settings,
        }
        if not self._engine.export_start(out_path, opts):
            QMessageBox.warning(
                self,
                "書き出しエラー" if self._ja else "Export Error",
                "書き出しを開始できませんでした。曲が読み込まれているか確認してください。"
                if self._ja
                else "Could not start export. Make sure a track is loaded.",
            )
            return

        self._active_clipboard_mode = clipboard_mode
        self._active_out_path = Path(out_path)
        self._running = True
        self.start_btn.setEnabled(False)
        self.clipboard_check.setEnabled(False)
        self.status_lbl.setText("レンダリング中..." if self._ja else "Rendering...")
        self._poll_timer.start()

    def _poll(self) -> None:
        prog, running, res = self._engine.export_poll()
        self.progress.setValue(int(prog * 1000))
        if res is not None:
            self._poll_timer.stop()
            self._running = False
            self.start_btn.setEnabled(True)
            self.clipboard_check.setEnabled(True)
            if res.get("ok"):
                self.progress.setValue(1000)
                kb = res.get("bytes", 0) / 1024.0
                if self._active_clipboard_mode:
                    out_p = Path(res.get("path") or str(self._active_out_path or ""))
                    if copy_file_to_clipboard(out_p):
                        self.status_lbl.setText(
                            f"{out_p.name} ({kb:.1f} KB) をクリップボードにコピーしました（終了時に一時ファイル自動削除）"
                            if self._ja
                            else f"Copied {out_p.name} ({kb:.1f} KB) to clipboard (temp file auto-deleted on exit)"
                        )
                    else:
                        self.status_lbl.setText(
                            "クリップボードへのコピーに失敗しました。"
                            if self._ja
                            else "Failed to copy file to clipboard."
                        )
                else:
                    self.status_lbl.setText(
                        f"完了: {res.get('path')} ({kb:.1f} KB)"
                        if self._ja
                        else f"Done: {res.get('path')} ({kb:.1f} KB)"
                    )
            else:
                if self._active_clipboard_mode:
                    cleanup_clipboard_cache()
                self.status_lbl.setText(str(res.get("error", "Export failed")))
        elif not running:
            self._poll_timer.stop()
            self._running = False
            self.start_btn.setEnabled(True)
            self.clipboard_check.setEnabled(True)

    def _on_cancel(self) -> None:
        if self._running:
            self._engine.export_cancel()
            self.status_lbl.setText("キャンセル中..." if self._ja else "Cancelling...")
        else:
            self.reject()

    def closeEvent(self, event) -> None:  # noqa: N802
        if self._running:
            self._engine.export_cancel()
            if self._active_clipboard_mode:
                cleanup_clipboard_cache()
        self._poll_timer.stop()
        super().closeEvent(event)
