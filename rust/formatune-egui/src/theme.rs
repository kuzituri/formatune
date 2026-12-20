use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Visuals};

// Formatune brand palette (@minimal_gradient)
pub const BG_DEEP: Color32 = Color32::from_rgb(0x0E, 0x11, 0x1B); // #0E111B deep midnight navy
pub const BG_SURFACE: Color32 = Color32::from_rgb(0x14, 0x19, 0x27);
pub const BG_CARD: Color32 = Color32::from_rgb(0x1A, 0x20, 0x33);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(0x23, 0x2B, 0x44);
pub const BG_INPUT: Color32 = Color32::from_rgb(0x11, 0x15, 0x22);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x29, 0x32, 0x4C);

pub const ACCENT_COBALT: Color32 = Color32::from_rgb(0x26, 0x56, 0xFF); // #2656FF cobalt blue
pub const ACCENT_COBALT_LIGHT: Color32 = Color32::from_rgb(0x5B, 0x84, 0xFF);
pub const ACCENT_CORAL: Color32 = Color32::from_rgb(0xFF, 0x57, 0x38); // #FF5738 coral orange
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xF5, 0xF5, 0xF7); // #F5F5F7 soft off-white
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x94, 0xA0, 0xB8);

pub const CHANNEL_COLORS: [Color32; 16] = [
    Color32::from_rgb(0x4F, 0x86, 0xFF), // Cobalt sky
    Color32::from_rgb(0xFF, 0x6B, 0x4A), // Coral
    Color32::from_rgb(0x38, 0xD3, 0x9F), // Mint
    Color32::from_rgb(0xFF, 0xC1, 0x45), // Amber
    Color32::from_rgb(0xA6, 0x6C, 0xFF), // Violet
    Color32::from_rgb(0x33, 0xC9, 0xF5), // Cyan
    Color32::from_rgb(0xFF, 0x5E, 0x9C), // Rose
    Color32::from_rgb(0x8B, 0xE0, 0x4E), // Lime
    Color32::from_rgb(0xFF, 0x92, 0x48), // Tangerine
    Color32::from_rgb(0x63, 0xA4, 0xFF), // Azure
    Color32::from_rgb(0xE8, 0x79, 0xF9), // Orchid
    Color32::from_rgb(0x2D, 0xD4, 0xBF), // Teal
    Color32::from_rgb(0xFB, 0x71, 0x85), // Flamingo
    Color32::from_rgb(0xFA, 0xCC, 0x15), // Gold
    Color32::from_rgb(0x81, 0x8C, 0xF8), // Indigo
    Color32::from_rgb(0x4A, 0xDE, 0x80), // Emerald
];

pub fn channel_color(index: usize) -> Color32 {
    CHANNEL_COLORS[index % CHANNEL_COLORS.len()]
}

pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.dark_mode = true;
    visuals.window_fill = BG_SURFACE;
    visuals.panel_fill = BG_DEEP;
    visuals.faint_bg_color = BG_CARD;
    visuals.extreme_bg_color = BG_INPUT;
    visuals.code_bg_color = BG_CARD;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.hyperlink_color = ACCENT_COBALT_LIGHT;

    visuals.selection.bg_fill = ACCENT_COBALT;
    visuals.selection.stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.weak_bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = BG_CARD;
    visuals.widgets.inactive.weak_bg_fill = BG_CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = BG_ELEVATED;
    visuals.widgets.hovered.weak_bg_fill = BG_ELEVATED;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT_COBALT_LIGHT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = ACCENT_COBALT;
    visuals.widgets.active.weak_bg_fill = ACCENT_COBALT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, TEXT_PRIMARY);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    visuals.widgets.open.bg_fill = BG_ELEVATED;
    visuals.widgets.open.weak_bg_fill = BG_ELEVATED;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT_COBALT);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.open.corner_radius = CornerRadius::same(8);

    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.slider_trailing_fill = true;

    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Light, visuals.clone());
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 7.0);
    style.spacing.button_padding = egui::vec2(11.0, 5.5);
    style.spacing.slider_width = 160.0;
    style.spacing.slider_rail_height = 6.0;
    style.spacing.interact_size.y = 26.0;
    ctx.set_style(style);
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
            // Put CJK system font first for Proportional so Japanese and Latin glyphs share one clean baseline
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
