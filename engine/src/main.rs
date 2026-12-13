#![windows_subsystem = "windows"]

mod behaviour;
mod bubble;
mod clock;
mod config;
mod monitors;
mod mouse;
mod pack;
mod personality;
mod pet;
mod reminders;
mod rng;
mod scene;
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
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT,
    WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CancelWaitableTimer, CreateMutexW,
    CreateWaitableTimerExW, INFINITE, SetWaitableTimer, TIMER_ALL_ACCESS,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, DispatchMessageW, MB_ICONERROR, MB_OK, MSG, MessageBoxW,
    MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, PostQuitMessage, QS_ALLINPUT,
    RegisterWindowMessageW, TranslateMessage, WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_POWERBROADCAST, WM_QUIT, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_WTSSESSION_CHANGE,
};
use windows::core::{HSTRING, PCWSTR, w};

use config::Config;
use reminders::Schedule;
use scene::Scene;

/// How often to push the pets back above other topmost windows.
const TOPMOST_INTERVAL: Duration = Duration::from_secs(5);
/// How often to see whether a reminder is due.
const REMINDER_CHECK: Duration = Duration::from_secs(5);

/// Set when the taskbar or the displays change.
static AREA_CHANGED: AtomicBool = AtomicBool::new(false);
/// Requests from the tray menu and the manager, handled by the main loop.
static RELOAD: AtomicBool = AtomicBool::new(false);
/// Like `RELOAD`, but the user asked, so problems are worth a message box.
static RELOAD_ASKED: AtomicBool = AtomicBool::new(false);
static SLEEP_ALL: AtomicBool = AtomicBool::new(false);
/// The manager asked to see a reminder.
static PREVIEW: AtomicBool = AtomicBool::new(false);
/// The tray's choice about reminders: one of the values below, or nothing new.
static REMINDER_CHOICE: AtomicU32 = AtomicU32::new(0);
/// Whether the tray should offer to pause or to resume them.
static REMINDERS: AtomicU32 = AtomicU32::new(0);
const PAUSE_HOUR: u32 = 1;
const PAUSE_TODAY: u32 = 2;
const RESUME: u32 = 3;
static PAUSED: AtomicBool = AtomicBool::new(false);

/// Explorer broadcasts this message after a restart, when icons must be re-added.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
/// The manager posts this after saving the config.
static RELOAD_MESSAGE: AtomicU32 = AtomicU32::new(0);
/// The manager's "Show one now".
static REMIND_MESSAGE: AtomicU32 = AtomicU32::new(0);

fn main() {
    if let Err(error) = run() {
        report(&format!("DeskComp could not start.\n\n{error}"));
    }
}

fn report(text: &str) {
    let text = HSTRING::from(text);
    // SAFETY: both strings outlive the call.
    unsafe { MessageBoxW(None, &text, w!("DeskComp"), MB_OK | MB_ICONERROR) };
}

fn run() -> Result<(), Box<dyn Error>> {
    // Held until the process ends, so a second copy can see it.
    // SAFETY: the name is a static literal.
    unsafe {
        CreateMutexW(None, false, w!("Local\\DeskComp.Engine"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
    }
    // SAFETY: called before any window exists.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)? };

    // SAFETY: a plain name lookup for this executable.
    let instance: HINSTANCE = unsafe { GetModuleHandleW(None)? }.into();
    pet::register_class(instance)?;
    // SAFETY: the strings are static literals.
    unsafe {
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Relaxed,
        );
        RELOAD_MESSAGE.store(
            RegisterWindowMessageW(w!("DeskComp.Reload")),
            Ordering::Relaxed,
        );
        REMIND_MESSAGE.store(
            RegisterWindowMessageW(w!("DeskComp.Remind")),
            Ordering::Relaxed,
        );
    }
    // Never shown. It is top-level, not message-only, so it receives broadcasts
    // and the manager can find it.
    let host = pet::register_and_create(instance, w!("DeskComp.Engine"), Some(host_proc))?;

    let mut problems = Vec::new();
    // A broken file must not stop the engine: start with the defaults.
    let config = match Config::load(&Config::path()) {
        Ok(config) => config,
        Err(error) => {
            problems.push(error.to_string());
            Config::parse("{}")?
        }
    };
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos() as u64);
    let mut scene = Scene::new(instance, seed).ok_or("Windows reported no monitors")?;
    problems.extend(scene.apply(&config));
    if scene.is_empty() && !config.pets().is_empty() {
        return Err(problems.join("\n").into());
    }
    PAUSED.store(config.general.paused, Ordering::Relaxed);

    tray::add(host);
    let watch = suppress::Watch::new(host);
    if !problems.is_empty() {
        report(&problems.join("\n"));
    }

    let result = animate(&mut scene, config);

    drop(watch);
    tray::remove(host);
    drop(scene);
    // SAFETY: the window belongs to this thread.
    let _ = unsafe { DestroyWindow(host) };
    result
}

