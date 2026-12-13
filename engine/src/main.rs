#![windows_subsystem = "windows"]

mod motion;
mod pack;
mod pet;
mod surface;
mod tray;

use std::error::Error;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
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
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, IDC_ARROW, LoadCursorW,
    MA_NOACTIVATE, MB_ICONERROR, MB_OK, MSG, MessageBoxW, MsgWaitForMultipleObjects, PM_REMOVE,
    PeekMessageW, PostQuitMessage, QS_ALLINPUT, RegisterClassW, RegisterWindowMessageW,
    SPI_GETWORKAREA, SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ShowWindow,
    SystemParametersInfoW, TranslateMessage, WINDOW_EX_STYLE, WM_CONTEXTMENU, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_MOUSEACTIVATE, WM_QUIT, WM_RBUTTONUP, WM_SETTINGCHANGE, WNDCLASSW,
    WNDPROC, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};

use motion::{Heading, Walker};
use pack::{Animation, Pack};
use pet::PetWindow;
use surface::Surface;

const DEFAULT_PACK: &str = "orange-cream-cat";
/// How often to push the pet back above other topmost windows.
const TOPMOST_INTERVAL: Duration = Duration::from_secs(5);
/// Tick rate while the pet is moving. At rest it ticks once per animation frame.
const MOVING_TICK: Duration = Duration::from_millis(33);
/// Longest time step, so a stall (such as an open menu) does not teleport the pet.
const MAX_STEP: f32 = 0.25;

/// Set when the taskbar or the displays change.
static AREA_CHANGED: AtomicBool = AtomicBool::new(false);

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
    let width = pack.frames.iter().map(|f| f.width).max().unwrap_or(1);
    let height = pack.frames.iter().map(|f| f.height).max().unwrap_or(1);
    let surface = Surface::new(width, height)?;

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

    let mut view = PetWindow::new(pet, surface);
    let stage = Stage::current(&pack)?;
    let mut walker = Walker::new(stage.max_x, Heading::Left, 2.0);
    let mut sprite = Sprite::default();
    sprite.draw(&mut view, &pack, &walker, &stage)?;
    // SAFETY: `pet` is a window of this thread.
    let _ = unsafe { ShowWindow(pet, SW_SHOWNOACTIVATE) };
    tray::add(host);

    let result = animate(&mut view, &pack, stage, &mut walker, &mut sprite);

    tray::remove(host);
    // SAFETY: both windows belong to this thread.
    unsafe {
        let _ = DestroyWindow(pet);
        let _ = DestroyWindow(host);
    }
    result
}

/// Sleep until the next tick is due or a message arrives, until Quit.
fn animate(
    view: &mut PetWindow,
    pack: &Pack,
    mut stage: Stage,
    walker: &mut Walker,
    sprite: &mut Sprite,
) -> Result<(), Box<dyn Error>> {
    let timer = Timer::new()?;
    let mut last_tick = Instant::now();
    let mut last_topmost = last_tick;
    timer.start(sprite.tick_length(pack, walker))?;

    loop {
        // SAFETY: the timer handle is valid for the whole loop.
        let woke =
            unsafe { MsgWaitForMultipleObjects(Some(&[timer.0]), false, INFINITE, QS_ALLINPUT) };
        if woke == WAIT_OBJECT_0 {
            let now = Instant::now();
            let dt = (now - last_tick).as_secs_f32().min(MAX_STEP);
            last_tick = now;

            walker.update(dt, stage.min_x, stage.max_x);
            sprite.advance(dt, pack, walker);
            // A failure here is usually passing (display change), so go on.
            let _ = sprite.draw(view, pack, walker, &stage);

            if now - last_topmost >= TOPMOST_INTERVAL {
                last_topmost = now;
                view.raise();
            }
            timer.start(sprite.tick_length(pack, walker))?;
        } else if woke.0 == WAIT_OBJECT_0.0 + 1 {
            if !pump_messages() {
                return Ok(());
            }
            if AREA_CHANGED.swap(false, Ordering::Relaxed) {
                stage = Stage::current(pack)?;
                walker.keep_within(stage.min_x, stage.max_x);
                let _ = sprite.draw(view, pack, walker, &stage);
            }
        } else {
            return Err(windows::core::Error::from_thread().into());
        }
    }
}

/// The ground and walls, from the primary monitor's work area. That area already
/// excludes a taskbar on any edge.
struct Stage {
    floor: i32,
    min_x: f32,
    max_x: f32,
}

impl Stage {
    fn current(pack: &Pack) -> windows::core::Result<Stage> {
        let area = work_area()?;
        // The furthest any frame reaches from its anchor, in either direction.
        let reach = pack
            .frames
            .iter()
            .map(|f| f.anchor.0.max(f.width - f.anchor.0))
            .max()
            .unwrap_or(0);
        Ok(Stage {
            floor: area.bottom,
            min_x: (area.left + reach) as f32,
            max_x: (area.right - reach) as f32,
        })
    }
}

/// Which animation is playing and how far into it.
#[derive(Default)]
struct Sprite {
    walking: bool,
    index: usize,
    elapsed: f32,
}

impl Sprite {
    fn animation<'a>(&self, pack: &'a Pack) -> &'a Animation {
        // A pack without a walk animation glides along in its idle pose.
        let walk = self.walking.then(|| pack.animations.get("walk")).flatten();
        walk.unwrap_or_else(|| &pack.animations["idle"])
    }

    fn advance(&mut self, dt: f32, pack: &Pack, walker: &Walker) {
        if self.walking == walker.resting() {
            self.walking = !walker.resting();
            (self.index, self.elapsed) = (0, 0.0);
            return;
        }
        let animation = self.animation(pack);
        let frame_time = 1.0 / animation.fps;
        self.elapsed += dt;
        while self.elapsed >= frame_time {
            self.elapsed -= frame_time;
            self.index = (self.index + 1) % animation.frames.len();
        }
    }

    fn tick_length(&self, pack: &Pack, walker: &Walker) -> Duration {
        if walker.resting() {
            Duration::from_secs_f32(1.0 / self.animation(pack).fps)
        } else {
            MOVING_TICK
        }
    }

    fn draw(
        &self,
        view: &mut PetWindow,
        pack: &Pack,
        walker: &Walker,
        stage: &Stage,
    ) -> windows::core::Result<()> {
        let index = self.animation(pack).frames[self.index];
        let mirrored = (walker.heading == Heading::Right) == pack.faces_left;
        let feet = POINT {
            x: walker.x.round() as i32,
            y: stage.floor,
        };
        view.draw(index, &pack.frames[index], mirrored, feet)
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

extern "system" fn host_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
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
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            AREA_CHANGED.store(true, Ordering::Relaxed);
            LRESULT(0)
        }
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
