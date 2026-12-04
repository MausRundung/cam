//! Screen and window capture for the camera-in-the-corner layout, built on
//! Windows Graphics Capture.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::monitor::Monitor;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings, TryIntoCaptureItemWithType,
};
use windows_capture::window::Window;

type Slot = Arc<Mutex<Option<Arc<ScreenFrame>>>>;
type HandlerFlags = (Slot, Arc<AtomicBool>, Arc<AtomicBool>);
type HandlerError = Box<dyn std::error::Error + Send + Sync>;

fn make_settings<T: TryIntoCaptureItemWithType>(
    item: T,
    flags: HandlerFlags,
) -> Settings<HandlerFlags, T> {
    Settings::new(
        item,
        CursorCaptureSettings::Default,
        DrawBorderSettings::WithoutBorder,
        SecondaryWindowSettings::Include,
        MinimumUpdateIntervalSettings::Default,
        DirtyRegionSettings::Default,
        ColorFormat::Rgba8,
        flags,
    )
}

/// A capture source that survives restarts: monitors by index, windows by
/// handle with the title kept as a fallback.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ScreenTarget {
    Monitor { index: u32, name: String },
    Window { handle: i64, title: String },
}

impl ScreenTarget {
    pub fn label(&self) -> String {
        match self {
            ScreenTarget::Monitor { index, name } => {
                if name.trim().is_empty() {
                    format!("Display {}", index + 1)
                } else {
                    name.clone()
                }
            }
            ScreenTarget::Window { title, .. } => title.clone(),
        }
    }
}

/// One entry in the source picker.
#[derive(Clone, Debug)]
pub struct SourceOption {
    pub target: ScreenTarget,
    pub label: String,
    pub detail: String,
}

/// An RGBA frame copied out of the capture pipeline.
#[derive(Clone, Debug)]
pub struct ScreenFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// A running capture session. Dropping it stops the capture thread.
pub struct ScreenCapture {
    latest: Slot,
    stop: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    label: String,
    control: Option<CaptureControl<ScreenHandler, HandlerError>>,
}

impl ScreenCapture {
    pub fn start(target: &ScreenTarget, latest: Slot) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let closed = Arc::new(AtomicBool::new(false));
        if let Ok(mut slot) = latest.lock() {
            *slot = None;
        }
        let flags = (latest.clone(), stop.clone(), closed.clone());

        let control = match target {
            ScreenTarget::Monitor { index, .. } => {
                let monitor = Monitor::from_index(*index as usize)
                    .map_err(|error| format!("display {index}: {error}"))?;
                ScreenHandler::start_free_threaded(make_settings(monitor, flags.clone()))
                    .map_err(|error| format!("capture start: {error}"))?
            }
            ScreenTarget::Window { handle, title } => {
                let window = if *handle != 0 {
                    Window::from_raw_hwnd(*handle as *mut c_void)
                } else {
                    Window::from_name(title)
                        .map_err(|error| format!("window '{title}': {error}"))?
                };
                if !window.is_valid() {
                    return Err(format!("window '{title}' is no longer open"));
                }
                ScreenHandler::start_free_threaded(make_settings(window, flags))
                    .map_err(|error| format!("capture start: {error}"))?
            }
        };

        Ok(Self {
            latest,
            stop,
            closed,
            label: target.label(),
            control: Some(control),
        })
    }

    pub fn latest(&self) -> Option<Arc<ScreenFrame>> {
        self.latest.lock().ok().and_then(|slot| slot.clone())
    }

    pub fn closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    pub fn label(&self) -> &str {
        &self.label
    }
}

impl Drop for ScreenCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(control) = self.control.take() {
            let _ = control.stop();
        }
    }
}

struct ScreenHandler {
    latest: Slot,
    stop: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    last: Instant,
}

impl GraphicsCaptureApiHandler for ScreenHandler {
    type Flags = (Slot, Arc<AtomicBool>, Arc<AtomicBool>);
    type Error = HandlerError;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self {
            latest: ctx.flags.0,
            stop: ctx.flags.1,
            closed: ctx.flags.2,
            last: Instant::now() - Duration::from_secs(1),
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        capture_control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        if self.stop.load(Ordering::Relaxed) {
            capture_control.stop();
            return Ok(());
        }
        if self.last.elapsed() < Duration::from_millis(30) {
            return Ok(());
        }
        self.last = Instant::now();

        let mut buffer = frame.buffer()?;
        let width = buffer.width();
        let height = buffer.height();
        let data = buffer.as_nopadding_buffer()?;
        if let Ok(mut slot) = self.latest.lock() {
            *slot = Some(Arc::new(ScreenFrame {
                width,
                height,
                rgba: data.to_vec(),
            }));
        }
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        self.closed.store(true, Ordering::Relaxed);
        Ok(())
    }
}

/// Lists displays and capturable windows for the picker.
pub fn sources() -> Vec<SourceOption> {
    let mut list = Vec::new();

    if let Ok(monitors) = Monitor::enumerate() {
        let mut seen = std::collections::HashSet::new();
        for (position, monitor) in monitors.iter().enumerate() {
            let device = monitor.device_name().unwrap_or_default();
            if !device.is_empty() && !seen.insert(device.clone()) {
                continue;
            }
            let name = monitor
                .name()
                .unwrap_or_else(|_| format!("Display {}", position + 1));
            let short_device = device.trim_start_matches("\\\\.\\").to_owned();
            let width = monitor.width().unwrap_or(0);
            let height = monitor.height().unwrap_or(0);
            let label = if short_device.is_empty() {
                name.clone()
            } else {
                format!("{name} ({short_device})")
            };
            list.push(SourceOption {
                target: ScreenTarget::Monitor {
                    index: (position + 1) as u32,
                    name: name.clone(),
                },
                label,
                detail: format!("Display · {width}×{height}"),
            });
        }
    }

    if let Ok(windows) = Window::enumerate() {
        let own = std::process::id();
        for window in windows {
            let Ok(title) = window.title() else {
                continue;
            };
            let title = title.trim().to_owned();
            if title.is_empty() || title == "Program Manager" {
                continue;
            }
            if window.process_id().ok() == Some(own) {
                continue;
            }
            let process = window
                .process_name()
                .map(|name| name.trim_end_matches(".exe").to_owned())
                .unwrap_or_default();
            let handle = window.as_raw_hwnd() as isize as i64;
            list.push(SourceOption {
                target: ScreenTarget::Window {
                    handle,
                    title: title.clone(),
                },
                label: title,
                detail: if process.is_empty() {
                    "Window".to_owned()
                } else {
                    format!("Window · {process}")
                },
            });
        }
    }

    list
}
