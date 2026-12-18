//! Loads a UnitySpout2 DLL (old C++ or new Rust), drives it like Unity does,
//! then reads the result back as a Spout receiver would and dumps it.
use std::ffi::c_void;
use windows::core::{Interface, PCSTR};
use windows::Win32::Foundation::{HANDLE, HMODULE};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
use windows::Win32::System::Memory::*;

#[repr(C)]
struct EventData { sender: *mut c_void, texture: *mut c_void }

unsafe fn read_map(name: &str, len: usize) -> Option<Vec<u8>> {
    let n = format!("{name}\0");
    let h = OpenFileMappingA(FILE_MAP_ALL_ACCESS.0, false, PCSTR(n.as_ptr())).ok()?;
    let v = MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, 0);
    let out = std::slice::from_raw_parts(v.Value as *const u8, len).to_vec();
    let _ = UnmapViewOfFile(v);
    Some(out)
}
fn cstr(b: &[u8]) -> String { let e = b.iter().position(|&x| x == 0).unwrap_or(b.len()); String::from_utf8_lossy(&b[..e]).into() }
fn u32at(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }

fn recv() {
    unsafe {
        let active = read_map("ActiveSenderName", 256).expect("no ActiveSenderName map");
        let name = cstr(&active);
        println!("active sender = {name:?}");
        let info = read_map(&name, 280).expect("sender map");
        let (w, h) = (u32at(&info, 4), u32at(&info, 8));
        println!("info: w={w} h={h} format={} host={:?}", u32at(&info, 12), cstr(&info[20..276]));
        let mut dev = None; let mut ctx = None;
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_FLAG(0),
            None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx)).unwrap();
        let (dev, ctx) = (dev.unwrap(), ctx.unwrap());
        let mut t: Option<ID3D11Texture2D> = None;
        dev.OpenSharedResource(HANDLE(u32at(&info, 0) as usize as *mut c_void), &mut t).expect("OpenSharedResource");
        let shared = t.unwrap();
        let desc = D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 1, ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..Default::default() };
        let mut stage = None;
        dev.CreateTexture2D(&desc, None, Some(&mut stage)).unwrap();
        let stage = stage.unwrap();
        ctx.CopyResource(&stage, &shared);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&stage, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
        for (x, y) in [(0, 0), (w / 2, h / 2), (w - 1, h - 1)] {
            let px = std::slice::from_raw_parts((m.pData as *const u8).add((y * m.RowPitch + x * 4) as usize), 4);
            println!("pixel({x},{y}) = {px:?}");
        }
    }
}

