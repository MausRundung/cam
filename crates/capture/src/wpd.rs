//! Prototype access to the EOS PTP device through Windows Portable Devices.
//!
//! WPD's MTP driver exposes a vendor-operation channel
//! (`WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS`). If the camera answers Canon's
//! vendor opcodes through it, CamCam can pull live view without replacing the
//! Canon driver.

use windows::Win32::Devices::PortableDevices::{
    IPortableDevice, IPortableDeviceManager, IPortableDevicePropVariantCollection,
    IPortableDeviceValues, WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS, WPD_CLIENT_MAJOR_VERSION,
    WPD_CLIENT_MINOR_VERSION, WPD_CLIENT_NAME, WPD_CLIENT_REVISION,
    WPD_COMMAND_MTP_EXT_END_DATA_TRANSFER, WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITHOUT_DATA_PHASE,
    WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_READ,
    WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_WRITE,
    WPD_COMMAND_MTP_EXT_GET_SUPPORTED_VENDOR_OPCODES,
    WPD_COMMAND_MTP_EXT_GET_VENDOR_EXTENSION_DESCRIPTION, WPD_COMMAND_MTP_EXT_READ_DATA,
    WPD_COMMAND_MTP_EXT_WRITE_DATA, WPD_PROPERTY_COMMON_COMMAND_CATEGORY,
    WPD_PROPERTY_COMMON_COMMAND_ID, WPD_PROPERTY_COMMON_HRESULT,
    WPD_PROPERTY_MTP_EXT_OPERATION_CODE,
    WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS, WPD_PROPERTY_MTP_EXT_OPTIMAL_TRANSFER_BUFFER_SIZE,
    WPD_PROPERTY_MTP_EXT_RESPONSE_CODE, WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT,
    WPD_PROPERTY_MTP_EXT_TRANSFER_DATA, WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_READ,
    WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_READ,
    WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_WRITE,
    WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE,
    WPD_PROPERTY_MTP_EXT_VENDOR_EXTENSION_DESCRIPTION, WPD_PROPERTY_MTP_EXT_VENDOR_OPERATION_CODES,
};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::System::Variant::VT_UI4;
use windows::core::{GUID, PCWSTR, PWSTR};

const CLSID_PORTABLE_DEVICE: GUID = GUID::from_u128(0x728a21c5_3d9e_48d7_9810_864848f0f404);
const CLSID_PORTABLE_DEVICE_FTM: GUID = GUID::from_u128(0xf7c0039a_4762_488a_b4b3_760ef9a1ba9b);
const CLSID_PORTABLE_DEVICE_MANAGER: GUID = GUID::from_u128(0x0af10cec_2ecd_4b92_9581_34f6ae0637f3);
const CLSID_PORTABLE_DEVICE_VALUES: GUID = GUID::from_u128(0x0c15d503_d017_47ce_9016_7b3f978721cc);
const CLSID_PORTABLE_DEVICE_PROPCOLL: GUID = GUID::from_u128(0x08a99e2f_6d6d_4b80_af5a_baf2bcbe4cb9);

const PTP_RC_OK: u32 = 0x2001;
const EOS_SET_REMOTE_MODE: u32 = 0x9114;
const EOS_SET_EVENT_MODE: u32 = 0x9115;
const EOS_KEEP_DEVICE_ON: u32 = 0x911D;
const EOS_SET_PROP_VALUE_EX: u32 = 0x9110;
const EOS_REQUEST_PROP_VALUE: u32 = 0x9127;
const EOS_INITIATE_VIEWFINDER: u32 = 0x9151;
const EOS_TERMINATE_VIEWFINDER: u32 = 0x9152;
const EOS_GET_VIEWFINDER_DATA: u32 = 0x9153;
const EOS_EVF_OUTPUT_DEVICE: u32 = 0xD1B0;
const EOS_EVF_MODE: u32 = 0xD1B1;

#[derive(Clone, Debug)]
pub struct WpdDevice {
    pub id: String,
    pub friendly_name: String,
    pub manufacturer: String,
    pub description: String,
}

