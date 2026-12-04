//! CamCam — clean-room EOS webcam with a real-time denoise/upscale stack.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autostart;
mod instance;
mod theme;
mod tray;
mod vcam;

use std::sync::Arc;

fn window_icon() -> Arc<egui::IconData> {
    let size = 256usize;
    let mut rgba = vec![0u8; size * size * 4];
    let half = size as f32 / 2.0;
    let reach = half - 5.0;
    let corner = 54.0;
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5 - half;
            let py = y as f32 + 0.5 - half;
            let qx = px.abs() - (reach - corner);
            let qy = py.abs() - (reach - corner);
            let outside = qx.max(0.0).hypot(qy.max(0.0));
            let inside = qx.max(qy).min(0.0);
            let distance = outside + inside - corner;
            let coverage = (0.75 - distance).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }

            let radial = (px * px + py * py).sqrt();
            let mut color = [0x14u8, 0x14, 0x16];
            let ring = (1.0 - (radial - 74.0).abs() / 8.0).clamp(0.0, 1.0);
            if ring > 0.0 {
                color = blend(color, [0xDE, 0x00, 0x78], ring);
            }
            if radial < 27.0 {
                color = [0x37, 0x58, 0xFF];
            } else if radial < 31.0 {
                let edge = (31.0 - radial) / 4.0;
                color = blend([0x14, 0x14, 0x16], [0x37, 0x58, 0xFF], edge);
            }
            let glint = if (px + 26.0).hypot(py + 26.0) < 7.0 {
                0.85
            } else {
                0.0
            };
            if glint > 0.0 {
                color = blend(color, [0xF4, 0xF4, 0xF5], glint);
            }

            let i = (y * size + x) * 4;
            rgba[i] = color[0];
            rgba[i + 1] = color[1];
            rgba[i + 2] = color[2];
            rgba[i + 3] = (coverage * 255.0) as u8;
        }
    }

    Arc::new(egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    })
}

fn blend(base: [u8; 3], tint: [u8; 3], amount: f32) -> [u8; 3] {
    let amount = amount.clamp(0.0, 1.0);
    let mix = |a: u8, b: u8| {
        (a as f32 * (1.0 - amount) + b as f32 * amount)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [mix(base[0], tint[0]), mix(base[1], tint[1]), mix(base[2], tint[2])]
}

fn main() -> eframe::Result<()> {
    if !instance::claim_primary() {
        return Ok(());
    }
    let start_hidden = std::env::args().any(|arg| arg == "--minimized");
    let icon = window_icon();

    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([1180.0, 800.0])
        .with_min_inner_size([1000.0, 680.0])
        .with_title("CamCam")
        .with_decorations(false)
        .with_app_id("camcam")
        .with_visible(!start_hidden)
        .with_icon(icon.clone());

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "CamCam",
        options,
        Box::new(move |cc| Ok(Box::new(app::CamCamApp::new(cc, start_hidden, icon.clone())))),
    )
}
