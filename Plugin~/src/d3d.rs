//! D3D11 / D3D12 plumbing shared by senders and receivers.
//!
//! D3D12 textures are reached through a D3D11On12 device, so the texture that
//! is shared with other applications is always a regular D3D11 one.

use std::ffi::c_void;
use windows::core::{IUnknown, Interface};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Direct3D11on12::{D3D11On12CreateDevice, ID3D11On12Device, D3D11_RESOURCE_FLAGS};
use windows::Win32::Graphics::Direct3D12::*;

pub fn log_error(label: &str, name: &[u8], code: u32) {
    println!("UnitySpout2 error: {label} ({}) - {code:x}", String::from_utf8_lossy(name));
}

fn borrow_unknown(raw: &*mut c_void) -> Option<&IUnknown> {
    unsafe { IUnknown::from_raw_borrowed(raw) }
}

pub fn as_resource11(raw: *mut c_void) -> Option<ID3D11Resource> {
    // Borrow the caller's reference; `cast` does a QueryInterface and owns the result.
    borrow_unknown(&raw)?.cast().ok()
}

pub fn as_resource12(raw: *mut c_void) -> Option<ID3D12Resource> {
    borrow_unknown(&raw)?.cast().ok()
}

/// A D3D11On12 device plus the Unity texture wrapped on it.
pub struct On12 {
    device: ID3D11On12Device,
    /// Keeps the wrapped Unity texture alive between frames.
    wrapped: Option<(*mut c_void, ID3D11Resource)>,
}

impl On12 {
    /// Run `f` with the Unity D3D12 texture `source` acquired as a D3D11 resource.
    pub fn with_wrapped(&mut self, source: *mut c_void, name: &[u8], f: impl FnOnce(&ID3D11Resource)) -> bool {
        if self.wrapped.as_ref().map(|w| w.0) != Some(source) {
            self.wrapped = None;
            let Some(res12) = as_resource12(source) else {
                log_error("Texture type", name, 0);
                return false;
            };
            let flags = D3D11_RESOURCE_FLAGS { BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() };
            let mut wrapped: Option<ID3D11Resource> = None;
            // Unity leaves render textures in the render target state at end of frame.
            let state = D3D12_RESOURCE_STATE_RENDER_TARGET;
            if let Err(e) = unsafe { self.device.CreateWrappedResource(&res12, &flags, state, state, &mut wrapped) } {
                log_error("CreateWrappedResource", name, e.code().0 as u32);
                return false;
            }
            self.wrapped = wrapped.map(|w| (source, w));
        }
        let Some((_, wrapped)) = &self.wrapped else { return false };
        unsafe { self.device.AcquireWrappedResources(&[Some(wrapped.clone())]) };
        f(wrapped);
        unsafe { self.device.ReleaseWrappedResources(&[Some(wrapped.clone())]) };
        true
    }
}

pub struct Gfx {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    /// Present when the Unity texture is a D3D12 one.
    pub on12: Option<On12>,
}

/// Derive the D3D11 device to work on from a Unity native texture pointer.
pub fn gfx_for(source: *mut c_void, name: &[u8]) -> Option<Gfx> {
    if let Some(src) = as_resource11(source) {
        let device = unsafe { src.GetDevice() }.ok()?;
        let context = unsafe { device.GetImmediateContext() }.ok()?;
        return Some(Gfx { device, context, on12: None });
    }
    let Some(src12) = as_resource12(source) else {
        log_error("Not a D3D11/D3D12 texture", name, 0);
        return None;
    };
    let mut device12: Option<ID3D12Device> = None;
    if let Err(e) = unsafe { src12.GetDevice(&mut device12) } {
        log_error("GetDevice (D3D12)", name, e.code().0 as u32);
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
                    log_error("CreateCommandQueue", name, e.code().0 as u32);
                    return None;
                }
            }
        }
    };

    let (mut device, mut context) = (None, None);
    let queue_unknown: IUnknown = queue.cast().ok()?;
    let hr = unsafe {
        D3D11On12CreateDevice(
            &device12,
            0,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            Some(&[Some(queue_unknown)]),
            0,
            Some(&mut device),
            Some(&mut context),
            None,
        )
    };
    if let Err(e) = hr {
        log_error("D3D11On12CreateDevice", name, e.code().0 as u32);
        return None;
    }
    let (device, context) = (device?, context?);
    let on12 = On12 { device: device.cast().ok()?, wrapped: None };
    Some(Gfx { device, context, on12: Some(on12) })
}
