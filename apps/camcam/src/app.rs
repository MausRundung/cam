use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use std::sync::atomic::{AtomicBool, Ordering};

use camcam_capture::screen::{ScreenCapture, ScreenFrame, ScreenTarget, SourceOption};
use camcam_capture::LiveView;
use camcam_core::{ComposeConfig, ComposeCorner, Frame, OverlayFrame, PipelineConfig, UpscaleMode};
use camcam_gpu::GpuPipeline;
use camcam_pipeline::Processor;
use raw_window_handle::HasWindowHandle;
use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Id, Layout, Margin, Rect, Sense,
    Stroke, StrokeKind, TextureOptions, Vec2, ViewportCommand, pos2, vec2,
};

use crate::theme::{self, Icon};
use crate::vcam;
use crate::{autostart, hotkey, tray};

const OFFLINE_PNG: &[u8] = include_bytes!("../assets/offline.png");
const PAUSED_PNG: &[u8] = include_bytes!("../assets/paused.png");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Preview,
    Processing,
    Camera,
    Output,
    Settings,
}

impl Tab {
    const ALL: [Tab; 5] = [
        Tab::Preview,
        Tab::Processing,
        Tab::Camera,
        Tab::Output,
        Tab::Settings,
    ];

    fn label(self) -> &'static str {
        match self {
            Tab::Preview => "Preview",
            Tab::Processing => "Processing",
            Tab::Camera => "Camera",
            Tab::Output => "Output",
            Tab::Settings => "Settings",
        }
    }
}

enum WorkerCmd {
    Config(PipelineConfig),
    Publish(bool),
    Active(bool),
    Compose(Option<ComposeConfig>),
}

#[derive(Clone, Debug, PartialEq)]
enum FeedState {
    Idle,
    Connecting,
    Live,
    Error(String),
}

impl FeedState {
    fn label(&self) -> &'static str {
        match self {
            FeedState::Idle => "IDLE",
            FeedState::Connecting => "CONNECTING",
            FeedState::Live => "LIVE",
            FeedState::Error(_) => "FEED ERROR",
        }
    }
}

struct Sample {
    raw: Arc<Frame>,
    out: Arc<Frame>,
    fps: f32,
    process_ms: f32,
    capture_ms: f32,
    decode_ms: f32,
    backend: Arc<str>,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Saved {
    config: PipelineConfig,
    compare: bool,
    start_paused: bool,
    publish: bool,
    start_minimized: bool,
    close_to_tray: bool,
    auto_register: bool,
    compose: bool,
    screen_target: Option<ScreenTarget>,
    compose_corner: ComposeCorner,
    compose_inset: f32,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            config: PipelineConfig::default(),
            compare: true,
            start_paused: false,
            publish: false,
            start_minimized: true,
            close_to_tray: true,
            auto_register: true,
            compose: false,
            screen_target: None,
            compose_corner: ComposeCorner::TopRight,
            compose_inset: 0.24,
        }
    }
}

pub struct CamCamApp {
    tab: Tab,
    cfg: PipelineConfig,
    sent_cfg: PipelineConfig,
    cmd_tx: Sender<WorkerCmd>,
    samples: Receiver<Sample>,
    feed: FeedState,
    feed_rx: Receiver<FeedState>,
    raw_tex: Option<egui::TextureHandle>,
    out_tex: Option<egui::TextureHandle>,
    logo_tex: egui::TextureHandle,
    raw_dims: (u32, u32),
    out_dims: (u32, u32),
    last_out: Option<Arc<Frame>>,
    fps: f32,
    process_ms: f32,
    capture_ms: f32,
    decode_ms: f32,
    backend: String,
    paused: bool,
    paused_flag: Arc<AtomicBool>,
    compare: bool,
    split: f32,
    start_paused: bool,
    compose: bool,
    corner: ComposeCorner,
    inset: f32,
    screen_target: Option<ScreenTarget>,
    screen: Option<ScreenCapture>,
    screen_sources: Vec<SourceOption>,
    screen_error: Option<String>,
    screen_attempt: Instant,
    latest_screen: Arc<Mutex<Option<Arc<ScreenFrame>>>>,
    offline_tex: Option<egui::TextureHandle>,
    paused_tex: Option<egui::TextureHandle>,
    publish: bool,
    registered: bool,
    dll_available: bool,
    vcam_ready: bool,
    vcam_error: Option<String>,
    vcam_hint: Option<String>,
    probe: camcam_capture::ProbeResult,
    scanning: bool,
    probe_rx: Receiver<camcam_capture::ProbeResult>,
    probe_wake: Sender<()>,
    worker_demand: bool,
    tray: Option<tray::Tray>,
    autostart: bool,
    start_minimized: bool,
    close_to_tray: bool,
    auto_register: bool,
    hidden: bool,
    minimized: bool,
    boot_park: u8,
    front_frames: u8,
    quitting: bool,
    last_input: Instant,
    ui_visible: Arc<AtomicBool>,
    toast: Option<(String, f64)>,
    snapshot: Option<PathBuf>,
    settings_path: PathBuf,
    saved_json: String,
    save_deadline: Option<Instant>,
}

