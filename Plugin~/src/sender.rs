use crate::spout::SenderNames;
use std::ffi::c_void;
use windows::core::{IUnknown, Interface};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Direct3D11on12::{D3D11On12CreateDevice, ID3D11On12Device, D3D11_RESOURCE_FLAGS};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIResource;

pub fn log_error(label: &str, name: &str, code: u32) {
    println!("UnitySpout2 error: {label} ({name}) - {code:x}");
}

/// D3D12 sources are copied through a D3D11On12 device, so that the shared
/// texture is a regular D3D11 one that every Spout receiver can open.
struct On12 {
    device: ID3D11On12Device,
    /// Keeps the wrapped Unity texture alive between frames.
    wrapped: Option<(*mut c_void, ID3D11Resource)>,
}

/// Derives the device from the source texture: mod loaders may never call UnityPluginLoad.
pub struct Sender {
    name: String,
    width: u32,
    height: u32,
    texture: Option<ID3D11Texture2D>,
    context: Option<ID3D11DeviceContext>,
    on12: Option<On12>,
    spout: SenderNames,
}

fn borrow_unknown(raw: &*mut c_void) -> Option<&IUnknown> {
    unsafe { IUnknown::from_raw_borrowed(raw) }
}

fn as_resource11(raw: *mut c_void) -> Option<ID3D11Resource> {
    // Borrow the caller's reference; `cast` does a QueryInterface and owns the result.
    borrow_unknown(&raw)?.cast().ok()
}

fn as_resource12(raw: *mut c_void) -> Option<ID3D12Resource> {
    borrow_unknown(&raw)?.cast().ok()
}

impl Sender {
    pub fn new(name: String, width: u32, height: u32) -> Self {
        Self { name, width, height, texture: None, context: None, on12: None, spout: SenderNames::new() }
    }

    pub fn update(&mut self, source: *mut c_void) {
        if source.is_null() {
            return;
        }
        if self.texture.is_none() && !self.initialize(source) {
            return;
        }
        let (Some(ctx), Some(tex)) = (&self.context, &self.texture) else { return };

        if let Some(on12) = &mut self.on12 {
            // D3D12 source: wrap it (cached per native pointer), copy, hand it back.
            if on12.wrapped.as_ref().map(|w| w.0) != Some(source) {
                on12.wrapped = None;
                let Some(res12) = as_resource12(source) else {
                    log_error("Texture type", &self.name, 0);
                    return;
                };
                let flags = D3D11_RESOURCE_FLAGS { BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() };
                let mut wrapped: Option<ID3D11Resource> = None;
                // Unity leaves render textures in the render target state at end of frame.
                let state = D3D12_RESOURCE_STATE_RENDER_TARGET;
                if let Err(e) = unsafe { on12.device.CreateWrappedResource(&res12, &flags, state, state, &mut wrapped) } {
                    log_error("CreateWrappedResource", &self.name, e.code().0 as u32);
                    return;
                }
                on12.wrapped = wrapped.map(|w| (source, w));
            }
            let Some((_, wrapped)) = &on12.wrapped else { return };
            unsafe {
                on12.device.AcquireWrappedResources(&[Some(wrapped.clone())]);
                ctx.CopyResource(tex, wrapped);
                on12.device.ReleaseWrappedResources(&[Some(wrapped.clone())]);
                ctx.Flush();
            }
            return;
        }

        let Some(src) = as_resource11(source) else {
            log_error("Texture type", &self.name, 0);
            return;
        };
        unsafe { ctx.CopyResource(tex, &src) };
    }

    /// Returns the D3D11 device to create the shared texture on (plus its immediate context).
    fn device_for(&mut self, source: *mut c_void) -> Option<(ID3D11Device, ID3D11DeviceContext)> {
        if let Some(src) = as_resource11(source) {
            let device = unsafe { src.GetDevice() }.ok()?;
            let ctx = unsafe { device.GetImmediateContext() }.ok()?;
            return Some((device, ctx));
        }
        let Some(src12) = as_resource12(source) else {
            log_error("Not a D3D11/D3D12 texture", &self.name, 0);
            return None;
        };
        let mut device12: Option<ID3D12Device> = None;
        if let Err(e) = unsafe { src12.GetDevice(&mut device12) } {
            log_error("GetDevice (D3D12)", &self.name, e.code().0 as u32);
            return None;
        }
        let device12 = device12?;

        // Prefer Unity's own queue so our copy is ordered with its rendering.
        let queue_raw = crate::unity_d3d12_queue();
        let queue: ID3D12CommandQueue = match unsafe { IUnknown::from_raw_borrowed(&queue_raw) } {
            Some(q) => q.cast().ok()?,
            None => {
                let desc = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() };
                match unsafe { device12.CreateCommandQueue(&desc) } {
                    Ok(q) => q,
                    Err(e) => {
                        log_error("CreateCommandQueue", &self.name, e.code().0 as u32);
                        return None;
                    }
                }
            }
        };

        let (mut device, mut ctx) = (None, None);
        let queue_unknown: IUnknown = queue.cast().ok()?;
        let hr = unsafe {
            D3D11On12CreateDevice(
                &device12,
                0,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                Some(&[Some(queue_unknown)]),
                0,
                Some(&mut device),
                Some(&mut ctx),
                None,
            )
        };
        if let Err(e) = hr {
            log_error("D3D11On12CreateDevice", &self.name, e.code().0 as u32);
            return None;
        }
        let (device, ctx) = (device?, ctx?);
        self.on12 = Some(On12 { device: device.cast().ok()?, wrapped: None });
        Some((device, ctx))
    }

    fn initialize(&mut self, source: *mut c_void) -> bool {
        let Some((device, context)) = self.device_for(source) else { return false };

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
        if let Err(e) = unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) } {
            log_error("CreateTexture2D", &self.name, e.code().0 as u32);
            self.on12 = None;
            return false;
        }
        let Some(texture) = texture else { return false };

        let handle = match texture.cast::<IDXGIResource>().and_then(|r| unsafe { r.GetSharedHandle() }) {
            Ok(h) => h,
            Err(e) => {
                log_error("GetSharedHandle", &self.name, e.code().0 as u32);
                self.on12 = None;
                return false;
            }
        };

        if !self.spout.create_sender(&self.name, self.width, self.height, handle.0 as isize, desc.Format.0 as u32) {
            log_error("CreateSender", &self.name, 0);
            self.on12 = None;
            return false;
        }

        self.context = Some(context);
        self.texture = Some(texture);
        true
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        if self.texture.take().is_some() {
            self.spout.release(&self.name);
        }
        self.on12 = None;
        self.context = None;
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

        let mut s = Sender::new("rs-e2e".into(), 64, 32);
        s.update(tex.as_raw());
        assert!(s.texture.is_some(), "shared texture created");

        let mem = crate::shm::SharedMemory::open("rs-e2e").expect("sender map visible");
        drop(mem);
        drop(s);
        assert!(crate::shm::SharedMemory::open("rs-e2e").is_none(), "map released");
    }
}
