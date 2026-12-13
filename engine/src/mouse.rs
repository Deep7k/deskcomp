//! The mouse: clicks and drags on the pet, and where the cursor is.
//!
//! No global hooks and no keyboard handling: the window reports the press, and
//! the engine polls only while it matters.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetCursorPos, GetSystemMetrics, MA_NOACTIVATE, SM_CXDRAG, SM_SWAPBUTTON,
    WM_CAPTURECHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
};

/// The window of the pet the button went down on, or zero.
static PRESSED: AtomicIsize = AtomicIsize::new(0);
/// Its release has been reported.
static RELEASED: AtomicBool = AtomicBool::new(false);
/// Where a bubble was last clicked, as `lParam` gives it, plus one.
static BUBBLE: AtomicIsize = AtomicIsize::new(0);

/// Window procedure for pet windows.
pub extern "system" fn pet_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        // Never take focus from whatever the user is working in.
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            RELEASED.store(false, Ordering::Relaxed);
            PRESSED.store(window.0 as isize, Ordering::Relaxed);
            // Keeps the release coming here if the cursor outruns the pet.
            // SAFETY: `window` belongs to this thread.
            unsafe { SetCapture(window) };
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            RELEASED.store(true, Ordering::Relaxed);
            LRESULT(0)
        }
        // SAFETY: passing the arguments through unchanged.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

/// Window procedure for speech bubbles.
pub extern "system" fn bubble_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP => {
            BUBBLE.store(lparam.0 + 1, Ordering::Relaxed);
            LRESULT(0)
        }
        // SAFETY: passing the arguments through unchanged.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

/// Where in the bubble the last click since the last call landed.
pub fn take_bubble_click() -> Option<(i32, i32)> {
    let packed = BUBBLE.swap(0, Ordering::Relaxed).checked_sub(1)?;
    (packed >= 0).then(|| {
        let low = |value: isize| i32::from(value as u16 as i16);
        (low(packed), low(packed >> 16))
    })
}

/// The window pressed since the last call, if any.
pub fn take_press() -> Option<isize> {
    Some(PRESSED.swap(0, Ordering::Relaxed)).filter(|&window| window != 0)
}

/// `None` if the cursor cannot be read, as on the lock screen.
pub fn cursor() -> Option<POINT> {
    let mut point = POINT::default();
    // SAFETY: `point` is a valid buffer.
    unsafe { GetCursorPos(&mut point) }.ok().map(|()| point)
}

pub fn button_held() -> bool {
    if RELEASED.load(Ordering::Relaxed) {
        return false;
    }
    // SAFETY: plain queries. The key state is physical, so swapped buttons
    // have to be allowed for.
    unsafe {
        let key = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        GetAsyncKeyState(key.0.into()) < 0
    }
}

/// Whether the cursor has moved far enough from `start` to mean a drag.
pub fn is_drag(start: POINT, now: POINT) -> bool {
    // SAFETY: a plain query.
    let slop = unsafe { GetSystemMetrics(SM_CXDRAG) };
    (now.x - start.x).abs() > slop || (now.y - start.y).abs() > slop
}

pub fn let_go() {
    // SAFETY: releases capture only if this thread holds it.
    let _ = unsafe { ReleaseCapture() };
}
