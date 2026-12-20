"""QSS themes and QPainter color palettes for Formatune Qt."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class ThemePalette:
    key: str
    label: str
    is_light: bool
    bg: str
    bg_alt: str
    surface: str
    surface_hover: str
    border: str
    text: str
    text_muted: str
    accent: str
    accent_hover: str
    accent_2: str
    selection_bg: str
    viz_bg: str
    viz_grid: str
    channel_colors: tuple[str, ...]


THEMES: dict[str, ThemePalette] = {
    "formatune_dark": ThemePalette(
        key="formatune_dark",
        label="Formatune Dark",
        is_light=False,
        bg="#10131E",
        bg_alt="#141826",
        surface="#191E2F",
        surface_hover="#232A40",
        border="#273049",
        text="#F5F5F7",
        text_muted="#94A0B8",
        accent="#2656FF",
        accent_hover="#3E6BFF",
        accent_2="#FF5738",
        selection_bg="#23376B",
        viz_bg="#0B0E17",
        viz_grid="#1C2338",
        channel_colors=(
            "#3B7BFF", "#FF5738", "#2AD1A3", "#F5B841",
            "#A86BFF", "#38C7FF", "#FF6FA5", "#7EE787",
        ),
    ),
    "catppuccin_mocha": ThemePalette(
        key="catppuccin_mocha",
        label="Catppuccin Mocha",
        is_light=False,
        bg="#1E1E2E",
        bg_alt="#181825",
        surface="#26263A",
        surface_hover="#313244",
        border="#3B3D52",
        text="#CDD6F4",
        text_muted="#A6ADC8",
        accent="#89B4FA",
        accent_hover="#A3C6FF",
        accent_2="#F38BA8",
        selection_bg="#36415E",
        viz_bg="#141421",
        viz_grid="#292B3F",
        channel_colors=(
            "#89B4FA", "#F38BA8", "#A6E3A1", "#F9E2AF",
            "#CBA6F7", "#89DCEB", "#FAB387", "#94E2D5",
        ),
    ),
    "tokyo_night": ThemePalette(
        key="tokyo_night",
        label="Tokyo Night",
        is_light=False,
        bg="#1A1B26",
        bg_alt="#16161E",
        surface="#222436",
        surface_hover="#292E42",
        border="#323854",
        text="#C0CAF5",
        text_muted="#828BB8",
        accent="#7AA2F7",
        accent_hover="#8DB2FF",
        accent_2="#F7768E",
        selection_bg="#2E3C64",
        viz_bg="#13141C",
        viz_grid="#24283B",
        channel_colors=(
            "#7AA2F7", "#F7768E", "#9ECE6A", "#E0AF68",
            "#BB9AF7", "#7DCFFF", "#FF9E64", "#73DACA",
        ),
    ),
    "catppuccin_latte": ThemePalette(
        key="catppuccin_latte",
        label="Catppuccin Latte",
        is_light=True,
        bg="#EFF1F5",
        bg_alt="#E6E9EF",
        surface="#FFFFFF",
        surface_hover="#DCE0E8",
        border="#CCD0DA",
        text="#4C4F69",
        text_muted="#6C6F85",
        accent="#1E66F5",
        accent_hover="#3376FA",
        accent_2="#E64553",
        selection_bg="#D6E2FC",
        viz_bg="#F8F9FC",
        viz_grid="#E2E6F0",
        channel_colors=(
            "#1E66F5", "#E64553", "#40A02B", "#DF8E1D",
            "#8839EF", "#04A5E5", "#FE640B", "#179299",
        ),
    ),
}


def build_stylesheet(t: ThemePalette) -> str:
    """Return a clean, native-feeling Qt 6 QSS stylesheet for the given palette."""
    accent_fg = "#FFFFFF" if not t.is_light or t.key == "catppuccin_latte" else "#10131E"
    return f"""
    QMainWindow, QDialog {{
        background-color: {t.bg};
        color: {t.text};
        font-family: "Yu Gothic UI", "Meiryo UI", "Segoe UI", sans-serif;
        font-size: 9.5pt;
    }}
    QWidget {{
        color: {t.text};
    }}
    QMenuBar {{
        background-color: {t.bg_alt};
        color: {t.text};
        border-bottom: 1px solid {t.border};
        padding: 2px 4px;
    }}
    QMenuBar::item {{
        padding: 4px 10px;
        border-radius: 4px;
    }}
    QMenuBar::item:selected {{
        background-color: {t.surface_hover};
    }}
    QMenu {{
        background-color: {t.surface};
        color: {t.text};
        border: 1px solid {t.border};
        padding: 4px;
    }}
    QMenu::item {{
        padding: 5px 22px 5px 12px;
        border-radius: 4px;
    }}
    QMenu::item:selected {{
        background-color: {t.selection_bg};
    }}
    QMenu::separator {{
        height: 1px;
        background-color: {t.border};
        margin: 4px 8px;
    }}
    QToolBar {{
        background-color: {t.bg_alt};
        border-bottom: 1px solid {t.border};
        spacing: 6px;
        padding: 4px 8px;
    }}
    QDockWidget {{
        color: {t.text};
        titlebar-close-icon: none;
        titlebar-normal-icon: none;
    }}
    QDockWidget::title {{
        background-color: {t.bg_alt};
        color: {t.text_muted};
        font-weight: 600;
        font-size: 8.8pt;
        padding: 5px 10px;
        border-bottom: 1px solid {t.border};
    }}
    QMainWindow::separator {{
        background-color: {t.border};
        width: 2px;
        height: 2px;
    }}
    QMainWindow::separator:hover {{
        background-color: {t.accent};
    }}
    QTabBar::tab {{
        background-color: {t.bg_alt};
        color: {t.text_muted};
        padding: 6px 14px;
        border: 1px solid {t.border};
        border-bottom: none;
        margin-right: 2px;
        border-top-left-radius: 4px;
        border-top-right-radius: 4px;
    }}
    QTabBar::tab:selected {{
        background-color: {t.surface};
        color: {t.text};
        font-weight: 600;
        border-top: 2px solid {t.accent};
    }}
    QTabBar::tab:hover:!selected {{
        background-color: {t.surface_hover};
        color: {t.text};
    }}
    QPushButton {{
        background-color: {t.surface};
        color: {t.text};
        border: 1px solid {t.border};
        border-radius: 5px;
        padding: 5px 11px;
    }}
    QPushButton:hover {{
        background-color: {t.surface_hover};
        border-color: {t.accent};
    }}
    QPushButton:pressed {{
        background-color: {t.selection_bg};
    }}
    QPushButton:checked {{
        background-color: {t.accent};
        color: {accent_fg};
        border-color: {t.accent};
        font-weight: 600;
    }}
    QPushButton[primary="true"] {{
        background-color: {t.accent};
        color: {accent_fg};
        border-color: {t.accent};
        font-weight: 600;
    }}
    QPushButton[primary="true"]:hover {{
        background-color: {t.accent_hover};
    }}
    QPushButton[danger="true"]:checked {{
        background-color: {t.accent_2};
        color: #FFFFFF;
        border-color: {t.accent_2};
    }}
    QLineEdit, QComboBox, QSpinBox, QDoubleSpinBox {{
        background-color: {t.surface};
        color: {t.text};
        border: 1px solid {t.border};
        border-radius: 5px;
        padding: 4px 8px;
    }}
    QLineEdit:focus, QComboBox:focus, QSpinBox:focus, QDoubleSpinBox:focus {{
        border-color: {t.accent};
    }}
    QComboBox QAbstractItemView {{
        background-color: {t.surface};
        color: {t.text};
        selection-background-color: {t.selection_bg};
        border: 1px solid {t.border};
    }}
    QTreeWidget, QTableWidget, QListWidget {{
        background-color: {t.bg};
        alternate-background-color: {t.bg_alt};
        color: {t.text};
        border: 1px solid {t.border};
        gridline-color: {t.border};
        outline: 0;
    }}
    QTreeWidget::item, QListWidget::item {{
        padding: 4px 6px;
        border-radius: 3px;
    }}
    QTreeWidget::item:selected, QTableWidget::item:selected, QListWidget::item:selected {{
        background-color: {t.selection_bg};
        color: {t.text};
    }}
    QTreeWidget::item:hover:!selected, QListWidget::item:hover:!selected {{
        background-color: {t.surface_hover};
    }}
    QHeaderView::section {{
        background-color: {t.bg_alt};
        color: {t.text_muted};
        font-weight: 600;
        padding: 5px 8px;
        border: none;
        border-right: 1px solid {t.border};
        border-bottom: 1px solid {t.border};
    }}
    QScrollArea {{
        background-color: {t.bg};
        border: none;
    }}
    QScrollBar:vertical {{
        background: {t.bg_alt};
        width: 10px;
        margin: 0;
    }}
    QScrollBar::handle:vertical {{
        background: {t.border};
        min-height: 28px;
        border-radius: 5px;
        margin: 2px;
    }}
    QScrollBar::handle:vertical:hover {{
        background: {t.text_muted};
    }}
    QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical {{
        height: 0;
    }}
    QScrollBar:horizontal {{
        background: {t.bg_alt};
        height: 10px;
        margin: 0;
    }}
    QScrollBar::handle:horizontal {{
        background: {t.border};
        min-width: 28px;
        border-radius: 5px;
        margin: 2px;
    }}
    QScrollBar::add-line:horizontal, QScrollBar::sub-line:horizontal {{
        width: 0;
    }}
    QSlider::groove:horizontal {{
        height: 5px;
        background: {t.border};
        border-radius: 2px;
    }}
    QSlider::sub-page:horizontal {{
        background: {t.accent};
        border-radius: 2px;
    }}
    QSlider::handle:horizontal {{
        background: {t.text};
        border: 2px solid {t.accent};
        width: 13px;
        height: 13px;
        margin: -5px 0;
        border-radius: 7px;
    }}
    QSlider::groove:vertical {{
        width: 5px;
        background: {t.border};
        border-radius: 2px;
    }}
    QSlider::add-page:vertical {{
        background: {t.accent};
        border-radius: 2px;
    }}
    QSlider::handle:vertical {{
        background: {t.text};
        border: 2px solid {t.accent};
        width: 13px;
        height: 13px;
        margin: 0 -5px;
        border-radius: 7px;
    }}
    QGroupBox {{
        border: 1px solid {t.border};
        border-radius: 6px;
        margin-top: 10px;
        padding: 10px 8px 8px 8px;
        font-weight: 600;
        color: {t.text_muted};
    }}
    QGroupBox::title {{
        subcontrol-origin: margin;
        left: 10px;
        padding: 0 6px;
    }}
    QProgressBar {{
        background-color: {t.surface};
        border: 1px solid {t.border};
        border-radius: 5px;
        text-align: center;
        color: {t.text};
        height: 18px;
    }}
    QProgressBar::chunk {{
        background-color: {t.accent};
        border-radius: 4px;
    }}
    QFrame#TransportBar {{
        background-color: {t.bg_alt};
        border-top: 1px solid {t.border};
    }}
    QFrame#NowPlayingCard {{
        background-color: {t.surface};
        border: 1px solid {t.border};
        border-radius: 8px;
    }}
    QLabel#MutedLabel {{
        color: {t.text_muted};
    }}
    QLabel#BadgeLabel {{
        background-color: {t.accent};
        color: {accent_fg};
        font-weight: 700;
        font-size: 8.5pt;
        padding: 2px 7px;
        border-radius: 4px;
    }}
    """
