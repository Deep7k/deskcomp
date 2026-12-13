//! What Windows says about the time and the user.

use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

/// Seconds since the user last touched the mouse or keyboard. A plain query,
/// with no hooks.
pub fn idle_seconds() -> f32 {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `last` has its size set and is valid for the call.
    if !unsafe { GetLastInputInfo(&mut last) }.as_bool() {
        return 0.0;
    }
    // SAFETY: a plain query. The counter wraps, so subtract the same way.
    let now = unsafe { GetTickCount() };
    now.wrapping_sub(last.dwTime) as f32 / 1000.0
}

/// The local time of day in minutes, and a number that changes with the date.
pub fn local() -> (u32, u32) {
    // SAFETY: a plain query.
    let time = unsafe { GetLocalTime() };
    let minute = u32::from(time.wHour) * 60 + u32::from(time.wMinute);
    let date = u32::from(time.wYear) * 10_000 + u32::from(time.wMonth) * 100 + u32::from(time.wDay);
    (minute, date)
}
