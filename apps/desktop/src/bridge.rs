//! Slint UI ↔ Rust state wiring for the desktop shell: callbacks, clock,
//! process indicators, Launchpad catalog, System Settings, Apple menu, Win32
//! window chrome and timer ticks.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app_core::app_menu::{profile_for_process, AppMenuProfile};
use app_core::catalog::{is_noise_name, normalize_catalog, AppEntry};
use app_core::config::{ShellConfig, Wallpaper};
use app_core::launchpad::{row_len, search_rows, AppTile};
use app_platform::icons::IconRgba;
use app_platform::{
    autostart, clock, icons, launch, processes, start_menu, system, veil, window, HWND,
};
use slint::ComponentHandle;
use tracing::{info, warn};

use crate::{
    AppleMenuWindow, DesktopWindow, DockWindow, LaunchRow, LaunchTile, LaunchpadWindow,
    MenuBarWindow, SettingsWindow,
};

const MAX_LAUNCHPAD_APPS: usize = 96;
const REPO_URL: &str = "https://github.com/mkzhou1991/windows-desktop";

/// All native Slint windows owned by the shell.
pub struct ShellWindows {
    pub desktop: DesktopWindow,
    pub menubar: MenuBarWindow,
    pub dock: DockWindow,
    pub launchpad: LaunchpadWindow,
    pub settings: SettingsWindow,
    pub apple_menu: AppleMenuWindow,
}

#[derive(Default)]
pub struct WindowHandles {
    pub desktop: Option<HWND>,
    pub menubar: Option<HWND>,
    pub dock: Option<HWND>,
    pub launchpad: Option<HWND>,
    pub settings: Option<HWND>,
    pub apple: Option<HWND>,
    pub menu_veil: Option<HWND>,
    pub dock_veil: Option<HWND>,
}

#[derive(Clone, Copy, Debug)]
enum PopupKind {
    Launchpad,
    Settings,
    Apple,
}

/// Background icon extractor. `SHGetFileInfoW` costs ~10-25 ms per shortcut,
/// so icons are extracted off the UI thread at startup and drained into Slint
/// `Image` handles on the UI thread as they become available.
pub struct IconPreloader {
    results: Mutex<HashMap<String, Option<IconRgba>>>,
    requested: Mutex<HashSet<String>>,
}

impl IconPreloader {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            results: Mutex::new(HashMap::new()),
            requested: Mutex::new(HashSet::new()),
        })
    }

    fn request(self: &Arc<Self>, paths: Vec<String>) {
        let fresh: Vec<String> = {
            let Ok(mut requested) = self.requested.lock() else {
                return;
            };
            paths
                .into_iter()
                .filter(|path| requested.insert(path.clone()))
                .collect()
        };
        if fresh.is_empty() {
            return;
        }
        let owner = Arc::clone(self);
        std::thread::spawn(move || {
            for path in fresh {
                let rgba = icons::load_icon(&path);
                if let Ok(mut results) = owner.results.lock() {
                    results.insert(path, rgba);
                }
            }
        });
    }

    /// Move finished extractions into the UI-side cache. Returns true when at
    /// least one new entry was added.
    fn drain(&self, cache: &mut HashMap<String, Option<slint::Image>>) -> bool {
        let drained: Vec<(String, Option<IconRgba>)> = {
            let Ok(mut results) = self.results.lock() else {
                return false;
            };
            results.drain().collect()
        };
        if drained.is_empty() {
            return false;
        }
        for (path, rgba) in drained {
            cache.insert(path, rgba.map(rgba_to_image));
        }
        true
    }
}

fn rgba_to_image(rgba: IconRgba) -> slint::Image {
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        &rgba.rgba,
        rgba.width,
        rgba.height,
    );
    slint::Image::from_rgba8(buffer)
}

pub struct AppState {
    pub desktop: DesktopWindow,
    pub menubar: MenuBarWindow,
    pub dock: DockWindow,
    pub launchpad: LaunchpadWindow,
    pub settings: SettingsWindow,
    pub apple_menu: AppleMenuWindow,
    pub config: RefCell<ShellConfig>,
    pub config_path: PathBuf,
    pub handles: RefCell<WindowHandles>,
    pub catalog: RefCell<Vec<AppEntry>>,
    pub icon_cache: RefCell<HashMap<String, Option<slint::Image>>>,
    pub icon_preloader: RefCell<Arc<IconPreloader>>,
    pub launchpad_query: RefCell<String>,
    pub launchpad_open: Cell<bool>,
    pub settings_open: Cell<bool>,
    pub apple_open: Cell<bool>,
    pub last_clock: RefCell<String>,
    pub last_active_key: RefCell<String>,
    pub last_running_check: RefCell<Instant>,
    pub dock_hover_gen: Cell<u64>,
    pub taskbar_hidden: Cell<bool>,
    pub timer: RefCell<Option<slint::Timer>>,
    pub started: Instant,
}

