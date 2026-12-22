"""Entry point for Formatune Qt 6 desktop player."""

from __future__ import annotations

import sys
from pathlib import Path

from PySide6.QtGui import QIcon
from PySide6.QtWidgets import QApplication

from formatune_qt.main_window import FormatuneMainWindow


def _resolve_icon() -> Path | None:
    candidates: list[Path] = []
    if getattr(sys, "frozen", False):
        meipass = getattr(sys, "_MEIPASS", None)
        if meipass:
            candidates.append(Path(meipass) / "assets" / "icon.png")
        candidates.append(Path(sys.executable).resolve().parent / "assets" / "icon.png")
    here = Path(__file__).resolve().parent
    candidates.extend([
        here / "assets" / "icon.png",
        here.parent / "rust" / "target" / "release" / "formatune.ico",
    ])
    for c in candidates:
        if c.is_file():
            return c
    return None


def main() -> int:
    app = QApplication(sys.argv)
    app.setApplicationName("Formatune")
    app.setOrganizationName("Formatune")
    app.setStyle("Fusion")

    if icon_path := _resolve_icon():
        app.setWindowIcon(QIcon(str(icon_path)))

    win = FormatuneMainWindow()
    win.show()

    # Optional CLI argument: open file or folder passed at launch
    if len(sys.argv) > 1:
        target = Path(sys.argv[1])
        if target.is_dir():
            win.load_folder(target, auto_play=True)
        elif target.is_file():
            win.load_folder(target.parent, auto_play=False)
            for i, e in enumerate(win._library_entries):
                if e.path.resolve() == target.resolve():
                    win.play_entry(i)
                    break

    return app.exec()


if __name__ == "__main__":
    raise SystemExit(main())
