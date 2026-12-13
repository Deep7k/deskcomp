#![windows_subsystem = "windows"]

mod behaviour;
mod monitors;
mod mouse;
mod pack;
mod pet;
mod rng;
mod sprite;
mod suppress;
mod surface;
mod tray;
mod world;

use std::error::Error;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{
    CloseHandle, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CancelWaitableTimer, CreateWaitableTimerExW, INFINITE,
    SetWaitableTimer, TIMER_ALL_ACCESS,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, IDC_ARROW, IDC_HAND,
    LoadCursorW, MB_ICONERROR, MB_OK, MSG, MessageBoxW, MsgWaitForMultipleObjects, PM_REMOVE,
    PeekMessageW, PostQuitMessage, QS_ALLINPUT, RegisterClassW, RegisterWindowMessageW,
    TranslateMessage, WINDOW_EX_STYLE, WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_POWERBROADCAST, WM_QUIT, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_WTSSESSION_CHANGE, WNDCLASSW,
    WNDPROC, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};

use behaviour::{Pet, Traits};
use pack::Pack;
use pet::PetWindow;
use rng::Rng;
use sprite::Sprite;
use surface::Surface;
use world::{Heading, World};

const DEFAULT_PACK: &str = "orange-cream-cat";
/// How often to push the pet back above other topmost windows.
const TOPMOST_INTERVAL: Duration = Duration::from_secs(5);
/// Longest time step, so a stall (such as an open menu) does not teleport the
/// pet. Physics needs a much finer limit than the timers of a resting pet.
const MAX_MOVING_STEP: f32 = 0.1;
const MAX_RESTING_STEP: f32 = 1.0;
/// Tick rate while the mouse button is down on the pet.
const HELD_TICK: Duration = Duration::from_millis(16);
/// How often to look at a cursor that is not near the pet.
const LOOK_INTERVAL: Duration = Duration::from_millis(250);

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
        IDC_ARROW,
    )?;
    let pet = create_window(
        instance,
        w!("DeskComp.Pet"),
        Some(mouse::pet_proc),
        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
        IDC_HAND,
    )?;

    let world = monitors::world().ok_or("Windows reported no monitors")?;
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos() as u64);
    let mut rng = Rng::new(seed);
    // The furthest any frame reaches from its anchor, in either direction.
    let reach = pack
        .frames
        .iter()
        .map(|f| f.anchor.0.max(f.width - f.anchor.0))
        .max()
        .unwrap_or(0);
    let pet_state = Pet::new(&world, reach as f32, Traits::default());
    let sprite = Sprite::new(pet_state.state.name(), &pack, &mut rng);
    let mut scene = Scene {
        view: PetWindow::new(pet, surface),
        pet: pet_state,
        sprite,
        world,
        rng,
        press: None,
        looked: Instant::now(),
    };
    scene.draw(&pack)?;
    scene.view.show(true);
    tray::add(host);
    let watch = suppress::Watch::new(host);

    let result = animate(&mut scene, &pack);

    drop(watch);

    tray::remove(host);
    // SAFETY: both windows belong to this thread.
    unsafe {
        let _ = DestroyWindow(pet);
        let _ = DestroyWindow(host);
    }
    result
}

/// Everything that changes while the engine runs.
struct Scene {
    view: PetWindow,
    pet: Pet,
    sprite: Sprite,
    world: World,
    rng: Rng,
    press: Option<Press>,
    /// When the cursor was last read.
    looked: Instant,
}

/// The mouse button held down on the pet.
struct Press {
    start: POINT,
    /// From the cursor to the pet's feet.
    offset: (f32, f32),
    dragging: bool,
}

impl Scene {
    fn update(&mut self, dt: f32, pack: &Pack) {
        if self.press.is_some() {
            self.follow_mouse();
        } else {
            if self.pet.watching() || self.looked.elapsed() >= LOOK_INTERVAL {
                self.looked = Instant::now();
                let cursor = mouse::cursor().map(|c| (c.x as f32, c.y as f32));
                self.pet.see(cursor);
            }
            self.pet.update(dt, &self.world, &mut self.rng);
        }
        self.sprite
            .advance(dt, self.pet.state.name(), pack, &mut self.rng);
    }

    /// The button just went down on the pet. It waits to see what happens.
    fn press(&mut self) {
        if let Some(start) = mouse::cursor() {
            self.press = Some(Press {
                start,
                offset: (self.pet.x - start.x as f32, self.pet.y - start.y as f32),
                dragging: false,
            });
        }
    }

    /// Turn the held button into a drag, or on release into a click.
    fn follow_mouse(&mut self) {
        let Some(press) = &mut self.press else {
            return;
        };
        let held = mouse::button_held();
        if let Some(cursor) = mouse::cursor() {
            if !press.dragging && mouse::is_drag(press.start, cursor) {
                press.dragging = true;
                self.pet.grab();
            }
            if press.dragging {
                self.pet.drag_to(
                    cursor.x as f32 + press.offset.0,
                    cursor.y as f32 + press.offset.1,
                );
            }
        }
        if !held {
            if press.dragging {
                self.pet.release(&self.world);
            } else {
                self.pet.click(&mut self.rng);
            }
            self.press = None;
            mouse::let_go();
        }
    }

    /// Re-read the monitors and put the pet back inside them.
    fn refresh_world(&mut self, pack: &Pack) {
        if let Some(world) = monitors::world() {
            self.world = world;
            self.pet.rescue(&self.world);
            self.sprite
                .advance(0.0, self.pet.state.name(), pack, &mut self.rng);
        }
    }

