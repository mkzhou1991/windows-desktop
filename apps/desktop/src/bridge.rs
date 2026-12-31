//! Slint UI ↔ Rust state wiring for the desktop shell: callbacks, clock,
//! process indicators, Win32 window chrome and timer ticks.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use app_core::config::{ShellConfig, Wallpaper};
use app_platform::{clock, launch, processes, window, HWND};
use tracing::{info, warn};

use crate::{DesktopWindow, DockWindow, MenuBarWindow};

#[derive(Default)]
pub struct WindowHandles {
    pub desktop: Option<HWND>,
    pub menubar: Option<HWND>,
    pub dock: Option<HWND>,
}

pub struct AppState {
    pub desktop: DesktopWindow,
    pub menubar: MenuBarWindow,
    pub dock: DockWindow,
    pub config: RefCell<ShellConfig>,
    pub config_path: PathBuf,
    pub handles: RefCell<WindowHandles>,
    pub last_clock: RefCell<String>,
    pub last_running_check: RefCell<Instant>,
    pub taskbar_hidden: Cell<bool>,
    pub timer: RefCell<Option<slint::Timer>>,
    pub started: Instant,
}

impl AppState {
    pub fn new(
        desktop: DesktopWindow,
        menubar: MenuBarWindow,
        dock: DockWindow,
        config: ShellConfig,
        config_path: PathBuf,
    ) -> Self {
        Self {
            desktop,
            menubar,
            dock,
            config: RefCell::new(config),
            config_path,
            handles: RefCell::new(WindowHandles::default()),
            last_clock: RefCell::new(String::new()),
            last_running_check: RefCell::new(Instant::now() - Duration::from_secs(10)),
            taskbar_hidden: Cell::new(false),
            timer: RefCell::new(None),
            started: Instant::now(),
        }
    }

    #[allow(dead_code)] // wired to Settings in the next milestone
    pub fn save_config(&self) {
        let config = self.config.borrow().clone();
        if let Err(err) = config.save(&self.config_path) {
            warn!(%err, "failed to save shell config");
        }
    }
}

/// Push persisted config and live state into the Slint windows.
pub fn init_ui(state: &AppState) {
    let config = state.config.borrow().clone();
    state.desktop.set_wallpaper(config.wallpaper.id());
    state.desktop.set_show_icons(config.show_desktop_icons);
    update_clock(state, true);
    update_running_indicators(state, true);
}

fn update_clock(state: &AppState, force: bool) {
    let (time, date) = clock::local_clock();
    let key = format!("{date} {time}");
    let mut last = state.last_clock.borrow_mut();
    if force || *last != key {
        *last = key;
        state.menubar.set_clock_text(time.into());
        state.menubar.set_date_text(date.into());
    }
}

fn update_running_indicators(state: &AppState, force: bool) {
    let mut last = state.last_running_check.borrow_mut();
    if !force && last.elapsed() < Duration::from_secs(3) {
        return;
    }
    *last = Instant::now();
    drop(last);
    state.dock.set_finder_running(processes::explorer_running());
    state.dock.set_browser_running(processes::browser_running());
    state
        .dock
        .set_terminal_running(processes::terminal_running());
}

fn log_launch(result: Result<(), String>, action: &str) {
    match result {
        Ok(()) => info!(action, "launched"),
        Err(err) => warn!(action, %err, "launch failed"),
    }
}

