//! Per-user install and removal: files, shortcuts, virtual-camera
//! registration, autostart and the Apps & features entry.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::process::Command;

use camcam_vcam_shm::{FILTER_CLSID, FILTER_DLL_NAME};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, FreeLibrary};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IPersistFile,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
    REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath,
    ShellLink,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, s};

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const UNINSTALL_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\CamCam";
const VIDEO_INPUT_CATEGORY: &str = "{860BB310-5D01-11D0-BD3B-00A0C911CE86}";
const APP_EXE_NAME: &str = "camcam.exe";
const SHORTCUT_NAME: &str = "Cam JD.lnk";
const LEGACY_SHORTCUT: &str = "CamCam.lnk";
const PRODUCT_NAME: &str = "Cam | JD";
const ICON_PREFIX: &str = "camcam-";
const UNINSTALLER_NAME: &str = "uninstall.exe";

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const PUBLISHER: &str = "Jansky Design";

#[derive(Clone, Copy)]
pub struct Options {
    pub autostart: bool,
    pub desktop_shortcut: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            autostart: true,
            desktop_shortcut: true,
        }
    }
}

pub struct Outcome {
    pub dir: PathBuf,
    pub warnings: Vec<String>,
}

pub fn install_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Programs")
        .join("CamCam")
}

pub fn installed_exe() -> PathBuf {
    install_dir().join(APP_EXE_NAME)
}

pub fn is_installed() -> bool {
    installed_exe().is_file()
}

pub fn payload_ready() -> bool {
    !APP_EXE.is_empty() && !FILTER_DLL.is_empty()
}

pub fn install(options: &Options) -> Result<Outcome, String> {
    if !payload_ready() {
        return Err(
            "This setup was built without the app payload. Build the workspace in release mode, then rebuild the installer.".to_owned(),
        );
    }
    let _com = Com::init()?;
    let dir = install_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;

    let exe = dir.join(APP_EXE_NAME);
    write_app(&exe, APP_EXE).map_err(|error| {
        format!(
            "cannot write {}: {error}. Close Cam | JD and try again.",
            exe.display()
        )
    })?;
    let dll = dir.join(FILTER_DLL_NAME);
    write_file(&dll, FILTER_DLL)
        .map_err(|error| format!("cannot write {}: {error}", dll.display()))?;

    // The icon file name carries its content hash so Explorer cannot keep
    // serving a stale cached icon across updates.
    let icon_bytes = camcam_brand::ico_bytes(&[16, 20, 24, 32, 40, 48, 64, 96, 128, 256]);
    let icon_name = format!("{ICON_PREFIX}{:08x}.ico", content_hash(&icon_bytes));
    remove_stale_icons(&dir, &icon_name);
    let icon = dir.join(&icon_name);
    write_file(&icon, &icon_bytes)
        .map_err(|error| format!("cannot write {}: {error}", icon.display()))?;
    notify_shell(&icon);

    let mut warnings = Vec::new();
    let uninstaller = dir.join(UNINSTALLER_NAME);
    let current = std::env::current_exe().map_err(|error| error.to_string())?;
    if current != uninstaller {
        if let Err(error) = std::fs::copy(&current, &uninstaller) {
            warnings.push(format!("uninstaller copy failed: {error}"));
        }
    }

    write_uninstall_entry(&dir, &icon, &uninstaller).unwrap_or_else(|error| {
        warnings.push(format!("cannot list Cam | JD in Apps & features: {error}"))
    });

    if let Err(error) = set_run_entry(options.autostart, &exe) {
        warnings.push(format!("autostart: {error}"));
    }

    let mut created = 0;
    if options.desktop_shortcut {
        match known_folder(&FOLDERID_Desktop) {
            Ok(desktop) => {
                remove_legacy_links(&desktop);
                if let Err(error) = create_shortcut(&desktop.join(SHORTCUT_NAME), &exe, &dir, &icon)
                {
                    warnings.push(format!("desktop shortcut: {error}"));
                } else {
                    created += 1;
                }
            }
            Err(error) => warnings.push(format!("desktop folder: {error}")),
        }
    }
    match known_folder(&FOLDERID_Programs) {
        Ok(programs) => {
            remove_legacy_links(&programs);
            if let Err(error) = create_shortcut(&programs.join(SHORTCUT_NAME), &exe, &dir, &icon) {
                warnings.push(format!("Start menu shortcut: {error}"));
            } else {
                created += 1;
            }
        }
        Err(error) => warnings.push(format!("Start menu folder: {error}")),
    }

    if let Err(error) = register_filter(&dll) {
        warnings.push(format!(
            "virtual camera registration: {error}; Cam | JD registers it on first start"
        ));
    } else {
        let _ = camcam_vcam_shm::write_preferred_format(camcam_vcam_shm::PreferredFormat {
            width: 1920,
            height: 1080,
            fps: 30,
        });
    }

    println!(
        "[setup] installed Cam | JD {VERSION} to {} ({created} shortcuts)",
        dir.display()
    );
    Ok(Outcome { dir, warnings })
}