/// Sleep until the next tick is due or a message arrives, until Quit.
///
/// While the pets are hidden they do not tick at all.
fn animate(scene: &mut Scene, mut config: Config) -> Result<(), Box<dyn Error>> {
    let mut timer = Timer::new()?;
    let mut last_tick = Instant::now();
    let mut last_topmost = last_tick;
    let mut last_poll = last_tick;
    let mut fullscreen = false;
    // Start hidden, so the first pass decides whether to show.
    let mut hidden = true;
    let mut nag = Nag::new(&config);
    timer.start(Duration::ZERO)?;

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
            let asked = RELOAD_ASKED.swap(false, Ordering::Relaxed);
            if RELOAD.swap(false, Ordering::Relaxed) || asked {
                let problems = reload(scene, &mut config);
                nag.apply(scene, &config);
                if asked && !problems.is_empty() {
                    report(&problems.join("\n"));
                }
            }
            if SLEEP_ALL.swap(false, Ordering::Relaxed) {
                scene.put_to_sleep();
            }
        }
        nag.choose(scene);

        let now = Instant::now();
        // Paused, locked, dark or no pets: a message will say when that ends.
        let dormant =
            PAUSED.load(Ordering::Relaxed) || suppress::nobody_watching() || scene.is_empty();
        if config.general.hide_on_fullscreen && !dormant {
            // Coming out of dormancy, ask before showing anything over an app.
            let waking = hidden && !timer.pending;
            // While hidden by a fullscreen app, every tick is a poll.
            if waking || (ticked && (hidden || now - last_poll >= suppress::FULLSCREEN_POLL)) {
                last_poll = now;
                fullscreen = suppress::fullscreen();
            }
        } else {
            fullscreen = false;
        }

        if dormant {
            // Asked for with nothing to show it: do not bring it up later.
            PREVIEW.store(false, Ordering::Relaxed);
        } else {
            nag.check(scene, now, !fullscreen);
        }

        let hide = dormant || fullscreen;
        if hide != hidden {
            hidden = hide;
            if hidden {
                scene.hide();
            } else {
                scene.show();
                // The pets were frozen, so the time away does not count.
                last_tick = now;
                timer.start(scene.tick_length())?;
            }
        }

        if hidden {
            if dormant {
                timer.cancel()?;
            } else if ticked || !timer.pending {
                timer.start(suppress::FULLSCREEN_POLL)?;
            }
            continue;
        }

        if ticked {
            let elapsed = (now - last_tick).as_secs_f32();
            last_tick = now;
            scene.update(elapsed);
            scene.draw();
            nag.collect(scene);
            if now - last_topmost >= TOPMOST_INTERVAL {
                last_topmost = now;
                scene.raise();
            }
            timer.start(scene.tick_length())?;
        } else {
            if let Some(window) = mouse::take_press() {
                scene.press(window);
                // Do not sleep on through a slow tick while being dragged.
                timer.start(scene.tick_length())?;
            }
            if AREA_CHANGED.swap(false, Ordering::Relaxed) {
                scene.refresh_world();
            }
            if let Some((x, y)) = mouse::take_bubble_click() {
                scene.click_bubble(x, y);
                nag.collect(scene);
                timer.start(scene.tick_length())?;
            }
            scene.draw();
        }
    }
}

/// The reminders: their schedule, and any pause chosen from the tray.
struct Nag {
    schedule: Schedule,
    checked: Instant,
    paused_until: Option<Instant>,
    paused_date: Option<u32>,
    /// The reminder on screen is only a look, so its answer does not count.
    preview: bool,
}

impl Nag {
    fn new(config: &Config) -> Nag {
        let nag = Nag {
            schedule: Schedule::new(&config.general.reminders),
            checked: Instant::now(),
            paused_until: None,
            paused_date: None,
            preview: false,
        };
        nag.publish();
        nag
    }

    fn apply(&mut self, scene: &mut Scene, config: &Config) {
        let settings = &config.general.reminders;
        if *settings != *self.schedule.settings() {
            scene.end_reminder(None);
            self.schedule.apply(settings);
        }
        self.publish();
    }

    fn paused(&self) -> bool {
        self.paused_until
            .is_some_and(|until| Instant::now() < until)
            || self.paused_date == Some(clock::local().1)
    }

    /// Tell the tray menu which entries to show.
    fn publish(&self) {
        let state = if !self.schedule.settings().any_enabled() {
            tray::Reminders::Off
        } else if self.paused() {
            tray::Reminders::Paused
        } else {
            tray::Reminders::Running
        };
        REMINDERS.store(state as u32, Ordering::Relaxed);
    }

