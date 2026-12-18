//! Spout2 sender plugin for Unity (D3D11, Windows).
#![allow(non_snake_case)]

mod d3d;
mod sender;
mod shm;
mod spout;

use sender::Sender;
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::Mutex;

// Must match UnitySpout2.EventID (Event.cs)
const EVENT_UPDATE_SENDER: i32 = 0;
const EVENT_CLOSE_SENDER: i32 = 1;

// Layout must match UnitySpout2.EventData (Event.cs)
#[repr(C)]
struct EventData {
    instance: *mut c_void, // Sender or Receiver, depending on the event
    texture: *mut c_void, // ID3D11Resource
}

// Serialize sender access between the main and render threads.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

type RenderEventCallback = extern "system" fn(i32, *mut c_void);

extern "system" fn on_render_event(event_id: i32, event_data: *mut c_void) {
    let _guard = lock();
    if event_data.is_null() {
        return;
    }
    let data = unsafe { &*(event_data as *const EventData) };
    if data.instance.is_null() {
        return;
    }
    match event_id {
        EVENT_UPDATE_SENDER => unsafe { (*(data.instance as *mut Sender)).update(data.texture) },
        EVENT_CLOSE_SENDER => drop(unsafe { Box::from_raw(data.instance as *mut Sender) }),
        _ => {}
    }
}

// --- Unity interfaces (only what is needed) ---

#[repr(C)]
struct UnityInterfaces {
    get_interface: *const c_void,
    register_interface: *const c_void,
    get_interface_split: extern "system" fn(u64, u64) -> *mut c_void,
    register_interface_split: *const c_void,
}

// IUnityGraphicsD3D12v4 (GUID 0x498FFCC13EC94006, 0xB18F8B0FF67778C8)
#[repr(C)]
struct UnityGraphicsD3D12v4 {
    get_device: *const c_void,
    get_frame_fence: *const c_void,
    get_next_frame_fence_value: *const c_void,
    execute_command_list: *const c_void,
    set_physical_video_memory_control_values: *const c_void,
    get_command_queue: extern "system" fn() -> *mut c_void,
}

static D3D12_INTERFACE: AtomicPtr<UnityGraphicsD3D12v4> = AtomicPtr::new(std::ptr::null_mut());

/// Unity's D3D12 command queue (borrowed, not AddRef'd), or null when the
/// plugin was loaded without `UnityPluginLoad` or Unity is not on D3D12.
pub(crate) fn unity_d3d12_queue() -> *mut c_void {
    let iface = D3D12_INTERFACE.load(Ordering::Acquire);
    if iface.is_null() { std::ptr::null_mut() } else { unsafe { ((*iface).get_command_queue)() } }
}

// Standard Unity entry points; manual loading does not call them.
#[no_mangle]
pub extern "system" fn UnityPluginLoad(interfaces: *mut c_void) {
    if interfaces.is_null() {
        return;
    }
    let interfaces = unsafe { &*(interfaces as *const UnityInterfaces) };
    let d3d12 = (interfaces.get_interface_split)(0x498FFCC13EC94006, 0xB18F8B0FF67778C8);
    D3D12_INTERFACE.store(d3d12 as *mut UnityGraphicsD3D12v4, Ordering::Release);
}

#[no_mangle]
pub extern "system" fn UnityPluginUnload() {
    D3D12_INTERFACE.store(std::ptr::null_mut(), Ordering::Release);
}

#[no_mangle]
pub extern "system" fn GetRenderEventCallback() -> RenderEventCallback {
    on_render_event
}

#[no_mangle]
pub unsafe extern "system" fn CreateSender(name: *const c_char, width: i32, height: i32) -> *mut Sender {
    let _guard = lock();
    if name.is_null() {
        return std::ptr::null_mut();
    }
    let name = CStr::from_ptr(name).to_bytes().to_vec();
    Box::into_raw(Box::new(Sender::new(name, width.max(0) as u32, height.max(0) as u32)))
}
