//! Windows named file mapping that backs the frame [`Region`].

use crate::{MAPPING_NAME, READER_MAPPING_NAME, REGION_BYTES, Region};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_ALL_ACCESS, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS,
    MapViewOfFile, OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::core::HSTRING;

/// Milliseconds since boot; the same clock in every process of the session.
pub fn now_ms() -> u64 {
    // SAFETY: no preconditions.
    unsafe { GetTickCount64() }
}

/// An owned mapping of the shared frame region.
pub struct SharedMemory {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    region: Region,
}

// SAFETY: the handle and view are process-wide kernel objects; access to the
// mapped memory goes through `Region`, which is Send + Sync.
unsafe impl Send for SharedMemory {}
unsafe impl Sync for SharedMemory {}

impl SharedMemory {
    /// Creates (or reuses) the mapping as the producer and initialises it.
    pub fn create() -> windows::core::Result<Self> {
        let name = HSTRING::from(MAPPING_NAME);
        // SAFETY: plain Win32 calls with valid arguments; failures are mapped
        // to errors and the handle is closed on every early return.
        unsafe {
            let handle = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                0,
                REGION_BYTES as u32,
                &name,
            )?;
            Self::map(handle, FILE_MAP_ALL_ACCESS.0).inspect(|shm| shm.region.init())
        }
    }

    /// Opens an existing mapping read-only as a consumer.
    pub fn open() -> windows::core::Result<Self> {
        let name = HSTRING::from(MAPPING_NAME);
        // SAFETY: as above.
        unsafe {
            let handle = OpenFileMappingW(FILE_MAP_READ.0, false, &name)?;
            Self::map(handle, FILE_MAP_READ.0)
        }
    }

    unsafe fn map(handle: HANDLE, access: u32) -> windows::core::Result<Self> {
        // SAFETY: `handle` is a valid file mapping of at least REGION_BYTES.
        let view = unsafe {
            MapViewOfFile(
                handle,
                windows::Win32::System::Memory::FILE_MAP(access),
                0,
                0,
                REGION_BYTES,
            )
        };
        if view.Value.is_null() {
            let err = windows::core::Error::from_thread();
            // SAFETY: we own the handle.
            unsafe {
                let _ = CloseHandle(handle);
            }
            return Err(err);
        }
        // SAFETY: the view is page aligned, REGION_BYTES long and lives until
        // Drop unmaps it; Region does not outlive SharedMemory.
        let region = unsafe { Region::from_raw(view.Value.cast()) };
        Ok(Self {
            handle,
            view,
            region,
        })
    }

    pub fn region(&self) -> &Region {
        &self.region
    }
}

impl Drop for SharedMemory {
    fn drop(&mut self) {
        // SAFETY: view and handle were created in `map` and are released once.
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
    }
}

/// Tiny shared cell where the DirectShow consumer stamps the time it last
/// pulled a frame. The producer reads it to skip work while no application is
/// using the virtual camera.
pub struct ReaderSignal {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

// SAFETY: the handle and view are process-wide kernel objects; the cell is
// only touched with volatile 64-bit reads and writes.
unsafe impl Send for ReaderSignal {}
unsafe impl Sync for ReaderSignal {}

impl ReaderSignal {
    /// Creates or opens the reader cell on either side.
    pub fn open() -> windows::core::Result<Self> {
        let name = HSTRING::from(READER_MAPPING_NAME);
        // SAFETY: plain Win32 calls with a fixed 8-byte size.
        unsafe {
            let handle = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                0,
                std::mem::size_of::<u64>() as u32,
                &name,
            )?;
            let view = MapViewOfFile(
                handle,
                FILE_MAP_ALL_ACCESS,
                0,
                0,
                std::mem::size_of::<u64>(),
            );
            if view.Value.is_null() {
                let err = windows::core::Error::from_thread();
                let _ = CloseHandle(handle);
                return Err(err);
            }
            Ok(Self { handle, view })
        }
    }

    /// Consumer side: records that a frame was pulled now.
    pub fn beat(&self) {
        // SAFETY: the view is an 8-byte, 8-aligned mapping owned by self.
        unsafe { std::ptr::write_volatile(self.view.Value.cast::<u64>(), now_ms()) };
    }

    /// Producer side: timestamp of the last pull, or 0 when never pulled.
    pub fn last_beat(&self) -> u64 {
        // SAFETY: as above; 64-bit aligned volatile read is atomic on x86-64.
        unsafe { std::ptr::read_volatile(self.view.Value.cast::<u64>()) }
    }
}

impl Drop for ReaderSignal {
    fn drop(&mut self) {
        // SAFETY: view and handle are owned and released once.
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
    }
}
