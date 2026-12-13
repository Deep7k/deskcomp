#![windows_subsystem = "windows"]

mod pack;
mod surface;
mod tray;

use std::error::Error;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, INFINITE, SetWaitableTimer,
    TIMER_ALL_ACCESS,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, HWND_TOPMOST, IDC_ARROW,
    LoadCursorW, MA_NOACTIVATE, MB_ICONERROR, MB_OK, MSG, MessageBoxW, MsgWaitForMultipleObjects,
    PM_REMOVE, PeekMessageW, PostQuitMessage, QS_ALLINPUT, RegisterClassW, RegisterWindowMessageW,
    SPI_GETWORKAREA, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetWindowPos, ShowWindow, SystemParametersInfoW,
    TranslateMessage, WINDOW_EX_STYLE, WM_CONTEXTMENU, WM_DESTROY, WM_MOUSEACTIVATE, WM_QUIT,
    WM_RBUTTONUP, WNDCLASSW, WNDPROC, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};

use pack::{Animation, Pack};
use surface::Surface;

const DEFAULT_PACK: &str = "orange-cream-cat";
/// How often to push the pet back above other topmost windows.
const TOPMOST_INTERVAL: Duration = Duration::from_secs(5);

/// Explorer broadcasts this message after a restart, when icons must be re-added.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

fn main() {
    if let Err(error) = run() {
        let text = HSTRING::from(format!("DeskComp could not start.\n\n{error}"));
        // SAFETY: both strings outlive the call.
        unsafe { MessageBoxW(None, &text, w!("DeskComp"), MB_OK | MB_ICONERROR) };
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    // SAFETY: called before any window exists.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)? };

    let pack = Pack::load(&find_pack(DEFAULT_PACK)?)?;
    let idle = &pack.animations["idle"];
    let width = pack.frames.iter().map(|f| f.width).max().unwrap_or(1);
    let height = pack.frames.iter().map(|f| f.height).max().unwrap_or(1);
    let mut surface = Surface::new(width, height)?;

    // SAFETY: a plain name lookup for this executable.
    let instance: HINSTANCE = unsafe { GetModuleHandleW(None)? }.into();
    // SAFETY: the string is a static literal.
    TASKBAR_CREATED.store(
        unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
        Ordering::Relaxed,
    );

    // Never shown. It is top-level, not message-only, so it receives broadcasts.
    let host = create_window(
        instance,
        w!("DeskComp.Engine"),
        Some(host_proc),
        WINDOW_EX_STYLE(0),
    )?;
    let pet = create_window(
        instance,
        w!("DeskComp.Pet"),
        Some(pet_proc),
        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
    )?;

    // Where the pet's feet are: on top of the taskbar, near the right edge.
    let area = work_area()?;
    let ground = POINT {
        x: area.right - 2 * width,
        y: area.bottom,
    };
    show_frame(&mut surface, pet, &pack, idle, 0, ground)?;
    // SAFETY: `pet` is a window of this thread.
    let _ = unsafe { ShowWindow(pet, SW_SHOWNOACTIVATE) };
    tray::add(host);

    let result = animate(&mut surface, pet, &pack, idle, ground);

    tray::remove(host);
    // SAFETY: both windows belong to this thread.
    unsafe {
        let _ = DestroyWindow(pet);
        let _ = DestroyWindow(host);
    }
    result
}

/// Sleep until the next frame is due or a message arrives, until Quit.
fn animate(
    surface: &mut Surface,
    pet: HWND,
    pack: &Pack,
    animation: &Animation,
    ground: POINT,
) -> Result<(), Box<dyn Error>> {
    let timer = Timer::new()?;
    let frame_time = Duration::from_secs_f32(1.0 / animation.fps);
    let mut index = 0;
    let mut last_topmost = Instant::now();
    timer.start(frame_time)?;

    loop {
        // SAFETY: the timer handle is valid for the whole loop.
        let woke = unsafe {
            MsgWaitForMultipleObjects(Some(&[timer.0]), false, INFINITE, QS_ALLINPUT)
        };
        if woke == WAIT_OBJECT_0 {
            let next = (index + 1) % animation.frames.len();
            // Redraw only when the picture really changes.
            if animation.frames[next] != animation.frames[index] {
                // A failure here is usually passing (display change), so go on.
                let _ = show_frame(surface, pet, pack, animation, next, ground);
            }
            index = next;
            if last_topmost.elapsed() >= TOPMOST_INTERVAL {
                last_topmost = Instant::now();
                raise(pet);
            }
            timer.start(frame_time)?;
        } else if woke.0 == WAIT_OBJECT_0.0 + 1 {
            if !pump_messages() {
                return Ok(());
            }
        } else {
            return Err(windows::core::Error::from_thread().into());
        }
    }
}

/// Handle all waiting messages. Returns false once the app should quit.
fn pump_messages() -> bool {
    let mut message = MSG::default();
    // SAFETY: `message` is a valid buffer for the calls.
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            if message.message == WM_QUIT {
                return false;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    true
}

fn show_frame(
    surface: &mut Surface,
    pet: HWND,
    pack: &Pack,
    animation: &Animation,
    index: usize,
    ground: POINT,
) -> windows::core::Result<()> {
    let frame = &pack.frames[animation.frames[index]];
    let position = POINT {
        x: ground.x - frame.anchor.0,
        y: ground.y - frame.anchor.1,
    };
    surface.present(pet, frame, position)
}

fn raise(window: HWND) {
    let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
    // SAFETY: `window` is a window of this thread.
    let _ = unsafe { SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) };
}

fn create_window(
    instance: HINSTANCE,
    class: PCWSTR,
    procedure: WNDPROC,
    style: WINDOW_EX_STYLE,
) -> windows::core::Result<HWND> {
    // SAFETY: the class name is a static literal and the procedure is valid for
    // the life of the process.
    unsafe {
        let definition = WNDCLASSW {
            lpfnWndProc: procedure,
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&definition) == 0 {
            return Err(windows::core::Error::from_thread());
        }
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

fn work_area() -> windows::core::Result<RECT> {
    let mut area = RECT::default();
    // SAFETY: SPI_GETWORKAREA writes a RECT.
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&raw mut area).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )?;
    }
    Ok(area)
}

