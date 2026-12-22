//! KAT-GUI: the desktop interface of KAT, the Keyfob Analysis Toolkit.

// No console window behind the program on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod capture;
mod doc;
mod lanes;
mod notes;
mod session;
#[cfg(test)]
mod tests;
mod theme;
mod time;
mod wave;

use eframe::egui;
use std::path::PathBuf;

const HELP: &str = "KAT-GUI, the desktop interface of KAT

Usage: kat-gui [RECORDING]...

Opens Flipper .sub files and IQ recordings (.cs8, .cu8, .cf32, .C8, .C16).";

fn main() -> eframe::Result {
    let mut files = Vec::new();
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{HELP}");
                return Ok(());
            }
            Some("-V" | "--version") => {
                println!("kat-gui {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => files.push(PathBuf::from(arg)),
        }
    }
    let window = egui::ViewportBuilder::default()
        .with_title("KAT-GUI")
        // The name of the desktop file: Wayland finds the window's icon by it.
        .with_app_id("kat-gui")
        .with_icon(app::icon())
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([960.0, 620.0])
        .with_clamp_size_to_monitor_size(true)
        .with_drag_and_drop(true);
    let options = eframe::NativeOptions { viewport: window, ..Default::default() };
    eframe::run_native("KAT-GUI", options, Box::new(move |cc| Ok(Box::new(app::App::new(&cc.egui_ctx, &files)))))
}