/// Connect every Slint callback to Rust behaviour. Closures hold `Weak`
/// references so that Slint ↔ Rust ownership does not form a reference cycle.
pub fn wire_callbacks(state: &Rc<AppState>) {
    // ---- Desktop ---------------------------------------------------------
    {
        let weak = Rc::downgrade(state);
        state.desktop.on_desktop_clicked(move || {
            if let Some(state) = weak.upgrade() {
                info!("desktop clicked");
                let _ = &state;
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.desktop.on_open_this_pc(move || {
            if weak.upgrade().is_some() {
                log_launch(launch::open_this_pc(), "open_this_pc");
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.desktop.on_open_recycle_bin(move || {
            if weak.upgrade().is_some() {
                log_launch(launch::open_recycle_bin(), "open_recycle_bin");
            }
        });
    }

    // ---- Menu bar --------------------------------------------------------
    {
        let weak = Rc::downgrade(state);
        state.menubar.on_apple_clicked(move || {
            if let Some(state) = weak.upgrade() {
                info!("apple menu clicked");
                let _ = &state;
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.menubar.on_launchpad_clicked(move || {
            if let Some(state) = weak.upgrade() {
                info!("menu bar search clicked");
                let _ = &state;
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.menubar.on_settings_clicked(move || {
            if let Some(state) = weak.upgrade() {
                info!("control center clicked");
                let _ = &state;
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.menubar.on_menu_item_clicked(move |title| {
            if weak.upgrade().is_some() {
                info!(title = %title, "menu item clicked");
            }
        });
    }

    // ---- Dock ------------------------------------------------------------
    {
        let weak = Rc::downgrade(state);
        state.dock.on_launchpad_clicked(move || {
            if let Some(state) = weak.upgrade() {
                info!("dock launchpad clicked");
                let _ = &state;
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.dock.on_finder_clicked(move || {
            if weak.upgrade().is_some() {
                log_launch(launch::open_explorer(), "open_explorer");
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.dock.on_browser_clicked(move || {
            if weak.upgrade().is_some() {
                log_launch(launch::open_browser(), "open_browser");
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.dock.on_terminal_clicked(move || {
            if weak.upgrade().is_some() {
                log_launch(launch::open_terminal(), "open_terminal");
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.dock.on_settings_clicked(move || {
            if let Some(state) = weak.upgrade() {
                info!("dock settings clicked");
                let _ = &state;
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.dock.on_trash_clicked(move || {
            if weak.upgrade().is_some() {
                log_launch(launch::open_recycle_bin(), "open_recycle_bin");
            }
        });
    }
}

/// Start the 200 ms housekeeping timer: single-instance activation, clock and
/// running indicators. Only changed values are written back to Slint.
pub fn start_timers(state: &Rc<AppState>) {
    let timer = slint::Timer::default();
    let weak = Rc::downgrade(state);
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(200),
        move || {
            let Some(state) = weak.upgrade() else {
                return;
            };
            if window::take_activation_request() {
                info!("activation requested by another instance");
            }
            update_clock(&state, false);
            update_running_indicators(&state, false);
        },
    );
    *state.timer.borrow_mut() = Some(timer);
}

/// Locate the native HWNDs after the Slint event loop starts, apply Win32
/// chrome, reserve AppBar strips and correct positions once more after winit
/// settles.
pub fn schedule_chrome(state: &Rc<AppState>) {
    let weak = Rc::downgrade(state);
    slint::Timer::single_shot(Duration::from_millis(0), move || {
        if let Some(state) = weak.upgrade() {
            pump_chrome(state, 0);
        }
    });
}

fn pump_chrome(state: Rc<AppState>, attempt: u32) {
    let desktop = window::find_window_by_title("WD Desktop");
    let menubar = window::find_window_by_title("WD MenuBar");
    let dock = window::find_window_by_title("WD Dock");

    if desktop.is_none() || menubar.is_none() || dock.is_none() {
        if attempt < 120 {
            let weak = Rc::downgrade(&state);
            slint::Timer::single_shot(Duration::from_millis(25), move || {
                if let Some(state) = weak.upgrade() {
                    pump_chrome(state, attempt + 1);
                }
            });
        } else {
            warn!(
                attempt,
                "could not locate all shell windows; chrome not fully applied"
            );
        }
        return;
    }

    {
        let mut handles = state.handles.borrow_mut();
        handles.desktop = desktop;
        handles.menubar = menubar;
        handles.dock = dock;
    }
    apply_chrome(&state, true);
    info!(
        attempt,
        ui_to_chrome_ms = state.started.elapsed().as_millis() as u64,
        "shell window chrome installed"
    );

    // winit may apply its own initial window placement after our first pass;
    // correct geometry once more shortly after.
    let weak = Rc::downgrade(&state);
    slint::Timer::single_shot(Duration::from_millis(160), move || {
        if let Some(state) = weak.upgrade() {
            apply_chrome(&state, false);
        }
    });
}

/// Position and decorate every shell window.
fn apply_chrome(state: &AppState, first_pass: bool) {
    let handles = state.handles.borrow();
    let (Some(desktop), Some(menubar), Some(dock)) =
        (handles.desktop, handles.menubar, handles.dock)
    else {
        return;
    };
    let (_, _, screen_w, screen_h) = window::screen_rect();
    let menu_h = window::to_physical(30.0);
    let dock_window_h = window::to_physical(104.0);
    // Maximized third-party windows should end at the Dock card's top edge.
    // The hidden Explorer taskbar may still reserve work-area space, so
    // compute how much extra bottom strip we actually need to reserve.
    let desired_work_bottom = screen_h - window::to_physical(84.0);

    if first_pass {
        let write = state.config.borrow().hide_taskbar;
        if write {
            let found = app_platform::taskbar::set_taskbar_visible(false);
            state.taskbar_hidden.set(found);
            info!(found, "native taskbar hidden");
        }
    }

    // Desktop layer: full screen, bottom-most, no taskbar button.
    window::make_tool_window(desktop);
    window::place_window(desktop, 0, 0, screen_w, screen_h);
    if first_pass {
        window::send_to_bottom(desktop);
        window::install_shell_hook(desktop, 0, 0);
    }

    // Menu bar: full width, 30 logical px tall, topmost.
    window::make_tool_window(menubar);
    window::place_window(menubar, 0, 0, screen_w, menu_h);
    window::set_topmost(menubar, true);
    if first_pass {
        window::install_shell_hook(menubar, 0, 0);
        let reserved = app_platform::appbar::reserve_top(menubar, menu_h);
        info!(reserved, height = menu_h, "menu bar appbar reserved");
    }

    // Dock: full-width bottom strip with chroma-key transparency, topmost.
    window::place_window(dock, 0, screen_h - dock_window_h, screen_w, dock_window_h);
    if first_pass {
        let key = window::enable_color_key(dock);
        window::install_shell_hook(dock, 0, 0);
        let current_bottom = window::work_area().3;
        let dock_reserve = (current_bottom - desired_work_bottom).max(0);
        let reserved = if dock_reserve > 0 {
            app_platform::appbar::reserve_bottom(dock, dock_reserve)
        } else {
            false
        };
        info!(
            key,
            reserved,
            height = dock_reserve,
            "dock layered + appbar reserved"
        );
    }
    window::set_topmost(dock, true);
}

/// Restore the native taskbar / work area before the event loop exits.
pub fn shutdown(state: &AppState) {
    let handles = state.handles.borrow();
    if let Some(menubar) = handles.menubar {
        app_platform::appbar::remove(menubar);
    }
    if let Some(dock) = handles.dock {
        app_platform::appbar::remove(dock);
    }
    if state.taskbar_hidden.get() {
        app_platform::taskbar::set_taskbar_visible(true);
        info!("native taskbar restored");
    }
    info!("desktop shell shutdown complete");
}

/// Apply a wallpaper choice immediately and persist it.
#[allow(dead_code)] // wired to Settings in the next milestone
pub fn set_wallpaper(state: &AppState, wallpaper: Wallpaper) {
    state.desktop.set_wallpaper(wallpaper.id());
    state.config.borrow_mut().wallpaper = wallpaper;
    state.save_config();
}