/// Look for `assets/packs/<name>` beside the executable or any folder above it.
fn find_pack(name: &str) -> Result<PathBuf, Box<dyn Error>> {
    let exe = std::env::current_exe()?;
    exe.ancestors()
        .skip(1)
        .map(|dir| dir.join("assets").join("packs").join(name))
        .find(|dir| dir.join("manifest.json").is_file())
        .ok_or_else(|| format!("sprite pack '{name}' was not found near {}", exe.display()).into())
}

extern "system" fn host_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        tray::CALLBACK => {
            if matches!(lparam.0 as u32, WM_RBUTTONUP | WM_CONTEXTMENU)
                && let Ok(Some(tray::Choice::Quit)) = tray::show_menu(window)
            {
                // SAFETY: ends this thread's message loop.
                unsafe { PostQuitMessage(0) };
            }
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        _ if message == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            tray::add(window);
            LRESULT(0)
        }
        // SAFETY: passing the arguments through unchanged.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

extern "system" fn pet_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // SAFETY: passing the arguments through unchanged.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

/// A high-resolution one-shot waitable timer.
struct Timer(HANDLE);

impl Timer {
    fn new() -> windows::core::Result<Timer> {
        // SAFETY: the handle is closed in `drop`.
        unsafe {
            CreateWaitableTimerExW(
                None,
                PCWSTR::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
        }
        .map(Timer)
    }

    fn start(&self, after: Duration) -> windows::core::Result<()> {
        // Negative means relative, in units of 100 ns.
        let due = -((after.as_nanos() / 100) as i64);
        // SAFETY: the handle is valid and `due` outlives the call.
        unsafe { SetWaitableTimer(self.0, &due, 0, None, None, false) }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        // SAFETY: the handle was created in `new` and is closed only here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}
