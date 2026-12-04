//! Installing the DirectShow virtual camera and publishing frames to it.
//!
//! The filter DLL is built from `crates/vcam-dshow`. It is copied to
//! `%LOCALAPPDATA%\CamCam\vcam\` under a content-hashed name and registered
//! for the current user (no administrator rights), so running video apps keep
//! working while a new build replaces the old one.

use std::path::{Path, PathBuf};

use camcam_core::Frame;
use camcam_vcam_shm::{Nv12View, ReaderSignal, SharedMemory, now_ms, rgb_to_nv12};
use windows::Win32::Foundation::FreeLibrary;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegDeleteTreeW, RegOpenKeyExW,
};
use windows::core::{HRESULT, HSTRING, s};

const VIDEO_INPUT_CATEGORY: &str = "{860BB310-5D01-11D0-BD3B-00A0C911CE86}";
const CLSID: &str = "{CA3CC0A1-6F2D-4D8B-9B61-2A7D5E314C88}";

fn class_path() -> String {
    format!("Software\\Classes\\CLSID\\{CLSID}")
}

fn instance_path() -> String {
    format!("Software\\Classes\\CLSID\\{VIDEO_INPUT_CATEGORY}\\Instance\\{CLSID}")
}

pub fn dll_available() -> bool {
    filter_dll().is_some()
}

/// The filter is normally next to the app. During development only the
/// release workspace build may exist, so fall back to it.
fn filter_dll() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let direct = dir.join(camcam_vcam_shm::FILTER_DLL_NAME);
    if direct.exists() {
        return Some(direct);
    }
    let release = dir
        .parent()?
        .join("release")
        .join(camcam_vcam_shm::FILTER_DLL_NAME);
    release.exists().then_some(release)
}

pub fn is_registered() -> bool {
    let mut key = HKEY::default();
    // SAFETY: opens our own per-user COM key and closes it on success.
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(class_path()),
            None,
            KEY_READ,
            &mut key,
        )
    };
    if opened.is_ok() {
        // SAFETY: the handle was opened above.
        let _ = unsafe { RegCloseKey(key) };
        true
    } else {
        false
    }
}

fn content_hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ byte as u64).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn vcam_dir() -> Result<PathBuf, String> {
    std::env::var_os("LOCALAPPDATA")
        .map(|dir| PathBuf::from(dir).join("CamCam").join("vcam"))
        .ok_or_else(|| "LOCALAPPDATA is not set".to_owned())
}

fn call_export(path: &Path, register: bool) -> Result<(), String> {
    // SAFETY: we load our own DLL, call its documented COM self-registration
    // export with the expected signature and unload it again.
    unsafe {
        let module = LoadLibraryW(&HSTRING::from(path.as_os_str())).map_err(|e| e.to_string())?;
        let entry = if register {
            s!("DllRegisterServer")
        } else {
            s!("DllUnregisterServer")
        };
        let result = match GetProcAddress(module, entry) {
            Some(proc) => {
                let function: unsafe extern "system" fn() -> HRESULT = std::mem::transmute(proc);
                function().ok().map_err(|e| e.to_string())
            }
            None => Err("the filter DLL has no registration exports".to_owned()),
        };
        let _ = FreeLibrary(module);
        result
    }
}

/// Installs and registers the virtual camera for the current user.
/// Returns a hint when running apps must be restarted to see the new build.
pub fn register() -> Result<Option<String>, String> {
    let built = filter_dll().ok_or_else(|| {
        format!(
            "{} was not found next to the app; build the workspace first",
            camcam_vcam_shm::FILTER_DLL_NAME
        )
    })?;
    let bytes = std::fs::read(&built).map_err(|error| format!("{}: {error}", built.display()))?;

    let dir = vcam_dir()?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let stem = camcam_vcam_shm::FILTER_DLL_NAME.trim_end_matches(".dll");
    let file_name = format!("{stem}-{:016x}.dll", content_hash(&bytes));
    let installed = dir.join(&file_name);
    if std::fs::read(&installed).ok().as_deref() != Some(bytes.as_slice()) {
        std::fs::write(&installed, &bytes)
            .map_err(|e| format!("cannot install {}: {e}", installed.display()))?;
    }

    call_export(&installed, true)?;
    let _ = camcam_vcam_shm::write_preferred_format(camcam_vcam_shm::PreferredFormat {
        width: 1920,
        height: 1080,
        fps: 30,
    });

    let mut in_use = false;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name != file_name
                && name.starts_with(stem)
                && name.ends_with(".dll")
                && std::fs::remove_file(entry.path()).is_err()
            {
                in_use = true;
            }
        }
    }
    Ok(in_use.then(|| {
        "Video apps that were already open keep the previous filter until you restart them."
            .to_owned()
    }))
}

/// Removes the registration and the installed filter copies.
pub fn unregister() -> Result<(), String> {
    let dir = vcam_dir()?;
    let stem = camcam_vcam_shm::FILTER_DLL_NAME.trim_end_matches(".dll");
    let mut first_error = None;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(stem) && name.ends_with(".dll") {
                if let Err(error) = call_export(&entry.path(), false) {
                    first_error.get_or_insert(error);
                }
            }
        }
    }

    for path in [class_path(), instance_path()] {
        // SAFETY: removes keys this app created for the current user.
        unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(path)); }
    }

    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(stem) && name.ends_with(".dll") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Producer side of the shared-memory transport.
pub struct Output {
    shm: SharedMemory,
    reader: ReaderSignal,
    nv12: Vec<u8>,
}

impl Output {
    pub fn open() -> Result<Self, String> {
        SharedMemory::create()
            .and_then(|shm| ReaderSignal::open().map(|reader| (shm, reader)))
            .map(|(shm, reader)| Self {
                shm,
                reader,
                nv12: Vec::new(),
            })
            .map_err(|e| e.to_string())
    }

    /// True while a video app is actively pulling frames from the filter.
    pub fn consumer_active(&self) -> bool {
        let beat = self.reader.last_beat();
        beat != 0 && now_ms().saturating_sub(beat) <= 1500
    }

    pub fn publish(&mut self, frame: &Frame) -> bool {
        let (width, height) = (frame.width as usize, frame.height as usize);
        if width < 2 || height < 2 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return false;
        }
        rgb_to_nv12(&frame.rgb, width, height, &mut self.nv12);
        match Nv12View::packed(&self.nv12, width, height) {
            Some(view) => {
                self.shm.region().publish(&view, now_ms());
                true
            }
            None => false,
        }
    }

    pub fn stop(&self) {
        self.shm.region().mark_stopped();
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.stop();
    }
}