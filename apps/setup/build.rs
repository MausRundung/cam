//! Embeds the release build of the app and the filter DLL into the setup
//! executable. Build the release workspace before building this crate.

use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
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
