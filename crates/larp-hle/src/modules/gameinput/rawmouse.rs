//! The mouse of the title's window, as RDR2 on a PC takes it (read in its code, 2026-12-24; its
//! `rage::ioMouse`). The one place that asks Windows for raw input, reads it, keeps the pointer in
//! the window and hides it; `mouse` and `mnk` say when.
//!
//! - Raw input is asked for once, for the generic mouse, without flags and without a window: it
//!   goes to whichever window of ours has the focus.
//! - While the game has the mouse the pointer is hidden and kept to the window's whole client
//!   area. It is not moved: a mouse that gives motion gives it at a side too, and one that gives
//!   positions (`positions`) needs the way.
//! - Refused by Windows, the motion is that of the pointer's messages: its place less the middle
//!   of the window, where it is then put back.

use std::sync::OnceLock;
use super::mouse::Free;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

/// Asks for the mouse's raw input, once in a run; false where Windows refused it.
pub(crate) fn ask() -> bool {
    use windows_sys::Win32::UI::Input::{RAWINPUTDEVICE, RegisterRawInputDevices};
    static GIVEN: OnceLock<bool> = OnceLock::new();
    *GIVEN.get_or_init(|| {
        if cfg!(test) {
            return true;
        }
        let mouse = RAWINPUTDEVICE { usUsagePage: 0x01, usUsage: 0x02, dwFlags: 0, hwndTarget: std::ptr::null_mut() };
        // SAFETY: one valid entry.
        let given = unsafe { RegisterRawInputDevices(&mouse, 1, size_of::<RAWINPUTDEVICE>() as u32) } != 0;
        if given {
            tracing::info!("mouse: raw input asked for");
        } else {
            tracing::warn!(error = %std::io::Error::last_os_error(), "mouse: raw input refused: the pointer's messages are read instead");
        }
        given
    })
}

/// What came to the window, whoever had the mouse: raw events, moves and clicks; and of the raw
/// events those left out, by reason.
pub(super) static CAME: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
pub(super) static LEFT_OUT: [AtomicU32; Free::ALL.len()] = [const { AtomicU32::new(0) }; Free::ALL.len()];

/// A message of the window; `free`: why the game does not have the mouse.
pub(crate) fn came(message: u32, free: Option<Free>) {
    let kind = match message {
        wm::WM_INPUT => 0,
        wm::WM_MOUSEMOVE => 1,
        wm::WM_LBUTTONDOWN | wm::WM_RBUTTONDOWN | wm::WM_MBUTTONDOWN | wm::WM_XBUTTONDOWN => 2,
        _ => return,
    };
    CAME[kind].fetch_add(1, Relaxed);
    if let Some(n) = free.filter(|_| kind == 0).and_then(|free| Free::ALL.iter().position(|f| *f == free)) {
        LEFT_OUT[n].fetch_add(1, Relaxed);
    }
}

/// The motion in a `WM_INPUT`; none for other devices, nor for a click of a mouse that gives positions.
pub(super) fn read(lparam: isize) -> Option<(i32, i32)> {
    use windows_sys::Win32::UI::Input::{GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTHEADER, RID_INPUT, RIM_TYPEMOUSE};
    let mut raw = std::mem::MaybeUninit::<RAWINPUT>::zeroed();
    let mut size = size_of::<RAWINPUT>() as u32;
    let head = size_of::<RAWINPUTHEADER>() as u32;
    // SAFETY: a buffer of the size given; zeroes are a valid `RAWINPUT`.
    let (got, raw) = unsafe {
        let got = GetRawInputData(lparam as HRAWINPUT, RID_INPUT, raw.as_mut_ptr().cast(), &mut size, head);
        (got, raw.assume_init())
    };
    if got == u32::MAX || got < head || raw.header.dwType != RIM_TYPEMOUSE {
        return None;
    }
    // SAFETY: a mouse's data.
    super::positions::motion(unsafe { &raw.data.mouse })
}