impl CamCamApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        start_hidden: bool,
        icon: Arc<egui::IconData>,
    ) -> Self {
        theme::install(&cc.egui_ctx);
        let logo_tex = cc.egui_ctx.load_texture(
            "camcam-mark",
            egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            ),
            egui::TextureOptions::LINEAR,
        );

        let settings_path = settings_path();
        let saved = std::fs::read_to_string(&settings_path)
            .ok()
            .and_then(|text| serde_json::from_str::<Saved>(&text).ok())
            .unwrap_or_default();

        let autostart = autostart::is_enabled();
        let tray = match tray::install(&icon, autostart) {
            Ok(tray) => {
                tray::bind(&cc.egui_ctx);
                tray::spawn_listener();
                Some(tray)
            }
            Err(error) => {
                eprintln!("[tray] {error}");
                None
            }
        };

        let dll_available = vcam::dll_available();
        let mut registered = vcam::is_registered();
        let mut vcam_hint = None;
        if saved.auto_register && dll_available {
            match vcam::register() {
                Ok(hint) => {
                    registered = true;
                    vcam_hint = hint;
                }
                Err(error) => {
                    vcam_hint = Some(format!("Virtual camera registration failed: {error}"));
                }
            }
        }

        let (sink, vcam_error) = match vcam::Output::open() {
            Ok(output) => (Some(Arc::new(Mutex::new(output))), None),
            Err(error) => (None, Some(error)),
        };
        let vcam_ready = sink.is_some();
        let publish = saved.publish && registered;
        let paused_flag = Arc::new(AtomicBool::new(saved.start_paused));
        let latest_screen: Arc<Mutex<Option<Arc<ScreenFrame>>>> = Arc::new(Mutex::new(None));
        let hidden = start_hidden && tray.is_some();
        tray::set_visible(!hidden);
        let ui_visible = Arc::new(AtomicBool::new(!hidden));
        // USB probing wakes the UI only when the EOS appears or disappears,
        // so an idle window never repaints just to poll the bus.
        let (probe_tx, probe_rx) = mpsc::channel();
        let (probe_wake_tx, probe_wake_rx) = mpsc::channel::<()>();
        {
            let ctx = cc.egui_ctx.clone();
            let visible = ui_visible.clone();
            std::thread::spawn(move || {
                let mut last_sig = u64::MAX;
                let mut first = true;
                loop {
                    let manual = if first {
                        first = false;
                        false
                    } else {
                        probe_wake_rx.recv_timeout(Duration::from_secs(2)).is_ok()
                    };
                    if !visible.load(Ordering::Relaxed) {
                        continue;
                    }
                    let result = camcam_capture::probe();
                    let signature = if result.accessible {
                        result.devices.len() as u64 + 1
                    } else {
                        0
                    };
                    let changed = signature != last_sig;
                    last_sig = signature;
                    if probe_tx.send(result).is_err() {
                        break;
                    }
                    if (manual || changed) && visible.load(Ordering::Relaxed) {
                        ctx.request_repaint();
                    }
                }
            });
        }
        let (cmd_tx, samples, feed_rx) = spawn_worker(
            cc.egui_ctx.clone(),
            ui_visible.clone(),
            saved.config.clone(),
            sink,
            paused_flag.clone(),
            Arc::new(decode_card(OFFLINE_PNG)),
            Arc::new(decode_card(PAUSED_PNG)),
            latest_screen.clone(),
        );
        if publish {
            let _ = cmd_tx.send(WorkerCmd::Publish(true));
        }
        let initial_tab = match std::env::var("CAMCAM_TAB").as_deref() {
            Ok("output") => Tab::Output,
            Ok("processing") => Tab::Processing,
            Ok("camera") => Tab::Camera,
            Ok("settings") => Tab::Settings,
            _ => Tab::Preview,
        };
        let mut app = Self {
            tab: initial_tab,
            cfg: saved.config.clone(),
            sent_cfg: saved.config.clone(),
            cmd_tx,
            samples,
            feed: FeedState::Idle,
            feed_rx,
            raw_tex: None,
            out_tex: None,
            logo_tex,
            raw_dims: (960, 540),
            out_dims: (1280, 720),
            last_out: None,
            fps: 0.0,
            process_ms: 0.0,
            capture_ms: 0.0,
            decode_ms: 0.0,
            backend: "starting".to_owned(),
            paused: saved.start_paused,
            paused_flag: paused_flag.clone(),
            compare: saved.compare,
            split: 0.5,
            start_paused: saved.start_paused,
            compose: saved.compose,
            corner: saved.compose_corner,
            inset: saved.compose_inset,
            screen_target: saved.screen_target.clone(),
            screen: None,
            screen_sources: camcam_capture::sources(),
            screen_error: None,
            screen_attempt: Instant::now() - Duration::from_secs(10),
            latest_screen,
            offline_tex: Some(card_texture(&cc.egui_ctx, "offline-card", OFFLINE_PNG)),
            paused_tex: Some(card_texture(&cc.egui_ctx, "paused-card", PAUSED_PNG)),
            publish,
            registered,
            dll_available,
            vcam_ready,
            vcam_error,
            vcam_hint,
            probe: camcam_capture::ProbeResult::default(),
            scanning: false,
            probe_rx,
            probe_wake: probe_wake_tx,
            worker_demand: true,
            tray,
            autostart,
            start_minimized: saved.start_minimized,
            close_to_tray: saved.close_to_tray,
            auto_register: saved.auto_register,
            hidden,
            minimized: false,
            boot_park: if hidden { 2 } else { 0 },
            // eframe's first present shows the window without activating it;
            // raise it from the second frame, once the first frame is painted.
            front_frames: if hidden { 0 } else { 2 },
            quitting: false,
            last_input: Instant::now(),
            ui_visible,
            toast: None,
            snapshot: None,
            settings_path,
            saved_json: serde_json::to_string(&saved).unwrap_or_default(),
            save_deadline: None,
        };
        app.sync_screen_demand();
        if app.compose {
            let _ = app.cmd_tx.send(WorkerCmd::Compose(Some(ComposeConfig {
                corner: app.corner,
                inset: app.inset,
            })));
        }
        let ctx = cc.egui_ctx.clone();
        let hotkey_visible = app.ui_visible.clone();
        hotkey::spawn(paused_flag, move || {
            if hotkey_visible.load(Ordering::Relaxed) {
                ctx.request_repaint();
            }
        });
        app
    }

    fn apply_autostart(&mut self, enabled: bool, ctx: &egui::Context) {
        match autostart::set_enabled(enabled, self.start_minimized) {
            Ok(()) => {
                self.autostart = enabled;
                if let Some(tray) = &self.tray {
                    tray.set_autostart_checked(enabled);
                }
                self.set_toast(
                    ctx,
                    if enabled {
                        "Cam | JD will start with Windows"
                    } else {
                        "Auto-start disabled"
                    },
                );
            }
            Err(error) => self.set_toast(ctx, format!("Auto-start failed: {error}")),
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let keys = [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num3,
            egui::Key::Num4,
            egui::Key::Num5,
        ];
        for (index, key) in keys.iter().enumerate() {
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(*key)) {
                self.tab = Tab::ALL[index];
            }
        }
    }

    fn poll_worker(&mut self, ctx: &egui::Context) {
        while let Ok(feed) = self.feed_rx.try_recv() {
            self.feed = feed;
        }
        let mut latest = None;
        while let Ok(sample) = self.samples.try_recv() {
            latest = Some(sample);
        }
        if let Some(sample) = latest {
            self.upload(ctx, sample);
        }
    }

    fn upload(&mut self, ctx: &egui::Context, sample: Sample) {
        self.raw_dims = (sample.raw.width, sample.raw.height);
        self.out_dims = (sample.out.width, sample.out.height);
        self.fps = sample.fps;
        self.process_ms = sample.process_ms;
        self.capture_ms = sample.capture_ms;
        self.decode_ms = sample.decode_ms;
        self.backend = sample.backend.to_string();
        self.last_out = Some(sample.out.clone());

        if self.tab != Tab::Preview {
            return;
        }

        if self.compare {
            let raw = rgba_bytes(&sample.raw);
            let raw_image = egui::ColorImage::from_rgba_unmultiplied(
                [sample.raw.width as usize, sample.raw.height as usize],
                &raw,
            );
            if let Some(texture) = self.raw_tex.as_mut() {
                texture.set(raw_image, TextureOptions::LINEAR);
            } else {
                self.raw_tex =
                    Some(ctx.load_texture("camcam-raw", raw_image, TextureOptions::LINEAR));
            }
        }

        let out = rgba_bytes(&sample.out);
        let out_image = egui::ColorImage::from_rgba_unmultiplied(
            [sample.out.width as usize, sample.out.height as usize],
            &out,
        );
        if let Some(texture) = self.out_tex.as_mut() {
            texture.set(out_image, TextureOptions::LINEAR);
        } else {
            self.out_tex = Some(ctx.load_texture("camcam-out", out_image, TextureOptions::LINEAR));
        }
    }

    fn frame_ms(&self) -> f32 {
        if self.fps > 0.5 {
            1000.0 / self.fps
        } else {
            self.capture_ms.max(self.decode_ms + self.process_ms)
        }
    }

    fn begin_hide(&mut self) {
        if self.hidden {
            return;
        }
        self.hidden = true;
        self.ui_visible.store(false, Ordering::Relaxed);
        tray::set_visible(false);
        tray::park();
    }

    fn sync_demand(&mut self) {
        let demand = self.tab == Tab::Preview && self.ui_visible.load(Ordering::Relaxed);
        if demand != self.worker_demand {
            self.worker_demand = demand;
            let _ = self.cmd_tx.send(WorkerCmd::Active(demand));
        }
    }

    fn poll_probe(&mut self, ctx: &egui::Context) {
        let mut latest = None;
        while let Ok(result) = self.probe_rx.try_recv() {
            latest = Some(result);
            self.scanning = false;
        }
        if let Some(result) = latest {
            let was_found = self.probe.accessible;
            let found = result.accessible;
            self.probe = result;
            if found && !was_found {
                self.set_toast(ctx, "EOS PTP device detected on USB");
            }
        }
    }

    fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.paused_flag.store(paused, Ordering::Relaxed);
    }

    fn sync_screen(&mut self) {
        if !self.compose || self.screen_target.is_none() {
            self.stop_screen();
            return;
        }
        if self.screen.is_none() {
            let Some(target) = self.screen_target.clone() else {
                return;
            };
            if self.screen_error.is_some()
                && self.screen_attempt.elapsed() < Duration::from_secs(2)
            {
                return;
            }
            self.screen_attempt = Instant::now();
            match ScreenCapture::start(&target, self.latest_screen.clone()) {
                Ok(capture) => {
                    self.screen = Some(capture);
                    self.screen_error = None;
                }
                Err(error) => {
                    self.screen_error = Some(error);
                }
            }
        }
    }

    fn sync_screen_demand(&mut self) {
        let wanted =
            self.compose && !self.hidden && (self.publish || self.tab == Tab::Preview);
        if wanted {
            self.sync_screen();
        } else {
            self.stop_screen();
        }
    }

    fn stop_screen(&mut self) {
        self.screen = None;
        if let Ok(mut slot) = self.latest_screen.lock() {
            *slot = None;
        }
    }

    fn send_compose(&self) {
        let _ = self.cmd_tx.send(WorkerCmd::Compose(if self.compose {
            Some(ComposeConfig {
                corner: self.corner,
                inset: self.inset,
            })
        } else {
            None
        }));
    }

    fn set_toast(&mut self, ctx: &egui::Context, message: impl Into<String>) {
        let expiry = ctx.input(|i| i.time) + 3.4;
        self.toast = Some((message.into(), expiry));
    }

    fn persist_tick(&mut self) {
        if self.cfg != self.sent_cfg {
            let _ = self.cmd_tx.send(WorkerCmd::Config(self.cfg.clone()));
            self.sent_cfg = self.cfg.clone();
        }

        let saved = Saved {
            config: self.cfg.clone(),
            compare: self.compare,
            start_paused: self.start_paused,
            publish: self.publish,
            start_minimized: self.start_minimized,
            close_to_tray: self.close_to_tray,
            auto_register: self.auto_register,
            compose: self.compose,
            screen_target: self.screen_target.clone(),
            compose_corner: self.corner,
            compose_inset: self.inset,
        };
        let json = serde_json::to_string(&saved).unwrap_or_default();
        if json != self.saved_json && self.save_deadline.is_none() {
            self.save_deadline = Some(Instant::now());
        }
        if let Some(deadline) = self.save_deadline {
            if deadline.elapsed() >= Duration::from_millis(450) {
                if let Some(dir) = self.settings_path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(
                    &self.settings_path,
                    serde_json::to_string_pretty(&saved).unwrap_or_default(),
                );
                self.saved_json = json;
                self.save_deadline = None;
            }
        }
    }

    fn title_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let bar = ui.max_rect();
        let drag = ui.interact(bar, Id::new("camcam-title-drag"), Sense::click_and_drag());
        if drag.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }

        ui.horizontal_centered(|ui| {
            ui.add(egui::Image::new((self.logo_tex.id(), Vec2::splat(26.0))));
            ui.add_space(2.0);
            ui.label(egui::RichText::new("Cam | JD").font(theme::bold(15.0)).color(theme::INK));

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::window_button(ui, Icon::Close, true).clicked() {
                    if self.close_to_tray && self.tray.is_some() && !self.quitting {
                        self.begin_hide();
                    } else {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
                let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                let icon = if maximized { Icon::Restore } else { Icon::Maximize };
                if theme::window_button(ui, icon, false).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                }
                if theme::window_button(ui, Icon::Minimize, false).clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }
            });
        });

        ui.painter().hline(
            bar.x_range(),
            bar.bottom() - 0.5,
            Stroke::new(1.0_f32, theme::BORDER),
        );
    }

    fn rail(&mut self, ui: &mut egui::Ui) {
        theme::section_label(ui, "Workspace");
        ui.add_space(8.0);
        for tab in Tab::ALL {
            if nav_item(ui, tab, self.tab == tab).clicked() {
                self.tab = tab;
            }
            ui.add_space(2.0);
        }

        ui.add_space(18.0);
        theme::section_label(ui, "Source");
        ui.add_space(8.0);
        self.rail_camera(ui);

        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.label(
                egui::RichText::new("Cam | JD 0.1.0 · Proprietary")
                    .size(10.0)
                    .color(theme::MUTED.gamma_multiply(0.8)),
            );
        });
    }

    /// Small rotating arc; keeps its 10 px line so the source card stays compact.
fn paint_spinner(ui: &egui::Ui, rect: Rect, color: Color32) {
    use std::f32::consts::TAU;

    let angle = (ui.input(|i| i.time) as f32 * 4.0) % TAU;
    let radius = rect.width() * 0.38;
    let mut points = Vec::with_capacity(13);
    for step in 0..=12 {
        let sweep = angle + step as f32 / 12.0 * TAU * 0.72;
        points.push(rect.center() + vec2(sweep.cos(), sweep.sin()) * radius);
    }
    ui.painter()
        .add(egui::Shape::line(points, Stroke::new(1.4_f32, color)));
}

