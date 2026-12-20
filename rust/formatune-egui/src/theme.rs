use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Visuals};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreset {
    FormatuneDark,
    CatppuccinMocha,
    CatppuccinMacchiato,
    CatppuccinFrappe,
    TokyoNight,
    CatppuccinLatte,
}

impl Default for ThemePreset {
    fn default() -> Self {
        Self::FormatuneDark
    }
}

impl ThemePreset {
    pub const ALL: [ThemePreset; 6] = [
        ThemePreset::FormatuneDark,
        ThemePreset::CatppuccinMocha,
        ThemePreset::CatppuccinMacchiato,
        ThemePreset::CatppuccinFrappe,
        ThemePreset::TokyoNight,
        ThemePreset::CatppuccinLatte,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::FormatuneDark => "Formatune Dark",
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::CatppuccinMacchiato => "Catppuccin Macchiato",
            Self::CatppuccinFrappe => "Catppuccin Frappe",
            Self::TokyoNight => "Tokyo Night",
            Self::CatppuccinLatte => "Catppuccin Latte (Light)",
        }
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            Self::FormatuneDark => ThemePalette {
                is_dark: true,
                bg_deep: Color32::from_rgb(0x0E, 0x11, 0x1B),
                bg_surface: Color32::from_rgb(0x14, 0x19, 0x27),
                bg_card: Color32::from_rgb(0x1A, 0x20, 0x33),
                bg_elevated: Color32::from_rgb(0x23, 0x2B, 0x44),
                bg_input: Color32::from_rgb(0x11, 0x15, 0x22),
                bg_viz: Color32::from_rgb(0x0A, 0x0D, 0x16),
                border: Color32::from_rgb(0x29, 0x32, 0x4C),
                accent: Color32::from_rgb(0x26, 0x56, 0xFF),
                accent_soft: Color32::from_rgb(0x5B, 0x84, 0xFF),
                secondary: Color32::from_rgb(0xFF, 0x57, 0x38),
                text_primary: Color32::from_rgb(0xF5, 0xF5, 0xF7),
                text_muted: Color32::from_rgb(0x94, 0xA0, 0xB8),
            },
            Self::CatppuccinMocha => ThemePalette {
                is_dark: true,
                bg_deep: Color32::from_rgb(0x11, 0x11, 0x1B),     // Crust
                bg_surface: Color32::from_rgb(0x18, 0x18, 0x25),  // Mantle
                bg_card: Color32::from_rgb(0x1E, 0x1E, 0x2E),     // Base
                bg_elevated: Color32::from_rgb(0x31, 0x32, 0x44), // Surface0
                bg_input: Color32::from_rgb(0x18, 0x18, 0x25),
                bg_viz: Color32::from_rgb(0x11, 0x11, 0x1B),
                border: Color32::from_rgb(0x45, 0x47, 0x5A),      // Surface1
                accent: Color32::from_rgb(0x89, 0xB4, 0xFA),      // Blue
                accent_soft: Color32::from_rgb(0xB4, 0xBE, 0xFE), // Lavender
                secondary: Color32::from_rgb(0xFA, 0xB3, 0x87),   // Peach
                text_primary: Color32::from_rgb(0xCD, 0xD6, 0xF4),// Text
                text_muted: Color32::from_rgb(0xA6, 0xAD, 0xC8),  // Subtext0
            },
            Self::CatppuccinMacchiato => ThemePalette {
                is_dark: true,
                bg_deep: Color32::from_rgb(0x18, 0x19, 0x26),
                bg_surface: Color32::from_rgb(0x1E, 0x20, 0x30),
                bg_card: Color32::from_rgb(0x24, 0x27, 0x3A),
                bg_elevated: Color32::from_rgb(0x36, 0x3A, 0x4F),
                bg_input: Color32::from_rgb(0x1E, 0x20, 0x30),
                bg_viz: Color32::from_rgb(0x18, 0x19, 0x26),
                border: Color32::from_rgb(0x49, 0x4D, 0x64),
                accent: Color32::from_rgb(0x8A, 0xAD, 0xF4),
                accent_soft: Color32::from_rgb(0xB7, 0xBD, 0xF8),
                secondary: Color32::from_rgb(0xF5, 0xA9, 0x7F),
                text_primary: Color32::from_rgb(0xCA, 0xD3, 0xF5),
                text_muted: Color32::from_rgb(0xA5, 0xAD, 0xCB),
            },
            Self::CatppuccinFrappe => ThemePalette {
                is_dark: true,
                bg_deep: Color32::from_rgb(0x23, 0x26, 0x34),
                bg_surface: Color32::from_rgb(0x29, 0x2C, 0x3C),
                bg_card: Color32::from_rgb(0x30, 0x34, 0x46),
                bg_elevated: Color32::from_rgb(0x41, 0x45, 0x59),
                bg_input: Color32::from_rgb(0x29, 0x2C, 0x3C),
                bg_viz: Color32::from_rgb(0x23, 0x26, 0x34),
                border: Color32::from_rgb(0x51, 0x57, 0x6D),
                accent: Color32::from_rgb(0x8C, 0xAA, 0xEE),
                accent_soft: Color32::from_rgb(0xBA, 0xBB, 0xF1),
                secondary: Color32::from_rgb(0xEF, 0x9F, 0x76),
                text_primary: Color32::from_rgb(0xC6, 0xD0, 0xF5),
                text_muted: Color32::from_rgb(0xA5, 0xAD, 0xCE),
            },
            Self::TokyoNight => ThemePalette {
                is_dark: true,
                bg_deep: Color32::from_rgb(0x16, 0x16, 0x1E),
                bg_surface: Color32::from_rgb(0x1A, 0x1B, 0x26),
                bg_card: Color32::from_rgb(0x24, 0x28, 0x3B),
                bg_elevated: Color32::from_rgb(0x2F, 0x35, 0x4D),
                bg_input: Color32::from_rgb(0x16, 0x16, 0x1E),
                bg_viz: Color32::from_rgb(0x12, 0x13, 0x1B),
                border: Color32::from_rgb(0x3B, 0x42, 0x61),
                accent: Color32::from_rgb(0x7A, 0xA2, 0xF7),
                accent_soft: Color32::from_rgb(0x7D, 0xCF, 0xFF),
                secondary: Color32::from_rgb(0xFF, 0x9E, 0x64),
                text_primary: Color32::from_rgb(0xC0, 0xCA, 0xF5),
                text_muted: Color32::from_rgb(0x8C, 0x96, 0xB8),
            },
            Self::CatppuccinLatte => ThemePalette {
                is_dark: false,
                bg_deep: Color32::from_rgb(0xDC, 0xE0, 0xE8),     // Crust
                bg_surface: Color32::from_rgb(0xE6, 0xE9, 0xEF),  // Mantle
                bg_card: Color32::from_rgb(0xEF, 0xF1, 0xF5),     // Base
                bg_elevated: Color32::from_rgb(0xCC, 0xD0, 0xDA), // Surface0
                bg_input: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                bg_viz: Color32::from_rgb(0x1A, 0x1E, 0x2C),      // Keep visualizer dark for crisp scope contrast
                border: Color32::from_rgb(0xBC, 0xC0, 0xCC),      // Surface1
                accent: Color32::from_rgb(0x1E, 0x66, 0xF5),      // Blue
                accent_soft: Color32::from_rgb(0x72, 0x87, 0xFD), // Lavender
                secondary: Color32::from_rgb(0xFE, 0x64, 0x0B),   // Peach
                text_primary: Color32::from_rgb(0x4C, 0x4F, 0x69),// Text
                text_muted: Color32::from_rgb(0x6C, 0x6F, 0x85),  // Subtext0
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub bg_deep: Color32,
    pub bg_surface: Color32,
    pub bg_card: Color32,
    pub bg_elevated: Color32,
    pub bg_input: Color32,
    pub bg_viz: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub secondary: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
}

impl ThemePalette {
    pub fn on_accent(&self) -> Color32 {
        // Compute luminance to ensure readable foreground text on accent buttons
        let lum = 0.299 * self.accent.r() as f32
            + 0.587 * self.accent.g() as f32
            + 0.114 * self.accent.b() as f32;
        if lum > 155.0 {
            Color32::from_rgb(0x11, 0x11, 0x1B)
        } else {
            Color32::from_rgb(0xF8, 0xFA, 0xFC)
        }
    }
}

pub const CHANNEL_COLORS: [Color32; 16] = [
    Color32::from_rgb(0x4F, 0x86, 0xFF),
    Color32::from_rgb(0xFF, 0x6B, 0x4A),
    Color32::from_rgb(0x38, 0xD3, 0x9F),
    Color32::from_rgb(0xFF, 0xC1, 0x45),
    Color32::from_rgb(0xA6, 0x6C, 0xFF),
    Color32::from_rgb(0x33, 0xC9, 0xF5),
    Color32::from_rgb(0xFF, 0x5E, 0x9C),
    Color32::from_rgb(0x8B, 0xE0, 0x4E),
    Color32::from_rgb(0xFF, 0x92, 0x48),
    Color32::from_rgb(0x63, 0xA4, 0xFF),
    Color32::from_rgb(0xE8, 0x79, 0xF9),
    Color32::from_rgb(0x2D, 0xD4, 0xBF),
    Color32::from_rgb(0xFB, 0x71, 0x85),
    Color32::from_rgb(0xFA, 0xCC, 0x15),
    Color32::from_rgb(0x81, 0x8C, 0xF8),
    Color32::from_rgb(0x4A, 0xDE, 0x80),
];

pub fn channel_color(index: usize) -> Color32 {
    CHANNEL_COLORS[index % CHANNEL_COLORS.len()]
}

pub fn apply_theme(ctx: &egui::Context, preset: ThemePreset) {
    let p = preset.palette();
    let mut visuals = if p.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.dark_mode = p.is_dark;
    visuals.window_fill = p.bg_surface;
    visuals.panel_fill = p.bg_deep;
    visuals.faint_bg_color = p.bg_card;
    visuals.extreme_bg_color = p.bg_input;
    visuals.code_bg_color = p.bg_card;
    visuals.override_text_color = Some(p.text_primary);
    visuals.hyperlink_color = p.accent_soft;

    visuals.selection.bg_fill = p.accent;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.on_accent());

