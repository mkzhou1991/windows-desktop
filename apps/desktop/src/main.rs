//! Temporary bootstrap entry point while the platform layer lands.
//! The full Slint desktop shell replaces this in the next commit.

fn main() {
    app_platform::window::enable_dpi_awareness();
    let shortcuts = app_platform::start_menu::scan_start_menu();
    let catalog = app_core::catalog::normalize_catalog(
        shortcuts
            .into_iter()
            .filter(|s| !app_core::catalog::is_noise_name(&s.name))
            .map(|s| app_core::catalog::AppEntry::new(s.name, s.path))
            .collect(),
    );
    println!(
        "windows-desktop shell bootstrap: {} launchpad apps, dpi scale {:.2}",
        catalog.len(),
        app_platform::window::dpi_scale()
    );
}
