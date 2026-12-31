#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;

use std::rc::Rc;
use std::time::Instant;

use anyhow::Context;
use slint::ComponentHandle;
use tracing::{info, warn};

use app_core::config::ShellConfig;
use app_platform::single_instance::InstanceGuard;
use app_platform::window;

slint::include_modules!();

fn init_logging() {
    let log_dir = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("windows-desktop")
        .join("logs");
    let _ = std::fs::create_dir_all(&log_dir);
    let appender = tracing_appender::rolling::daily(&log_dir, "windows-desktop.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);
    // Keep the non-blocking writer guard alive for the whole process.
    Box::leak(Box::new(guard));
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .try_init();
}

fn main() -> anyhow::Result<()> {
    window::enable_dpi_awareness();
    init_logging();
    let startup = Instant::now();
    info!(
        version = env!("CARGO_PKG_VERSION"),
        "starting windows-desktop shell"
    );

    let instance = InstanceGuard::acquire();
    if instance.already_running() {
        instance.notify_existing();
        info!("another instance is already running; activating primary shell");
        return Ok(());
    }

    // Slint software rasterization is the default for the always-on shell;
    // FemtoVG/OpenGL can be enabled explicitly for GPU rendering.
    let renderer = std::env::var("WINDOWS_DESKTOP_RENDERER").unwrap_or_else(|_| "software".into());
    if let Err(err) = slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name(renderer.clone())
        .select()
    {
        warn!(renderer = %renderer, %err, "failed to select Slint backend");
    }

    let config_path = ShellConfig::default_path();
    let config = ShellConfig::load(&config_path);
    let catalog = bridge::load_catalog();
    info!(apps = catalog.len(), "start menu catalog loaded");

    let desktop = DesktopWindow::new().map_err(|err| anyhow::anyhow!("创建桌面层失败：{err}"))?;
    let menubar = MenuBarWindow::new().map_err(|err| anyhow::anyhow!("创建菜单栏失败：{err}"))?;
    let dock = DockWindow::new().map_err(|err| anyhow::anyhow!("创建 Dock 失败：{err}"))?;
    let launchpad =
        LaunchpadWindow::new().map_err(|err| anyhow::anyhow!("创建启动台失败：{err}"))?;
    let settings =
        SettingsWindow::new().map_err(|err| anyhow::anyhow!("创建设置窗口失败：{err}"))?;
    let apple_menu =
        AppleMenuWindow::new().map_err(|err| anyhow::anyhow!("创建 Apple 菜单失败：{err}"))?;

    let (_, _, screen_w, screen_h) = window::screen_rect();
    let scale = window::dpi_scale();
    let logical_w = screen_w as f32 / scale;
    let logical_h = screen_h as f32 / scale;

    desktop
        .window()
        .set_size(slint::LogicalSize::new(logical_w, logical_h));
    menubar
        .window()
        .set_size(slint::LogicalSize::new(logical_w, 30.0));
    dock.window()
        .set_size(slint::LogicalSize::new(logical_w, 104.0));
    launchpad
        .window()
        .set_size(slint::LogicalSize::new(logical_w, logical_h));
    settings
        .window()
        .set_size(slint::LogicalSize::new(720.0, 500.0));
    apple_menu
        .window()
        .set_size(slint::LogicalSize::new(236.0, 148.0));

    let state = Rc::new(bridge::AppState::new(
        bridge::ShellWindows {
            desktop,
            menubar,
            dock,
            launchpad,
            settings,
            apple_menu,
        },
        config,
        config_path,
        catalog,
    ));
    bridge::init_ui(&state);
    bridge::wire_callbacks(&state);

    state
        .desktop
        .show()
        .map_err(|err| anyhow::anyhow!("显示桌面层失败：{err}"))?;
    state
        .menubar
        .show()
        .map_err(|err| anyhow::anyhow!("显示菜单栏失败：{err}"))?;
    state
        .dock
        .show()
        .map_err(|err| anyhow::anyhow!("显示 Dock 失败：{err}"))?;

    info!(
        ui_shown_ms = startup.elapsed().as_millis() as u64,
        "shell windows shown"
    );

    bridge::schedule_chrome(&state);
    bridge::start_timers(&state);

    slint::run_event_loop_until_quit().context("Slint 事件循环异常退出")?;
    bridge::shutdown(&state);
    Ok(())
}