    visuals.widgets.noninteractive.bg_fill = p.bg_card;
    visuals.widgets.noninteractive.weak_bg_fill = p.bg_surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(7);

    visuals.widgets.inactive.bg_fill = p.bg_card;
    visuals.widgets.inactive.weak_bg_fill = p.bg_card;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);

    visuals.widgets.hovered.bg_fill = p.bg_elevated;
    visuals.widgets.hovered.weak_bg_fill = p.bg_elevated;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent_soft);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.4_f32, p.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);

    visuals.widgets.active.bg_fill = p.accent;
    visuals.widgets.active.weak_bg_fill = p.accent;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.on_accent());
    visuals.widgets.active.fg_stroke = Stroke::new(1.4_f32, p.on_accent());
    visuals.widgets.active.corner_radius = CornerRadius::same(7);

    visuals.widgets.open.bg_fill = p.bg_elevated;
    visuals.widgets.open.weak_bg_fill = p.bg_elevated;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text_primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(7);

    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.window_stroke = Stroke::new(1.0_f32, p.border);
    visuals.slider_trailing_fill = true;

    let target_theme = if p.is_dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(target_theme);
    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Light, visuals.clone());
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.slider_width = 150.0;
    style.spacing.slider_rail_height = 6.0;
    style.spacing.interact_size.y = 24.0;
    ctx.set_style(style);
}

