// Windowed (no console) only in release. Debug builds keep a console so
// panics and any stdout/CLI output are visible under `cargo run`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analysis;
mod app;
mod catalogue;
mod clock;
mod config;
mod drill;
mod git_update;
mod kpi;
mod library;
mod reinforce;
mod session;
mod strict;
mod wordbag;

use eframe::egui;

// These constants are the single source of truth for app identity.
// The bootstrap script (scripts/new_app.ps1) rewrites them for a new app.
pub const APP_NAME: &str = "TypeDrill";
pub const APP_WINDOW_TITLE: &str = "TypeDrill";
// GitHub repo in "owner/repo" form — used by the update checker.
pub const APP_GH_REPO: &str = "ophiocus/TypeDrill";

fn main() -> eframe::Result<()> {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([800.0, 500.0])
            .with_title(APP_WINDOW_TITLE),
        ..Default::default()
    };

    eframe::run_native(
        APP_NAME,
        native_options,
        Box::new(|cc| Ok(Box::new(app::TypedrillApp::new(cc)))),
    )
}
