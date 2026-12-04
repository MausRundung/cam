//! Notification-area icon, menu and a listener that survives a hidden window.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::time::Duration;

use egui::IconData;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    SetForegroundWindow, ShowWindow, SW_SHOW,
};

use crate::autostart;

static UI_CTX: OnceLock<egui::Context> = OnceLock::new();
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);
static SHOW_REQUESTED: AtomicBool = AtomicBool::new(false);

pub struct Tray {
    _icon: TrayIcon,
    autostart: CheckMenuItem,
}

pub fn install(icon: &IconData, autostart_enabled: bool) -> Result<Tray, String> {
    let menu = Menu::new();
    let show = MenuItem::with_id("camcam.show", "Show Cam | JD", true, None);
    let start = CheckMenuItem::with_id(
        "camcam.autostart",
        "Start with Windows",
        true,
        autostart_enabled,
        None,
    );
    let separator = PredefinedMenuItem::separator();
    let quit = MenuItem::with_id("camcam.quit", "Quit", true, None);
    menu.append_items(&[&show, &start, &separator, &quit])
        .map_err(|error| format!("tray menu: {error}"))?;

    let icon = Icon::from_rgba(icon.rgba.clone(), icon.width, icon.height)
        .map_err(|error| format!("tray icon: {error}"))?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Cam | JD")
        .with_icon(icon)
        .with_menu_on_left_click(false)
        .build()
        .map_err(|error| format!("tray icon: {error}"))?;

    Ok(Tray {
        _icon: tray,
        autostart: start,
    })
}

impl Tray {
    pub fn set_autostart_checked(&self, checked: bool) {
        self.autostart.set_checked(checked);
    }
}

pub fn bind(ctx: &egui::Context) {
    let _ = UI_CTX.set(ctx.clone());
}

pub fn set_hwnd(hwnd: isize) {
    MAIN_HWND.store(hwnd, Ordering::Relaxed);
}

pub fn take_quit() -> bool {
    QUIT_REQUESTED.swap(false, Ordering::Relaxed)
}

pub fn take_show() -> bool {
    SHOW_REQUESTED.swap(false, Ordering::Relaxed)
}

fn wake() {
    if let Some(ctx) = UI_CTX.get() {
        ctx.request_repaint();
    }
}

pub fn request_show() {
    SHOW_REQUESTED.store(true, Ordering::Relaxed);
    let raw = MAIN_HWND.load(Ordering::Relaxed);
    if raw != 0 {
        unsafe {
            let hwnd = HWND(raw as *mut core::ffi::c_void);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
    }
    wake();
}

/// The egui loop stops painting while the window is hidden, so tray events
/// are consumed here instead of in `update`.
pub fn spawn_listener() {
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(Duration::from_millis(40));
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                if event.id == "camcam.show" {
                    request_show();
                } else if event.id == "camcam.autostart" {
                    let enabled = autostart::is_enabled();
                    let minimized = autostart::is_minimized();
                    let _ = autostart::set_enabled(!enabled, minimized);
                    wake();
                } else if event.id == "camcam.quit" {
                    QUIT_REQUESTED.store(true, Ordering::Relaxed);
                    request_show();
                }
            }
            while let Ok(event) = TrayIconEvent::receiver().try_recv() {
                match event {
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                    | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    } => request_show(),
                    _ => {}
                }
            }
        }
    });
}