struct Com;

impl Com {
    fn init() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_err() && hr != windows::Win32::Foundation::RPC_E_CHANGED_MODE {
            return Err(format!("CoInitializeEx failed: {hr:?}"));
        }
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn pwstr_to_string(value: PWSTR) -> String {
    if value.is_null() {
        return String::new();
    }
    unsafe { value.to_string().unwrap_or_default() }
}

pub fn list_devices() -> Result<Vec<WpdDevice>, String> {
    let _com = Com::init()?;
    let manager: IPortableDeviceManager =
        unsafe { CoCreateInstance(&CLSID_PORTABLE_DEVICE_MANAGER, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| format!("PortableDeviceManager: {error}"))?;

    let _ = unsafe { manager.RefreshDeviceList() };
    let mut ids: *mut PWSTR = std::ptr::null_mut();
    let mut count = 0u32;
    unsafe { manager.GetDevices(&mut ids as *mut _ as *mut PWSTR, &mut count) }
        .map_err(|error| format!("GetDevices: {error}"))?;

    let mut devices = Vec::new();
    if !ids.is_null() {
        let slice = unsafe { std::slice::from_raw_parts(ids, count as usize) };
        for id in slice {
            let id_text = pwstr_to_string(*id);
            if id_text.is_empty() {
                continue;
            }
            let id_wide = wide(&id_text);
            devices.push(WpdDevice {
                friendly_name: device_text(&manager, &id_wide, "name"),
                manufacturer: device_text(&manager, &id_wide, "manufacturer"),
                description: device_text(&manager, &id_wide, "description"),
                id: id_text,
            });
        }
        unsafe { CoTaskMemFree(Some(ids as *const _)) };
    }
    Ok(devices)
}

fn device_text(manager: &IPortableDeviceManager, id: &[u16], kind: &str) -> String {
    let mut buffer = vec![0u16; 512];
    let mut length = buffer.len() as u32;
    let id = PCWSTR(id.as_ptr());
    let target = PWSTR(buffer.as_mut_ptr());
    let result = unsafe {
        match kind {
            "name" => manager.GetDeviceFriendlyName(id, target, &mut length),
            "manufacturer" => manager.GetDeviceManufacturer(id, target, &mut length),
            _ => manager.GetDeviceDescription(id, target, &mut length),
        }
    };
    if result.is_err() {
        return String::new();
    }
    let end = buffer.iter().position(|&unit| unit == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

pub fn probe_vendor_ops(device: &WpdDevice) -> Result<Vec<String>, String> {
    let _com = Com::init()?;
    let mut log = Vec::new();

    let info: IPortableDeviceValues =
        unsafe { CoCreateInstance(&CLSID_PORTABLE_DEVICE_VALUES, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| format!("PortableDeviceValues: {error}"))?;
    let name = wide("CamCam");
    unsafe {
        info.SetStringValue(&WPD_CLIENT_NAME, PCWSTR(name.as_ptr()))
            .map_err(|error| format!("client name: {error}"))?;
        info.SetUnsignedIntegerValue(&WPD_CLIENT_MAJOR_VERSION, 0)
            .map_err(|error| format!("client version: {error}"))?;
        info.SetUnsignedIntegerValue(&WPD_CLIENT_MINOR_VERSION, 1)
            .map_err(|error| format!("client version: {error}"))?;
        info.SetUnsignedIntegerValue(&WPD_CLIENT_REVISION, 0)
            .map_err(|error| format!("client version: {error}"))?;
    }

    let api: IPortableDevice =
        unsafe { CoCreateInstance(&CLSID_PORTABLE_DEVICE, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| format!("PortableDevice: {error}"))?;
    let device_id = wide(&device.id);
    unsafe { api.Open(PCWSTR(device_id.as_ptr()), &info) }
        .map_err(|error| format!("Open({}): {error}", device.friendly_name))?;
    log.push(format!("opened {}", device.friendly_name));

    let params: IPortableDeviceValues =
        unsafe { CoCreateInstance(&CLSID_PORTABLE_DEVICE_VALUES, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| format!("command values: {error}"))?;
    unsafe {
        params
            .SetGuidValue(
                &WPD_PROPERTY_COMMON_COMMAND_CATEGORY,
                &WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS,
            )
            .map_err(|error| format!("command category: {error}"))?;
        params
            .SetUnsignedIntegerValue(
                &WPD_PROPERTY_COMMON_COMMAND_ID,
                WPD_COMMAND_MTP_EXT_GET_SUPPORTED_VENDOR_OPCODES.pid,
            )
            .map_err(|error| format!("command id: {error}"))?;
    }

    match unsafe { api.SendCommand(0, &params) } {
        Ok(result) => {
            match unsafe {
                result.GetIPortableDevicePropVariantCollectionValue(
                    &WPD_PROPERTY_MTP_EXT_VENDOR_OPERATION_CODES,
                )
            } {
                Ok(list) => {
                    let count = 0u32;
                    if unsafe { list.GetCount(&count) }.is_ok() {
                        log.push(format!("vendor opcodes supported: {count}"));
                        for index in 0..count {
                            let mut value = PROPVARIANT::default();
                            match unsafe { list.GetAt(index, &mut value) } {
                                Ok(()) => {
                                    let (vt, number) = unsafe {
                                        (
                                            value.Anonymous.Anonymous.vt,
                                            value.Anonymous.Anonymous.Anonymous.ulVal,
                                        )
                                    };
                                    log.push(format!("  opcode {:04X} vt={vt:?}", number));
                                }
                                Err(error) => log.push(format!("  opcode {index}: {error}")),
                            }
                        }
                    }
                }
                Err(error) => log.push(format!("vendor opcode list unavailable: {error}")),
            }
        }
        Err(error) => log.push(format!("GET_SUPPORTED_VENDOR_OPCODES failed: {error}")),
    }

    let description_params: IPortableDeviceValues =
        unsafe { CoCreateInstance(&CLSID_PORTABLE_DEVICE_VALUES, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| format!("description values: {error}"))?;
    unsafe {
        description_params
            .SetGuidValue(
                &WPD_PROPERTY_COMMON_COMMAND_CATEGORY,
                &WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS,
            )
            .map_err(|error| format!("command category: {error}"))?;
        description_params
            .SetUnsignedIntegerValue(
                &WPD_PROPERTY_COMMON_COMMAND_ID,
                WPD_COMMAND_MTP_EXT_GET_VENDOR_EXTENSION_DESCRIPTION.pid,
            )
            .map_err(|error| format!("command id: {error}"))?;
    }
    match unsafe { api.SendCommand(0, &description_params) } {
        Ok(result) => {
            match unsafe {
                result.GetStringValue(&WPD_PROPERTY_MTP_EXT_VENDOR_EXTENSION_DESCRIPTION)
            } {
                Ok(text) => log.push(format!("vendor description: {}", pwstr_to_string(text))),
                Err(error) => log.push(format!("vendor description unavailable: {error}")),
            }
        }
        Err(error) => log.push(format!("GET_VENDOR_EXTENSION_DESCRIPTION failed: {error}")),
    }

    Ok(log)
}

fn dump_values(values: &IPortableDeviceValues, reason: &str) {
    let count = 0u32;
    if unsafe { values.GetCount(&count) }.is_err() {
        eprintln!("[wpd] response code missing ({reason}); values unreadable");
        return;
    }
    eprintln!("[wpd] response code missing ({reason}); {count} values:");
    for index in 0..count {
        let mut key = PROPERTYKEY::default();
        let mut value = PROPVARIANT::default();
        if unsafe { values.GetAt(index, &mut key, &mut value) }.is_err() {
            continue;
        }
        let vt = unsafe { value.Anonymous.Anonymous.vt };
        let scode = unsafe { value.Anonymous.Anonymous.Anonymous.scode };
        let number =
            unsafe { values.GetUnsignedIntegerValue(&key) }.unwrap_or_default();
        let large = unsafe { values.GetUnsignedLargeIntegerValue(&key) }.unwrap_or_default();
        let mut text = String::new();
        if let Ok(string) = unsafe { values.GetStringValue(&key) } {
            text = pwstr_take(string);
        }
        eprintln!(
            "[wpd]   pid={} vt={vt:?} scode={scode:#010X} u32={number} u64={large} str={text:?}",
            key.pid
        );
    }
}

fn new_values() -> Result<IPortableDeviceValues, String> {
    unsafe { CoCreateInstance(&CLSID_PORTABLE_DEVICE_VALUES, None, CLSCTX_INPROC_SERVER) }
        .map_err(|error| format!("PortableDeviceValues: {error}"))
}

fn prop_u32(value: u32) -> PROPVARIANT {
    let mut inner = PROPVARIANT_0_0::default();
    inner.vt = VT_UI4;
    inner.Anonymous.ulVal = value;
    PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: std::mem::ManuallyDrop::new(inner),
        },
    }
}

fn param_collection(params: &[u32]) -> Result<IPortableDevicePropVariantCollection, String> {
    let collection: IPortableDevicePropVariantCollection =
        unsafe { CoCreateInstance(&CLSID_PORTABLE_DEVICE_PROPCOLL, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| format!("OperationParams: {error}"))?;
    for param in params {
        let variant = prop_u32(*param);
        unsafe { collection.Add(&variant) }
            .map_err(|error| format!("OperationParams.Add: {error}"))?;
    }
    Ok(collection)
}

fn pwstr_take(value: PWSTR) -> String {
    if value.is_null() {
        return String::new();
    }
    let text = unsafe { value.to_string().unwrap_or_default() };
    unsafe { CoTaskMemFree(Some(value.0 as *const _)) };
    text
}

/// An open WPD session to a Canon body.
///
/// Keeps COM initialised and forwards Canon EOS vendor opcodes through the
/// Windows MTP driver's vendor-operation channel.
pub struct Session {
    api: IPortableDevice,
    _com: Com,
}

impl Session {
    pub fn open(device: &WpdDevice) -> Result<Self, String> {
        let com = Com::init()?;
        let info = new_values()?;
        let name = wide("CamCam");
        unsafe {
            info.SetStringValue(&WPD_CLIENT_NAME, PCWSTR(name.as_ptr()))
                .map_err(|error| format!("client name: {error}"))?;
            info.SetUnsignedIntegerValue(&WPD_CLIENT_MAJOR_VERSION, 0)
                .map_err(|error| format!("client version: {error}"))?;
            info.SetUnsignedIntegerValue(&WPD_CLIENT_MINOR_VERSION, 1)
                .map_err(|error| format!("client version: {error}"))?;
            info.SetUnsignedIntegerValue(&WPD_CLIENT_REVISION, 0)
                .map_err(|error| format!("client version: {error}"))?;
        }
        let api: IPortableDevice =
            unsafe { CoCreateInstance(&CLSID_PORTABLE_DEVICE_FTM, None, CLSCTX_INPROC_SERVER) }
                .map_err(|error| format!("PortableDeviceFTM: {error}"))?;
        let device_id = wide(&device.id);
        unsafe { api.Open(PCWSTR(device_id.as_ptr()), &info) }
            .map_err(|error| format!("Open({}): {error}", device.friendly_name))?;
        Ok(Self { api, _com: com })
    }

    fn command(&self, command: &PROPERTYKEY) -> Result<IPortableDeviceValues, String> {
        let values = new_values()?;
        unsafe {
            values
                .SetGuidValue(
                    &WPD_PROPERTY_COMMON_COMMAND_CATEGORY,
                    &WPD_CATEGORY_MTP_EXT_VENDOR_OPERATIONS,
                )
                .map_err(|error| format!("command category: {error}"))?;
            values
                .SetUnsignedIntegerValue(&WPD_PROPERTY_COMMON_COMMAND_ID, command.pid)
                .map_err(|error| format!("command id: {error}"))?;
        }
        Ok(values)
    }

    fn send(&self, values: &IPortableDeviceValues) -> Result<IPortableDeviceValues, String> {
        unsafe { self.api.SendCommand(0, values) }
            .map_err(|error| format!("SendCommand: {error}"))
    }

    fn set_operation(
        &self,
        command: &IPortableDeviceValues,
        opcode: u32,
        params: &[u32],
    ) -> Result<(), String> {
        unsafe {
            command
                .SetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPERATION_CODE, opcode)
                .map_err(|error| format!("operation code: {error}"))?;
            let collection = param_collection(params)?;
            command
                .SetIPortableDevicePropVariantCollectionValue(
                    &WPD_PROPERTY_MTP_EXT_OPERATION_PARAMS,
                    &collection,
                )
                .map_err(|error| format!("operation params: {error}"))?;
        }
        Ok(())
    }

    fn context_of(&self, values: &IPortableDeviceValues) -> Result<String, String> {
        let context =
            unsafe { values.GetStringValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT) }
                .map_err(|error| format!("transfer context: {error}"))?;
        Ok(pwstr_take(context))
    }

    fn end_transfer(&self, context: &str) {
        let Ok(command) = self.command(&WPD_COMMAND_MTP_EXT_END_DATA_TRANSFER) else {
            return;
        };
        let wide_context = wide(context);
        let ok = unsafe {
            command
                .SetStringValue(
                    &WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT,
                    PCWSTR(wide_context.as_ptr()),
                )
                .is_ok()
        };
        if ok {
            let _ = self.send(&command);
        }
    }

    fn response_code(values: &IPortableDeviceValues) -> u32 {
        match unsafe { values.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_RESPONSE_CODE) } {
            Ok(code) => code,
            Err(error) => {
                dump_values(values, &error.to_string());
                0xFFFF_FFFF
            }
        }
    }

    /// The MTP driver reports a successful data-phase command as VT_ERROR
    /// S_OK instead of a PTP response code, so accept either representation.
    fn transfer_status(values: &IPortableDeviceValues) -> Result<u32, String> {
        let count = 0u32;
        if unsafe { values.GetCount(&count) }.is_err() {
            return Ok(0xFFFF_FFFF);
        }
        for index in 0..count {
            let mut key = PROPERTYKEY::default();
            let mut raw = PROPVARIANT::default();
            if unsafe { values.GetAt(index, &mut key, &mut raw) }.is_err() {
                continue;
            }
            let is_mtp = key.fmtid == WPD_PROPERTY_MTP_EXT_RESPONSE_CODE.fmtid
                && key.pid == WPD_PROPERTY_MTP_EXT_RESPONSE_CODE.pid;
            let is_common = key.fmtid == WPD_PROPERTY_COMMON_HRESULT.fmtid
                && key.pid == WPD_PROPERTY_COMMON_HRESULT.pid;
            if !is_mtp && !is_common {
                continue;
            }
            let vt = unsafe { raw.Anonymous.Anonymous.vt };
            let code = unsafe { raw.Anonymous.Anonymous.Anonymous.scode };
            match vt.0 {
                19 => return Ok(code as u32),
                10 => {
                    return if code == 0 {
                        Ok(PTP_RC_OK)
                    } else {
                        Err(format!("PTP status {code:#010X}"))
                    };
                }
                _ => {}
            }
        }
        dump_values(values, "no numeric response");
        Ok(0xFFFF_FFFF)
    }

    fn retry_busy<F>(&self, mut call: F) -> Result<u32, String>
    where
        F: FnMut() -> Result<u32, String>,
    {
        let mut last = String::new();
        for attempt in 0..6 {
            match call() {
                Ok(code) => return Ok(code),
                Err(error) => {
                    let busy = error.contains("800700AA") || error.contains("800705B4");
                    last = error;
                    if !busy || attempt == 5 {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
            }
        }
        Err(last)
    }

    /// Executes a vendor opcode with no data phase; returns the PTP response.
    pub fn execute(&self, opcode: u32, params: &[u32]) -> Result<u32, String> {
        let command = self.command(&WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITHOUT_DATA_PHASE)?;
        self.set_operation(&command, opcode, params)?;
        let result = self.send(&command)?;
        Ok(Self::response_code(&result))
    }

    /// Executes a vendor opcode and drains its data phase.
    pub fn read(&self, opcode: u32, params: &[u32]) -> Result<(u32, Vec<u8>), String> {
        let command = self.command(&WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_READ)?;
        self.set_operation(&command, opcode, params)?;
        let result = self.send(&command)?;
        let response = Self::transfer_status(&result)?;
        if response != PTP_RC_OK {
            return Ok((response, Vec::new()));
        }
        let context = self.context_of(&result)?;
        let total = unsafe {
            result.GetUnsignedLargeIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE)
        }
        .unwrap_or(0);
        let chunk = unsafe {
            result.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPTIMAL_TRANSFER_BUFFER_SIZE)
        }
        .unwrap_or(1 << 20)
        .clamp(64 * 1024, 4 * 1024 * 1024);

        let mut data = Vec::new();
        loop {
            let command = self.command(&WPD_COMMAND_MTP_EXT_READ_DATA)?;
            let wide_context = wide(&context);
            let buffer = vec![0u8; chunk as usize];
            unsafe {
                command
                    .SetStringValue(
                        &WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT,
                        PCWSTR(wide_context.as_ptr()),
                    )
                    .map_err(|error| format!("read context: {error}"))?;
                command
                    .SetUnsignedIntegerValue(
                        &WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_READ,
                        chunk,
                    )
                    .map_err(|error| format!("read size: {error}"))?;
                command
                    .SetBufferValue(
                        &WPD_PROPERTY_MTP_EXT_TRANSFER_DATA,
                        buffer.as_slice(),
                    )
                    .map_err(|error| format!("read buffer: {error}"))?;
            }
            let part = self.send(&command)?;
            let mut buffer: *mut u8 = std::ptr::null_mut();
            let mut length = 0u32;
            let buffer_result = unsafe {
                part.GetBufferValue(
                    &WPD_PROPERTY_MTP_EXT_TRANSFER_DATA,
                    &mut buffer,
                    &mut length,
                )
            };
            if buffer_result.is_err() {
                eprintln!("[wpd] read failed: {buffer_result:?}");
                dump_values(&part, "read");
            }
            if buffer_result.is_ok() && !buffer.is_null() {
                if length > 0 {
                    data.extend_from_slice(unsafe {
                        std::slice::from_raw_parts(buffer, length as usize)
                    });
                }
                unsafe { CoTaskMemFree(Some(buffer.cast())) };
            }
            let received = unsafe {
                part.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_READ)
            }
            .unwrap_or(length);
            if received == 0 || length == 0 {
                break;
            }
            if total > 0 && data.len() as u64 >= total {
                break;
            }
        }
        self.end_transfer(&context);
        Ok((response, data))
    }

    /// Executes a vendor opcode with a host-to-device data phase.
    pub fn write(&self, opcode: u32, params: &[u32], payload: &[u8]) -> Result<u32, String> {
        let command = self.command(&WPD_COMMAND_MTP_EXT_EXECUTE_COMMAND_WITH_DATA_TO_WRITE)?;
        self.set_operation(&command, opcode, params)?;
        unsafe {
            command
                .SetUnsignedLargeIntegerValue(
                    &WPD_PROPERTY_MTP_EXT_TRANSFER_TOTAL_DATA_SIZE,
                    payload.len() as u64,
                )
                .map_err(|error| format!("transfer size: {error}"))?;
        }
        let result = self.send(&command)?;
        let response = Self::transfer_status(&result)?;
        if response != PTP_RC_OK {
            return Ok(response);
        }
        let context = self.context_of(&result)?;
        let chunk = unsafe {
            result.GetUnsignedIntegerValue(&WPD_PROPERTY_MTP_EXT_OPTIMAL_TRANSFER_BUFFER_SIZE)
        }
        .unwrap_or(1 << 16)
        .clamp(1024, 4 * 1024 * 1024) as usize;

        let mut offset = 0;
        while offset < payload.len() {
            let count = (payload.len() - offset).min(chunk);
            let command = self.command(&WPD_COMMAND_MTP_EXT_WRITE_DATA)?;
            let wide_context = wide(&context);
            unsafe {
                command
                    .SetStringValue(
                        &WPD_PROPERTY_MTP_EXT_TRANSFER_CONTEXT,
                        PCWSTR(wide_context.as_ptr()),
                    )
                    .map_err(|error| format!("write context: {error}"))?;
                command
                    .SetBufferValue(
                        &WPD_PROPERTY_MTP_EXT_TRANSFER_DATA,
                        &payload[offset..offset + count],
                    )
                    .map_err(|error| format!("write data: {error}"))?;
                command
                    .SetUnsignedIntegerValue(
                        &WPD_PROPERTY_MTP_EXT_TRANSFER_NUM_BYTES_TO_WRITE,
                        count as u32,
                    )
                    .map_err(|error| format!("write size: {error}"))?;
            }
            let _ = self.send(&command)?;
            offset += count;
        }
        self.end_transfer(&context);
        Ok(response)
    }

    fn set_eos_property(&self, property: u32, value: &[u8]) -> Result<u32, String> {
        let size = (8 + value.len()) as u32;
        let mut payload = Vec::with_capacity(size as usize);
        payload.extend_from_slice(&size.to_le_bytes());
        payload.extend_from_slice(&property.to_le_bytes());
        payload.extend_from_slice(value);
        self.write(EOS_SET_PROP_VALUE_EX, &[], &payload)
    }

    pub fn set_eos_u16(&self, property: u32, value: u16) -> Result<u32, String> {
        let mut bytes = value.to_le_bytes().to_vec();
        bytes.extend_from_slice(&[0, 0]);
        self.set_eos_property(property, &bytes)
    }

    pub fn set_eos_u32(&self, property: u32, value: u32) -> Result<u32, String> {
        self.set_eos_property(property, &value.to_le_bytes())
    }

    pub fn read_eos_property(&self, property: u32) -> Result<(u32, Vec<u8>), String> {
        self.read(EOS_REQUEST_PROP_VALUE, &[property])
    }

    /// Switches the body into remote mode and starts Canon live view.
    pub fn start_live_view(&self) -> Result<Vec<String>, String> {
        let mut log = Vec::new();
        let mut record = |name: &str, result: Result<u32, String>| match result {
            Ok(code) => log.push(format!("{name}: 0x{code:04X}")),
            Err(error) => log.push(format!("{name}: {error}")),
        };
        record("remote mode", self.execute(EOS_SET_REMOTE_MODE, &[1]));
        record("event mode", self.execute(EOS_SET_EVENT_MODE, &[1]));
        record("keep device on", self.execute(EOS_KEEP_DEVICE_ON, &[]));
        record(
            "evf mode",
            self.retry_busy(|| self.set_eos_u16(EOS_EVF_MODE, 1)),
        );
        record(
            "evf output PC",
            self.retry_busy(|| self.set_eos_u32(EOS_EVF_OUTPUT_DEVICE, 2)),
        );
        record(
            "initiate viewfinder",
            self.retry_busy(|| self.execute(EOS_INITIATE_VIEWFINDER, &[])),
        );
        drop(record);
        std::thread::sleep(std::time::Duration::from_millis(1200));
        Ok(log)
    }

    /// Pulls one live-view frame. The body returns length/type-tagged
    /// segments; the JPEG payload is returned when present.
    pub fn grab_jpeg(&self) -> Result<(u32, Option<Vec<u8>>), String> {
        let (response, data) = self.read(EOS_GET_VIEWFINDER_DATA, &[0x0020_0000, 0, 0])?;
        if response != PTP_RC_OK {
            return Ok((response, None));
        }
        let mut offset = 0;
        while offset + 8 <= data.len() {
            let length =
                u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
            let kind = u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap());
            if length < 8 || offset + length > data.len() {
                break;
            }
            if matches!(kind, 1 | 9 | 11) {
                let payload = &data[offset + 8..offset + length];
                if payload.starts_with(&[0xFF, 0xD8]) {
                    return Ok((response, Some(payload.to_vec())));
                }
            }
            offset += length;
        }
        Ok((response, None))
    }

    pub fn stop_live_view(&self) {
        let _ = self.execute(EOS_TERMINATE_VIEWFINDER, &[]);
        let _ = self.execute(EOS_SET_REMOTE_MODE, &[0]);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop_live_view();
    }
}

const WPD_EOS_INTERFACE: &str = "{6ac27878-a6fa-4155-ba85-f98f491d4f33}";

fn direct_device(instance: &str) -> WpdDevice {
    WpdDevice {
        id: format!(
            "\\\\?\\usb#vid_04a9&pid_32b4#{}#{}",
            instance.to_ascii_lowercase(),
            WPD_EOS_INTERFACE
        ),
        friendly_name: "Canon EOS 1300D".to_owned(),
        manufacturer: "Canon".to_owned(),
        description: "EOS 1300D".to_owned(),
    }
}

/// The Windows WPD enumerator is unreliable on this body, so fall back to
/// the PnP instance under the USB registry key when devices are listed empty.
fn registry_instances() -> Vec<String> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW,
    };
    let path = wide(r"SYSTEM\CurrentControlSet\Enum\USB\VID_04A9&PID_32B4");
    let mut key = HKEY::default();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(path.as_ptr()),
            None,
            KEY_READ,
            &mut key,
        )
    };
    if opened.is_err() {
        return Vec::new();
    }
    let mut instances = Vec::new();
    let mut index = 0u32;
    loop {
        let mut name = [0u16; 256];
        let mut length = name.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                key,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut length,
                None,
                None,
                None,
                None,
            )
        };
        if status.is_err() {
            break;
        }
        instances.push(String::from_utf16_lossy(&name[..length as usize]));
        index += 1;
    }
    unsafe {
        let _ = RegCloseKey(key);
    }
    instances
}

