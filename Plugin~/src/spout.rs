//! Spout sender registry: sender name list, active sender and per-sender
//! texture info, stored in named shared memory (Spout 2.007 protocol).

use crate::shm::SharedMemory;
use std::collections::{BTreeSet, HashMap};
use std::ffi::c_void;
use windows::core::PCSTR;
use windows::Win32::System::LibraryLoader::GetModuleFileNameA;
use windows::Win32::System::Registry::{RegGetValueA, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

const MAX_NAME_LEN: usize = 256;
const DEFAULT_MAX_SENDERS: usize = 64;

/// Layout shared with all Spout apps (280 bytes).
#[repr(C)]
struct SharedTextureInfo {
    share_handle: u32,
    width: u32,
    height: u32,
    format: u32,
    usage: u32,
    description: [u8; 256],
    partner_id: u32,
}
const _: () = assert!(std::mem::size_of::<SharedTextureInfo>() == 280);

pub struct SenderNames {
    max_senders: usize,
    names: Option<SharedMemory>,
    active: Option<SharedMemory>,
    senders: HashMap<Vec<u8>, SharedMemory>,
}

fn read_max_senders() -> usize {
    let mut value: u32 = 0;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueA(
            HKEY_CURRENT_USER,
            PCSTR(b"Software\\Leading Edge\\Spout\0".as_ptr()),
            PCSTR(b"MaxSenders\0".as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    if r.is_ok() && value > 0 { value as usize } else { DEFAULT_MAX_SENDERS }
}

/// # Safety
/// `buf` must point to at least `max * MAX_NAME_LEN` readable bytes.
unsafe fn read_set(buf: *const u8, max: usize) -> BTreeSet<Vec<u8>> {
    let mut set = BTreeSet::new();
    for i in 0..max {
        let slot = std::slice::from_raw_parts(buf.add(i * MAX_NAME_LEN), MAX_NAME_LEN);
        if slot[0] == 0 {
            break; // end of list. (The original also stopped at bytes >= 0x80 via signed `char`.)
        }
        let len = slot.iter().position(|&b| b == 0).unwrap_or(MAX_NAME_LEN);
        set.insert(slot[..len].to_vec());
    }
    set
}

/// # Safety
/// `buf` must point to at least `max * MAX_NAME_LEN` writable bytes.
unsafe fn write_set(set: &BTreeSet<Vec<u8>>, buf: *mut u8, max: usize) {
    let mut n = 0;
    for name in set {
        let slot = buf.add(n * MAX_NAME_LEN);
        let len = name.len().min(MAX_NAME_LEN - 1);
        std::ptr::copy_nonoverlapping(name.as_ptr(), slot, len);
        *slot.add(len) = 0;
        n += 1;
        if n >= max {
            break;
        }
    }
    if n < max {
        *buf.add(n * MAX_NAME_LEN) = 0; // terminate the list
    }
}

impl SenderNames {
    pub fn new() -> Self {
        Self { max_senders: read_max_senders(), names: None, active: None, senders: HashMap::new() }
    }

    fn ensure_set(&mut self) -> bool {
        if self.names.is_none() {
            self.names = SharedMemory::create(b"SpoutSenderNames", self.max_senders * MAX_NAME_LEN);
        }
        self.names.is_some()
    }

    fn set_active(active: &mut Option<SharedMemory>, name: &[u8]) -> bool {
        if name.is_empty() || name.len() + 1 > MAX_NAME_LEN {
            return false;
        }
        if active.is_none() {
            *active = SharedMemory::create(b"ActiveSenderName", MAX_NAME_LEN);
        }
        let Some(active) = active else { return false };
        let Some(g) = active.lock() else { return false };
        unsafe {
            std::ptr::copy_nonoverlapping(name.as_ptr(), g.ptr(), name.len());
            *g.ptr().add(name.len()) = 0;
        }
        true
    }

    fn get_active(active: &Option<SharedMemory>) -> Option<Vec<u8>> {
        let g = active.as_ref()?.lock()?;
        let slot = unsafe { std::slice::from_raw_parts(g.ptr(), MAX_NAME_LEN) };
        let len = slot.iter().position(|&b| b == 0).unwrap_or(MAX_NAME_LEN);
        Some(slot[..len].to_vec())
    }

    /// Drop names whose per-sender map no longer exists (dead senders).
    fn clean(&self, set: &mut BTreeSet<Vec<u8>>) -> bool {
        let before = set.len();
        set.retain(|n| {
            self.senders.contains_key(n)
                || SharedMemory::open(n).is_some()
        });
        set.len() != before
    }

    pub fn register(&mut self, name: &[u8]) -> bool {
        if !self.ensure_set() {
            return false;
        }
        let max = self.max_senders;
        let (ok, activate) = {
            let Some(g) = self.names.as_ref().and_then(|m| m.lock()) else { return false };
            let mut set = unsafe { read_set(g.ptr(), max) };
            if set.len() == max {
                return true; // full: skip registration, same as the original
            }
            let mut inserted = set.insert(name.to_vec());
            if !inserted {
                if self.clean(&mut set) {
                    unsafe { write_set(&set, g.ptr(), max) };
                }
                inserted = set.insert(name.to_vec());
            }
            if inserted {
                unsafe { write_set(&set, g.ptr(), max) };
            }
            (inserted, inserted)
        };
        if activate {
            // The sender set lock is released first: the active-sender map has its own mutex.
            Self::set_active(&mut self.active, name);
        }
        ok
    }

    pub fn release(&mut self, name: &[u8]) -> bool {
        if name.is_empty() || !self.ensure_set() {
            return false;
        }
        self.senders.remove(name);
        let max = self.max_senders;
        let Some(g) = self.names.as_ref().and_then(|m| m.lock()) else { return false };
        let mut set = unsafe { read_set(g.ptr(), max) };
        if !set.remove(name) {
            return false;
        }
        unsafe { write_set(&set, g.ptr(), max) };
        if let Some(first) = set.iter().next().cloned() {
            let was_active = Self::get_active(&self.active).is_some_and(|a| a == name);
            if was_active || set.len() == 1 {
                Self::set_active(&mut self.active, &first);
            }
        }
        true
    }

    /// Register the sender and publish its texture info.
    pub fn create_sender(&mut self, name: &[u8], width: u32, height: u32, handle: isize, format: u32) -> bool {
        self.register(name);
        if !self.senders.contains_key(name) {
            match SharedMemory::create(name, std::mem::size_of::<SharedTextureInfo>()) {
                Some(m) => {
                    self.senders.insert(name.to_vec(), m);
                }
                None => return false,
            }
        }
        let Some(g) = self.senders[name].lock() else { return false };

        let mut info = SharedTextureInfo {
            share_handle: handle as u32, // legacy 32-bit handle, as in Spout
            width,
            height,
            format,
            usage: 0,
            description: [0; 256],
            partner_id: 0,
        };
        // Host path, stored as bytes in the wide-char description field.
        let mut path = [0u8; 256];
        unsafe { GetModuleFileNameA(None, &mut path) };
        info.description = path;
        unsafe { std::ptr::write(g.ptr() as *mut SharedTextureInfo, info) };
        true
    }
}

/// What a sender publishes about its shared texture.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct SenderInfo {
    pub handle: u32,
    pub width: u32,
    pub height: u32,
    pub format: u32,
}

/// Read the texture info from a sender's own map.
pub fn read_info(mem: &SharedMemory) -> Option<SenderInfo> {
    let g = mem.lock()?;
    let info = unsafe { std::ptr::read(g.ptr() as *const SharedTextureInfo) };
    Some(SenderInfo { handle: info.share_handle, width: info.width, height: info.height, format: info.format })
}

/// Read-only view of the sender list and the active sender.
pub struct Reader {
    max_senders: usize,
    names: Option<SharedMemory>,
    active: Option<SharedMemory>,
}

impl Reader {
    pub fn new() -> Self {
        Self { max_senders: read_max_senders(), names: None, active: None }
    }

    /// Sender names, sorted.
    pub fn list(&mut self) -> Vec<Vec<u8>> {
        if self.names.is_none() {
            // Created when no sender ever existed; an existing map keeps its size.
            self.names = SharedMemory::open(b"SpoutSenderNames")
                .or_else(|| SharedMemory::create(b"SpoutSenderNames", self.max_senders * MAX_NAME_LEN));
        }
        let Some(g) = self.names.as_ref().and_then(|m| m.lock()) else { return Vec::new() };
        unsafe { read_set(g.ptr(), self.max_senders) }.into_iter().collect()
    }

    pub fn active(&mut self) -> Option<Vec<u8>> {
        if self.active.is_none() {
            self.active = SharedMemory::open(b"ActiveSenderName");
        }
        let g = self.active.as_ref()?.lock()?;
        let slot = unsafe { std::slice::from_raw_parts(g.ptr(), MAX_NAME_LEN) };
        let len = slot.iter().position(|&b| b == 0).unwrap_or(MAX_NAME_LEN);
        if len == 0 { None } else { Some(slot[..len].to_vec()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_roundtrip() {
        let mut a = SenderNames::new();
        assert!(a.create_sender(b"rs-test-a", 640, 360, 0x1234, 28));
        let mut b = SenderNames::new();
        assert!(b.create_sender(b"rs-test-b", 1, 2, 0x99, 28));

        // Read back as an independent receiver would.
        let names = SharedMemory::open(b"SpoutSenderNames").unwrap();
        let g = names.lock().unwrap();
        let set = unsafe { read_set(g.ptr(), read_max_senders()) };
        assert!(set.contains(&b"rs-test-a"[..]) && set.contains(&b"rs-test-b"[..]));
        drop(g);

        let info_mem = SharedMemory::open(b"rs-test-a").unwrap();
        let g = info_mem.lock().unwrap();
        let info = unsafe { &*(g.ptr() as *const SharedTextureInfo) };
        assert_eq!((info.share_handle, info.width, info.height, info.format), (0x1234, 640, 360, 28));
        assert_ne!(info.description[0], 0, "host path recorded");
        drop(g);

        let active = SharedMemory::open(b"ActiveSenderName").unwrap();
        let g = active.lock().unwrap();
        let slot = unsafe { std::slice::from_raw_parts(g.ptr(), 9) };
        assert_eq!(slot, b"rs-test-b");
        drop(g);

        assert!(b.release(b"rs-test-b"));
        assert!(a.release(b"rs-test-a"));
        let g = names.lock().unwrap();
        let set = unsafe { read_set(g.ptr(), read_max_senders()) };
        assert!(!set.contains(&b"rs-test-a"[..]) && !set.contains(&b"rs-test-b"[..]));
    }
}
