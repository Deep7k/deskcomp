//! The notification area icon and its menu.

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFY_ICON_MESSAGE, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, IDI_APPLICATION, LoadIconW, MF_GRAYED,
    MF_SEPARATOR, MF_STRING, PostMessageW, SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenu, WM_APP, WM_NULL,
};
use windows::core::{PCWSTR, Result, w};

/// Sent to the owner window when the user interacts with the icon.
pub const CALLBACK: u32 = WM_APP + 1;

const ICON_ID: u32 = 1;

#[derive(Clone, Copy)]
pub enum Choice {
    Pause,
    SleepAll,
    Reload,
    Manage,
    Quit,
}

pub fn add(owner: HWND) {
    let mut data = data(owner);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = CALLBACK;
    // SAFETY: loading a built-in icon, which is shared and never destroyed.
    data.hIcon = unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or_default();
    let tip: Vec<u16> = "DeskComp".encode_utf16().collect();
    data.szTip[..tip.len()].copy_from_slice(&tip);
    // Fails when Explorer is not running yet; "TaskbarCreated" retries it.
    notify(NIM_ADD, &data);
}

pub fn remove(owner: HWND) {
    notify(NIM_DELETE, &data(owner));
}

/// Show the menu at the cursor and wait for the user to pick or dismiss it.
pub fn show_menu(owner: HWND, paused: bool, can_manage: bool) -> Result<Option<Choice>> {
    let manage = if can_manage {
        MF_STRING
    } else {
        MF_STRING | MF_GRAYED
    };
    let pause = if paused {
        w!("Resume")
    } else {
        w!("Pause (hide pets)")
    };
    // A menu item's id is its position here plus one; zero means no choice.
    let items = [
        (Some(Choice::Pause), MF_STRING, pause),
        (
            Some(Choice::SleepAll),
            MF_STRING,
            w!("Put all pets to sleep"),
        ),
        (Some(Choice::Reload), MF_STRING, w!("Reload settings")),
        (Some(Choice::Manage), manage, w!("Manage pets...")),
        (None, MF_SEPARATOR, PCWSTR::null()),
        (Some(Choice::Quit), MF_STRING, w!("Quit")),
    ];

    // SAFETY: the menu is created, used and destroyed here.
    unsafe {
        let menu = CreatePopupMenu()?;
        let filled = items
            .iter()
            .enumerate()
            .try_for_each(|(i, (_, flags, label))| AppendMenuW(menu, *flags, i + 1, *label));
        let picked = filled.and_then(|()| {
            let mut cursor = POINT::default();
            GetCursorPos(&mut cursor)?;
            // Without this the menu does not close on an outside click.
            let _ = SetForegroundWindow(owner);
            let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
            let picked = TrackPopupMenu(menu, flags, cursor.x, cursor.y, None, owner, None);
            wake(owner);
            Ok(picked.0 as usize)
        });
        let _ = DestroyMenu(menu);
        let index = picked?.checked_sub(1);
        Ok(index.and_then(|i| items.get(i)).and_then(|item| item.0))
    }
}

/// Post an empty message, so the message loop goes round once.
pub fn wake(owner: HWND) {
    // SAFETY: posting to a window of this thread.
    let _ = unsafe { PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0)) };
}

fn data(owner: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: owner,
        uID: ICON_ID,
        ..Default::default()
    }
}

fn notify(action: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) {
    // SAFETY: `data` is fully initialised and outlives the call.
    let _ = unsafe { Shell_NotifyIconW(action, data) };
}