impl AppState {
    pub fn new(
        windows: ShellWindows,
        config: ShellConfig,
        config_path: PathBuf,
        catalog: Vec<AppEntry>,
    ) -> Self {
        let preloader = IconPreloader::new();
        preloader.request(catalog.iter().map(|entry| entry.path.clone()).collect());
        Self {
            desktop: windows.desktop,
            menubar: windows.menubar,
            dock: windows.dock,
            launchpad: windows.launchpad,
            settings: windows.settings,
            apple_menu: windows.apple_menu,
            config: RefCell::new(config),
            config_path,
            handles: RefCell::new(WindowHandles::default()),
            catalog: RefCell::new(catalog),
            icon_cache: RefCell::new(HashMap::new()),
            icon_preloader: RefCell::new(preloader),
            launchpad_query: RefCell::new(String::new()),
            launchpad_open: Cell::new(false),
            settings_open: Cell::new(false),
            apple_open: Cell::new(false),
            last_clock: RefCell::new(String::new()),
            last_active_key: RefCell::new(String::new()),
            last_running_check: RefCell::new(Instant::now() - Duration::from_secs(10)),
            dock_hover_gen: Cell::new(0),
            taskbar_hidden: Cell::new(false),
            timer: RefCell::new(None),
            started: Instant::now(),
        }
    }

    pub fn save_config(&self) {
        let config = self.config.borrow().clone();
        if let Err(err) = config.save(&self.config_path) {
            warn!(%err, "failed to save shell config");
        }
    }
}

/// Scan the Start Menu, drop uninstallers/help noise, deduplicate and cap the
/// catalog size used by the Launchpad.
pub fn load_catalog() -> Vec<AppEntry> {
    let raw: Vec<AppEntry> = start_menu::scan_start_menu()
        .into_iter()
        .map(|shortcut| AppEntry::new(shortcut.name, shortcut.path))
        .filter(|entry| !is_noise_name(&entry.name))
        .collect();
    let mut catalog = normalize_catalog(raw);
    catalog.truncate(MAX_LAUNCHPAD_APPS);
    catalog
}

fn stats_text() -> String {
    let stats = system::stats();
    format!(
        "{} · 系统内存占用 {}% · {} 线程",
        system::format_bytes(stats.process_working_set_bytes),
        stats.memory_load_percent,
        stats.cpu_threads
    )
}

/// Push persisted config and live state into the Slint windows.
pub fn init_ui(state: &Rc<AppState>) {
    let config = state.config.borrow().clone();
    state.desktop.set_wallpaper(config.wallpaper.id());
    state.desktop.set_show_icons(config.show_desktop_icons);
    state.launchpad.set_wallpaper(config.wallpaper.id());
    state
        .launchpad
        .set_app_count(state.catalog.borrow().len() as i32);
    state.settings.set_version(env!("CARGO_PKG_VERSION").into());
    refresh_settings(state, Some(0));
    update_clock(state, true);
    update_active_app(state, true);
    update_running_indicators(state, true);
}

