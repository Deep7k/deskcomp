//! When the pet should vanish and stop ticking: a fullscreen app or
//! presentation, a locked session, or the display switched off.
//!
//! Lock and display changes arrive as messages. Windows sends nothing for
//! fullscreen apps, so that one is polled, slowly.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::Power::{
    HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification,
    UnregisterPowerSettingNotification,
};
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DEVICE_NOTIFY_WINDOW_HANDLE, PBT_POWERSETTINGCHANGE, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE,
    WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};

/// How often to ask about fullscreen apps.
pub const FULLSCREEN_POLL: Duration = Duration::from_secs(1);

static LOCKED: AtomicBool = AtomicBool::new(false);
static DISPLAY_OFF: AtomicBool = AtomicBool::new(false);

/// Keeps the engine window subscribed to lock and display messages.
pub struct Watch {
    window: HWND,
    power: Option<HPOWERNOTIFY>,
}

impl Watch {
    /// Failing to subscribe only loses that one reason to hide, so it is not
    /// an error.
    pub fn new(window: HWND) -> Watch {
        // SAFETY: `window` outlives the returned value, which unsubscribes.
        unsafe {
            let _ = WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
            // Windows answers at once with the display's current state.
            let power = RegisterPowerSettingNotification(
                HANDLE(window.0),
                &GUID_CONSOLE_DISPLAY_STATE,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            )
            .ok();
            Watch { window, power }
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: undoes the registrations made in `new`.
        unsafe {
            let _ = WTSUnRegisterSessionNotification(self.window);
            if let Some(power) = self.power {
                let _ = UnregisterPowerSettingNotification(power);
            }
        }
    }
}

/// Note a lock or display message sent to the engine window.
pub fn handle(message: u32, wparam: WPARAM, lparam: LPARAM) {
    let event = wparam.0 as u32;
    if message == WM_WTSSESSION_CHANGE {
        if event == WTS_SESSION_LOCK {
            LOCKED.store(true, Ordering::Relaxed);
        } else if event == WTS_SESSION_UNLOCK {
            LOCKED.store(false, Ordering::Relaxed);
        }
    } else if message == WM_POWERBROADCAST && event == PBT_POWERSETTINGCHANGE && lparam.0 != 0 {
        // SAFETY: for this event Windows points `lparam` at a setting, whose
        // data here is a single number: 0 off, 1 on, 2 dimmed.
        unsafe {
            let setting = &*(lparam.0 as *const POWERBROADCAST_SETTING);
            if setting.PowerSetting == GUID_CONSOLE_DISPLAY_STATE && setting.DataLength >= 1 {
                DISPLAY_OFF.store(setting.Data[0] == 0, Ordering::Relaxed);
            }
        }
    }
}

/// Locked or dark. A message will announce the end, so no timer is needed.
pub fn nobody_watching() -> bool {
    LOCKED.load(Ordering::Relaxed) || DISPLAY_OFF.load(Ordering::Relaxed)
}

/// A fullscreen app, game or presentation has the screen.
pub fn fullscreen() -> bool {
    // SAFETY: a plain query.
    let state = unsafe { SHQueryUserNotificationState() };
    state.is_ok_and(|state| {
        [
            QUNS_BUSY,
            QUNS_RUNNING_D3D_FULL_SCREEN,
            QUNS_PRESENTATION_MODE,
        ]
        .contains(&state)
    })
}
