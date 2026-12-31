//! Embeds the release build of the app and the filter DLL into the setup
//! executable. Build the release workspace before building this crate.

use std::fs;
use std::path::PathBuf;

const ICON_SIZES: &[usize] = &[16, 20, 24, 32, 40, 48, 64, 96, 128, 256];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../crates/brand/src/lib.rs");
    println!("cargo:rerun-if-changed=../../crates/brand/assets/logo.png");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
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
    // OUT_DIR is target/<profile>/build/camcam-setup-<hash>/out.
    let profile_dir = out
        .ancestors()
        .nth(3)
        .expect("profile directory")
        .to_path_buf();
    let app = profile_dir.join("camcam.exe");
    let dll = profile_dir.join("camcam_vcam_dshow.dll");
    println!("cargo:rerun-if-changed={}", app.display());
    println!("cargo:rerun-if-changed={}", dll.display());

    let code = if app.exists() && dll.exists() {
        let app_copy = out.join("payload-camcam.exe");
        let dll_copy = out.join("payload-vcam.dll");
        fs::copy(&app, &app_copy).expect("copy camcam.exe");
        fs::copy(&dll, &dll_copy).expect("copy filter dll");
        let app_path = app_copy.display().to_string().replace('\\', "/");
        let dll_path = dll_copy.display().to_string().replace('\\', "/");
        format!(
            "pub const APP_EXE: &[u8] = include_bytes!(r\"{app_path}\");\n\
             pub const FILTER_DLL: &[u8] = include_bytes!(r\"{dll_path}\");\n"
        )
    } else {
        "pub const APP_EXE: &[u8] = &[];\n\
         pub const FILTER_DLL: &[u8] = &[];\n"
            .to_owned()
    };
    fs::write(out.join("payload.rs"), code).expect("write payload.rs");
}