pub fn uninstall() -> Result<Vec<String>, String> {
    let _com = Com::init()?;
    let dir = uninstall_dir();
    let mut warnings = Vec::new();

    let _ = Command::new("taskkill")
        .args(["/IM", APP_EXE_NAME, "/F"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    std::thread::sleep(std::time::Duration::from_millis(400));

    if let Err(error) = set_run_entry(false, &installed_exe()) {
        warnings.push(format!("autostart: {error}"));
    }
    let dll = dir.join(FILTER_DLL_NAME);
    if let Err(error) = unregister_filter(&dll) {
        warnings.push(format!("virtual camera: {error}"));
    }
    for path in clsid_paths() {
        if let Err(error) = delete_tree(&path) {
            warnings.push(format!("{path}: {error}"));
        }
    }
    if let Err(error) = delete_tree(UNINSTALL_KEY) {
        warnings.push(format!("Apps & features entry: {error}"));
    }

    for folder in [
        known_folder(&FOLDERID_Desktop),
        known_folder(&FOLDERID_Programs),
    ] {
        if let Ok(folder) = folder {
            for name in [SHORTCUT_NAME, LEGACY_SHORTCUT] {
                let link = folder.join(name);
                let _ = std::fs::remove_file(&link);
                notify_shell(&link);
            }
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let _ = std::fs::remove_dir_all(PathBuf::from(local).join("CamCam").join("vcam"));
    }

    let _ = std::fs::remove_dir_all(&dir);
    schedule_cleanup(&dir);

    println!("[setup] removed Cam | JD from {}", dir.display());
    Ok(warnings)
}

/// Prefers the recorded install location so the uninstaller works even when
/// it is started from elsewhere.
fn uninstall_dir() -> PathBuf {
    if let Some(dir) = read_install_location() {
        if dir.is_dir() {
            return dir;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if exe.file_name().is_some_and(|name| name == UNINSTALLER_NAME) {
            if let Some(parent) = exe.parent() {
                return parent.to_path_buf();
            }
        }
    }
    install_dir()
}

/// Removes the install and filter folders once this process has exited; a
/// running uninstaller cannot delete its own exe, and just-stopped DLLs stay
/// locked for a moment.
fn schedule_cleanup(dir: &Path) {
    let vcam = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|local| local.join("CamCam").join("vcam"));
    let batch = std::env::temp_dir().join(format!("camcam-cleanup-{}.bat", std::process::id()));
    let mut script = String::from("@echo off\r\nping -n 3 127.0.0.1 >nul\r\n");
    script.push_str(&format!(
        "if exist \"{0}\" rmdir /s /q \"{0}\"\r\n",
        dir.display()
    ));
    if let Some(vcam) = &vcam {
        script.push_str(&format!(
            "if exist \"{0}\" rmdir /s /q \"{0}\"\r\n",
            vcam.display()
        ));
    }
    script.push_str("(goto) 2>nul & del /f /q \"%~f0\" 2>nul\r\n");
    if std::fs::write(&batch, script).is_ok() {
        let _ = Command::new("cmd")
            .args(["/C", &batch.to_string_lossy()])
            .spawn();
    }
}

fn write_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, bytes)
}

/// Replacing a running app's exe fails; close CamCam once and retry.
fn write_app(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    match std::fs::write(path, bytes) {
        Ok(()) => Ok(()),
        Err(first) => {
            let _ = Command::new("taskkill")
                .args(["/IM", APP_EXE_NAME, "/F"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            std::thread::sleep(std::time::Duration::from_millis(700));
            std::fs::write(path, bytes).map_err(|_| first)
        }
    }
}

fn known_folder(id: &windows::core::GUID) -> Result<PathBuf, String> {
    // SAFETY: the API allocates the string with CoTaskMem and we free it.
    unsafe {
        let raw: PWSTR = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None)
            .map_err(|error| error.to_string())?;
        let text = raw.to_string().map_err(|error| error.to_string());
        CoTaskMemFree(Some(raw.0 as *const c_void));
        Ok(PathBuf::from(text?))
    }
}

fn create_shortcut(
    link_path: &Path,
    target: &Path,
    workdir: &Path,
    icon: &Path,
) -> Result<(), String> {
    // SAFETY: COM is initialized for this thread and all strings outlive the
    // calls; the link is saved before the objects are dropped.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| error.to_string())?;
        link.SetPath(&HSTRING::from(target))
            .map_err(|error| error.to_string())?;
        link.SetWorkingDirectory(&HSTRING::from(workdir))
            .map_err(|error| error.to_string())?;
        link.SetDescription(&HSTRING::from("Cam | JD virtual camera"))
            .map_err(|error| error.to_string())?;
        link.SetIconLocation(&HSTRING::from(icon), 0)
            .map_err(|error| error.to_string())?;
        let file: IPersistFile =
            windows::core::Interface::cast(&link).map_err(|error| error.to_string())?;
        file.Save(&HSTRING::from(link_path), true)
            .map_err(|error| error.to_string())?;
    }
    notify_shell(link_path);
    Ok(())
}

/// Asks Explorer to re-read one shell item instead of trusting its cache.
fn notify_shell(path: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::Shell::{SHCNE_UPDATEITEM, SHCNF_PATHW, SHChangeNotify};

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: the API only reads the NUL-terminated path for this call.
    unsafe {
        SHChangeNotify(
            SHCNE_UPDATEITEM,
            SHCNF_PATHW,
            Some(wide.as_ptr() as *const c_void),
            None,
        );
    }
}

fn content_hash(bytes: &[u8]) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for &byte in bytes {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn remove_legacy_links(folder: &Path) {
    let link = folder.join(LEGACY_SHORTCUT);
    if link.exists() {
        let _ = std::fs::remove_file(&link);
        notify_shell(&link);
    }
}

fn remove_stale_icons(dir: &Path, keep: &str) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let ours = name == "camcam.ico"
            || (name.starts_with(ICON_PREFIX) && name.ends_with(".ico"));
        if ours && name != keep {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn register_filter(dll: &Path) -> Result<(), String> {
    call_export(dll, true)
}

fn unregister_filter(dll: &Path) -> Result<(), String> {
    if dll.is_file() {
        call_export(dll, false)
    } else {
        Ok(())
    }
}

fn call_export(path: &Path, register: bool) -> Result<(), String> {
    // SAFETY: loads our own filter DLL and calls its registration export.
    unsafe {
        let module = LoadLibraryW(&HSTRING::from(path)).map_err(|error| error.to_string())?;
        let name = if register {
            s!("DllRegisterServer")
        } else {
            s!("DllUnregisterServer")
        };
        let result = match GetProcAddress(module, name) {
            Some(proc) => {
                let function: unsafe extern "system" fn() -> windows::core::HRESULT =
                    std::mem::transmute(proc);
                function().ok().map_err(|error| error.to_string())
            }
            None => Err("the filter DLL has no registration exports".to_owned()),
        };
        let _ = FreeLibrary(module);
        result
    }
}

fn clsid() -> String {
    let g = windows::core::GUID::from_u128(FILTER_CLSID);
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7]
    )
}

fn clsid_paths() -> Vec<String> {
    let clsid = clsid();
    vec![
        format!("Software\\Classes\\CLSID\\{clsid}"),
        format!("Software\\Classes\\CLSID\\{VIDEO_INPUT_CATEGORY}\\Instance\\{clsid}"),
    ]
}

fn set_run_entry(enabled: bool, exe: &Path) -> Result<(), String> {
    if enabled {
        let command = format!("\"{}\" --minimized", exe.display());
        set_string(RUN_KEY, Some("CamCam"), &command)
    } else {
        delete_value(RUN_KEY, "CamCam")
    }
}

fn write_uninstall_entry(dir: &Path, icon: &Path, uninstaller: &Path) -> Result<(), String> {
    set_string(UNINSTALL_KEY, Some("DisplayName"), PRODUCT_NAME)?;
    set_string(UNINSTALL_KEY, Some("DisplayVersion"), VERSION)?;
    set_string(UNINSTALL_KEY, Some("Publisher"), PUBLISHER)?;
    set_string(
        UNINSTALL_KEY,
        Some("InstallLocation"),
        &dir.display().to_string(),
    )?;
    set_string(
        UNINSTALL_KEY,
        Some("DisplayIcon"),
        &icon.display().to_string(),
    )?;
    set_string(
        UNINSTALL_KEY,
        Some("UninstallString"),
        &format!("\"{}\" --uninstall", uninstaller.display()),
    )?;
    set_string(
        UNINSTALL_KEY,
        Some("QuietUninstallString"),
        &format!("\"{}\" --uninstall --silent", uninstaller.display()),
    )?;
    let size_kb = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| entry.metadata().ok())
                .filter(|meta| meta.is_file())
                .map(|meta| meta.len())
                .sum::<u64>()
        })
        .unwrap_or(0)
        / 1024;
    set_dword(UNINSTALL_KEY, "EstimatedSize", size_kb as u32)?;
    set_dword(UNINSTALL_KEY, "NoModify", 1)?;
    set_dword(UNINSTALL_KEY, "NoRepair", 1)?;
    Ok(())
}

