use std::time::Duration;

use camcam_capture::wpd;

fn main() {
    let devices = match wpd::list_devices() {
        Ok(devices) => devices,
        Err(error) => {
            println!("WPD enumeration failed: {error}");
            return;
        }
    };
    println!("WPD devices: {}", devices.len());
    for device in &devices {
        println!(
            "- {} | {} | {} | {}",
            device.friendly_name, device.manufacturer, device.description, device.id
        );
    }
    let Some(device) = devices.iter().find(|device| {
        let text = format!(
            "{} {} {}",
            device.friendly_name, device.manufacturer, device.id
        )
        .to_lowercase();
        text.contains("canon") || text.contains("04a9")
    }) else {
        println!("No Canon body found on WPD.");
        return;
    };

    println!("\nOpening {}", device.friendly_name);
    let session = match wpd::Session::open(device) {
        Ok(session) => session,
        Err(error) => {
            println!("Open failed: {error}");
            return;
        }
    };
    match session.start_live_view() {
        Ok(log) => {
            for line in log {
                println!("  {line}");
            }
        }
        Err(error) => println!("Live view setup failed: {error}"),
    }

    std::thread::sleep(Duration::from_millis(800));
    let mut saved = false;
    for attempt in 0..30 {
        match session.grab_jpeg() {
            Ok((response, Some(jpeg))) => {
                let path = std::env::temp_dir().join("camcam-live.jpg");
                match std::fs::write(&path, &jpeg) {
                    Ok(()) => println!(
                        "frame {attempt}: {response:#06X}, {} bytes -> {}",
                        jpeg.len(),
                        path.display()
                    ),
                    Err(error) => println!("frame {attempt}: write failed: {error}"),
                }
                saved = true;
                break;
            }
            Ok((response, None)) => println!("frame {attempt}: response {response:#06X}, no JPEG yet"),
            Err(error) => {
                println!("frame {attempt}: {error}");
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    session.stop_live_view();
    if !saved {
        println!("No live-view JPEG received.");
    }
}