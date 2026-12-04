//! Lists capture sources and saves one frame to %TEMP%\camcam-screen.png.
//!
//! Usage: cargo run -p camcam-capture --example screen_shot -- monitor:1
//!        cargo run -p camcam-capture --example screen_shot -- title:Notepad

use std::sync::{Arc, Mutex};
use std::time::Duration;

use camcam_capture::{ScreenCapture, ScreenTarget, sources};

fn main() {
    for option in sources().iter().take(25) {
        println!("{:<40} {}", option.label, option.detail);
    }
    let argument = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "monitor:1".to_owned());
    let target = if let Some(title) = argument.strip_prefix("title:") {
        ScreenTarget::Window {
            handle: 0,
            title: title.to_owned(),
        }
    } else {
        let index = argument
            .strip_prefix("monitor:")
            .and_then(|index| index.parse().ok())
            .unwrap_or(1);
        ScreenTarget::Monitor {
            index,
            name: format!("Display {index}"),
        }
    };

    let slot = Arc::new(Mutex::new(None));
    let capture = ScreenCapture::start(&target, slot).expect("capture start");
    let mut frame = None;
    for _ in 0..60 {
        frame = capture.latest();
        if frame.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let frame = frame.expect("no screen frames arrived");
    let image = image::RgbaImage::from_raw(frame.width, frame.height, frame.rgba.clone())
        .expect("rgba image");
    let path = std::env::temp_dir().join("camcam-screen.png");
    image.save(&path).expect("save png");
    println!(
        "saved {} ({}x{})",
        path.display(),
        frame.width,
        frame.height
    );
}