fn rail_camera(&self, ui: &mut egui::Ui) {
        let searching = !self.probe.accessible;
        let (detail, color) = if searching {
            ("Searching", theme::AMBER)
        } else {
            ("USB · PTP visible", theme::GREEN)
        };

        theme::inset_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                ui.painter().rect_filled(rect, CornerRadius::same(7), theme::SURFACE_HI);
                paint_tab_icon(ui.painter(), rect.shrink(7.0), Tab::Camera, theme::INK);
                ui.add_space(2.0);
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("Canon EOS 1300D").size(11.5).color(theme::INK));
                    if searching {
                        let (row, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 14.0),
                            Sense::hover(),
                        );
                        let spin = Rect::from_center_size(
                            pos2(row.left() + 5.0, row.center().y),
                            Vec2::splat(10.0),
                        );
                        Self::paint_spinner(ui, spin, color);
                        ui.painter().text(
                            pos2(row.left() + 14.0, row.center().y),
                            Align2::LEFT_CENTER,
                            detail,
                            FontId::new(10.0, FontFamily::Proportional),
                            color,
                        );
                    } else {
                        ui.label(egui::RichText::new(detail).size(10.0).color(color));
                    }
                });
            });
        });
    }

    fn preview_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let available = ui.available_width();
        let max_stage_height = (ctx.available_rect().height() - 180.0).max(180.0);
        let column = available.min(max_stage_height * 16.0 / 9.0);
        ui.horizontal(|ui| {
            ui.add_space((available - column).max(0.0) / 2.0);
            ui.vertical(|ui| {
                ui.set_width(column);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Preview")
                            .font(theme::bold(21.0))
                            .color(theme::INK),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if self.paused { "Resume" } else { "Pause" };
                        if theme::action_button(ui, label, true, false).clicked() {
                            self.set_paused(!self.paused);
                        }
                        if theme::action_button(ui, "Compare", false, self.compare).clicked() {
                            self.compare = !self.compare;
                        }
                    });
                });
                ui.add_space(10.0);
                self.stage(ui, max_stage_height);
                ui.add_space(10.0);

                let width = ((ui.available_width() - 30.0) / 4.0).max(120.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    theme::metric_card(
                        ui,
                        width,
                        "Frame rate",
                        &format!("{:.0} fps", self.fps),
                        "30 fps ceiling",
                        theme::GREEN,
                    );
                    ui.add_space(10.0);
                    let breakdown = format!(
                        "USB {:.0} · decode {:.0} · pipe {:.0} ms",
                        self.capture_ms, self.decode_ms, self.process_ms
                    );
                    theme::metric_card(
                        ui,
                        width,
                        "Frame time",
                        &format!("{:.0} ms", self.frame_ms()),
                        &breakdown,
                        theme::BRAND_BLUE,
                    );
                    ui.add_space(10.0);
                    theme::metric_card(
                        ui,
                        width,
                        "Sensor feed",
                        &format!("{}×{}", self.raw_dims.0, self.raw_dims.1),
                        match self.feed {
                            FeedState::Live => "EOS live view",
                            FeedState::Connecting => "connecting",
                            FeedState::Error(_) => "no feed",
                            FeedState::Idle => "idle",
                        },
                        theme::BRAND_YELLOW,
                    );
                    ui.add_space(10.0);
                    theme::metric_card(
                        ui,
                        width,
                        "Output",
                        &format!("{}×{}", self.out_dims.0, self.out_dims.1),
                        self.mode_label(),
                        theme::BRAND_PINK,
                    );
                });
            });
        });
    }

    fn mode_label(&self) -> &'static str {
        if !self.cfg.spatial
            && !self.cfg.temporal
            && self.cfg.sharpen <= 0.001
            && self.cfg.upscale == UpscaleMode::Off
        {
            "Bypass"
        } else if self.cfg.upscale == UpscaleMode::Off {
            "Processed"
        } else {
            "Lanczos3"
        }
    }

    fn stage(&mut self, ui: &mut egui::Ui, max_height: f32) {
        let width = ui.available_width().min(max_height * 16.0 / 9.0);
        let height = width * 9.0 / 16.0;
        let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let stage_rect = Rect::from_center_size(slot.center(), vec2(width, height));
        let painter = ui.painter();
        painter.rect(
            stage_rect,
            CornerRadius::same(12),
            theme::SURFACE,
            Stroke::new(1.0_f32, theme::BORDER),
            StrokeKind::Inside,
        );
        let image_rect = stage_rect.shrink(1.0);

        let state_card = if self.paused {
            self.paused_tex.as_ref()
        } else if !matches!(self.feed, FeedState::Live) {
            self.offline_tex.as_ref()
        } else {
            None
        };

        if let Some(card) = state_card {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(card.id(), image_rect, uv, Color32::WHITE);
            paint_tag(
                painter,
                pos2(image_rect.left() + 12.0, image_rect.bottom() - 12.0),
                false,
                if self.paused {
                    "PAUSED · CTRL+ALT+P"
                } else {
                    self.feed.label()
                },
                if self.paused { theme::AMBER } else { theme::AMBER },
            );
            paint_tag(
                painter,
                pos2(image_rect.right() - 12.0, image_rect.top() + 12.0),
                true,
                &format!(
                    "{}×{} · {}",
                    self.out_dims.0,
                    self.out_dims.1,
                    self.mode_label()
                ),
                theme::MUTED,
            );
        } else {
        match (&self.out_tex, &self.raw_tex) {
            (Some(out), Some(raw)) => {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                painter.image(out.id(), image_rect, uv, Color32::WHITE);

                if self.compare {
                    let split_x = image_rect.left() + image_rect.width() * self.split;
                    let clip = Rect::from_min_max(image_rect.min, pos2(split_x, image_rect.max.y));
                    painter
                        .with_clip_rect(clip.intersect(image_rect))
                        .image(raw.id(), image_rect, uv, Color32::WHITE);
                    painter.line_segment(
                        [pos2(split_x, image_rect.top()), pos2(split_x, image_rect.bottom())],
                        Stroke::new(1.5_f32, Color32::from_white_alpha(190)),
                    );
                    let knob = pos2(split_x, image_rect.center().y);
                    painter.circle_filled(knob, 11.0, Color32::from_black_alpha(165));
                    painter.circle_stroke(knob, 11.0, Stroke::new(1.0_f32, Color32::from_white_alpha(120)));
                    for (from, to) in [
                        (vec2(-4.0, -2.0), vec2(-1.0, 0.0)),
                        (vec2(-4.0, 2.0), vec2(-1.0, 0.0)),
                        (vec2(4.0, -2.0), vec2(1.0, 0.0)),
                        (vec2(4.0, 2.0), vec2(1.0, 0.0)),
                    ] {
                        painter.line_segment([knob + from, knob + to], Stroke::new(1.3_f32, theme::INK));
                    }
                }

                if self.paused {
                    painter.rect_filled(image_rect, CornerRadius::same(0), Color32::from_black_alpha(140));
                    painter.text(image_rect.center(), Align2::CENTER_CENTER, "PAUSED", theme::bold(20.0), theme::INK);
                }

                paint_tag(
                    painter,
                    pos2(image_rect.left() + 12.0, image_rect.top() + 12.0),
                    false,
                    &format!("RAW · {}×{}", self.raw_dims.0, self.raw_dims.1),
                    theme::BRAND_YELLOW,
                );
                paint_tag(
                    painter,
                    pos2(image_rect.right() - 12.0, image_rect.top() + 12.0),
                    true,
                    &format!(
                        "{}×{} · {}",
                        self.out_dims.0,
                        self.out_dims.1,
                        self.mode_label()
                    ),
                    theme::GREEN,
                );
                paint_tag(
                    painter,
                    pos2(image_rect.left() + 12.0, image_rect.bottom() - 12.0),
                    false,
                    &format!("{:.0} FPS · PIPE {:.1} MS", self.fps, self.process_ms),
                    if self.paused { theme::AMBER } else { theme::GREEN },
                );
            }
            _ => {
                let (title, detail) = match &self.feed {
                    FeedState::Connecting => (
                        "Connecting to the EOS…",
                        "Switching the body into remote live view".to_owned(),
                    ),
                    FeedState::Error(error) => ("Camera feed unavailable", short(error, 90)),
                    FeedState::Live => ("Waiting for the first frame…", "USB PTP live view".to_owned()),
                    FeedState::Idle => (
                        "Preview paused",
                        "Open Preview to reconnect the camera".to_owned(),
                    ),
                };
                painter.text(
                    pos2(image_rect.center().x, image_rect.center().y - 9.0),
                    Align2::CENTER_CENTER,
                    title,
                    theme::bold(15.0),
                    theme::MUTED,
                );
                painter.text(
                    pos2(image_rect.center().x, image_rect.center().y + 14.0),
                    Align2::CENTER_CENTER,
                    detail,
                    FontId::new(11.0, FontFamily::Proportional),
                    theme::MUTED.gamma_multiply(0.7),
                );
            }
        }
        }

        let drag = ui.interact(stage_rect, Id::new("camcam-stage"), Sense::click_and_drag());
        if self.compare && state_card.is_none() && (drag.dragged() || drag.clicked()) {
            if let Some(pointer) = drag.interact_pointer_pos() {
                self.split = ((pointer.x - image_rect.left()) / image_rect.width()).clamp(0.06, 0.94);
            }
        }
        if self.compare && state_card.is_none() && drag.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
    }

    fn apply_preset(&mut self, index: usize) {
        let flip_h = self.cfg.flip_horizontal;
        let flip_v = self.cfg.flip_vertical;
        self.cfg = match index {
            0 => PipelineConfig {
                temporal: false,
                spatial: false,
                sharpen: 0.0,
                upscale: UpscaleMode::Off,
                ..PipelineConfig::default()
            },
            1 => PipelineConfig::default(),
            _ => PipelineConfig {
                temporal: true,
                temporal_strength: 0.75,
                spatial: true,
                spatial_strength: 0.62,
                sharpen: 0.30,
                upscale: UpscaleMode::Lanczos3,
                output_width: 1920,
                test_noise: 0.10,
                ..PipelineConfig::default()
            },
        };
        self.cfg.flip_horizontal = flip_h;
        self.cfg.flip_vertical = flip_v;
    }

    fn processing_page(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        page_header(
            ui,
            "Processing",
            "Real-time GPU compute · automatic CPU fallback",
        );

        let current = preset_of(&self.cfg);
        ui.horizontal(|ui| {
            theme::section_label(ui, "Presets");
            ui.add_space(10.0);
            for (index, name) in ["Bypass", "Balanced", "Quality"].iter().enumerate() {
                if theme::chip_button_active(ui, name, current == Some(index)).clicked() {
                    self.apply_preset(index);
                }
            }
            if current.is_none() {
                theme::chip(ui, "CUSTOM", theme::MUTED, Some(theme::BRAND_PINK));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::text_button(ui, "Reset").clicked() {
                    self.cfg = PipelineConfig::default();
                }
            });
        });
        ui.add_space(14.0);

        let total = ui.available_width();
        let left = (total * 0.62 - 6.0).max(320.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(left, 10.0),
                Layout::top_down(Align::Min),
                |ui| self.pipeline_card(ui),
            );
            ui.add_space(12.0);
            ui.allocate_ui_with_layout(
                vec2((total - left - 12.0).max(240.0), 10.0),
                Layout::top_down(Align::Min),
                |ui| {
                    self.source_card(ui);
                    ui.add_space(12.0);
                    self.framing_card(ui);
                    ui.add_space(12.0);
                    self.performance_card(ui);
                },
            );
        });
    }

    fn pipeline_card(&mut self, ui: &mut egui::Ui) {
        theme::inset_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_label(ui, "Denoise");
            ui.add_space(4.0);
            theme::switch_row(ui, "Temporal accumulation", &mut self.cfg.temporal);
            slider_row(
                ui,
                "Temporal strength",
                &mut self.cfg.temporal_strength,
                1.0,
                self.cfg.temporal,
            );
            ui.add_space(10.0);
            theme::divider(ui);
            ui.add_space(8.0);
            theme::switch_row(ui, "Edge-aware spatial", &mut self.cfg.spatial);
            slider_row(
                ui,
                "Spatial strength",
                &mut self.cfg.spatial_strength,
                1.0,
                self.cfg.spatial,
            );
            ui.add_space(10.0);
            theme::divider(ui);
            ui.add_space(8.0);
            theme::section_label(ui, "Detail");
            ui.add_space(4.0);
            slider_row(ui, "Unsharp mask", &mut self.cfg.sharpen, 1.0, true);
            ui.add_space(10.0);
            theme::divider(ui);
            ui.add_space(8.0);
            theme::section_label(ui, "Upscaler");
            ui.add_space(6.0);
            let current = if self.cfg.upscale == UpscaleMode::Lanczos3 { 1 } else { 0 };
            if let Some(index) = theme::segmented(ui, &["Off", "Lanczos3"], current) {
                self.cfg.upscale = if index == 0 {
                    UpscaleMode::Off
                } else {
                    UpscaleMode::Lanczos3
                };
            }
            if self.cfg.upscale == UpscaleMode::Lanczos3 {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Target width").size(12.0).color(theme::INK));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let current = if self.cfg.output_width >= 2560 {
                            2
                        } else if self.cfg.output_width >= 1920 {
                            1
                        } else {
                            0
                        };
                        if let Some(index) = theme::segmented(ui, &["1280", "1920", "2560"], current) {
                            self.cfg.output_width = [1280, 1920, 2560][index];
                        }
                    });
                });
            } else {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("Upscaler off — output matches the sensor feed.")
                        .size(11.0)
                        .color(theme::MUTED),
                );
            }
        });
    }

    fn framing_card(&mut self, ui: &mut egui::Ui) {
        theme::inset_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_label(ui, "Framing");
            ui.add_space(4.0);
            theme::switch_row(ui, "Mirror horizontally", &mut self.cfg.flip_horizontal);
            theme::switch_row(ui, "Flip vertically", &mut self.cfg.flip_vertical);
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(
                    "Selfie mirror. Applies to the preview, the virtual camera and the corner overlay.",
                )
                .size(11.0)
                .color(theme::MUTED),
            );
        });
    }

    fn source_card(&mut self, ui: &mut egui::Ui) {
        theme::inset_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_label(ui, "Live source");
            ui.add_space(6.0);
            theme::key_value(
                ui,
                "State",
                self.feed.label(),
            );
            theme::key_value(
                ui,
                "Frame",
                format!("{}×{}", self.raw_dims.0, self.raw_dims.1),
            );
            ui.add_space(8.0);
            let detail = match &self.feed {
                FeedState::Live => "EOS 1300D live view over USB PTP. The capture frame is cropped to 16:9 before denoise and upscaling.",
                FeedState::Connecting => "Switching the body into remote live view.",
                FeedState::Error(error) => error.as_str(),
                FeedState::Idle => "Open Preview or publish to wake the camera feed.",
            };
            ui.label(
                egui::RichText::new(short(detail, 220))
                    .size(11.0)
                    .color(theme::MUTED),
            );
        });
    }

    fn performance_card(&self, ui: &mut egui::Ui) {
        theme::inset_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_label(ui, "Performance");
            ui.add_space(8.0);
            theme::key_value(ui, "Frame rate", format!("{:.1} fps", self.fps));
            theme::key_value(
                ui,
                "Frame time",
                format!("{:.1} ms", self.frame_ms()),
            );
            theme::key_value(ui, "USB read", format!("{:.1} ms", self.capture_ms));
            theme::key_value(ui, "JPEG decode", format!("{:.1} ms", self.decode_ms));
            theme::key_value(ui, "Pipeline", format!("{:.1} ms", self.process_ms));
            theme::key_value(ui, "Backend", self.backend.clone());
            theme::key_value(ui, "Budget", "33.3 ms");
            ui.add_space(10.0);
            theme::divider(ui);
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(
                    "Denoise, temporal blend, sharpening and Lanczos scaling run as wgpu compute passes on the GPU (DX12/Vulkan). The fixed-point CPU pipeline stays as an automatic fallback.",
                )
                .size(11.0)
                .color(theme::MUTED),
            );
        });
    }

    fn camera_page(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("Camera").font(theme::bold(21.0)).color(theme::INK));
                ui.label(
                    egui::RichText::new("Clean-room USB PTP transport for the EOS 1300D")
                        .size(11.5)
                        .color(theme::MUTED),
                );
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.scanning {
                    theme::chip(ui, "SCANNING", theme::AMBER, Some(theme::AMBER));
                }
                if theme::secondary_button(ui, "Rescan").clicked() && !self.scanning {
                    self.scanning = true;
                    let _ = self.probe_wake.send(());
                }
            });
        });
        ui.add_space(16.0);

        let probe = self.probe.clone();
        let (status_label, status_color) = if probe.accessible {
            ("USB DETECTED", theme::GREEN)
        } else {
            ("NOT FOUND", theme::AMBER)
        };

        theme::inset_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                ui.painter().rect_filled(rect, CornerRadius::same(10), theme::SURFACE_HI);
                paint_tab_icon(ui.painter(), rect.shrink(11.0), Tab::Camera, theme::INK);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Canon EOS 1300D").font(theme::bold(14.0)));
                        theme::chip(ui, "USB PTP", theme::MUTED, None);
                    });
                    ui.label(
                        egui::RichText::new("APS-C 18 MP · live view target")
                            .size(11.0)
                            .color(theme::MUTED),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    theme::chip(ui, status_label, status_color, Some(status_color));
                });
            });
            ui.add_space(10.0);
            theme::divider(ui);
            ui.add_space(6.0);
            theme::key_value(ui, "VID / PID", "0x04A9 / 0x32B4");
            theme::key_value(ui, "Transport", "USB 2.0 · PTP containers");
            theme::key_value(ui, "Driver", "wpdmtp · MTP extension channel");
            let (feed_color, feed_text) = match &self.feed {
                FeedState::Live => (theme::GREEN, "Live".to_owned()),
                FeedState::Connecting => (theme::AMBER, "Connecting".to_owned()),
                FeedState::Error(error) => (theme::AMBER, format!("Error · {}", short(error, 70))),
                FeedState::Idle => (theme::MUTED, "Idle".to_owned()),
            };
            ui.horizontal(|ui| {
                theme::key_value(ui, "Live view", feed_text);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    theme::chip(ui, self.feed.label(), feed_color, Some(feed_color));
                });
            });
            ui.add_space(8.0);
            ui.label(egui::RichText::new(&probe.detail).size(11.5).color(theme::MUTED));
            if !probe.devices.is_empty() {
                ui.add_space(8.0);
                for device in &probe.devices {
                    theme::key_value(
                        ui,
                        "Interface",
                        format!("{:04X}:{:04X}", device.vendor, device.product),
                    );
                }
            }
        });

        ui.add_space(14.0);
        if probe.accessible {
            match &self.feed {
                FeedState::Error(error) => callout(
                    ui,
                    theme::AMBER,
                    "Live view did not start",
                    &short(error, 240),
                ),
                _ => callout(
                    ui,
                    theme::GREEN,
                    "Streaming through the MTP extension channel",
                    "The 1300D keeps the Windows wpdmtp driver, so the EOS Webcam Utility entry stays intact. CamCam sends Canon vendor opcodes through WPD, receives JPEG live-view frames, denoises and upscales them, and republishes the result to its own virtual camera.",
                ),
            }
        } else {
            callout(
                ui,
                theme::AMBER,
                "Camera asleep or switched off",
                "The 1300D removes its USB device when it auto-powers off, which is why it often looks missing. Half-press the shutter or turn the camera back on and this page updates by itself within two seconds. Setting Auto power off to Off in the camera menu prevents it entirely.",
            );
        }
        }

    fn layout_card(&mut self, ui: &mut egui::Ui) {
        if self.screen_sources.is_empty() {
            self.screen_sources = camcam_capture::sources();
        }
        theme::inset_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                theme::section_label(ui, "Screen layout");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mode = if self.compose { 1 } else { 0 };
                    if let Some(index) =
                        theme::segmented(ui, &["Camera only", "Screen + camera"], mode)
                    {
                        self.compose = index == 1;
                        if self.compose && self.screen_target.is_none() {
                            self.screen_target = self
                                .screen_sources
                                .iter()
                                .find(|option| matches!(option.target, ScreenTarget::Monitor { .. }))
                                .or_else(|| self.screen_sources.first())
                                .map(|option| option.target.clone());
                        }
                        self.sync_screen();
                        self.send_compose();
                    }
                });
            });

            if !self.compose {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(
                        "Full-frame camera. Switch to Screen + camera to put the processed feed in a corner over a display or window of your choice.",
                    )
                    .size(11.0)
                    .color(theme::MUTED),
                );
                return;
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Source").size(12.0).color(theme::INK));
                let current = self
                    .screen_target
                    .as_ref()
                    .and_then(|target| self.screen_sources.iter().position(|o| &o.target == target));
                let label = current
                    .map(|index| self.screen_sources[index].label.clone())
                    .unwrap_or_else(|| "Choose a display or window".to_owned());
                let mut selected = current;
                egui::ComboBox::from_id_salt("camcam-screen-source")
                    .width(320.0)
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for (index, option) in self.screen_sources.iter().enumerate() {
                            let text = format!("{}   ·   {}", option.label, option.detail);
                            if ui.selectable_label(selected == Some(index), text).clicked() {
                                selected = Some(index);
                            }
                        }
                    });
                if theme::secondary_button(ui, "Refresh").clicked() {
                    self.screen_sources = camcam_capture::sources();
                }
                if let Some(index) = selected {
                    let target = self.screen_sources[index].target.clone();
                    if self.screen_target.as_ref() != Some(&target) {
                        self.stop_screen();
                        self.screen_target = Some(target);
                        self.sync_screen();
                    }
                }
            });

            ui.add_space(10.0);
            let corner = match self.corner {
                ComposeCorner::TopLeft => 0,
                ComposeCorner::TopRight => 1,
                ComposeCorner::BottomLeft => 2,
                ComposeCorner::BottomRight => 3,
            };
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Camera corner").size(12.0).color(theme::INK));
                if let Some(index) = theme::segmented(
                    ui,
                    &["Top left", "Top right", "Bottom left", "Bottom right"],
                    corner,
                ) {
                    self.corner = match index {
                        0 => ComposeCorner::TopLeft,
                        1 => ComposeCorner::TopRight,
                        2 => ComposeCorner::BottomLeft,
                        _ => ComposeCorner::BottomRight,
                    };
                    self.send_compose();
                }
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Camera size").size(12.0).color(theme::INK));
                let mut percent = (self.inset * 100.0).round();
                let response = ui.add(
                    egui::Slider::new(&mut percent, 15.0..=40.0)
                        .suffix("%")
                        .show_value(true),
                );
                if response.changed() {
                    self.inset = percent / 100.0;
                    self.send_compose();
                }
            });

            ui.add_space(8.0);
            if let Some(error) = &self.screen_error {
                ui.label(
                    egui::RichText::new(format!("Capture: {error}"))
                        .size(11.0)
                        .color(theme::RED),
                );
            } else if let Some(screen) = &self.screen {
                let frame = self
                    .latest_screen
                    .lock()
                    .ok()
                    .and_then(|slot| slot.as_ref().map(|frame| (frame.width, frame.height)));
                let detail = match frame {
                    Some((width, height)) => format!(" · {width}×{height}"),
                    None => " · waiting for frames".to_owned(),
                };
                ui.label(
                    egui::RichText::new(format!("Sharing {}{detail}", screen.label()))
                        .size(11.0)
                        .color(theme::GREEN),
                );
            } else {
                ui.label(
                    egui::RichText::new("Pick a display or window to start sharing.")
                        .size(11.0)
                        .color(theme::MUTED),
                );
            }
        });
    }

    fn output_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        page_header(
            ui,
            "Output",
            "Publish the processed feed to every conferencing app.",
        );

        self.layout_card(ui);
        ui.add_space(14.0);

        let (status, status_color) = if !self.dll_available {
            ("FILTER DLL MISSING", theme::RED)
        } else if self.registered {
            ("REGISTERED", theme::GREEN)
        } else {
            ("NOT REGISTERED", theme::AMBER)
        };

        ui.columns(2, |cols| {
            theme::inset_frame().show(&mut cols[0], |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    theme::section_label(ui, "Virtual camera");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        theme::chip(ui, status, status_color, Some(status_color));
                    });
                });
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("CamCam").font(theme::bold(14.0)),
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(
                        "A pure-Rust DirectShow source filter. Video apps list it as a normal camera; frames arrive over shared memory from this pipeline.",
                    )
                    .size(11.0)
                    .color(theme::MUTED),
                );
                ui.add_space(10.0);
                theme::key_value(ui, "Format", "NV12 · YUY2 · I420");
                theme::key_value(ui, "Resolution", "Up to 1920 × 1080");
                theme::key_value(ui, "Rate", "30 fps");
                theme::key_value(ui, "Audio", "Not provided");
                ui.add_space(10.0);
                theme::divider(ui);
                ui.add_space(6.0);

                if self.vcam_ready {
                    let before = self.publish;
                    theme::switch_row(ui, "Publish processed frames", &mut self.publish);
                    if self.publish != before {
                        let _ = self.cmd_tx.send(WorkerCmd::Publish(self.publish));
                    }
                } else if let Some(error) = &self.vcam_error {
                    ui.label(
                        egui::RichText::new(format!("Shared memory unavailable: {error}"))
                            .size(10.5)
                            .color(theme::RED),
                    );
                }

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if self.registered {
                        if theme::secondary_button(ui, "Unregister camera").clicked() {
                            match vcam::unregister() {
                                Ok(()) => {
                                    self.registered = false;
                                    self.auto_register = false;
                                    self.publish = false;
                                    self.vcam_hint = None;
                                    let _ = self.cmd_tx.send(WorkerCmd::Publish(false));
                                    self.set_toast(ctx, "CamCam camera unregistered");
                                }
                                Err(error) => {
                                    self.set_toast(ctx, format!("Unregister failed: {error}"))
                                }
                            }
                        }
                    } else if theme::primary_button_enabled(
                        ui,
                        "Register camera",
                        self.dll_available,
                    )
                    .clicked()
                    {
                        match vcam::register() {
                            Ok(hint) => {
                                self.registered = true;
                                self.dll_available = true;
                                self.publish = true;
                                self.vcam_hint = hint;
                                let _ = self.cmd_tx.send(WorkerCmd::Publish(true));
                                self.set_toast(ctx, "Registered the CamCam camera");
                            }
                            Err(error) => {
                                self.set_toast(ctx, format!("Registration failed: {error}"))
                            }
                        }
                    }
                });

                if !self.dll_available {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(
                            "Build the filter first: cargo build --release -p camcam-vcam-dshow, then restart Cam | JD.",
                        )
                        .size(10.5)
                        .color(theme::MUTED),
                    );
                }
                if let Some(hint) = &self.vcam_hint {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(hint).size(10.5).color(theme::AMBER));
                }
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(
                        "Pick “CamCam” in your video app. Apps that were open before registration need a restart.",
                    )
                    .size(10.5)
                    .color(theme::MUTED),
                );
            });

            theme::inset_frame().show(&mut cols[1], |ui| {
                ui.set_width(ui.available_width());
                theme::section_label(ui, "Snapshot");
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Save the processed frame").font(theme::bold(14.0)));
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(
                        "Writes the full-resolution output to Pictures\\CamCam as PNG, straight from the live pipeline.",
                    )
                    .size(11.0)
                    .color(theme::MUTED),
                );
                ui.add_space(10.0);
                if theme::primary_button(ui, "Save snapshot").clicked() {
                    self.take_snapshot(ctx);
                }
                if let Some(path) = &self.snapshot {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(path.display().to_string())
                            .size(10.5)
                            .color(theme::MUTED),
                    );
                }
            });
        });

        ui.add_space(12.0);
        theme::inset_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_label(ui, "Pipeline output");
            ui.add_space(8.0);
            theme::key_value(ui, "Upscaler", self.mode_label());
            theme::key_value(ui, "Target", format!("{} px wide", self.cfg.output_width));
            theme::key_value(
                ui,
                "Temporal",
                if self.cfg.temporal { "on" } else { "off" },
            );
            theme::key_value(
                ui,
                "Spatial",
                if self.cfg.spatial { "on" } else { "off" },
            );
            theme::key_value(ui, "Sharpen", format!("{:.0}%", self.cfg.sharpen * 100.0));
        });
    }

    fn take_snapshot(&mut self, ctx: &egui::Context) {
        let Some(frame) = self.last_out.clone() else {
            self.set_toast(ctx, "No processed frame yet");
            return;
        };
        let dir = pictures_dir().join("CamCam");
        if let Err(error) = std::fs::create_dir_all(&dir) {
            self.set_toast(ctx, format!("Could not create {}: {error}", dir.display()));
            return;
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let path = dir.join(format!("camcam-{stamp}.png"));
        match image::save_buffer(
            &path,
            &frame.rgb,
            frame.width,
            frame.height,
            image::ExtendedColorType::Rgb8,
        ) {
            Ok(()) => {
                self.snapshot = Some(path.clone());
                self.set_toast(ctx, format!("Saved {}", path.display()));
            }
            Err(error) => self.set_toast(ctx, format!("Snapshot failed: {error}")),
        }
    }

    fn tray_error_text(&self) -> Option<String> {
        if self.tray.is_none() {
            Some("Tray icon unavailable; close will quit the app.".to_owned())
        } else {
            None
        }
    }

    fn settings_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        page_header(
            ui,
            "Settings",
            "Pipeline defaults, launch behavior and diagnostics.",
        );

        ui.columns(2, |cols| {
            theme::inset_frame().show(&mut cols[0], |ui| {
                ui.set_width(ui.available_width());
                theme::section_label(ui, "Capture");
                ui.add_space(4.0);
                slider_row(ui, "Unsharp mask", &mut self.cfg.sharpen, 1.0, true);
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(
                        "Sharpening applies after denoise and before scaling. The capture source is the EOS live view.",
                    )
                    .size(11.0)
                    .color(theme::MUTED),
                );
            });

            theme::inset_frame().show(&mut cols[1], |ui| {
                ui.set_width(ui.available_width());
                theme::section_label(ui, "Launch");
                ui.add_space(4.0);
                theme::switch_row(ui, "Start paused", &mut self.start_paused);
                theme::switch_row(ui, "Compare on launch", &mut self.compare);
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("Saved to %APPDATA%\\CamCam\\settings.json")
                        .size(10.5)
                        .color(theme::MUTED),
                );
            });
        });

        ui.add_space(12.0);
        theme::inset_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_label(ui, "Windows");
            ui.add_space(4.0);
            ui.columns(2, |cols| {
                let autostart_before = self.autostart;
                theme::switch_row(&mut cols[0], "Start with Windows", &mut self.autostart);
                if self.autostart != autostart_before {
                    self.apply_autostart(self.autostart, ctx);
                }

                let minimized_before = self.start_minimized;
                theme::switch_row(
                    &mut cols[1],
                    "Start minimized to tray",
                    &mut self.start_minimized,
                );
                if self.start_minimized != minimized_before && self.autostart {
                    match autostart::set_enabled(true, self.start_minimized) {
                        Ok(()) => {}
                        Err(error) => {
                            self.start_minimized = minimized_before;
                            self.set_toast(ctx, format!("Auto-start failed: {error}"));
                        }
                    }
                }

                theme::switch_row(&mut cols[0], "Close to tray", &mut self.close_to_tray);
                let keep_before = self.auto_register;
                theme::switch_row(
                    &mut cols[1],
                    "Keep camera registered",
                    &mut self.auto_register,
                );
                if !keep_before && self.auto_register && !self.registered && self.dll_available {
                    match vcam::register() {
                        Ok(hint) => {
                            self.registered = true;
                            self.publish = true;
                            self.vcam_hint = hint;
                            let _ = self.cmd_tx.send(WorkerCmd::Publish(true));
                            self.set_toast(ctx, "Registered the CamCam camera");
                        }
                        Err(error) => {
                            self.auto_register = false;
                            self.set_toast(ctx, format!("Registration failed: {error}"));
                        }
                    }
                }
            });
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(
                    "Closing the window keeps Cam | JD in the notification area while the virtual camera stays available. Left-click the tray icon to reopen; right-click for the menu.",
                )
                .size(11.0)
                .color(theme::MUTED),
            );
            if let Some(error) = self.tray_error_text() {
                ui.add_space(6.0);
                ui.label(egui::RichText::new(error).size(10.5).color(theme::RED));
            }
            ui.add_space(6.0);
            let (hint, color) = if hotkey::is_registered() {
                (
                    format!(
                        "{} pauses the camera from anywhere, even while Cam | JD sits in the tray.",
                        hotkey::COMBO
                    ),
                    theme::MUTED,
                )
            } else {
                (
                    format!(
                        "{} is owned by another app, so the global pause hotkey is unavailable.",
                        hotkey::COMBO
                    ),
                    theme::AMBER,
                )
            };
            ui.label(egui::RichText::new(hint).size(10.5).color(color));
        });

        ui.add_space(12.0);
        ui.columns(2, |cols| {
            theme::inset_frame().show(&mut cols[0], |ui| {
                ui.set_width(ui.available_width());
                theme::section_label(ui, "Diagnostics");
                ui.add_space(8.0);
                theme::key_value(ui, "Renderer", "glow · OpenGL");
                theme::key_value(ui, "Backend", "egui 0.32 / eframe");
                theme::key_value(ui, "Output", format!("{}×{}", self.out_dims.0, self.out_dims.1));
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if theme::secondary_button(ui, "Copy diagnostics").clicked() {
                        let text = format!(
                            "Cam | JD {} · egui 0.32 glow · {}×{} → {}×{} · {:.1} fps · {:.1} ms",
                            env!("CARGO_PKG_VERSION"),
                            self.raw_dims.0,
                            self.raw_dims.1,
                            self.out_dims.0,
                            self.out_dims.1,
                            self.fps,
                            self.process_ms
                        );
                        ctx.copy_text(text);
                        self.set_toast(ctx, "Diagnostics copied");
                    }
                    if theme::secondary_button(ui, "Open settings folder").clicked() {
                        if let Some(dir) = self.settings_path.parent() {
                            let _ = std::process::Command::new("explorer").arg(dir).spawn();
                        }
                    }
                });
            });

            theme::inset_frame().show(&mut cols[1], |ui| {
                ui.set_width(ui.available_width());
                theme::section_label(ui, "About");
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Cam | JD 0.1.0").font(theme::bold(14.0)));
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(
                        "Clean-room Rust rewrite of the EOS Webcam Utility. No Canon EDSDK, no Electron, no webview.",
                    )
                    .size(11.0)
                    .color(theme::MUTED),
                );
                ui.add_space(8.0);
                theme::key_value(ui, "License", "Proprietary");
                theme::key_value(ui, "Crates", "core · pipeline · capture");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if theme::text_button(ui, "Reset all settings").clicked() {
                        self.cfg = PipelineConfig::default();
                        self.compare = true;
                        self.start_paused = false;
                        self.set_paused(false);
                        self.set_toast(ctx, "Settings reset");
                    }
                });
            });
        });
    }

    fn toast_overlay(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let Some((text, expiry)) = self.toast.clone() else {
            return;
        };
        if now > expiry {
            self.toast = None;
            return;
        }
        egui::Area::new(Id::new("camcam-toast"))
            .anchor(Align2::RIGHT_BOTTOM, vec2(-18.0, -18.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                theme::popover_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                        ui.painter().circle_filled(rect.center(), 3.0, theme::GREEN);
                        ui.label(egui::RichText::new(text).size(11.5).color(theme::INK));
                    });
                });
            });
    }
}