pub fn dock_style(ctx: &egui::Context, preset: ThemePreset) -> egui_dock::Style {
    let p = preset.palette();
    let mut style = egui_dock::Style::from_egui(ctx.style().as_ref());
    style.main_surface_border_stroke = Stroke::new(1.0_f32, p.border);
    style.dock_area_padding = Some(egui::Margin::same(6));
    style.separator.width = 4.0;
    style.separator.color_idle = p.bg_deep;
    style.separator.color_hovered = p.accent_soft;
    style.separator.color_dragged = p.accent;
    style.tab_bar.bg_fill = p.bg_surface;
    style.tab_bar.height = 28.0;
    style.tab_bar.hline_color = p.border;
    style.tab.tab_body.bg_fill = p.bg_card;
    style.tab.tab_body.stroke = Stroke::new(1.0_f32, p.border);
    style.tab.tab_body.inner_margin = egui::Margin::same(10);
    style.tab.active.bg_fill = p.bg_card;
    style.tab.active.text_color = p.text_primary;
    style.tab.active.outline_color = p.border;
    style.tab.focused.bg_fill = p.bg_card;
    style.tab.focused.text_color = p.accent_soft;
    style.tab.focused.outline_color = p.accent;
    style.tab.inactive.bg_fill = p.bg_surface;
    style.tab.inactive.text_color = p.text_muted;
    style.tab.inactive.outline_color = Color32::TRANSPARENT;
    style.tab.hovered.bg_fill = p.bg_elevated;
    style.tab.hovered.text_color = p.text_primary;
    style.tab.hovered.outline_color = p.border;
    style
}

pub fn install_cjk_fonts(ctx: &egui::Context) {
    let candidates: &[&str] = &[
        r"C:\Windows\Fonts\YuGothM.ttc",
        r"C:\Windows\Fonts\meiryo.ttc",
        r"C:\Windows\Fonts\YuGothR.ttc",
        r"C:\Windows\Fonts\msgothic.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
    ];

    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let mut fonts = FontDefinitions::default();
            fonts.font_data.insert(
                "system_cjk".to_owned(),
                FontData::from_owned(bytes).into(),
            );
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "system_cjk".to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push("system_cjk".to_owned());
            ctx.set_fonts(fonts);
            return;
        }
    }
}
