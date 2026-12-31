//! CamCam — clean-room EOS webcam with a real-time denoise/upscale stack.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autostart;
mod hotkey;
mod instance;
mod theme;
mod tray;
mod vcam;

use std::sync::Arc;

fn window_icon() -> Arc<egui::IconData> {
    let (rgba, width, height) = camcam_brand::logo_rgba(256);
    Arc::new(egui::IconData {
        rgba,
        width,
        height,
    })
}

fn main() -> eframe::Result<()> {
    if !instance::claim_primary() {
        return Ok(());
    }
    let start_hidden = std::env::args().skip(1).any(|arg| {
        matches!(
            arg.trim().to_ascii_lowercase().as_str(),
            "/minimize" | "/minimized" | "--tray" | "--minimize" | "--minimized"
        )
    });
    let icon = window_icon();

    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([1180.0, 800.0])
        .with_min_inner_size([1000.0, 680.0])
        .with_title("Cam | JD")
        .with_decorations(false)
        .with_active(false)
        .with_app_id("camcam")
        .with_icon(icon.clone());

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Cam | JD",
        options,
        Box::new(move |cc| Ok(Box::new(app::CamCamApp::new(cc, start_hidden, icon.clone())))),
    )
}
