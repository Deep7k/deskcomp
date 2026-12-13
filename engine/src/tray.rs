//! The notification area icon and its menu.

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFY_ICON_MESSAGE, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, IDI_APPLICATION, LoadIconW, MF_STRING,
    PostMessageW, SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP,
    WM_NULL,
};
use windows::core::{Result, w};

/// Sent to the owner window when the user interacts with the icon.
pub const CALLBACK: u32 = WM_APP + 1;

const ICON_ID: u32 = 1;
const QUIT: usize = 1;

pub enum Choice {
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
pub fn show_menu(owner: HWND) -> Result<Option<Choice>> {
    // SAFETY: the menu is created, used and destroyed here.
    unsafe {
        let menu = CreatePopupMenu()?;
        let shown = AppendMenuW(menu, MF_STRING, QUIT, w!("Quit")).and_then(|()| {
            let mut cursor = POINT::default();
            GetCursorPos(&mut cursor)?;
            // Without this the menu does not close on an outside click.
            let _ = SetForegroundWindow(owner);
            let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
            let picked = TrackPopupMenu(menu, flags, cursor.x, cursor.y, None, owner, None);
            let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
            Ok(picked.0 as usize)
        });
        let _ = DestroyMenu(menu);
        Ok((shown? == QUIT).then_some(Choice::Quit))
    }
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