/// True when CamCam has an autostart entry for this user.
pub fn autostart_enabled() -> bool {
    read_string(RUN_KEY, "CamCam").is_some()
}

fn read_install_location() -> Option<PathBuf> {
    read_string(UNINSTALL_KEY, "InstallLocation").map(PathBuf::from)
}

fn read_string(path: &str, name: &str) -> Option<String> {
    let mut key = HKEY::default();
    // SAFETY: read-only key access; the key is closed below.
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            None,
            KEY_READ,
            &mut key,
        )
    };
    if opened.ok().is_err() {
        return None;
    }
    let mut kind = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let mut value = None;
    // SAFETY: the probe asks for the size, then the buffer is filled.
    unsafe {
        let probe = RegQueryValueExW(
            key,
            &HSTRING::from(name),
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        );
        if probe.ok().is_ok() && size > 0 {
            let mut data = vec![0u8; size as usize];
            if RegQueryValueExW(
                key,
                &HSTRING::from(name),
                None,
                Some(&mut kind),
                Some(data.as_mut_ptr()),
                Some(&mut size),
            )
            .ok()
            .is_ok()
            {
                let units: Vec<u16> = data[..size as usize]
                    .chunks_exact(2)
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                    .take_while(|&unit| unit != 0)
                    .collect();
                value = Some(String::from_utf16_lossy(&units));
            }
        }
        let _ = RegCloseKey(key);
    }
    value
}

