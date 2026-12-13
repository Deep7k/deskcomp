//! Reads the monitors' work areas from Windows.

use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows::core::BOOL;

use crate::world::{Area, World};

/// The current monitors, primary first. `None` if Windows reports none, which
/// can happen briefly while displays are being reconfigured.
pub fn world() -> Option<World> {
    let mut areas: Vec<Area> = Vec::new();
    // SAFETY: the callback only runs during this call, while `areas` is alive.
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(add_area),
            LPARAM((&raw mut areas) as isize),
        )
    };
    (!areas.is_empty()).then_some(World { areas })
}

unsafe extern "system" fn add_area(
    monitor: HMONITOR,
    _dc: HDC,
    _clip: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `data` is the vector passed by `world`, and `info` has its size set.
    unsafe {
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let areas = &mut *(data.0 as *mut Vec<Area>);
            let work = info.rcWork;
            let area = Area {
                left: work.left as f32,
                top: work.top as f32,
                right: work.right as f32,
                floor: work.bottom as f32,
            };
            if info.dwFlags & MONITORINFOF_PRIMARY != 0 {
                areas.insert(0, area);
            } else {
                areas.push(area);
            }
        }
    }
    true.into()
}
