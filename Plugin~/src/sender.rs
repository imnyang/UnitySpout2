use crate::d3d::{as_resource11, gfx_for, log_error, Gfx};
use crate::spout::SenderNames;
use std::ffi::c_void;
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIResource;

/// Derives the device from the source texture: mod loaders may never call UnityPluginLoad.
pub struct Sender {
    name: Vec<u8>,
    width: u32,
    height: u32,
    texture: Option<ID3D11Texture2D>,
    gfx: Option<Gfx>,
    spout: SenderNames,
}

impl Sender {
    pub fn new(name: Vec<u8>, width: u32, height: u32) -> Self {
        Self { name, width, height, texture: None, gfx: None, spout: SenderNames::new() }
    }

    pub fn update(&mut self, source: *mut c_void) {
        if source.is_null() {
            return;
        }
        if self.texture.is_none() && !self.initialize(source) {
            return;
        }
        let (Some(gfx), Some(tex)) = (&mut self.gfx, &self.texture) else { return };

        if let Some(on12) = &mut gfx.on12 {
            // D3D12 source: wrap it (cached per native pointer), copy, hand it back.
            let ctx = &gfx.context;
            if on12.with_wrapped(source, &self.name, |wrapped| unsafe { ctx.CopyResource(tex, wrapped) }) {
                unsafe { ctx.Flush() };
            }
            return;
        }

        let Some(src) = as_resource11(source) else {
            log_error("Texture type", &self.name, 0);
            return;
        };
        unsafe { gfx.context.CopyResource(tex, &src) };
    }

    fn initialize(&mut self, source: *mut c_void) -> bool {
        let Some(gfx) = gfx_for(source, &self.name) else { return false };

        let desc = D3D11_TEXTURE2D_DESC {
            Width: self.width,
            Height: self.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_SHARED.0 as u32,
        };

        let mut texture = None;
        if let Err(e) = unsafe { gfx.device.CreateTexture2D(&desc, None, Some(&mut texture)) } {
            log_error("CreateTexture2D", &self.name, e.code().0 as u32);
            return false;
        }
        let Some(texture) = texture else { return false };

        let handle = match texture.cast::<IDXGIResource>().and_then(|r| unsafe { r.GetSharedHandle() }) {
            Ok(h) => h,
            Err(e) => {
                log_error("GetSharedHandle", &self.name, e.code().0 as u32);
                return false;
            }
        };

        if !self.spout.create_sender(&self.name, self.width, self.height, handle.0 as isize, desc.Format.0 as u32) {
            log_error("CreateSender", &self.name, 0);
            return false;
        }

        self.gfx = Some(gfx);
        self.texture = Some(texture);
        true
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        if self.texture.take().is_some() {
            self.spout.release(&self.name);
        }
        self.gfx = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;

    #[test]
    fn sender_end_to_end() {
        let mut device = None;
        unsafe {
            D3D11CreateDevice(
                None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(),
                D3D11_CREATE_DEVICE_FLAG(0), None, D3D11_SDK_VERSION, Some(&mut device), None, None,
            )
            .unwrap();
        }
        let device = device.unwrap();
        let desc = D3D11_TEXTURE2D_DESC {
            Width: 64, Height: 32, MipLevels: 1, ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let mut tex = None;
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut tex)).unwrap() };
        let tex = tex.unwrap();

        let mut s = Sender::new(b"rs-e2e".to_vec(), 64, 32);
        s.update(tex.as_raw());
        assert!(s.texture.is_some(), "shared texture created");

        let mem = crate::shm::SharedMemory::open(b"rs-e2e").expect("sender map visible");
        drop(mem);
        drop(s);
        assert!(crate::shm::SharedMemory::open(b"rs-e2e").is_none(), "map released");
    }
}
