use std::time::Duration;

use camcam_capture::wpd;

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ byte as u64).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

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
    let args: Vec<String> = std::env::args().collect();
    let direct_id = if args.iter().any(|arg| arg == "--direct") {
        Some(r"\\?\usb#vid_04a9&pid_32b4#6&d0dc2f0&0&4#{6ac27878-a6fa-4155-ba85-f98f491d4f33}".to_owned())
    } else {
        args.get(1).cloned()
    };
    let discovered = devices.iter().find(|device| {
        let text = format!(
            "{} {} {}",
            device.friendly_name, device.manufacturer, device.id
        )
        .to_lowercase();
        text.contains("canon") || text.contains("04a9")
    });
    let device = match (discovered, direct_id) {
        (Some(device), _) => device.clone(),
        (None, Some(id)) => {
            println!("Using direct device id: {id}");
            wpd::WpdDevice {
                id,
                friendly_name: "Canon EOS 1300D (direct)".to_owned(),
                manufacturer: String::new(),
                description: String::new(),
            }
        }
        (None, None) => {
            println!("No Canon body found on WPD.");
            return;
        }
    };
    let device = &device;

    println!("\nOpening {}", device.friendly_name);
    let session = match wpd::Session::open(device) {
        Ok(session) => session,
        Err(error) => {
            println!("Open failed: {error}");
            return;
        }
    };
    match session.read(0x1001, &[]) {
        Ok((response, data)) => {
            println!("GetDeviceInfo: response {response:#06X} bytes {}", data.len())
        }
        Err(error) => println!("GetDeviceInfo failed: {error}"),
    }
    match session.start_live_view() {
        Ok(log) => {
            for line in log {
                println!("  {line}");
            }
        }
        Err(error) => println!("Live view setup failed: {error}"),
    }

    for property in [0xD1B1u32, 0xD1B0] {
        match session.read_eos_property(property) {
            Ok((response, data)) => println!(
                "property {property:#06X}: response {response:#06X} data {data:02X?}"
            ),
            Err(error) => println!("property {property:#06X}: {error}"),
        }
    }
    std::thread::sleep(Duration::from_millis(800));
    if std::env::args().any(|arg| arg == "--bench") {
        let started = std::time::Instant::now();
        let mut grabs = 0usize;
        let mut unique = 0usize;
        let mut last = 0u64;
        let mut total_us = 0u128;
        while started.elapsed() < Duration::from_secs(6) {
            let t = std::time::Instant::now();
            match session.grab_jpeg() {
                Ok((_, Some(jpeg))) => {
                    total_us += t.elapsed().as_micros();
                    grabs += 1;
                    let digest = fnv(&jpeg);
                    if digest != last {
                        unique += 1;
                        last = digest;
                    }
                }
                Ok((_, None)) => std::thread::sleep(Duration::from_millis(2)),
                Err(error) => {
                    println!("grab error: {error}");
                    break;
                }
            }
        }
        let avg = if grabs > 0 {
            total_us as f64 / 1000.0 / grabs as f64
        } else {
            0.0
        };
        println!(
            "bench: grabs={grabs} unique={unique} avg_grab={avg:.1} ms unique_fps={:.1}",
            unique as f64 / started.elapsed().as_secs_f64()
        );
        session.stop_live_view();
        return;
    }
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