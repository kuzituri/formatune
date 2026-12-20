#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod audio;
mod config;
mod theme;
mod visualizers;

use eframe::egui;

fn load_app_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Formatune")
        .with_inner_size([1240.0, 800.0])
        .with_min_inner_size([880.0, 580.0])
        .with_drag_and_drop(true);

    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Formatune",
        options,
        Box::new(|cc| {
            theme::install_cjk_fonts(&cc.egui_ctx);
            theme::apply_theme(&cc.egui_ctx);
            Ok(Box::new(app::FormatuneApp::new()))
        }),
    )
}
