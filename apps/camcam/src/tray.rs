//! Notification-area icon, menu and a listener that survives a hidden window.

use std::sync::{Mutex, OnceLock, PoisonError};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use egui::IconData;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{ITaskbarList, TaskbarList};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, HWND_TOP, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, SW_SHOW,
};

use crate::autostart;

static UI_CTX: OnceLock<egui::Context> = OnceLock::new();
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);
static SHOW_REQUESTED: AtomicBool = AtomicBool::new(false);
/// Repainting a hidden window never completes and leaves eframe polling, so
/// requests from other threads are dropped unless the window is on screen.
static UI_VISIBLE: AtomicBool = AtomicBool::new(true);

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

pub fn set_visible(visible: bool) {
    UI_VISIBLE.store(visible, Ordering::Relaxed);
}

pub fn is_visible() -> bool {
    UI_VISIBLE.load(Ordering::Relaxed)
}

fn wake() {
    if is_visible() {
        if let Some(ctx) = UI_CTX.get() {
            ctx.request_repaint();
        }
    }
}

/// Off-screen parking instead of hiding: winit keeps believing the window is
/// visible, so any redraw request can always be satisfied. An actually hidden
/// window never answers a redraw, which leaves eframe polling at full speed.
/// A parked window is marked as a tool window so it drops out of Alt+Tab and
/// Task View, leaving nothing in the shell to switch to while hidden.
static SAVED_POS: Mutex<Option<(i32, i32)>> = Mutex::new(None);

unsafe fn set_parked_style(hwnd: HWND, parked: bool) {
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
    let next = if parked {
        (ex & !(WS_EX_APPWINDOW.0 as isize)) | WS_EX_TOOLWINDOW.0 as isize
    } else {
        (ex & !(WS_EX_TOOLWINDOW.0 as isize)) | WS_EX_APPWINDOW.0 as isize
    };
    if next != ex {
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

fn park_offscreen(show: bool) {
    let raw = MAIN_HWND.load(Ordering::Relaxed);
    if raw == 0 {
        return;
    }
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    unsafe {
        if show {
            set_parked_style(hwnd, false);
            let saved = SAVED_POS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some((x, y)) = saved {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        } else {
            let mut saved = SAVED_POS.lock().unwrap_or_else(PoisonError::into_inner);
            if saved.is_none() {
                let mut rect = RECT::default();
                if GetWindowRect(hwnd, &mut rect).is_ok() {
                    *saved = Some((rect.left, rect.top));
                }
            }
            drop(saved);
            let _ = SetWindowPos(
                hwnd,
                None,
                -30000,
                -30000,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            set_parked_style(hwnd, true);
        }
        if let Ok(list) =
            CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
        {
            let _ = list.HrInit();
            let _ = if show { list.AddTab(hwnd) } else { list.DeleteTab(hwnd) };
        }
    }
    if show {
        raise();
    }
}

pub fn park() {
    park_offscreen(false);
}

pub fn unpark() {
    park_offscreen(true);
}

/// Shows, raises and focuses the main window.
pub fn raise() {
    let raw = MAIN_HWND.load(Ordering::Relaxed);
    if raw == 0 {
        return;
    }
    let hwnd = HWND(raw as *mut core::ffi::c_void);
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let _ = SetForegroundWindow(hwnd);
    }
}

pub fn request_show() {
    SHOW_REQUESTED.store(true, Ordering::Relaxed);
    UI_VISIBLE.store(true, Ordering::Relaxed);
    wake();
}

/// Blocking receivers instead of a polling loop so an idle app never wakes
/// just to look for tray events.
pub fn spawn_listener() {
    std::thread::spawn(|| {
        while let Ok(event) = MenuEvent::receiver().recv() {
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
    });
    std::thread::spawn(|| {
        while let Ok(event) = TrayIconEvent::receiver().recv() {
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
    });
}
