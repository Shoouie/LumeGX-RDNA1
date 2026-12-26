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