impl eframe::App for CamCamApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // Only real interaction re-arms the spinner animation; pointer jitter
        // while the cursor rests on the window should not keep repainting.
        let activity = ctx.input(|i| {
            i.pointer.delta().length() > 4.0
                || i.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::PointerButton { .. }
                            | egui::Event::Key { .. }
                            | egui::Event::Text(_)
                            | egui::Event::MouseWheel { .. }
                    )
                })
        });
        if activity {
            self.last_input = Instant::now();
        }
        if tray::take_quit() {
            self.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        let external_pause = self.paused_flag.load(Ordering::Relaxed);
        if external_pause != self.paused {
            self.paused = external_pause;
            self.set_toast(
                ctx,
                if external_pause {
                    format!("Paused · {} to resume", hotkey::COMBO)
                } else {
                    "Camera resumed".to_owned()
                },
            );
        }
        if let Some(screen) = &self.screen {
            if screen.closed() {
                self.screen = None;
                self.screen_error = Some("the shared window closed".to_owned());
                self.set_toast(ctx, "Screen source closed");
            }
        }
        if let Ok(handle) = frame.window_handle() {
            if let raw_window_handle::RawWindowHandle::Win32(win32) = handle.as_raw() {
                tray::set_hwnd(win32.hwnd.get());
            }
        }
        // The tray un-hides the native window with a raw ShowWindow so the
        // loop wakes, but winit's visibility flag can still be false after a
        // minimized start; resync it and restore the parked position.
        if !self.quitting && tray::take_show() {
            self.hidden = false;
            self.boot_park = 0;
            self.front_frames = 0;
            self.last_input = Instant::now();
            tray::unpark();
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            ctx.request_repaint();
        }
        // eframe shows the window again after its first painted frame, so a
        // minimized start parks it off-screen; the second pass removes the
        // taskbar tab that only appears once the window is actually shown.
        if self.hidden && self.boot_park > 0 {
            self.boot_park -= 1;
            tray::park();
            if self.boot_park > 0 {
                ctx.request_repaint();
            }
        }
        if self.front_frames > 0 && !self.hidden {
            self.front_frames -= 1;
            if self.front_frames == 0 {
                tray::raise();
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            } else {
                ctx.request_repaint();
            }
        }
        let autostart_enabled = autostart::is_enabled();
        if autostart_enabled != self.autostart {
            self.autostart = autostart_enabled;
            if let Some(tray) = &self.tray {
                tray.set_autostart_checked(autostart_enabled);
            }
        }
        let close_requested = ctx.input(|i| i.viewport().close_requested());
        if close_requested
            && !self.quitting
            && self.close_to_tray
            && self.tray.is_some()
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.begin_hide();
        }
        self.poll_worker(ctx);
        self.poll_probe(ctx);
        self.shortcuts(ctx);

        egui::TopBottomPanel::top("camcam-title")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin {
                        left: 14,
                        right: 6,
                        top: 0,
                        bottom: 0,
                    }),
            )
            .exact_height(46.0)
            .show(ctx, |ui| self.title_bar(ui, ctx));

        egui::SidePanel::left("camcam-rail")
            .resizable(false)
            .exact_width(212.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin {
                        left: 12,
                        right: 12,
                        top: 14,
                        bottom: 14,
                    }),
            )
            .show(ctx, |ui| self.rail(ui));

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(theme::BG)
                    .inner_margin(Margin {
                        left: 16,
                        right: 16,
                        top: 14,
                        bottom: 14,
                    }),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        match self.tab {
                            Tab::Preview => self.preview_page(ui, ctx),
                            Tab::Processing => self.processing_page(ui, ctx),
                            Tab::Camera => self.camera_page(ui),
                            Tab::Output => self.output_page(ui, ctx),
                            Tab::Settings => self.settings_page(ui, ctx),
                        }
                    });
            });

        self.persist_tick();
        self.toast_overlay(ctx);
        self.minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        let on_screen = !self.hidden && !self.minimized;
        self.ui_visible.store(on_screen, Ordering::Relaxed);
        tray::set_visible(on_screen);
        self.sync_demand();
        self.sync_screen_demand();
        self.schedule_repaint(ctx, on_screen, focused);
    }
}

