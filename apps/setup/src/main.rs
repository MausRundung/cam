//! CamCam setup executable: `--silent` installs without a window,
//! `--uninstall` (optionally with `--silent`) removes the app.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod install;
mod ui;

use std::io::Write;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let silent = args.iter().any(|arg| arg == "--silent");
    let uninstall = args.iter().any(|arg| arg == "--uninstall");

    if silent {
        let code = if uninstall {
            silent_uninstall()
        } else {
            silent_install(&args)
        };
        std::process::exit(code);
    }

    let (rgba, width, height) = camcam_brand::logo_rgba(256);
    let icon = std::sync::Arc::new(egui::IconData {
        rgba,
        width,
        height,
    });
    if let Err(error) = ui::run(icon, uninstall) {
        eprintln!("[setup] {error}");
    }
}

fn log_path() -> PathBuf {
    std::env::temp_dir().join("camcam-setup.log")
}

fn log_line(text: &str) {
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
    {
        let _ = writeln!(file, "{text}");
    }
    eprintln!("{text}");
}

fn silent_install(args: &[String]) -> i32 {
    let options = install::Options {
        autostart: !args.iter().any(|arg| arg == "--no-autostart"),
        desktop_shortcut: !args.iter().any(|arg| arg == "--no-desktop-shortcut"),
    };
    match install::install(&options) {
        Ok(outcome) => {
            log_line(&format!("[setup] installed to {}", outcome.dir.display()));
            for warning in &outcome.warnings {
                log_line(&format!("[setup] warning: {warning}"));
            }
            0
        }
        Err(error) => {
            log_line(&format!("[setup] install failed: {error}"));
            1
        }
    }
}

fn silent_uninstall() -> i32 {
    match install::uninstall() {
        Ok(warnings) => {
            log_line("[setup] uninstalled");
            for warning in &warnings {
                log_line(&format!("[setup] warning: {warning}"));
            }
            0
        }
        Err(error) => {
            log_line(&format!("[setup] uninstall failed: {error}"));
            1
        }
    }
}
