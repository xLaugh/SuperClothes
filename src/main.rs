#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use superclothes::interface::{Application, LOGO};
use std::path::PathBuf;

fn icone() -> egui::IconData {
    eframe::icon_data::from_png_bytes(LOGO).expect("logo intégré")
}

fn main() -> eframe::Result {
    let demande = std::env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SuperClothes")
            .with_icon(icone())
            .with_inner_size([1480.0, 880.0])
            // La barre du logiciel remplace celle de Windows.
            .with_decorations(false)
            .with_has_shadow(true)
            .with_min_inner_size([1040.0, 640.0]),
        centered: true,
        ..Default::default()
    };
    eframe::run_native("SuperClothes", options, Box::new(|cc| Ok(Box::new(Application::new(&cc.egui_ctx, demande)))))
}
