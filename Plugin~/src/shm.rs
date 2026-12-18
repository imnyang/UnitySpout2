//! Named shared memory with a companion named mutex (`<name>_mutex`).
//! Wire-compatible with Spout's `SpoutSharedMemory`.

use std::ffi::CString;
use windows::core::PCSTR;
use windows::Win32::Foundation::{
    CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows::Win32::System::Memory::{
    CreateFileMappingA, MapViewOfFile, OpenFileMappingA, UnmapViewOfFile, FILE_MAP_ALL_ACCESS,
    MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};
use windows::Win32::System::Threading::{CreateMutexA, ReleaseMutex, WaitForSingleObject};

const LOCK_TIMEOUT_MS: u32 = 67;

pub struct SharedMemory {
    map: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    mutex: HANDLE,
}

pub struct Guard<'a> {
    mem: &'a SharedMemory,
}

impl SharedMemory {
    /// Create a segment, or attach to an existing one (its size is kept).
    pub fn create(name: &[u8], size: usize) -> Option<Self> {
        let cname = CString::new(name).ok()?;
        let name_ptr = PCSTR(cname.as_ptr() as *const u8);
        unsafe {
            let map = CreateFileMappingA(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                0,
                size as u32,
                name_ptr,
            )
            .ok()?;
            Self::finish(map, &cname)
        }
    }

    /// Attach to an existing segment only.
    pub fn open(name: &[u8]) -> Option<Self> {
        let cname = CString::new(name).ok()?;
        unsafe {
            let map =
                OpenFileMappingA(FILE_MAP_ALL_ACCESS.0, false, PCSTR(cname.as_ptr() as *const u8))
                    .ok()?;
            Self::finish(map, &cname)
        }
    }

    unsafe fn finish(map: HANDLE, cname: &CString) -> Option<Self> {
        let view = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, 0);
        if view.Value.is_null() {
            let _ = CloseHandle(map);
            return None;
        }
        let mut mname = cname.as_bytes().to_vec();
        mname.extend_from_slice(b"_mutex\0");
        let mutex = match CreateMutexA(None, false, PCSTR(mname.as_ptr())) {
            Ok(m) => m,
            Err(_) => {
                let _ = UnmapViewOfFile(view);
                let _ = CloseHandle(map);
                return None;
            }
        };
        Some(Self { map, view, mutex })
    }

    /// Lock the segment; the guard yields the mapped buffer.
    pub fn lock(&self) -> Option<Guard<'_>> {
        unsafe {
            if WaitForSingleObject(self.mutex, LOCK_TIMEOUT_MS) != WAIT_OBJECT_0 {
                return None;
            }
        }
        Some(Guard { mem: self })
    }
}

impl Guard<'_> {
    pub fn ptr(&self) -> *mut u8 {
        self.mem.view.Value as *mut u8
    }
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.mem.mutex);
        }
    }
}

impl Drop for SharedMemory {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.mutex);
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.map);
        }
    }
}