    /// Act on what was picked from the tray or asked for by the manager.
    fn choose(&mut self, scene: &mut Scene) {
        match REMINDER_CHOICE.swap(0, Ordering::Relaxed) {
            PAUSE_HOUR => self.paused_until = Some(Instant::now() + Duration::from_secs(3600)),
            PAUSE_TODAY => self.paused_date = Some(clock::local().1),
            RESUME => (self.paused_until, self.paused_date) = (None, None),
            _ => return,
        }
        if self.paused() {
            scene.end_reminder(None);
        }
        self.publish();
    }

    /// Now and then, see what is due. `visible` is false over a fullscreen app.
    fn check(&mut self, scene: &mut Scene, now: Instant, visible: bool) {
        if PREVIEW.swap(false, Ordering::Relaxed) && visible {
            scene.end_reminder(None);
            let settings = self.schedule.settings();
            let set = settings.preview();
            self.preview = scene.remind(set, &settings.message(set), &settings.pet);
        }
        let elapsed = now - self.checked;
        if elapsed < REMINDER_CHECK || !self.schedule.settings().any_enabled() {
            return;
        }
        self.checked = now;
        self.publish();
        if self.paused() {
            return;
        }
        let due = self.schedule.advance(
            elapsed.as_secs_f32(),
            clock::idle_seconds(),
            clock::local().0,
        );
        if due != 0 && visible && !scene.reminding() {
            let settings = self.schedule.settings();
            if scene.remind(due, &settings.message(due), &settings.pet) {
                self.preview = false;
            }
        }
    }

    /// Note the answer to a reminder, if one has just been given.
    fn collect(&mut self, scene: &mut Scene) {
        if let Some((set, answer)) = scene.take_answer()
            && !std::mem::take(&mut self.preview)
        {
            self.schedule.answer(set, answer);
        }
    }
}

/// Read the config again. A broken file leaves everything as it was.
fn reload(scene: &mut Scene, config: &mut Config) -> Vec<String> {
    match Config::load(&Config::path()) {
        Ok(new) => {
            // Only a changed setting overrides a pause chosen from the tray.
            if new.general.paused != config.general.paused {
                PAUSED.store(new.general.paused, Ordering::Relaxed);
            }
            let problems = scene.apply(&new);
            *config = new;
            problems
        }
        Err(error) => vec![error.to_string()],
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

/// The manager, if it has been installed beside the engine.
fn manager_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let manager = exe.with_file_name("DeskComp.Manager.exe");
    manager.is_file().then_some(manager)
}

fn tray_menu(window: HWND) {
    let manager = manager_path();
    let paused = PAUSED.load(Ordering::Relaxed);
    let reminders = match REMINDERS.load(Ordering::Relaxed) {
        x if x == tray::Reminders::Running as u32 => tray::Reminders::Running,
        x if x == tray::Reminders::Paused as u32 => tray::Reminders::Paused,
        _ => tray::Reminders::Off,
    };
    let choose = |choice| REMINDER_CHOICE.store(choice, Ordering::Relaxed);
    match tray::show_menu(window, paused, manager.is_some(), reminders) {
        Ok(Some(tray::Choice::Pause)) => PAUSED.store(!paused, Ordering::Relaxed),
        Ok(Some(tray::Choice::SleepAll)) => SLEEP_ALL.store(true, Ordering::Relaxed),
        Ok(Some(tray::Choice::Reload)) => RELOAD_ASKED.store(true, Ordering::Relaxed),
        Ok(Some(tray::Choice::Manage)) => {
            if let Some(manager) = manager {
                let _ = std::process::Command::new(manager).spawn();
            }
        }
        Ok(Some(tray::Choice::PauseHour)) => choose(PAUSE_HOUR),
        Ok(Some(tray::Choice::PauseToday)) => choose(PAUSE_TODAY),
        Ok(Some(tray::Choice::ResumeReminders)) => choose(RESUME),
        // SAFETY: ends this thread's message loop.
        Ok(Some(tray::Choice::Quit)) => unsafe { PostQuitMessage(0) },
        Ok(None) | Err(_) => {}
    }
}

extern "system" fn host_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        tray::CALLBACK => {
            if matches!(lparam.0 as u32, WM_RBUTTONUP | WM_CONTEXTMENU) {
                // Showing the menu also posts a message, which wakes the loop
                // to act on the choice.
                tray_menu(window);
                tray::wake(window);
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
        _ if message == RELOAD_MESSAGE.load(Ordering::Relaxed) => {
            RELOAD.store(true, Ordering::Relaxed);
            LRESULT(0)
        }
        _ if message == REMIND_MESSAGE.load(Ordering::Relaxed) => {
            PREVIEW.store(true, Ordering::Relaxed);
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