/// Where raw input was refused: the motion in a `WM_MOUSEMOVE` of the captured mouse.
pub(super) fn by_message(hwnd: HWND, lparam: isize) -> Option<(i32, i32)> {
    if ask() {
        return None;
    }
    let area = client(hwnd)?;
    let (x, y) = ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
    let mut at = POINT { x: i32::from(lparam as i16), y: i32::from((lparam >> 16) as i16) };
    // SAFETY: plain calls with a local point.
    unsafe {
        ClientToScreen(hwnd, &mut at);
        let by = (at.x - x, at.y - y);
        (by != (0, 0) && wm::SetCursorPos(x, y) != 0).then_some(by)
    }
}

/// The window's client area on the screen; none for a minimized window.
fn client(hwnd: HWND) -> Option<RECT> {
    let mut area = RECT::default();
    let (mut from, mut to) = (POINT { x: 0, y: 0 }, POINT { x: 0, y: 0 });
    // SAFETY: plain calls with local out values.
    unsafe {
        if wm::GetClientRect(hwnd, &mut area) == 0 || area.right <= 0 || area.bottom <= 0 {
            return None;
        }
        (to.x, to.y) = (area.right, area.bottom);
        if ClientToScreen(hwnd, &mut from) == 0 || ClientToScreen(hwnd, &mut to) == 0 {
            return None;
        }
    }
    Some(RECT { left: from.x, top: from.y, right: to.x, bottom: to.y })
}

/// The part of `area` on the desktop: Windows cuts a clip to it.
fn on_desktop(area: RECT, desktop: RECT) -> RECT {
    RECT {
        left: area.left.max(desktop.left),
        top: area.top.max(desktop.top),
        right: area.right.min(desktop.right),
        bottom: area.bottom.min(desktop.bottom),
    }
}

/// When the clip was last looked at (µs, `super::now`), and how often it is at most.
static LOOKED: AtomicU64 = AtomicU64::new(0);
const LOOK_US: u64 = 50_000;

/// Keeps the pointer to the window's client area while the window is in front. Windows drops the
/// clip whenever another window takes the front even for a moment (a notification, an overlay, a
/// launcher), or the window moves or changes its size: so also with each motion, but at most every
/// [`LOOK_US`] unless `now`.
pub(super) fn keep(hwnd: HWND, now: bool) {
    let time = super::now();
    if !now && time.saturating_sub(LOOKED.load(Relaxed)) < LOOK_US {
        return;
    }
    LOOKED.store(time, Relaxed);
    let Some(area) = client(hwnd) else { return };
    // SAFETY: plain calls with local values.
    unsafe {
        if wm::GetForegroundWindow() != hwnd {
            return;
        }
        let [left, top, width, height] =
            [wm::SM_XVIRTUALSCREEN, wm::SM_YVIRTUALSCREEN, wm::SM_CXVIRTUALSCREEN, wm::SM_CYVIRTUALSCREEN].map(|n| wm::GetSystemMetrics(n));
        let area = on_desktop(area, RECT { left, top, right: left + width, bottom: top + height });
        let mut clip = RECT::default();
        let of = |r: &RECT| (r.left, r.top, r.right, r.bottom);
        if wm::GetClipCursor(&mut clip) == 0 || of(&clip) != of(&area) {
            wm::ClipCursor(&area);
        }
    }
}

/// Lets the pointer go where it will.
pub(super) fn free() {
    // SAFETY: a plain call.
    unsafe { wm::ClipCursor(std::ptr::null()) };
}

/// Hides or shows the pointer over the windows of this thread, whose count Windows keeps.
pub(crate) fn show(shown: bool) {
    thread_local!(static SHOWN: std::cell::Cell<bool> = const { std::cell::Cell::new(true) });
    if SHOWN.replace(shown) == shown {
        return;
    }
    // SAFETY: plain calls.
    unsafe {
        if shown {
            while wm::ShowCursor(1) < 0 {}
        } else {
            while wm::ShowCursor(0) >= 0 {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_partly_off_the_desktop_keeps_the_pointer_to_the_part_seen() {
        let rect = |left, top, right, bottom| RECT { left, top, right, bottom };
        let of = |r: RECT| (r.left, r.top, r.right, r.bottom);
        let desktop = rect(-1920, 0, 2560, 1440);
        assert_eq!(of(on_desktop(rect(-2000, 100, 500, 1500), desktop)), (-1920, 100, 500, 1440));
        assert_eq!(of(on_desktop(rect(0, 0, 2560, 1440), desktop)), (0, 0, 2560, 1440));
    }
}
