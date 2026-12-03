fn main() {
    match camcam_capture::wpd::list_devices() {
        Ok(devices) => {
            println!("WPD devices: {}", devices.len());
            for device in &devices {
                println!(
                    "- {} | {} | {} | {}",
                    device.friendly_name, device.manufacturer, device.description, device.id
                );
            }
            for device in devices.iter().filter(|device| {
                let text = format!("{} {} {}", device.friendly_name, device.manufacturer, device.id);
                text.to_lowercase().contains("canon") || text.contains("04A9")
            }) {
                println!("\nProbing vendor operations on {}:", device.friendly_name);
                match camcam_capture::wpd::probe_vendor_ops(device) {
                    Ok(lines) => {
                        for line in lines {
                            println!("  {line}");
                        }
                    }
                    Err(error) => println!("  FAILED: {error}"),
                }
            }
        }
        Err(error) => println!("WPD enumeration failed: {error}"),
    }
}