impl CamCamApp {
    /// Repaint only for something that actually changes: the spinner while
    /// the window is focused and in recent use, or a pending toast/save
    /// deadline. Event handlers, probe changes and feed samples wake the UI.
    fn schedule_repaint(&self, ctx: &egui::Context, on_screen: bool, focused: bool) {
        if !on_screen {
            return;
        }
        let mut delay = Duration::MAX;
        let recently_active = self.last_input.elapsed() < Duration::from_secs(4);
        if !self.probe.accessible && focused && recently_active {
            delay = delay.min(Duration::from_millis(100));
        }
        if let Some((_, expiry)) = &self.toast {
            let now = ctx.input(|i| i.time);
            delay = delay.min(Duration::from_secs_f64((expiry - now).max(0.0)));
        }
        if let Some(deadline) = self.save_deadline {
            let remaining = Duration::from_millis(450).saturating_sub(deadline.elapsed());
            delay = delay.min(remaining);
        }
        if delay != Duration::MAX {
            ctx.request_repaint_after(delay);
        }
    }
}

fn spawn_worker(
    ctx: egui::Context,
    ui_visible: Arc<AtomicBool>,
    config: PipelineConfig,
    vcam: Option<Arc<Mutex<vcam::Output>>>,
    paused: Arc<AtomicBool>,
    offline_card: Arc<Frame>,
    paused_card: Arc<Frame>,
    screen: Arc<Mutex<Option<Arc<ScreenFrame>>>>,
) -> (
    Sender<WorkerCmd>,
    Receiver<Sample>,
    Receiver<FeedState>,
) {
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (sample_tx, sample_rx) = mpsc::sync_channel(2);
    let (feed_tx, feed_rx) = mpsc::channel();
    let (frame_tx, frame_rx) = mpsc::sync_channel::<(Vec<u8>, f32)>(1);
    let needed = Arc::new(AtomicBool::new(true));
    let running = Arc::new(AtomicBool::new(true));

    {
        let feed_tx = feed_tx.clone();
        let needed = needed.clone();
        let running = running.clone();
        let feed_ctx = ctx.clone();
        let feed_visible = ui_visible.clone();
        std::thread::spawn(move || {
            let announce = |feed: &mut FeedState, next: FeedState| {
                if *feed != next {
                    *feed = next.clone();
                    let _ = feed_tx.send(next);
                    if feed_visible.load(Ordering::Relaxed) {
                        feed_ctx.request_repaint();
                    }
                }
            };
            let mut live: Option<LiveView> = None;
            let mut feed = FeedState::Idle;
            let mut last_attempt: Option<Instant> = None;
            let mut last_digest = 0u64;
            // Idle camera: retry less and less often instead of hammering
            // the USB/PTP stack every two seconds.
            let mut retry = Duration::from_secs(2);

            while running.load(Ordering::Relaxed) {
                if !needed.load(Ordering::Relaxed) {
                    if live.take().is_some() {
                        announce(&mut feed, FeedState::Idle);
                    }
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                }
                if live.is_none() {
                    let due = last_attempt
                        .map(|attempt| attempt.elapsed() >= retry)
                        .unwrap_or(true);
                    if !due {
                        std::thread::sleep(Duration::from_millis(100));
                        continue;
                    }
                    last_attempt = Some(Instant::now());
                    announce(&mut feed, FeedState::Connecting);
                    match LiveView::open() {
                        Ok(view) => {
                            live = Some(view);
                            last_digest = 0;
                            retry = Duration::from_secs(2);
                            announce(&mut feed, FeedState::Live);
                        }
                        Err(error) => {
                            announce(&mut feed, FeedState::Error(error));
                            retry = (retry * 2).min(Duration::from_secs(4));
                            std::thread::sleep(Duration::from_millis(200));
                            continue;
                        }
                    }
                }

                let Some(view) = live.as_ref() else {
                    continue;
                };
                let grab_started = Instant::now();
                match view.frame() {
                    Ok(Some(jpeg)) => {
                        let capture_ms = grab_started.elapsed().as_secs_f32() * 1000.0;
                        let digest = fnv1a(&jpeg);
                        if digest == last_digest {
                            std::thread::sleep(Duration::from_millis(3));
                            continue;
                        }
                        last_digest = digest;
                        let _ = frame_tx.try_send((jpeg, capture_ms));
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                    Err(error) => {
                        live = None;
                        last_attempt = Some(Instant::now());
                        retry = (retry * 2).min(Duration::from_secs(4));
                        announce(&mut feed, FeedState::Error(error));
                    }
                }
            }
        });
    }

    std::thread::spawn(move || {
        let mut processor = Processor::new();
        let mut gpu = if std::env::var_os("CAMCAM_CPU").is_some() {
            None
        } else {
            match GpuPipeline::new() {
                Ok(pipeline) => {
                    eprintln!("[gpu] compute backend: {}", pipeline.adapter_name());
                    Some(pipeline)
                }
                Err(error) => {
                    eprintln!("[gpu] unavailable, using CPU: {error}");
                    None
                }
            }
        };
        let mut backend: Arc<str> = match &gpu {
            Some(pipeline) => Arc::from(format!("GPU · {}", pipeline.adapter_name())),
            None => Arc::from("CPU"),
        };
        let mut cfg = config;
        let mut compose: Option<ComposeConfig> = None;
        let mut publish = false;
        let mut active = true;
        let mut last_sent = Instant::now();
        let mut last_frame = Instant::now();
        let mut last_card = Instant::now() - Duration::from_secs(1);
        let mut fps = 0.0f32;

        loop {
            let mut stop = false;
            loop {
                match cmd_rx.try_recv() {
                    Ok(WorkerCmd::Config(next)) => cfg = next,
                    Ok(WorkerCmd::Compose(next)) => compose = next,
                    Ok(WorkerCmd::Active(next)) => active = next,
                    Ok(WorkerCmd::Publish(next)) => {
                        publish = next;
                        if !next {
                            if let Some(sink) = &vcam {
                                if let Ok(sink) = sink.lock() {
                                    sink.stop();
                                }
                            }
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        stop = true;
                        break;
                    }
                }
            }
            if stop {
                break;
            }
            let consumer = if publish {
                vcam.as_ref()
                    .and_then(|sink| sink.lock().ok().map(|sink| sink.consumer_active()))
                    .unwrap_or(false)
            } else {
                false
            };
            let paused = paused.load(Ordering::Relaxed);

            // While there is nothing live, camera apps get the branded card
            // instead of a frozen or black frame.
            if publish && consumer {
                let card = if paused {
                    Some(&paused_card)
                } else if last_frame.elapsed() >= Duration::from_millis(1200) {
                    Some(&offline_card)
                } else {
                    None
                };
                if let Some(card) = card {
                    if last_card.elapsed() >= Duration::from_millis(500) {
                        if let Some(sink) = &vcam {
                            if let Ok(mut sink) = sink.lock() {
                                sink.publish(card);
                            }
                        }
                        last_card = Instant::now();
                    }
                }
            }

            let want = !paused && (active || consumer);
            needed.store(want, Ordering::Relaxed);
            if !want {
                std::thread::sleep(Duration::from_millis(150));
                continue;
            }

            let (jpeg, capture_ms) = match frame_rx.recv_timeout(Duration::from_millis(250)) {
                Ok(frame) => frame,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            let decode_started = Instant::now();
            let raw = match decode_live_frame(&jpeg) {
                Ok(frame) => frame,
                Err(error) => {
                    eprintln!("[capture] {error}");
                    continue;
                }
            };
            let decode_ms = decode_started.elapsed().as_secs_f32() * 1000.0;
            let process_started = Instant::now();
            let screen_frame = compose.and_then(|settings| {
                screen
                    .lock()
                    .ok()
                    .and_then(|slot| slot.clone())
                    .map(|frame| (frame, settings))
            });
            let overlay_frame = screen_frame.as_ref().map(|(frame, _)| OverlayFrame {
                width: frame.width,
                height: frame.height,
                rgba: &frame.rgba,
            });
            let overlay = match (overlay_frame.as_ref(), screen_frame.as_ref()) {
                (Some(frame), Some((_, settings))) => Some((frame, *settings)),
                _ => None,
            };
            let mut gpu_error = None;
            let out = if let Some(pipeline) = gpu.as_mut() {
                match pipeline.process(&raw, &cfg, overlay) {
                    Ok(frame) => frame,
                    Err(error) => {
                        gpu_error = Some(error);
                        processor.process(&raw, &cfg, overlay)
                    }
                }
            } else {
                processor.process(&raw, &cfg, overlay)
            };
            if let Some(error) = gpu_error {
                eprintln!("[gpu] falling back to CPU: {error}");
                gpu = None;
                backend = Arc::from("CPU · GPU failed");
            }
            last_frame = Instant::now();
            let process_ms = process_started.elapsed().as_secs_f32() * 1000.0;
            if publish && consumer {
                if let Some(sink) = &vcam {
                    if let Ok(mut sink) = sink.lock() {
                        sink.publish(&out);
                    }
                }
            }

            let now = Instant::now();
            let elapsed = now.duration_since(last_sent).as_secs_f32();
            last_sent = now;
            if elapsed > 0.0 {
                let instant = 1.0 / elapsed;
                fps = if fps == 0.0 {
                    instant
                } else {
                    fps * 0.85 + instant * 0.15
                };
            }

            let sample = Sample {
                raw: Arc::new(raw),
                out: Arc::new(out),
                fps,
                process_ms,
                capture_ms,
                decode_ms,
                backend: backend.clone(),
            };
            match sample_tx.try_send(sample) {
                Ok(()) => {
                    // Drive the preview at the feed rate; the idle loop no
                    // longer polls on a timer.
                    if ui_visible.load(Ordering::Relaxed) {
                        ctx.request_repaint();
                    }
                }
                Err(TrySendError::Full(_)) => {}
                Err(TrySendError::Disconnected(_)) => break,
            }
        }
        running.store(false, Ordering::Relaxed);
    });

    (cmd_tx, sample_rx, feed_rx)
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ byte as u64).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn decode_live_frame(jpeg: &[u8]) -> Result<Frame, String> {
    let decoded = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
        .map_err(|error| format!("JPEG decode: {error}"))?;
    let rgb = decoded.to_rgb8();
    let (width, height) = rgb.dimensions();
    let cropped_height = ((width as f32 * 9.0 / 16.0).round() as u32).max(2) & !1;
    if height > cropped_height {
        let top = ((height - cropped_height) / 2) & !1;
        let cropped =
            image::imageops::crop_imm(&rgb, 0, top, width, cropped_height).to_image();
        Ok(Frame {
            width,
            height: cropped_height,
            rgb: cropped.into_raw(),
        })
    } else {
        Ok(Frame {
            width,
            height,
            rgb: rgb.into_raw(),
        })
    }
}

fn decode_card(bytes: &[u8]) -> Frame {
    let image = image::load_from_memory(bytes)
        .expect("embedded offline card")
        .into_rgb8();
    let (width, height) = image.dimensions();
    Frame {
        width,
        height,
        rgb: image.into_raw(),
    }
}

fn card_texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> egui::TextureHandle {
    let image = image::load_from_memory(bytes)
        .expect("embedded offline card")
        .into_rgba8();
    let (width, height) = image.dimensions();
    ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied(
            [width as usize, height as usize],
            image.as_raw(),
        ),
        TextureOptions::LINEAR,
    )
}

fn settings_path() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        PathBuf::from(appdata).join("CamCam").join("settings.json")
    } else {
        PathBuf::from("camcam-settings.json")
    }
}

