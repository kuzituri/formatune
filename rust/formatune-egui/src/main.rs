#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod audio;
mod config;
mod theme;
mod visualizers;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Formatune")
            .with_inner_size([1240.0, 800.0])
            .with_min_inner_size([880.0, 580.0])
            .with_drag_and_drop(true),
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
