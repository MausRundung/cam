//! Global pause/resume hotkey, active even while the window is hidden.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

pub const COMBO: &str = "Ctrl + Alt + P";

static REGISTERED: AtomicBool = AtomicBool::new(false);

/// Flips `paused` from a background message loop so the hotkey works while
/// CamCam sits in the tray, then wakes the UI.
pub fn spawn(paused: Arc<AtomicBool>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        // SAFETY: a thread-local hotkey with no window; the thread owns the
        // message queue until it exits with the process.
        let registered = unsafe {
            RegisterHotKey(
                None,
                0xCA11,
                MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                'P' as u32,
            )
        };
        if registered.is_err() {
            return;
        }
        REGISTERED.store(true, Ordering::Relaxed);
        let mut message = MSG::default();
        // SAFETY: standard message loop for this thread's queue.
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
            if message.message == WM_HOTKEY {
                paused.fetch_xor(true, Ordering::Relaxed);
                wake();
            }
        }
    });
}

pub fn is_registered() -> bool {
    REGISTERED.load(Ordering::Relaxed)
}