fn pictures_dir() -> PathBuf {
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        PathBuf::from(profile).join("Pictures")
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    }
}

fn rgba_bytes(frame: &Frame) -> Vec<u8> {
    let mut out = Vec::with_capacity(frame.rgb.len() / 3 * 4);
    for pixel in frame.rgb.chunks_exact(3) {
        out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
    }
    out
}

fn short(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        format!("{}…", text.chars().take(max).collect::<String>())
    }
}

fn page_header(ui: &mut egui::Ui, title: &str, caption: &str) {
    ui.label(egui::RichText::new(title).font(theme::bold(21.0)).color(theme::INK));
    ui.label(egui::RichText::new(caption).size(11.5).color(theme::MUTED));
    ui.add_space(16.0);
}

fn preset_of(cfg: &PipelineConfig) -> Option<usize> {
    if !cfg.temporal && !cfg.spatial && cfg.sharpen <= 0.001 && cfg.upscale == UpscaleMode::Off {
        return Some(0);
    }
    if cfg.upscale == UpscaleMode::Lanczos3
        && cfg.output_width == 1280
        && cfg.temporal
        && cfg.spatial
        && (cfg.temporal_strength - 0.55).abs() < 0.015
        && (cfg.spatial_strength - 0.45).abs() < 0.015
        && (cfg.sharpen - 0.18).abs() < 0.015
    {
        return Some(1);
    }
    if cfg.upscale == UpscaleMode::Lanczos3
        && cfg.output_width == 1920
        && cfg.temporal
        && cfg.spatial
        && (cfg.temporal_strength - 0.75).abs() < 0.015
        && (cfg.spatial_strength - 0.62).abs() < 0.015
        && (cfg.sharpen - 0.30).abs() < 0.015
    {
        return Some(2);
    }
    None
}