fn refresh_settings(state: &AppState, page: Option<i32>) {
    let config = state.config.borrow().clone();
    if let Some(page) = page {
        state.settings.set_page(page);
    }
    state.settings.set_wallpaper(config.wallpaper.id());
    state.settings.set_hide_taskbar(config.hide_taskbar);
    state
        .settings
        .set_show_desktop_icons(config.show_desktop_icons);
    state.settings.set_autostart(autostart::is_enabled());
    state
        .settings
        .set_app_count(state.catalog.borrow().len() as i32);
    state.settings.set_stats_text(stats_text().into());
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

fn apply_app_profile(state: &AppState, profile: &AppMenuProfile) {
    state.menubar.set_active_app(profile.name.clone().into());
    let menus: Vec<slint::SharedString> = profile
        .menus
        .iter()
        .map(|title| slint::SharedString::from(*title))
        .collect();
    state
        .menubar
        .set_menu_titles(slint::ModelRc::new(slint::VecModel::from(menus)));
}

/// Track the foreground application and update the top menu bar with its name
/// and top-level menus. Shell-owned foreground windows (menus, settings,
/// launchpad) are ignored so transient UI does not reset the active app.
fn update_active_app(state: &AppState, force: bool) {
    if let Some(app) = window::foreground_app_info() {
        let key = format!("{}|{}", app.exe_stem, app.title);
        {
            let mut last = state.last_active_key.borrow_mut();
            if !force && *last == key {
                return;
            }
            *last = key;
        }
        let profile = profile_for_process(&app.exe_stem, &app.title);
        apply_app_profile(state, &profile);
        info!(
            exe = %app.exe_stem,
            app = %profile.name,
            force,
            "active application menu applied"
        );
    } else if force {
        // Default to Finder (the Windows desktop shell) on startup.
        let profile = profile_for_process("explorer", "");
        apply_app_profile(state, &profile);
        *state.last_active_key.borrow_mut() = "explorer|".to_string();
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

// ---------------------------------------------------------------------------
// Launchpad catalog → Slint models
// ---------------------------------------------------------------------------

fn tile_to_ui(cell: &AppTile, cache: &HashMap<String, Option<slint::Image>>) -> LaunchTile {
    if !cell.present {
        return LaunchTile::default();
    }
    // Missing entries simply fall back to the colored monogram tile; the
    // background preloader fills them in on a later timer tick.
    let icon = cache.get(&cell.path).cloned().flatten();
    let has_icon = icon.is_some();
    LaunchTile {
        present: true,
        name: cell.name.clone().into(),
        path: cell.path.clone().into(),
        initials: cell.initials.clone().into(),
        accent: i32::from(cell.accent),
        has_icon,
        icon: icon.unwrap_or_default(),
    }
}

fn rebuild_launchpad(state: &AppState, query: &str) {
    let started = Instant::now();
    // Absorb any icons finished by the background worker right before building.
    {
        let mut cache = state.icon_cache.borrow_mut();
        let preloader = state.icon_preloader.borrow().clone();
        preloader.drain(&mut cache);
    }
    let rows = {
        let catalog = state.catalog.borrow();
        search_rows(&catalog, query)
    };
    let shown: usize = rows.iter().map(row_len).sum();
    let cache = state.icon_cache.borrow();
    let ui_rows: Vec<LaunchRow> = rows
        .iter()
        .map(|row| {
            let [t0, t1, t2, t3, t4, t5]: [LaunchTile; 6] =
                std::array::from_fn(|i| tile_to_ui(&row.cells[i], &cache));
            LaunchRow {
                t0,
                t1,
                t2,
                t3,
                t4,
                t5,
            }
        })
        .collect();
    drop(cache);
    state
        .launchpad
        .set_rows(slint::ModelRc::new(slint::VecModel::from(ui_rows)));
    state.launchpad.set_app_count(shown as i32);
    info!(
        query,
        shown,
        rows = rows.len(),
        elapsed_ms = started.elapsed().as_millis() as u64,
        "launchpad model rebuilt"
    );
}

// ---------------------------------------------------------------------------
// Popup windows (Launchpad / Settings / Apple menu)
// ---------------------------------------------------------------------------

fn focus_launchpad_search(state: &Rc<AppState>) {
    state.launchpad.invoke_focus_search();
    // Winit delivers the activation/focus event asynchronously after our
    // Win32 BringWindowToTop; focus the search box again once it settled.
    let weak = Rc::downgrade(state);
    slint::Timer::single_shot(Duration::from_millis(120), move || {
        if let Some(state) = weak.upgrade() {
            state.launchpad.invoke_focus_search();
        }
    });
}

fn place_launchpad(hwnd: HWND) {
    let (_, _, screen_w, screen_h) = window::screen_rect();
    window::place_window(hwnd, 0, 0, screen_w, screen_h);
}

fn place_settings(hwnd: HWND) {
    let (_, _, screen_w, screen_h) = window::screen_rect();
    let width = window::to_physical(720.0);
    let height = window::to_physical(500.0);
    window::place_window(
        hwnd,
        (screen_w - width) / 2,
        (screen_h - height) / 2,
        width,
        height,
    );
}

fn place_apple_menu(hwnd: HWND) {
    window::place_window(
        hwnd,
        window::to_physical(10.0),
        window::to_physical(30.0),
        window::to_physical(224.0),
        window::to_physical(138.0),
    );
}

/// Geometry of the floating glass Dock card inside its 493x142 window.
/// The card keeps its original on-screen footprint (top edge 92 logical px
/// above the window bottom); the extra 20 px of window height is transparent
/// hover headroom for the enlarged icon and its tooltip.
fn dock_card_rect() -> (i32, i32, i32, i32, i32) {
    (
        window::to_physical(18.0),
        window::to_physical(50.0),
        window::to_physical(457.0),
        window::to_physical(86.0),
        window::to_physical(26.0),
    )
}

/// Transparent headroom lobe exposed while Dock icon `index` is hovered: it
/// spans the enlarged 84 px icon column from the tooltip top down to the card
/// top edge, so the magnified icon can float above the card like macOS.
fn dock_hover_lobe(index: usize) -> Option<(i32, i32, i32, i32, i32)> {
    // Window-space centers of the six icon slots (card x=18 + slot center).
    let centers = [62.0_f32, 134.0, 206.0, 278.0, 359.0, 431.0];
    let center = *centers.get(index)?;
    let width = 84.0;
    Some((
        window::to_physical(center - width / 2.0),
        window::to_physical(3.0),
        window::to_physical(width),
        window::to_physical(47.0),
        window::to_physical(9.0),
    ))
}

/// Update the Dock window region for the hovered icon. While an icon is
/// hovered the region is card ∪ enlarge-lobe; after leaving, the card-only
/// region is restored after the 150 ms magnify/tooltip animation finishes.
/// A generation counter invalidates stale timer callbacks when the cursor
/// moves directly from one icon to another.
fn update_dock_region(state: &Rc<AppState>, index: i32, hovered: bool) {
    let generation = state.dock_hover_gen.get().wrapping_add(1);
    state.dock_hover_gen.set(generation);
    let Some(dock) = state.handles.borrow().dock else {
        return;
    };
    if hovered {
        let extras: Vec<_> = usize::try_from(index)
            .ok()
            .and_then(dock_hover_lobe)
            .into_iter()
            .collect();
        window::set_rounded_region(dock, dock_card_rect(), &extras);
        return;
    }
    let weak = Rc::downgrade(state);
    slint::Timer::single_shot(Duration::from_millis(180), move || {
        let Some(state) = weak.upgrade() else {
            return;
        };
        if state.dock_hover_gen.get() != generation {
            return;
        }
        let dock = state.handles.borrow().dock;
        if let Some(dock) = dock {
            window::set_rounded_region(dock, dock_card_rect(), &[]);
        }
    });
}

/// Windows raises every top-level window of the thread that owns the newly
/// activated window. Since Settings lives in the same Slint thread as the
/// full-screen wallpaper window, opening it used to hoist `WD Desktop` above
/// ordinary application windows and hide them behind the wallpaper. Pushing
/// the desktop layer back to the bottom keeps other apps visible around the
/// Settings window.
fn keep_desktop_below_windows(state: &AppState) {
    let desktop = state.handles.borrow().desktop;
    if let Some(desktop) = desktop {
        window::send_to_bottom(desktop);
    }
}

fn configure_popup(state: &Rc<AppState>, kind: PopupKind, hwnd: HWND) {
    match kind {
        PopupKind::Launchpad => {
            info!("launchpad chrome installed");
            window::make_tool_window(hwnd);
            window::install_shell_hook(hwnd, 0, 0);
            place_launchpad(hwnd);
            window::set_topmost(hwnd, true);
            window::bring_to_front(hwnd);
            focus_launchpad_search(state);
            keep_desktop_below_windows(state);
            state.handles.borrow_mut().launchpad = Some(hwnd);
        }
        PopupKind::Settings => {
            window::make_tool_window(hwnd);
            window::apply_dark_rounded(hwnd);
            window::install_shell_hook(hwnd, window::to_physical(52.0), window::to_physical(84.0));
            place_settings(hwnd);
            window::set_topmost(hwnd, false);
            window::bring_to_front(hwnd);
            keep_desktop_below_windows(state);
            state.handles.borrow_mut().settings = Some(hwnd);
            info!("settings dark chrome installed");
        }
        PopupKind::Apple => {
            // The window is exactly card-sized (224x138): acrylic fills it edge
            // to edge as a dark frosted backdrop, and DWM rounds its corners.
            window::make_tool_window(hwnd);
            let key = window::enable_glass_key(hwnd);
            let acrylic = window::enable_acrylic(hwnd, 0xE8202028);
            window::apply_dark_rounded(hwnd);
            window::install_shell_hook(hwnd, 0, 0);
            place_apple_menu(hwnd);
            window::set_topmost(hwnd, true);
            window::bring_to_front(hwnd);
            keep_desktop_below_windows(state);
            info!(key, acrylic, "apple menu acrylic glass applied");
            state.handles.borrow_mut().apple = Some(hwnd);
        }
    }
}

fn schedule_popup_chrome(state: &Rc<AppState>, kind: PopupKind, attempt: u32) {
    let title = match kind {
        PopupKind::Launchpad => "WD Launchpad",
        PopupKind::Settings => "WD Settings",
        PopupKind::Apple => "WD AppleMenu",
    };
    if let Some(hwnd) = window::find_window_by_title(title) {
        configure_popup(state, kind, hwnd);
        return;
    }
    if attempt < 160 {
        let weak = Rc::downgrade(state);
        slint::Timer::single_shot(Duration::from_millis(25), move || {
            if let Some(state) = weak.upgrade() {
                schedule_popup_chrome(&state, kind, attempt + 1);
            }
        });
    } else {
        warn!(?kind, "could not locate popup window for native chrome");
    }
}

fn open_launchpad(state: &Rc<AppState>) {
    hide_apple_menu(state);
    let wallpaper = state.config.borrow().wallpaper;
    state.launchpad.set_wallpaper(wallpaper.id());
    state.launchpad.set_query("".into());
    state.launchpad_query.replace(String::new());
    rebuild_launchpad(state, "");
    state.launchpad_open.set(true);
    if let Err(err) = state.launchpad.show() {
        warn!(%err, "failed to show launchpad");
        state.launchpad_open.set(false);
        return;
    }
    focus_launchpad_search(state);
    let existing = state.handles.borrow().launchpad;
    if let Some(hwnd) = existing {
        place_launchpad(hwnd);
        window::set_topmost(hwnd, true);
        window::bring_to_front(hwnd);
        keep_desktop_below_windows(state);
        focus_launchpad_search(state);
    } else {
        schedule_popup_chrome(state, PopupKind::Launchpad, 0);
    }
}

fn close_launchpad(state: &AppState) {
    if state.launchpad_open.replace(false) {
        let _ = state.launchpad.hide();
        info!("launchpad closed");
    }
}

fn toggle_launchpad(state: &Rc<AppState>) {
    if state.launchpad_open.get() {
        close_launchpad(state);
    } else {
        open_launchpad(state);
    }
}

fn open_settings(state: &Rc<AppState>, page: i32) {
    hide_apple_menu(state);
    close_launchpad(state);
    refresh_settings(state, Some(page));
    state.settings_open.set(true);
    if let Err(err) = state.settings.show() {
        warn!(%err, "failed to show settings");
        state.settings_open.set(false);
        return;
    }
    let existing = state.handles.borrow().settings;
    if let Some(hwnd) = existing {
        place_settings(hwnd);
        window::set_topmost(hwnd, false);
        window::bring_to_front(hwnd);
        keep_desktop_below_windows(state);
    } else {
        schedule_popup_chrome(state, PopupKind::Settings, 0);
    }
}

fn close_settings(state: &AppState) {
    if state.settings_open.replace(false) {
        let _ = state.settings.hide();
        info!("settings closed");
    }
}

fn show_apple_menu(state: &Rc<AppState>) {
    state.apple_open.set(true);
    if let Err(err) = state.apple_menu.show() {
        warn!(%err, "failed to show apple menu");
        state.apple_open.set(false);
        return;
    }
    let existing = state.handles.borrow().apple;
    if let Some(hwnd) = existing {
        place_apple_menu(hwnd);
        window::set_topmost(hwnd, true);
        window::bring_to_front(hwnd);
        keep_desktop_below_windows(state);
    } else {
        schedule_popup_chrome(state, PopupKind::Apple, 0);
    }
}

fn hide_apple_menu(state: &AppState) {
    if state.apple_open.replace(false) {
        let _ = state.apple_menu.hide();
    }
}

fn toggle_apple_menu(state: &Rc<AppState>) {
    if state.apple_open.get() {
        hide_apple_menu(state);
    } else {
        show_apple_menu(state);
    }
}

fn quit_shell(state: &Rc<AppState>) {
    info!("quit requested from shell UI");
    hide_apple_menu(state);
    close_launchpad(state);
    close_settings(state);
    let _ = slint::quit_event_loop();
}

fn reload_catalog(state: &AppState) -> usize {
    let catalog = load_catalog();
    let count = catalog.len();
    let paths: Vec<String> = catalog.iter().map(|entry| entry.path.clone()).collect();
    *state.catalog.borrow_mut() = catalog;
    state.icon_cache.borrow_mut().clear();
    let preloader = IconPreloader::new();
    preloader.request(paths);
    state.icon_preloader.replace(preloader);
    state.settings.set_app_count(count as i32);
    state.launchpad.set_app_count(count as i32);
    count
}

// ---------------------------------------------------------------------------
// Callback wiring
// ---------------------------------------------------------------------------

/// Connect every Slint callback to Rust behaviour. Closures hold `Weak`
/// references so that Slint ↔ Rust ownership does not form a reference cycle.
pub fn wire_callbacks(state: &Rc<AppState>) {
    // ---- Desktop ---------------------------------------------------------
    {
        let weak = Rc::downgrade(state);
        state.desktop.on_desktop_clicked(move || {
            if let Some(state) = weak.upgrade() {
                info!("desktop clicked");
                hide_apple_menu(&state);
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.desktop.on_open_this_pc(move || {
            if let Some(state) = weak.upgrade() {
                hide_apple_menu(&state);
                log_launch(launch::open_this_pc(), "open_this_pc");
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.desktop.on_open_recycle_bin(move || {
            if let Some(state) = weak.upgrade() {
                hide_apple_menu(&state);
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
                toggle_apple_menu(&state);
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.menubar.on_launchpad_clicked(move || {
            if let Some(state) = weak.upgrade() {
                info!("menu bar search clicked");
                toggle_launchpad(&state);
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.menubar.on_settings_clicked(move || {
            if let Some(state) = weak.upgrade() {
                info!("control center clicked");
                open_settings(&state, 0);
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.menubar.on_menu_item_clicked(move |title| {
            if let Some(state) = weak.upgrade() {
                info!(title = %title, "menu item clicked");
                hide_apple_menu(&state);
            }
        });
    }

    // ---- Dock ------------------------------------------------------------
    {
        let weak = Rc::downgrade(state);
        state.dock.on_hover_changed(move |index, hovered| {
            if let Some(state) = weak.upgrade() {
                update_dock_region(&state, index, hovered);
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.dock.on_launchpad_clicked(move || {
            if let Some(state) = weak.upgrade() {
                info!("dock launchpad clicked");
                toggle_launchpad(&state);
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.dock.on_finder_clicked(move || {
            if let Some(state) = weak.upgrade() {
                hide_apple_menu(&state);
                log_launch(launch::open_explorer(), "open_explorer");
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.dock.on_browser_clicked(move || {
            if let Some(state) = weak.upgrade() {
                hide_apple_menu(&state);
                log_launch(launch::open_browser(), "open_browser");
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.dock.on_terminal_clicked(move || {
            if let Some(state) = weak.upgrade() {
                hide_apple_menu(&state);
                log_launch(launch::open_terminal(), "open_terminal");
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.dock.on_settings_clicked(move || {
            if let Some(state) = weak.upgrade() {
                info!("dock settings clicked");
                open_settings(&state, 0);
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.dock.on_trash_clicked(move || {
            if let Some(state) = weak.upgrade() {
                hide_apple_menu(&state);
                log_launch(launch::open_recycle_bin(), "open_recycle_bin");
            }
        });
    }
    // ---- Launchpad -------------------------------------------------------
    {
        let weak = Rc::downgrade(state);
        state.launchpad.on_search_changed(move |query| {
            if let Some(state) = weak.upgrade() {
                let query = query.to_string();
                state.launchpad_query.replace(query.clone());
                rebuild_launchpad(&state, &query);
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.launchpad.on_app_activated(move |path| {
            if let Some(state) = weak.upgrade() {
                log_launch(launch::open_shortcut(&path), "open_shortcut");
                close_launchpad(&state);
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.launchpad.on_close_requested(move || {
            if let Some(state) = weak.upgrade() {
                close_launchpad(&state);
            }
        });
    }

    // ---- Apple menu ------------------------------------------------------
    {
        let weak = Rc::downgrade(state);
        state.apple_menu.on_about_clicked(move || {
            if let Some(state) = weak.upgrade() {
                hide_apple_menu(&state);
                open_settings(&state, 3);
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.apple_menu.on_settings_clicked(move || {
            if let Some(state) = weak.upgrade() {
                hide_apple_menu(&state);
                open_settings(&state, 0);
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.apple_menu.on_quit_clicked(move || {
            if let Some(state) = weak.upgrade() {
                quit_shell(&state);
            }
        });
    }

    // ---- Settings --------------------------------------------------------
    {
        let weak = Rc::downgrade(state);
        state.settings.on_window_control(move |which| {
            if let Some(state) = weak.upgrade() {
                match which {
                    0 => close_settings(&state),
                    1 => {
                        if let Some(hwnd) = state.handles.borrow().settings {
                            window::minimize_window(hwnd);
                        }
                    }
                    2 => {
                        if let Some(hwnd) = state.handles.borrow().settings {
                            window::toggle_maximize(hwnd);
                        }
                    }
                    _ => {}
                }
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.settings.on_page_changed(move |page| {
            if let Some(state) = weak.upgrade() {
                info!(page, "settings page changed");
                if page == 3 {
                    state.settings.set_stats_text(stats_text().into());
                    state
                        .settings
                        .set_app_count(state.catalog.borrow().len() as i32);
                }
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.settings.on_wallpaper_selected(move |id| {
            if let Some(state) = weak.upgrade() {
                let wallpaper = Wallpaper::from_id(id);
                info!(wallpaper = wallpaper.label(), "wallpaper selected");
                state.settings.set_wallpaper(wallpaper.id());
                state.launchpad.set_wallpaper(wallpaper.id());
                set_wallpaper(&state, wallpaper);
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.settings.on_hide_taskbar_toggled(move |hide| {
            if let Some(state) = weak.upgrade() {
                info!(hide, "hide taskbar toggled");
                state.config.borrow_mut().hide_taskbar = hide;
                state.save_config();
                if hide {
                    let found = app_platform::taskbar::set_taskbar_visible(false);
                    state.taskbar_hidden.set(found);
                    info!(found, "native taskbar hide requested");
                } else {
                    app_platform::taskbar::set_taskbar_visible(true);
                    state.taskbar_hidden.set(false);
                    info!("native taskbar restored from settings");
                }
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.settings.on_show_desktop_icons_toggled(move |show| {
            if let Some(state) = weak.upgrade() {
                info!(show, "desktop icons toggled");
                state.desktop.set_show_icons(show);
                state.config.borrow_mut().show_desktop_icons = show;
                state.save_config();
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.settings.on_autostart_toggled(move |enabled| {
            if let Some(state) = weak.upgrade() {
                match autostart::set_enabled(enabled) {
                    Ok(()) => {
                        info!(enabled, "autostart updated");
                        state.config.borrow_mut().autostart = enabled;
                        state.save_config();
                    }
                    Err(err) => warn!(%err, "failed to update autostart"),
                }
                state.settings.set_autostart(autostart::is_enabled());
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.settings.on_rescan_apps(move || {
            if let Some(state) = weak.upgrade() {
                let count = reload_catalog(&state);
                info!(count, "app catalog rescanned");
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.settings.on_repo_clicked(move || {
            if weak.upgrade().is_some() {
                log_launch(launch::open_url(REPO_URL), "open_repo");
            }
        });
    }
    {
        let weak = Rc::downgrade(state);
        state.settings.on_quit_clicked(move || {
            if let Some(state) = weak.upgrade() {
                quit_shell(&state);
            }
        });
    }
}

/// Start the 200 ms housekeeping timer: single-instance activation, clock,
/// running indicators and Apple-menu auto-dismiss when focus moves elsewhere.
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
                open_launchpad(&state);
            }
            update_clock(&state, false);
            update_active_app(&state, false);
            update_running_indicators(&state, false);
            // Absorb newly extracted icons; refresh the open Launchpad grid.
            let fresh_icons = {
                let mut cache = state.icon_cache.borrow_mut();
                let preloader = state.icon_preloader.borrow().clone();
                preloader.drain(&mut cache)
            };
            if fresh_icons && state.launchpad_open.get() {
                let query = state.launchpad_query.borrow().clone();
                rebuild_launchpad(&state, &query);
            }
            if state.apple_open.get() {
                let apple = state.handles.borrow().apple;
                if let Some(apple) = apple {
                    if window::is_visible(apple) {
                        let fg = window::foreground_window();
                        let menubar = state.handles.borrow().menubar;
                        if fg.is_some() && fg != Some(apple) && fg != menubar {
                            hide_apple_menu(&state);
                        }
                    }
                }
            }
        },
    );
    *state.timer.borrow_mut() = Some(timer);
}

// ---------------------------------------------------------------------------
// Native chrome for the three always-on desktop windows
// ---------------------------------------------------------------------------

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

/// Position and decorate the desktop, menu bar and Dock windows.
fn apply_chrome(state: &AppState, first_pass: bool) {
    let (desktop, menubar, dock) = {
        let handles = state.handles.borrow();
        match (handles.desktop, handles.menubar, handles.dock) {
            (Some(desktop), Some(menubar), Some(dock)) => (desktop, menubar, dock),
            _ => return,
        }
    };
    let (_, _, screen_w, screen_h) = window::screen_rect();
    let menu_h = window::to_physical(30.0);
    let dock_window_h = window::to_physical(142.0);
    let dock_window_w = window::to_physical(493.0);
    // Maximized third-party windows should end at the Dock card's top edge.
    // The hidden Explorer taskbar may still reserve work-area space, so
    // compute how much extra bottom strip we actually need to reserve
    // (window height 142 - card y 50 = 92 logical px above the screen bottom).
    let desired_work_bottom = screen_h - window::to_physical(92.0);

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

    // Menu bar: full width, 30 logical px tall, topmost frosted glass.
    window::make_tool_window(menubar);
    window::place_window(menubar, 0, 0, screen_w, menu_h);
    window::set_topmost(menubar, true);
    if first_pass {
        let glass_key = window::enable_glass_key(menubar);
        let blur = window::enable_blur_behind(menubar);
        window::install_shell_hook(menubar, 0, 0);
        let reserved = app_platform::appbar::reserve_top(menubar, menu_h);
        info!(
            reserved,
            height = menu_h,
            glass_key,
            blur,
            "menu bar glass appbar reserved"
        );
    }

    // Dock: centered floating glass card with black-key + DWM acrylic blur.
    let dock_x = (screen_w - dock_window_w) / 2;
    let dock_y = screen_h - dock_window_h;
    window::place_window(dock, dock_x, dock_y, dock_window_w, dock_window_h);
    if first_pass {
        let glass_key = window::enable_glass_key(dock);
        let blur = window::enable_blur_behind(dock);
        window::set_rounded_region(dock, dock_card_rect(), &[]);
        window::install_shell_hook(dock, 0, 0);
        let current_bottom = window::work_area().3;
        let dock_reserve = (current_bottom - desired_work_bottom).max(0);
        let reserved = if dock_reserve > 0 {
            app_platform::appbar::reserve_bottom(dock, dock_reserve)
        } else {
            false
        };
        info!(
            glass_key,
            blur,
            reserved,
            height = dock_reserve,
            "dock blur glass + appbar reserved"
        );
    }
    window::set_topmost(dock, true);

    // Topmost per-pixel-alpha tint veils: kept directly below the menu bar and
    // Dock in the topmost band so they stay visible above ordinary windows
    // dragged under the chrome. Created once, then re-anchored on every pass.
    if first_pass {
        let menu_veil = veil::create_menu_veil(0, 0, screen_w, menu_h);
        let card = dock_card_rect();
        let dock_veil =
            veil::create_dock_veil(dock_x + card.0, dock_y + card.1, card.2, card.3, card.4);
        if let Some(v) = menu_veil {
            veil::place_below(v, menubar);
        }
        if let Some(v) = dock_veil {
            veil::place_below(v, dock);
        }
        info!(
            menu_veil = menu_veil.is_some(),
            dock_veil = dock_veil.is_some(),
            "topmost glass veils installed"
        );
        let mut handles = state.handles.borrow_mut();
        handles.menu_veil = menu_veil;
        handles.dock_veil = dock_veil;
    } else {
        let handles = state.handles.borrow();
        if let Some(v) = handles.menu_veil {
            veil::place_below(v, menubar);
        }
        if let Some(v) = handles.dock_veil {
            veil::place_below(v, dock);
        }
    }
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
    if let Some(menu_veil) = handles.menu_veil {
        veil::destroy(menu_veil);
    }
    if let Some(dock_veil) = handles.dock_veil {
        veil::destroy(dock_veil);
    }
    if state.taskbar_hidden.get() {
        app_platform::taskbar::set_taskbar_visible(true);
        info!("native taskbar restored");
    }
    info!("desktop shell shutdown complete");
}

/// Apply a wallpaper choice immediately and persist it.
pub fn set_wallpaper(state: &AppState, wallpaper: Wallpaper) {
    state.desktop.set_wallpaper(wallpaper.id());
    state.config.borrow_mut().wallpaper = wallpaper;
    state.save_config();
}
