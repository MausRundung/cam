//! Embeds the CamCam mark and version info into camcam.exe, so Explorer,
//! the taskbar and Alt+Tab resolve the icon from the binary itself.

use std::path::PathBuf;

const ICON_SIZES: &[usize] = &[16, 20, 24, 32, 40, 48, 64, 96, 128, 256];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../crates/brand/src/lib.rs");
    println!("cargo:rerun-if-changed=../../crates/brand/assets/logo.png");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let icon = out.join("camcam.ico");
    std::fs::write(&icon, camcam_brand::ico_bytes(ICON_SIZES)).expect("write icon");

    let mut res = winresource::WindowsResource::new();
    res.set_icon(icon.to_str().expect("icon path"));
    res.set("ProductName", "Cam | JD");
    res.set("FileDescription", "Cam | JD");
    res.set("CompanyName", "Jansky Design");
    res.set(
        "LegalCopyright",
        "Copyright (c) 2026 Jansky Design. All rights reserved.",
    );
    res.compile().expect("compile Windows resources");
}