fn slider_row(ui: &mut egui::Ui, label: &str, value: &mut f32, max: f32, enabled: bool) {
    ui.horizontal(|ui| {
        let text_color = if enabled {
            theme::INK
        } else {
            theme::MUTED.gamma_multiply(0.6)
        };
        ui.label(egui::RichText::new(label).size(12.0).color(text_color));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                egui::RichText::new(format!("{:.0}%", *value * 100.0))
                    .size(11.0)
                    .color(if enabled { theme::MUTED } else { text_color }),
            );
        });
    });

    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), 16.0),
        if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    if enabled && (response.dragged() || response.clicked()) {
        if let Some(pointer) = response.interact_pointer_pos() {
            *value = ((pointer.x - rect.left()) / rect.width()).clamp(0.0, 1.0) * max;
        }
    }

    let painter = ui.painter();
    let center_y = rect.center().y;
    let track = Rect::from_min_max(
        pos2(rect.left(), center_y - 2.0),
        pos2(rect.right(), center_y + 2.0),
    );
    painter.rect_filled(track, CornerRadius::same(2), theme::SURFACE_HI);
    let ratio = (*value / max).clamp(0.0, 1.0);
    let x = track.left() + track.width() * ratio;
    if enabled {
        painter.rect_filled(
            Rect::from_min_max(track.min, pos2(x, track.max.y)),
            CornerRadius::same(2),
            theme::ACCENT,
        );
        painter.circle_filled(pos2(x, center_y), 6.0, theme::INK);
    } else {
        painter.circle_filled(pos2(x, center_y), 5.0, theme::MUTED.gamma_multiply(0.5));
    }
}

