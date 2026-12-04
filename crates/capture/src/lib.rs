pub mod screen;
pub mod wpd;

pub use screen::{ScreenCapture, ScreenFrame, ScreenTarget, SourceOption, sources};
pub use wpd::{LiveView, find_eos_device};

pub const CANON_VID: u16 = 0x04A9;
pub const CANON_EOS_1300D_PID: u16 = 0x32B4;

#[derive(Clone, Copy, Debug)]
pub struct UsbId {
    pub vendor: u16,
    pub product: u16,
}

#[derive(Clone, Debug)]
pub struct ProbeResult {
    pub accessible: bool,
    pub detail: String,
    pub devices: Vec<UsbId>,
}

impl Default for ProbeResult {
    fn default() -> Self {
        Self {
            accessible: false,
            detail: "USB bus not probed yet.".to_owned(),
            devices: Vec::new(),
        }
    }
}

/// Checks whether the EOS PTP interface is reachable through WinUSB.
/// The camera keeps its Windows MTP driver until CamCam ships its own virtual
/// camera, so a miss here is expected during bring-up.
pub fn probe() -> ProbeResult {
    match nusb::list_devices() {
        Ok(devices) => {
            let mut found = Vec::new();
            for device in devices {
                let vendor = device.vendor_id();
                let product = device.product_id();
                if vendor == CANON_VID && product == CANON_EOS_1300D_PID {
                    found.push(UsbId { vendor, product });
                }
            }

            let detail = if found.is_empty() {
                "The EOS is not on USB. The 1300D drops its USB connection when it auto-powers off, so half-press the shutter to wake it or set Auto power off to Off in the camera menu. This check repeats every couple of seconds.".to_owned()
            } else {
                let noun = if found.len() == 1 { "interface" } else { "interfaces" };
                format!(
                    "{} EOS live-view {noun} visible on USB. CamCam streams through the MTP extension channel, so the camera stays on the Windows driver. This status refreshes automatically.",
                    found.len()
                )
            };

            ProbeResult {
                accessible: !found.is_empty(),
                detail,
                devices: found,
            }
        }
        Err(error) => ProbeResult {
            accessible: false,
            detail: format!("USB enumeration failed: {error}"),
            devices: Vec::new(),
        },
    }
}
