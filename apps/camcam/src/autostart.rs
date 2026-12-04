//! Per-user Windows autostart through HKCU\...\CurrentVersion\Run.

use windows::core::HSTRING;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    REG_VALUE_TYPE,
};
use windows::core::PCWSTR;

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "CamCam";

pub fn command(minimized: bool) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let quoted = format!("\"{}\"", exe.display());
    Ok(if minimized {
        format!("{quoted} --minimized")
    } else {
        quoted
    })
}

pub fn is_enabled() -> bool {
    query().is_some()
}

pub fn is_minimized() -> bool {
    query().is_some_and(|command| command.contains("--minimized"))
}

pub fn query() -> Option<String> {
    let mut key = HKEY::default();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(RUN_KEY),
            None,
            KEY_READ,
            &mut key,
        )
    };
    if opened.is_err() {
        return None;
    }
    let name = HSTRING::from(VALUE_NAME);
    let mut kind = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let probe = unsafe {
        RegQueryValueExW(key, &name, None, Some(&mut kind), None, Some(&mut size))
    };
    if probe.is_err() || size == 0 {
        unsafe {
            let _ = RegCloseKey(key);
        }
        return None;
    }
    let mut data = vec![0u8; size as usize];
    let read = unsafe {
        RegQueryValueExW(
            key,
            &name,
            None,
            Some(&mut kind),
            Some(data.as_mut_ptr()),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    if read.is_err() {
        return None;
    }
    let units: Vec<u16> = data[..size as usize]
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|&unit| unit != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

pub fn set_enabled(enabled: bool, minimized: bool) -> Result<(), String> {
    if enabled {
        let command = command(minimized)?;
        write(&command)
    } else {
        delete()
    }
}

fn write(value: &str) -> Result<(), String> {
    let mut key = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(RUN_KEY),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
    };
    if status.is_err() {
        return Err(format!("cannot open Run key: {status:?}"));
    }
    let data: Vec<u8> = value
        .encode_utf16()
        .chain(Some(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    let result = unsafe {
        RegSetValueExW(
            key,
            &HSTRING::from(VALUE_NAME),
            None,
            REG_SZ,
            Some(&data),
        )
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    result.ok().map_err(|error| format!("cannot write Run entry: {error}"))
}

fn delete() -> Result<(), String> {
    let mut key = HKEY::default();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(RUN_KEY),
            None,
            KEY_WRITE,
            &mut key,
        )
    };
    if opened.is_err() {
        return Ok(());
    }
    let result = unsafe { RegDeleteValueW(key, &HSTRING::from(VALUE_NAME)) };
    unsafe {
        let _ = RegCloseKey(key);
    }
    if result == ERROR_FILE_NOT_FOUND || result.is_ok() {
        Ok(())
    } else {
        Err(format!("cannot remove Run entry: {result:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_entry_round_trips() {
        let previous = query();
        set_enabled(true, true).expect("write autostart");
        let written = query().expect("entry present");
        assert!(written.contains("--minimized"), "unexpected command: {written}");
        let exe = std::env::current_exe().unwrap();
        assert!(written.contains(&exe.display().to_string()));
        set_enabled(false, false).expect("remove autostart");
        assert!(query().is_none());

        if let Some(previous) = previous {
            write(&previous).expect("restore previous autostart");
        }
    }
}
