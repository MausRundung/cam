//! Embeds the release build of the app and the filter DLL into the setup
//! executable. Build the release workspace before building this crate.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const ICON_SIZES: &[usize] = &[16, 20, 24, 32, 40, 48, 64, 96, 128, 256];

/// Finds the directory holding the freshly built `camcam.exe` and filter DLL.
/// Prefers `CAMCAM_PAYLOAD_DIR`; otherwise walks up from `OUT_DIR`, whose depth
/// changed with Cargo 1.100's build-dir layout, so no fixed level is assumed.
fn payload_dir(out: &Path) -> Option<PathBuf> {
    if let Some(dir) = env::var_os("CAMCAM_PAYLOAD_DIR") {
        return Some(PathBuf::from(dir));
    }
    out.ancestors()
        .skip(1)
        .map(PathBuf::from)
        .find(|dir| dir.join("camcam.exe").is_file() && dir.join("camcam_vcam_dshow.dll").is_file())
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../crates/brand/src/lib.rs");
    println!("cargo:rerun-if-changed=../../crates/brand/assets/logo.png");
    println!("cargo:rerun-if-env-changed=CAMCAM_PAYLOAD_DIR");
    println!("cargo:rerun-if-env-changed=CAMCAM_REQUIRE_PAYLOAD");
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let icon = out.join("camcam.ico");
        fs::write(&icon, camcam_brand::ico_bytes(ICON_SIZES)).expect("write icon");
        let mut res = winresource::WindowsResource::new();
        res.set_icon(icon.to_str().expect("icon path"));
        res.set("ProductName", "Cam | JD");
        res.set("FileDescription", "Cam | JD Setup");
        res.set("CompanyName", "Jansky Design");
        res.set(
            "LegalCopyright",
            "Copyright (c) 2026 Jansky Design. All rights reserved.",
        );
        res.compile().expect("compile Windows resources");
    }

    let require = env::var_os("CAMCAM_REQUIRE_PAYLOAD").is_some_and(|value| value != "0");
    let dir = payload_dir(&out);
    let app = dir.as_ref().map(|dir| dir.join("camcam.exe"));
    let dll = dir.as_ref().map(|dir| dir.join("camcam_vcam_dshow.dll"));
    if let Some(app) = &app {
        println!("cargo:rerun-if-changed={}", app.display());
    }
    if let Some(dll) = &dll {
        println!("cargo:rerun-if-changed={}", dll.display());
    }

    let code = match (&app, &dll) {
        (Some(app), Some(dll)) if app.is_file() && dll.is_file() => {
            let app_copy = out.join("payload-camcam.exe");
            let dll_copy = out.join("payload-vcam.dll");
            fs::copy(app, &app_copy).expect("copy camcam.exe");
            fs::copy(dll, &dll_copy).expect("copy filter dll");
            let app_path = app_copy.display().to_string().replace('\\', "/");
            let dll_path = dll_copy.display().to_string().replace('\\', "/");
            format!(
                "pub const APP_EXE: &[u8] = include_bytes!(r\"{app_path}\");\n\
                 pub const FILTER_DLL: &[u8] = include_bytes!(r\"{dll_path}\");\n"
            )
        }
        _ if require => panic!(
            "installer payload missing: build camcam and camcam-vcam-dshow first, or set \
             CAMCAM_PAYLOAD_DIR (searched {}; OUT_DIR={})",
            dir.as_deref()
                .map(|dir| dir.display().to_string())
                .unwrap_or_else(|| "nothing".to_owned()),
            out.display()
        ),
        _ => {
            "pub const APP_EXE: &[u8] = &[];\n\
             pub const FILTER_DLL: &[u8] = &[];\n"
                .to_owned()
        }
    };
    fs::write(out.join("payload.rs"), code).expect("write payload.rs");
}