fn set_string(path: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    let mut key = HKEY::default();
    // SAFETY: valid key path and out-pointer; the key is closed below.
    unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
        .ok()
        .map_err(|error| format!("{error}"))?;
        let data: Vec<u8> = value
            .encode_utf16()
            .chain(Some(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        let name = name.map(HSTRING::from);
        let result = match &name {
            Some(name) => RegSetValueExW(key, name, None, REG_SZ, Some(&data)),
            None => RegSetValueExW(key, PCWSTR::null(), None, REG_SZ, Some(&data)),
        };
        let _ = RegCloseKey(key);
        result.ok().map_err(|error| format!("{error}"))
    }
}

fn set_dword(path: &str, name: &str, value: u32) -> Result<(), String> {
    let mut key = HKEY::default();
    // SAFETY: valid key path and out-pointer; the key is closed below.
    unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
        .ok()
        .map_err(|error| format!("{error}"))?;
        let data = value.to_le_bytes();
        let result = RegSetValueExW(key, &HSTRING::from(name), None, REG_DWORD, Some(&data));
        let _ = RegCloseKey(key);
        result.ok().map_err(|error| format!("{error}"))
    }
}

fn delete_value(path: &str, name: &str) -> Result<(), String> {
    let mut key = HKEY::default();
    // SAFETY: writes to a key we own; a missing value is not an error.
    unsafe {
        let opened = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            None,
            KEY_WRITE,
            &mut key,
        );
        if opened.ok().is_err() {
            return Ok(());
        }
        let result = RegDeleteValueW(key, &HSTRING::from(name));
        let _ = RegCloseKey(key);
        if result == ERROR_FILE_NOT_FOUND || result.ok().is_ok() {
            Ok(())
        } else {
            Err(format!("{result:?}"))
        }
    }
}

fn delete_tree(path: &str) -> Result<(), String> {
    // SAFETY: removes keys this installer created; a missing key is fine.
    let result = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(path)) };
    if result == ERROR_FILE_NOT_FOUND || result.ok().is_ok() {
        Ok(())
    } else {
        Err(format!("{result:?}"))
    }
}

struct Com;

impl Com {
    fn init() -> Result<Self, String> {
        // SAFETY: paired with CoUninitialize in Drop on the same thread.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .map_err(|error| error.to_string())?;
        }
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: balances the CoInitializeEx above.
        unsafe { CoUninitialize() };
    }
}

include!(concat!(env!("OUT_DIR"), "/payload.rs"));