pub fn find_eos_device() -> Option<WpdDevice> {
    if let Ok(devices) = list_devices() {
        for device in devices {
            let id = device.id.to_ascii_lowercase();
            if id.contains("vid_04a9") && id.contains("pid_32b4") {
                return Some(device);
            }
        }
    }
    registry_instances().first().map(|instance| direct_device(instance))
}

/// An EOS body streaming Canon live view over the WPD vendor channel.
pub struct LiveView {
    session: Session,
}

impl LiveView {
    pub fn open() -> Result<Self, String> {
        let mut candidates = Vec::new();
        if let Ok(devices) = list_devices() {
            candidates.extend(devices.into_iter().filter(|device| {
                let id = device.id.to_ascii_lowercase();
                id.contains("vid_04a9") && id.contains("pid_32b4")
            }));
        }
        for instance in registry_instances() {
            candidates.push(direct_device(&instance));
        }
        if candidates.is_empty() {
            return Err("EOS not present on USB".to_owned());
        }

        let mut errors = Vec::new();
        for device in candidates {
            match Session::open(&device) {
                Ok(session) => match session.start_live_view() {
                    Ok(log) => {
                        eprintln!("[wpd] live view ready: {}", log.join(", "));
                        return Ok(Self { session });
                    }
                    Err(error) => errors.push(format!("{}: {error}", device.id)),
                },
                Err(error) => errors.push(format!("{}: {error}", device.id)),
            }
        }
        Err(errors.join("; "))
    }

    /// Returns the newest JPEG frame, or `None` when the body has not
    /// produced a new one yet.
    pub fn frame(&self) -> Result<Option<Vec<u8>>, String> {
        let (code, jpeg) = self.session.grab_jpeg()?;
        if code == PTP_RC_OK {
            Ok(jpeg)
        } else {
            Err(format!("viewfinder response 0x{code:04X}"))
        }
    }
}