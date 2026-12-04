//! Minimal setup window: install, reinstall and remove CamCam.

use std::sync::Arc;

use egui::{Color32, RichText, TextureHandle};

use crate::install;

const BG: Color32 = Color32::from_rgb(0x14, 0x14, 0x16);
const SURFACE: Color32 = Color32::from_rgb(0x1B, 0x1B, 0x1E);
const BORDER: Color32 = Color32::from_rgb(0x2C, 0x2C, 0x31);
const INK: Color32 = Color32::from_rgb(0xF4, 0xF4, 0xF5);
const MUTED: Color32 = Color32::from_rgb(0x96, 0x96, 0x9D);
const ACCENT: Color32 = Color32::from_rgb(0xDE, 0x00, 0x78);
const RED: Color32 = Color32::from_rgb(0xFF, 0x4D, 0x4D);
const GREEN: Color32 = Color32::from_rgb(0x3D, 0xDC, 0x84);
const AMBER: Color32 = Color32::from_rgb(0xF5, 0xB5, 0x42);

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Install,
    Remove,
}

enum Phase {
    Idle,
    Done(String),
    Failed(String),
}

pub fn run(icon: Arc<egui::IconData>, uninstall: bool) -> eframe::Result<()> {
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([520.0, 470.0])
        .with_resizable(false)
        .with_title("Cam | JD Setup")
        .with_icon(icon);
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Cam | JD Setup",
        options,
        Box::new(move |cc| Ok(Box::new(SetupApp::new(cc, uninstall)))),
    )
}

struct SetupApp {
    view: View,
    installed: bool,
    autostart: bool,
    desktop_shortcut: bool,
    phase: Phase,
    logo: TextureHandle,
}

impl SetupApp {
    fn new(cc: &eframe::CreationContext<'_>, uninstall: bool) -> Self {
        install_style(&cc.egui_ctx);
        let (rgba, width, height) = camcam_brand::logo_rgba(256);
        let logo = cc.egui_ctx.load_texture(
            "camcam-logo",
            egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba),
            egui::TextureOptions::LINEAR,
        );
        let installed = install::is_installed();
        let phase = if install::payload_ready() {
            Phase::Idle
        } else {
            Phase::Failed(
                "This setup has no app payload. Build the workspace in release mode and rebuild the installer."
                    .to_owned(),
            )
        };
        Self {
            view: if uninstall {
                View::Remove
            } else {
                View::Install
            },
            installed,
            autostart: install::autostart_enabled(),
            desktop_shortcut: true,
            phase,
            logo,
        }
    }

    fn options(&self) -> install::Options {
        install::Options {
            autostart: self.autostart,
            desktop_shortcut: self.desktop_shortcut,
        }
    }

    fn run_install(&mut self) {
        match install::install(&self.options()) {
            Ok(outcome) => {
                self.installed = true;
                self.autostart = install::autostart_enabled();
                let mut message = format!("Cam | JD {} is installed.", install::VERSION);
                for warning in &outcome.warnings {
                    message.push_str("\n");
                    message.push_str(warning);
                }
                self.phase = Phase::Done(message);
            }
            Err(error) => self.phase = Phase::Failed(error),
        }
    }

    fn run_uninstall(&mut self) {
        match install::uninstall() {
            Ok(warnings) => {
                self.installed = false;
                self.autostart = false;
                let mut message = "Cam | JD was removed from this PC.".to_owned();
                for warning in &warnings {
                    message.push_str("\n");
                    message.push_str(warning);
                }
                self.phase = Phase::Done(message);
            }
            Err(error) => self.phase = Phase::Failed(error),
        }
    }
}

impl eframe::App for SetupApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(egui::Margin::same(28)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.image((self.logo.id(), egui::vec2(58.0, 58.0)));
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Cam | JD").size(26.0).strong().color(INK));
                        ui.label(
                            RichText::new(format!("Setup · version {}", install::VERSION))
                                .size(12.0)
                                .color(MUTED),
                        );
                    });
                });

                ui.add_space(22.0);
                match self.view {
                    View::Install => self.install_body(ui, ctx),
                    View::Remove => self.remove_body(ui, ctx),
                }
            });
    }
}

impl SetupApp {
    fn install_body(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(
            RichText::new(
                "Installs Cam | JD for this Windows user into your local programs folder. No administrator rights are needed.",
            )
            .size(13.0)
            .color(MUTED),
        );
        ui.add_space(18.0);

        ui.scope(|ui| {
            ui.visuals_mut().widgets.inactive.bg_fill = SURFACE;
            ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, BORDER);
            ui.visuals_mut().selection.bg_fill = ACCENT;
            ui.checkbox(
                &mut self.autostart,
                RichText::new("Start Cam | JD with Windows")
                    .size(13.5)
                    .color(INK),
            );
            ui.add_space(6.0);
            ui.checkbox(
                &mut self.desktop_shortcut,
                RichText::new("Put a Cam | JD shortcut on the desktop")
                    .size(13.5)
                    .color(INK),
            );
        });

