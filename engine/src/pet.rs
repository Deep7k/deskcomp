//! One pet's window. Touches the screen only when something has changed.

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_TOPMOST, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetWindowPos, ShowWindow,
};
use windows::core::Result;

use crate::pack::Frame;
use crate::surface::Surface;

pub struct PetWindow {
    window: HWND,
    surface: Surface,
    /// Frame index and mirroring currently on screen.
    picture: Option<(usize, bool)>,
    position: POINT,
}

impl PetWindow {
    pub fn new(window: HWND, surface: Surface) -> PetWindow {
        PetWindow {
            window,
            surface,
            picture: None,
            position: POINT::default(),
        }
    }

    /// Show `frame` with its anchor at `feet`.
    pub fn draw(&mut self, index: usize, frame: &Frame, mirrored: bool, feet: POINT) -> Result<()> {
        let anchor_x = if mirrored {
            frame.width - frame.anchor.0
        } else {
            frame.anchor.0
        };
        let position = POINT {
            x: feet.x - anchor_x,
            y: feet.y - frame.anchor.1,
        };

        if self.picture != Some((index, mirrored)) {
            self.surface
                .present(self.window, frame, mirrored, position)?;
            self.picture = Some((index, mirrored));
        } else if position != self.position {
            let flags = SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER;
            // SAFETY: `window` is a window of this thread.
            unsafe { SetWindowPos(self.window, None, position.x, position.y, 0, 0, flags)? };
        }
        self.position = position;
        Ok(())
    }

    /// Show or hide the window, without ever taking focus.
    pub fn show(&self, visible: bool) {
        let command = if visible { SW_SHOWNOACTIVATE } else { SW_HIDE };
        // SAFETY: `window` is a window of this thread.
        let _ = unsafe { ShowWindow(self.window, command) };
    }

    /// Put the window back above other topmost windows.
    pub fn raise(&self) {
        let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
        // SAFETY: `window` is a window of this thread.
        let _ = unsafe { SetWindowPos(self.window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) };
    }
}
