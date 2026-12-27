//! Tests on Windows' software device, one at a time in the program: every test that runs by default and
//! makes a device on it holds [`one`] from before the device to after its last object. D3D12 gives a
//! process one device an adapter, so tests at once share it, and the test program has ended in
//! `d3d10warp.dll` with an access violation while several did.

use std::sync::{Mutex, MutexGuard};

static ONE: Mutex<()> = Mutex::new(());

/// The software device is the caller's until this goes: named first in a test, it goes last.
pub(crate) fn one() -> MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A device on the AMD card, for a check on the card: Direct3D's own first adapter may be the processor's graphics.
/// None there: the first adapter's.
#[cfg(test)]
pub(crate) fn card() -> windows::Win32::Graphics::Direct3D12::ID3D12Device {
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
    use windows::Win32::Graphics::Direct3D12::{D3D12CreateDevice, ID3D12Device};
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIFactory6};
    let mut device: Option<ID3D12Device> = None;
    // SAFETY: plain queries and creations.
    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("a factory");
        let amd = (0..).map_while(|n| factory.EnumAdapters1(n).ok()).find(|a| a.GetDesc1().is_ok_and(|d| d.VendorId == 0x1002));
        match amd {
            Some(adapter) => {
                let name = adapter.GetDesc1().map(|d| String::from_utf16_lossy(&d.Description)).unwrap_or_default();
                println!("on {}", name.trim_end_matches('\0'));
                D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device)
            }
            None => D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device),
        }
        .expect("a device");
    }
    device.expect("a device")
}
