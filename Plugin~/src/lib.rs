//! Spout2 sender plugin for Unity (D3D11, Windows).
#![allow(non_snake_case)]

mod d3d;
mod receiver;
mod sender;
mod shm;
mod spout;

use receiver::{Receiver, ReceiverInfo};
use sender::Sender;
use std::ffi::{c_char, c_void, CStr};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::Mutex;

// Must match UnitySpout2.EventID (Event.cs)
const EVENT_UPDATE_SENDER: i32 = 0;
const EVENT_CLOSE_SENDER: i32 = 1;
const EVENT_UPDATE_RECEIVER: i32 = 2;
const EVENT_CLOSE_RECEIVER: i32 = 3;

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
        EVENT_UPDATE_RECEIVER => unsafe { (*(data.instance as *mut Receiver)).update(data.texture) },
        EVENT_CLOSE_RECEIVER => drop(unsafe { Box::from_raw(data.instance as *mut Receiver) }),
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

/// `name` may be null or empty to follow the active sender.
#[no_mangle]
pub unsafe extern "system" fn CreateReceiver(name: *const c_char) -> *mut Receiver {
    let _guard = lock();
    let name = if name.is_null() { Vec::new() } else { CStr::from_ptr(name).to_bytes().to_vec() };
    Box::into_raw(Box::new(Receiver::new(name)))
}

/// Returns 1 while a sender is connected. Fills `out` either way.
#[no_mangle]
pub unsafe extern "system" fn GetReceiverInfo(receiver: *mut Receiver, out: *mut ReceiverInfo) -> i32 {
    let _guard = lock();
    if receiver.is_null() || out.is_null() {
        return 0;
    }
    let info = (*receiver).query();
    *out = info;
    info.connected
}

/// Copies the connected sender's name into `buf`; returns its length, or 0.
#[no_mangle]
pub unsafe extern "system" fn GetReceiverSenderName(receiver: *mut Receiver, buf: *mut c_char, len: i32) -> i32 {
    let _guard = lock();
    if receiver.is_null() {
        return 0;
    }
    match (*receiver).sender_name() {
        Some(name) => write_cstr(&name, buf, len),
        None => 0,
    }
}

#[no_mangle]
pub extern "system" fn CountSenders() -> i32 {
    let _guard = lock();
    spout::Reader::new().list().len() as i32
}

/// Copies the name of sender `index` into `buf`; returns its length, or 0.
#[no_mangle]
pub unsafe extern "system" fn GetSenderName(index: i32, buf: *mut c_char, len: i32) -> i32 {
    let _guard = lock();
    let list = spout::Reader::new().list();
    match usize::try_from(index).ok().and_then(|i| list.get(i)) {
        Some(name) => write_cstr(name, buf, len),
        None => 0,
    }
}

unsafe fn write_cstr(s: &[u8], buf: *mut c_char, len: i32) -> i32 {
    if buf.is_null() || len <= 0 {
        return 0;
    }
    let n = s.len().min(len as usize - 1);
    std::ptr::copy_nonoverlapping(s.as_ptr(), buf as *mut u8, n);
    *buf.add(n) = 0;
    n as i32
}
