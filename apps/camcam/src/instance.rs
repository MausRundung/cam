//! Keeps a single CamCam instance and forwards activation to it.

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, HANDLE, GetLastError, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, INFINITE, SetEvent, WaitForSingleObject,
};
use windows::core::HSTRING;

const INSTANCE: &str = "Local\\CamCam.instance.v1";
const SHOW_EVENT: &str = "Local\\CamCam.show.v1";

/// Returns false when another instance already owns CamCam; that instance is
/// asked to show its window.
pub fn claim_primary() -> bool {
    let mutex_name = HSTRING::from(INSTANCE);
    let mutex = match unsafe { CreateMutexW(None, false, &mutex_name) } {
        Ok(handle) => handle,
        Err(_) => return true,
    };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        let event_name = HSTRING::from(SHOW_EVENT);
        if let Ok(event) = unsafe { CreateEventW(None, false, false, &event_name) } {
            unsafe {
                let _ = SetEvent(event);
                let _ = CloseHandle(event);
            }
        }
        unsafe {
            let _ = CloseHandle(mutex);
        }
        return false;
    }
    let _ = mutex;

    let event_name = HSTRING::from(SHOW_EVENT);
    if let Ok(event) = unsafe { CreateEventW(None, false, false, &event_name) } {
        let raw = event.0 as isize;
        std::thread::spawn(move || loop {
            let result = unsafe {
                WaitForSingleObject(HANDLE(raw as *mut core::ffi::c_void), INFINITE)
            };
            if result == WAIT_OBJECT_0 {
                crate::tray::request_show();
            }
        });
        let _ = event;
    }
    true
}
