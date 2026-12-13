//! One pet's window, or a bubble's. Touches the screen only when something has changed.

use windows::Win32::Foundation::{HINSTANCE, HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_TOPMOST, IDC_ARROW, IDC_HAND, LoadCursorW, RegisterClassW,
    SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    ShowWindow, WINDOW_EX_STYLE, WNDCLASSW, WNDPROC, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{Error, PCWSTR, Result, w};

use crate::mouse;
use crate::pack::{Frame, Pack};
use crate::surface::Surface;

const PET_CLASS: PCWSTR = w!("DeskComp.Pet");
const BUBBLE_CLASS: PCWSTR = w!("DeskComp.Bubble");

/// Call once, before any pet window is created.
pub fn register_class(instance: HINSTANCE) -> Result<()> {
    register(instance, PET_CLASS, Some(mouse::pet_proc), IDC_HAND)?;
    register(instance, BUBBLE_CLASS, Some(mouse::bubble_proc), IDC_HAND)
}

/// Register a class and make its one hidden window.
pub fn register_and_create(instance: HINSTANCE, class: PCWSTR, procedure: WNDPROC) -> Result<HWND> {
    register(instance, class, procedure, IDC_ARROW)?;
    create(instance, class, WINDOW_EX_STYLE(0))
}

fn register(instance: HINSTANCE, class: PCWSTR, procedure: WNDPROC, cursor: PCWSTR) -> Result<()> {
    // SAFETY: the class name is a static literal and the procedure is valid for
    // the life of the process.
    unsafe {
        let definition = WNDCLASSW {
            lpfnWndProc: procedure,
            hInstance: instance,
            hCursor: LoadCursorW(None, cursor)?,
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&definition) == 0 {
            return Err(Error::from_thread());
        }
    }
    Ok(())
}

fn create(instance: HINSTANCE, class: PCWSTR, style: WINDOW_EX_STYLE) -> Result<HWND> {
    // SAFETY: the class has been registered.
    unsafe {
        CreateWindowExW(
            style,
            class,
            w!("DeskComp"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
    }
}

pub struct PetWindow {
    window: HWND,
    surface: Surface,
    /// Frame index and mirroring currently on screen.
    picture: Option<(usize, bool)>,
    position: POINT,
}

impl PetWindow {
    /// A hidden window big enough for any of the pack's frames.
    pub fn create(instance: HINSTANCE, pack: &Pack) -> Result<PetWindow> {
        let width = pack.frames.iter().map(|f| f.width).max().unwrap_or(1);
        let height = pack.frames.iter().map(|f| f.height).max().unwrap_or(1);
        PetWindow::sized(instance, PET_CLASS, width, height)
    }

    /// A hidden window for a speech bubble of this size.
    pub fn bubble(instance: HINSTANCE, width: i32, height: i32) -> Result<PetWindow> {
        PetWindow::sized(instance, BUBBLE_CLASS, width, height)
    }

    fn sized(instance: HINSTANCE, class: PCWSTR, width: i32, height: i32) -> Result<PetWindow> {
        let surface = Surface::new(width, height)?;
        let style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        Ok(PetWindow {
            window: create(instance, class, style)?,
            surface,
            picture: None,
            position: POINT::default(),
        })
    }

    /// Identifies this window in mouse messages.
    pub fn handle(&self) -> isize {
        self.window.0 as isize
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

impl Drop for PetWindow {
    fn drop(&mut self) {
        // SAFETY: this thread created the window, and nothing uses it later.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}