        ui.add_space(20.0);
        match &self.phase {
            Phase::Done(message) => {
                let ok = self.installed;
                let (lines, warnings) = split_warnings(message);
                ui.label(
                    RichText::new(lines)
                        .size(13.0)
                        .color(if ok { GREEN } else { AMBER }),
                );
                for warning in warnings {
                    ui.label(RichText::new(warning).size(11.5).color(AMBER));
                }
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if ok {
                        if primary(ui, "Open Cam | JD").clicked() {
                            let _ = std::process::Command::new(install::installed_exe()).spawn();
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if secondary(ui, "Close").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    } else {
                        if primary(ui, "Close").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if secondary(ui, "Install again").clicked() {
                            self.phase = Phase::Idle;
                        }
                    }
                });
            }
            Phase::Failed(error) => {
                ui.label(RichText::new(error).size(12.5).color(RED));
                ui.add_space(12.0);
                if primary(ui, "Try again").clicked() {
                    self.run_install();
                }
            }
            Phase::Idle => {
                ui.horizontal(|ui| {
                    let label = if self.installed {
                        "Reinstall Cam | JD"
                    } else {
                        "Install Cam | JD"
                    };
                    if primary(ui, label).clicked() {
                        self.run_install();
                    }
                    if self.installed {
                        if secondary(ui, "Open Cam | JD").clicked() {
                            let _ = std::process::Command::new(install::installed_exe()).spawn();
                        }
                        if secondary(ui, "Uninstall").clicked() {
                            self.view = View::Remove;
                            self.phase = Phase::Idle;
                        }
                    }
                });
                if self.installed {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(format!("Installed at {}", install::install_dir().display()))
                            .size(11.5)
                            .color(MUTED),
                    );
                }
            }
        }
    }

    fn remove_body(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(
            RichText::new("Remove Cam | JD from this PC?")
                .size(19.0)
                .strong()
                .color(INK),
        );
        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "The app, its shortcuts, the autostart entry and the CamCam virtual camera registration are removed. Your pipeline settings are kept.",
            )
            .size(13.0)
            .color(MUTED),
        );
        ui.add_space(20.0);
        match &self.phase {
            Phase::Done(message) => {
                let warnings = split_warnings(message).1;
                ui.label(
                    RichText::new("Cam | JD was removed from this PC.")
                        .size(13.0)
                        .color(GREEN),
                );
                for warning in warnings {
                    ui.label(RichText::new(warning).size(11.5).color(AMBER));
                }
                ui.add_space(14.0);
                if primary(ui, "Close").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Phase::Failed(error) => {
                ui.label(RichText::new(error).size(12.5).color(RED));
                ui.add_space(12.0);
                if primary(ui, "Try again").clicked() {
                    self.run_uninstall();
                }
            }
            Phase::Idle => {
                if !self.installed {
                    ui.label(
                        RichText::new("Cam | JD is not installed.")
                            .size(13.0)
                            .color(MUTED),
                    );
                    ui.add_space(12.0);
                    if primary(ui, "Close").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                } else {
                    ui.horizontal(|ui| {
                        if primary(ui, "Remove Cam | JD").clicked() {
                            self.run_uninstall();
                        }
                        if secondary(ui, "Cancel").clicked() {
                            self.view = View::Install;
                        }
                    });
                }
            }
        }
    }
}

fn split_warnings(message: &str) -> (String, Vec<String>) {
    let mut lines = message.lines();
    let first = lines.next().unwrap_or_default().to_owned();
    (first, lines.map(str::to_owned).collect())
}

fn primary(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .size(13.5)
                .strong()
                .color(Color32::WHITE),
        )
        .fill(ACCENT)
        .corner_radius(8.0)
        .min_size(egui::vec2(0.0, 36.0)),
    )
}

fn secondary(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(13.0).color(INK))
            .fill(SURFACE)
            .stroke(egui::Stroke::new(1.0_f32, BORDER))
            .corner_radius(8.0)
            .min_size(egui::vec2(0.0, 36.0)),
    )
}

fn install_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.panel_fill = BG;
    style.visuals.window_fill = BG;
    style.visuals.override_text_color = Some(INK);
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    ctx.set_style(style);
}
