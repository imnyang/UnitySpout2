//! Spout receiver: follows a sender (by name, or the active one) and copies its
//! shared texture into a Unity texture.

use crate::d3d::{as_resource11, gfx_for, log_error, Gfx};
use crate::shm::SharedMemory;
use crate::spout::{read_info, Reader, SenderInfo};
use std::ffi::c_void;
use windows::core::Interface;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D11::*;

/// Returned to C# by `GetReceiverInfo`; layout must match UnitySpout2.ReceiverInfo (Plugin.cs).
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct ReceiverInfo {
    pub connected: i32,
    pub width: u32,
    pub height: u32,
    /// DXGI_FORMAT of the sender's texture.
    pub format: u32,
    /// Bumped whenever the sender, its size, format or texture changes.
    pub generation: u32,
}

struct Connection {
    name: Vec<u8>,
    map: SharedMemory,
}

pub struct Receiver {
    /// Requested sender; empty means "the active sender".
    requested: Vec<u8>,
    reader: Reader,
    conn: Option<Connection>,
    info: SenderInfo,
    generation: u32,
    gfx: Option<Gfx>,
    /// Shared texture opened for `info.handle`.
    shared: Option<ID3D11Texture2D>,
}

impl Receiver {
    pub fn new(requested: Vec<u8>) -> Self {
        Self {
            requested,
            reader: Reader::new(),
            conn: None,
            info: SenderInfo::default(),
            generation: 0,
            gfx: None,
            shared: None,
        }
    }

    pub fn sender_name(&self) -> Option<Vec<u8>> {
        self.conn.as_ref().map(|c| c.name.clone())
    }

    /// Re-read the sender list and its info; true while connected to a sender.
    fn refresh(&mut self) -> bool {
        let target = if self.requested.is_empty() {
            self.reader.active()
        } else {
            Some(self.requested.clone())
        };
        let Some(target) = target else { return self.disconnect() };
        if !self.reader.list().contains(&target) {
            return self.disconnect();
        }
        if self.conn.as_ref().map(|c| &c.name) != Some(&target) {
            let Some(map) = SharedMemory::open(&target) else {
                return self.disconnect();
            };
            self.conn = Some(Connection { name: target, map });
            self.info = SenderInfo::default();
        }
        let Some(info) = self.conn.as_ref().and_then(|c| read_info(&c.map)) else {
            return self.disconnect();
        };
        if info.handle == 0 || info.width == 0 || info.height == 0 {
            return self.disconnect();
        }
        if info != self.info {
            self.info = info;
            self.generation = self.generation.wrapping_add(1);
            self.shared = None;
        }
        true
    }

    fn disconnect(&mut self) -> bool {
        if self.conn.take().is_some() {
            self.generation = self.generation.wrapping_add(1);
        }
        self.info = SenderInfo::default();
        self.shared = None;
        false
    }

    /// Main-thread query: what a destination texture has to look like.
    pub fn query(&mut self) -> ReceiverInfo {
        let connected = self.refresh();
        ReceiverInfo {
            connected: connected as i32,
            width: self.info.width,
            height: self.info.height,
            format: self.info.format,
            generation: self.generation,
        }
    }

    /// Render-thread: copy the sender's texture into `dest` (a Unity native texture).
    pub fn update(&mut self, dest: *mut c_void) {
        if dest.is_null() || !self.refresh() {
            return;
        }
        let name = self.requested.clone();
        if self.gfx.is_none() {
            self.gfx = gfx_for(dest, &name);
        }
        let Some(gfx) = &mut self.gfx else { return };

        if self.shared.is_none() {
            let mut tex: Option<ID3D11Texture2D> = None;
            let handle = HANDLE(self.info.handle as usize as *mut c_void);
            if let Err(e) = unsafe { gfx.device.OpenSharedResource(handle, &mut tex) } {
                log_error("OpenSharedResource", &name, e.code().0 as u32);
                return;
            }
            self.shared = tex;
        }
        let Some(shared) = &self.shared else { return };

        // The destination is reallocated on the C# side after a change; skip until it matches.
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { shared.GetDesc(&mut desc) };
        let ctx = &gfx.context;
        let src: ID3D11Resource = match shared.cast() {
            Ok(r) => r,
            Err(_) => return,
        };

        if let Some(on12) = &mut gfx.on12 {
            if let Some(d12) = crate::d3d::as_resource12(dest) {
                let d = unsafe { d12.GetDesc() };
                if d.Width != desc.Width as u64 || d.Height != desc.Height {
                    return;
                }
            }
            if on12.with_wrapped(dest, &name, |wrapped| unsafe { ctx.CopyResource(wrapped, &src) }) {
                unsafe { ctx.Flush() };
            }
            return;
        }

        let Some(dst) = as_resource11(dest) else {
            log_error("Texture type", &name, 0);
            return;
        };
        if let Ok(t) = dst.cast::<ID3D11Texture2D>() {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            unsafe { t.GetDesc(&mut d) };
            if d.Width != desc.Width || d.Height != desc.Height {
                return;
            }
        }
        unsafe { ctx.CopyResource(&dst, &src) };
    }
}