/// `send <dll> <seconds> [name]`: keep a sender alive with a known pattern.
fn send() {
    let dll = std::env::args().nth(2).expect("dll path");
    let secs: u64 = std::env::args().nth(3).and_then(|s| s.parse().ok()).unwrap_or(30);
    let name = std::env::args().nth(4).unwrap_or("Harness Sender".into());
    unsafe {
        let lib = LoadLibraryA(PCSTR(format!("{dll}\0").as_ptr())).expect("load dll");
        let p = |n: &str| GetProcAddress(lib, PCSTR(format!("{n}\0").as_ptr())).expect(n);
        let create: extern "C" fn(*const u8, i32, i32) -> *mut c_void = std::mem::transmute(p("CreateSender"));
        let get_cb: extern "C" fn() -> extern "C" fn(i32, *mut c_void) = std::mem::transmute(p("GetRenderEventCallback"));
        let mut device = None;
        let mut ctx = None;
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_FLAG(0),
            None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut ctx)).unwrap();
        let (device, ctx) = (device.unwrap(), ctx.unwrap());
        let (w, h) = (320u32, 180u32);
        let desc = D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 1, ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, ..Default::default() };
        // R = x, G = y, B = 0x40, A = 255
        let pixels: Vec<u8> = (0..w * h).flat_map(|i| [(i % w) as u8, (i / w) as u8, 0x40, 0xFF]).collect();
        let init = D3D11_SUBRESOURCE_DATA { pSysMem: pixels.as_ptr() as *const c_void, SysMemPitch: w * 4, SysMemSlicePitch: 0 };
        let mut tex = None;
        device.CreateTexture2D(&desc, Some(&init), Some(&mut tex)).unwrap();
        let tex = tex.unwrap();
        let cname = format!("{name}\0");
        let sender = create(cname.as_ptr(), w as i32, h as i32);
        let cb = get_cb();
        let data = EventData { sender, texture: tex.as_raw() };
        println!("sending '{name}' for {secs}s");
        for _ in 0..secs * 30 {
            cb(0, &data as *const _ as *mut c_void);
            ctx.Flush();
            std::thread::sleep(std::time::Duration::from_millis(33));
        }
        cb(1, &EventData { sender, texture: std::ptr::null_mut() } as *const _ as *mut c_void);
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("recv") { return recv(); }
    if std::env::args().nth(1).as_deref() == Some("send") { return send(); }
    let dll = std::env::args().nth(1).expect("dll path");
    unsafe {
        let lib = LoadLibraryA(PCSTR(format!("{dll}\0").as_ptr())).expect("load dll");
        let p = |n: &str| GetProcAddress(lib, PCSTR(format!("{n}\0").as_ptr())).expect(n);
        let create: extern "C" fn(*const u8, i32, i32) -> *mut c_void = std::mem::transmute(p("CreateSender"));
        let get_cb: extern "C" fn() -> extern "C" fn(i32, *mut c_void) = std::mem::transmute(p("GetRenderEventCallback"));

        let mut device = None;
        let mut ctx = None;
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_FLAG(0),
            None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut ctx)).unwrap();
        let (device, ctx) = (device.unwrap(), ctx.unwrap());

        let (w, h) = (64u32, 32u32);
        let mut desc = D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 1, ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, ..Default::default() };
        let pixels: Vec<u8> = (0..w * h).flat_map(|i| [(i % 256) as u8, 0x22, 0x33, 0xFF]).collect();
        let init = D3D11_SUBRESOURCE_DATA { pSysMem: pixels.as_ptr() as *const c_void, SysMemPitch: w * 4, SysMemSlicePitch: 0 };
        let mut tex = None;
        device.CreateTexture2D(&desc, Some(&init), Some(&mut tex)).unwrap();
        let tex = tex.unwrap();

        let sender = create(b"Harness Sender\0".as_ptr(), w as i32, h as i32);
        let cb = get_cb();
        let data = EventData { sender, texture: tex.as_raw() };
        cb(0, &data as *const _ as *mut c_void);
        ctx.Flush();

        println!("sender ptr null: {}", sender.is_null());
        let names = read_map("SpoutSenderNames", 256 * 3).expect("SpoutSenderNames map");
        for i in 0..3 { println!("names[{i}] = {:?}", cstr(&names[i * 256..(i + 1) * 256])); }
        let active = read_map("ActiveSenderName", 256).expect("ActiveSenderName map");
        println!("active = {:?}", cstr(&active));
        let info = read_map("Harness Sender", 280).expect("sender map");
        println!("info: handle_nonzero={} w={} h={} format={} usage={} partner={}",
            u32at(&info, 0) != 0, u32at(&info, 4), u32at(&info, 8), u32at(&info, 12), u32at(&info, 16), u32at(&info, 276));
        println!("info.description = {:?}", cstr(&info[20..276]));

        // Receive: open the shared handle with an independent device and read pixels back.
        let mut dev2 = None;
        let mut ctx2 = None;
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_FLAG(0),
            None, D3D11_SDK_VERSION, Some(&mut dev2), None, Some(&mut ctx2)).unwrap();
        let (dev2, ctx2) = (dev2.unwrap(), ctx2.unwrap());
        let shared: ID3D11Texture2D = {
            let mut t: Option<ID3D11Texture2D> = None;
            dev2.OpenSharedResource(HANDLE(u32at(&info, 0) as usize as *mut c_void), &mut t).expect("OpenSharedResource");
            t.unwrap()
        };
        desc.BindFlags = 0; desc.Usage = D3D11_USAGE_STAGING; desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut stage = None;
        dev2.CreateTexture2D(&desc, None, Some(&mut stage)).unwrap();
        let stage = stage.unwrap();
        ctx2.CopyResource(&stage, &shared);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        ctx2.Map(&stage, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
        let mut ok = true;
        for y in 0..h { for x in 0..w {
            let px = std::slice::from_raw_parts((m.pData as *const u8).add((y * m.RowPitch + x * 4) as usize), 4);
            let i = y * w + x;
            if px != [(i % 256) as u8, 0x22, 0x33, 0xFF] { ok = false; }
        } }
        ctx2.Unmap(&stage, 0);
        println!("pixels match: {ok}");

        cb(1, &EventData { sender, texture: std::ptr::null_mut() } as *const _ as *mut c_void);
        let after = read_map("SpoutSenderNames", 256).map(|n| cstr(&n[..256])).unwrap_or("<no map>".into());
        println!("after close names[0] = {after:?}");
    }
}