fn nav_item(ui: &mut egui::Ui, tab: Tab, active: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    if active {
        painter.rect_filled(rect, CornerRadius::same(7), theme::SURFACE_HI);
        let pill = Rect::from_center_size(pos2(rect.left() + 2.0, rect.center().y), vec2(2.5, 16.0));
        painter.rect_filled(pill, CornerRadius::same(2), theme::BRAND_PINK);
    } else if hovered {
        painter.rect_filled(rect, CornerRadius::same(7), Color32::from_white_alpha(8));
    }
    let color = if active || hovered {
        theme::INK
    } else {
        theme::MUTED
    };
    paint_tab_icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.left() + 19.0, rect.center().y), Vec2::splat(16.0)),
        tab,
        color,
    );
    ui.painter().text(
        pos2(rect.left() + 38.0, rect.center().y),
        Align2::LEFT_CENTER,
        tab.label(),
        FontId::new(12.5, FontFamily::Proportional),
        color,
    );
    response
}

fn paint_tab_icon(painter: &egui::Painter, rect: Rect, tab: Tab, color: Color32) {
    let center = rect.center();
    let unit = rect.width() / 16.0;
    let stroke = Stroke::new(1.4_f32, color);

    match tab {
        Tab::Preview => {
            let screen = Rect::from_center_size(
                center + vec2(0.0, -1.0 * unit),
                vec2(13.0 * unit, 8.5 * unit),
            );
            painter.rect_stroke(
                screen,
                CornerRadius::same(2),
                stroke,
                StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    pos2(center.x - 1.8 * unit, screen.bottom() + 1.2 * unit),
                    pos2(center.x + 1.8 * unit, screen.bottom() + 1.2 * unit),
                ],
                stroke,
            );
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(center.x - 1.6 * unit, center.y - 3.6 * unit),
                    pos2(center.x + 2.2 * unit, center.y - 1.2 * unit),
                    pos2(center.x - 1.6 * unit, center.y + 1.2 * unit),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Tab::Processing => {
            for (offset_y, knob_x) in [(-5.0f32, 3.0f32), (0.0, -3.0), (5.0, 1.5)] {
                let y = center.y + offset_y * unit;
                painter.line_segment(
                    [pos2(center.x - 6.0 * unit, y), pos2(center.x + 6.0 * unit, y)],
                    stroke,
                );
                painter.circle_filled(pos2(center.x + knob_x * unit, y), 1.8 * unit, color);
            }
        }
        Tab::Camera => {
            let body = Rect::from_center_size(
                center + vec2(0.0, 1.2 * unit),
                vec2(13.0 * unit, 9.0 * unit),
            );
            painter.rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.rect_stroke(
                Rect::from_min_size(
                    pos2(body.left() + 1.6 * unit, body.top() - 2.0 * unit),
                    vec2(4.0 * unit, 2.4 * unit),
                ),
                CornerRadius::same(1),
                stroke,
                StrokeKind::Inside,
            );
            painter.circle_stroke(center + vec2(0.0, 1.2 * unit), 2.8 * unit, stroke);
        }
        Tab::Output => {
            let dot = center + vec2(0.0, 3.0 * unit);
            painter.circle_filled(dot, 1.4 * unit, color);
            for radius in [3.4f32, 6.0] {
                let mut points = Vec::new();
                for step in 0..=10 {
                    let t = step as f32 / 10.0;
                    let angle = (205.0 + t * 130.0f32).to_radians();
                    points.push(pos2(
                        dot.x + radius * unit * angle.cos(),
                        dot.y + radius * unit * angle.sin(),
                    ));
                }
                painter.add(egui::Shape::line(points, Stroke::new(1.3_f32, color)));
            }
        }
        Tab::Settings => theme::paint_icon(painter, rect, Icon::Gear, color),
    }
}


fn paint_tag(painter: &egui::Painter, anchor: egui::Pos2, right: bool, text: &str, dot: Color32) {
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::new(10.0, FontFamily::Proportional),
        theme::INK,
    );
    let size = vec2(galley.size().x + 30.0, 22.0);
    let min = if right {
        pos2(anchor.x - size.x, anchor.y)
    } else {
        anchor
    };
    let rect = Rect::from_min_size(min, size);
    painter.rect(
        rect,
        CornerRadius::same(5),
        theme::SURFACE,
        Stroke::new(1.0_f32, theme::BORDER),
        StrokeKind::Inside,
    );
    painter.circle_filled(pos2(rect.left() + 11.0, rect.center().y), 2.5, dot);
    painter.galley(
        pos2(rect.left() + 19.0, rect.center().y - galley.size().y / 2.0),
        galley,
        theme::INK,
    );
}

fn callout(ui: &mut egui::Ui, accent: Color32, title: &str, body: &str) {
    theme::inset_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            ui.painter().circle_filled(rect.center(), 3.5, accent);
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(title).font(theme::bold(12.0)).color(theme::INK));
                ui.add_space(2.0);
                ui.label(egui::RichText::new(body).size(11.0).color(theme::MUTED));
            });
        });
    });
}