    /// Take the pet off the screen, letting go of it first if it is held.
    fn hide(&mut self) {
        if let Some(press) = self.press.take() {
            if press.dragging {
                self.pet.release(&self.world);
            }
            mouse::let_go();
        }
        self.view.show(false);
    }

    /// Bring the pet back. Monitors may have changed while it was away.
    fn show(&mut self, pack: &Pack) {
        self.refresh_world(pack);
        let _ = self.draw(pack);
        self.view.show(true);
        self.view.raise();
    }

    fn draw(&mut self, pack: &Pack) -> windows::core::Result<()> {
        let index = self.sprite.frame(pack);
        let mirrored = (self.pet.heading == Heading::Right) == pack.faces_left;
        let feet = POINT {
            x: self.pet.x.round() as i32,
            y: self.pet.y.round() as i32,
        };
        self.view.draw(index, &pack.frames[index], mirrored, feet)
    }

    fn tick_length(&self, pack: &Pack) -> Duration {
        if self.press.is_some() {
            HELD_TICK
        } else {
            self.sprite.tick(pack, self.pet.state.moving())
        }
    }
}

/// Sleep until the next tick is due or a message arrives, until Quit.
///
/// While the pet is hidden it does not tick at all.
fn animate(scene: &mut Scene, pack: &Pack) -> Result<(), Box<dyn Error>> {
    let mut timer = Timer::new()?;
    let mut last_tick = Instant::now();
    let mut last_topmost = last_tick;
    let mut last_poll = last_tick;
    let mut fullscreen = false;
    let mut hidden = false;
    timer.start(scene.tick_length(pack))?;

    loop {
        // SAFETY: the timer handle is valid for the whole loop.
        let woke = unsafe {
            MsgWaitForMultipleObjects(Some(&[timer.handle]), false, INFINITE, QS_ALLINPUT)
        };
        let ticked = woke == WAIT_OBJECT_0;
        if !ticked {
            if woke.0 != WAIT_OBJECT_0.0 + 1 {
                return Err(windows::core::Error::from_thread().into());
            }
            if !pump_messages() {
                return Ok(());
            }
        }

        let now = Instant::now();
        // While hidden by a fullscreen app, every tick is a poll.
        if ticked && (hidden || now - last_poll >= suppress::FULLSCREEN_POLL) {
            last_poll = now;
            fullscreen = suppress::fullscreen();
        }
        // Just unlocked: find out before showing anything over a fullscreen app.
        if hidden && !timer.pending && !suppress::nobody_watching() {
            fullscreen = suppress::fullscreen();
        }
        let hide = fullscreen || suppress::nobody_watching();
        if hide != hidden {
            hidden = hide;
            if hidden {
                scene.hide();
            } else {
                scene.show(pack);
                // The pet was frozen, so the time away does not count.
                last_tick = now;
                timer.start(scene.tick_length(pack))?;
            }
        }

        if hidden {
            if suppress::nobody_watching() {
                // A message will wake us; nothing else needs to.
                timer.cancel()?;
                // Ask again once someone is back.
                fullscreen = false;
            } else if ticked || !timer.pending {
                timer.start(suppress::FULLSCREEN_POLL)?;
            }
            continue;
        }

        if ticked {
            let limit = if scene.pet.state.moving() {
                MAX_MOVING_STEP
            } else {
                MAX_RESTING_STEP
            };
            let dt = (now - last_tick).as_secs_f32().min(limit);
            last_tick = now;

            scene.update(dt, pack);
            // A failure here is usually passing (display change), so go on.
            let _ = scene.draw(pack);

            if now - last_topmost >= TOPMOST_INTERVAL {
                last_topmost = now;
                scene.view.raise();
            }
            timer.start(scene.tick_length(pack))?;
        } else {
            if mouse::take_press() {
                scene.press();
                // Do not sleep on through a slow tick while being dragged.
                timer.start(scene.tick_length(pack))?;
            }
            if AREA_CHANGED.swap(false, Ordering::Relaxed) {
                scene.refresh_world(pack);
                let _ = scene.draw(pack);
            }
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

fn create_window(
    instance: HINSTANCE,
    class: PCWSTR,
    procedure: WNDPROC,
    style: WINDOW_EX_STYLE,
    cursor: PCWSTR,
) -> windows::core::Result<HWND> {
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
        WM_WTSSESSION_CHANGE | WM_POWERBROADCAST => {
            suppress::handle(message, wparam, lparam);
            // TRUE, which power messages expect.
            LRESULT(1)
        }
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

/// A high-resolution one-shot waitable timer.
struct Timer {
    handle: HANDLE,
    /// Armed by `start` and not yet cancelled.
    pending: bool,
}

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
        .map(|handle| Timer {
            handle,
            pending: false,
        })
    }

    fn start(&mut self, after: Duration) -> windows::core::Result<()> {
        self.pending = true;
        // Negative means relative, in units of 100 ns.
        let due = -((after.as_nanos() / 100) as i64);
        // SAFETY: the handle is valid and `due` outlives the call.
        unsafe { SetWaitableTimer(self.handle, &due, 0, None, None, false) }
    }

    fn cancel(&mut self) -> windows::core::Result<()> {
        self.pending = false;
        // SAFETY: the handle is valid.
        unsafe { CancelWaitableTimer(self.handle) }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        // SAFETY: the handle was created in `new` and is closed only here.
        let _ = unsafe { CloseHandle(self.handle) };
    }
}
