//! KAT-GUI: the desktop interface of KAT, the Keyfob Analysis Toolkit.

// No console window behind the program on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analysis;
mod app;
mod bench;
mod capture;
mod cars;
mod codes;
mod create;
mod doc;
mod edit;
mod fall;
mod frame;
mod guide;
mod keep;
mod keys;
mod lanes;
mod last;
mod layout;
mod library;
mod live;
mod naming;
mod news;
mod notes;
mod pages;
mod paper;
mod playback;
mod protocols;
mod radio;
mod radios;
mod receiver;
mod recover;
mod remotes;
mod reverse;
mod session;
mod settings;
mod start;
mod story;
mod strip;
#[cfg(test)]
mod tests;
mod theme;
mod time;
mod tx;
mod update;
mod versus;
mod waterfall;
mod wave;
mod widths;
mod words;

use eframe::egui;
use std::path::PathBuf;

const HELP: &str = "KAT-GUI, the desktop interface of KAT

Usage: kat-gui [RECORDING]...
       kat-gui --play RECORDING
       kat-gui --update

Opens Flipper .sub files, KAT's .fob files, and IQ recordings (.cs8, .cu8,
.cf32, .C8, .C16).
Without one it starts with a page that leads to the radio (a HackRF, an RTL-SDR,
a Flipper Zero, or what SoapySDR drives), to a recording, or to an example. A
HackRF and a Flipper Zero can send too, from the screen Edit and send.

--play offers an IQ recording beside the radios, and plays it as if one heard it.
Give it several times to play several recordings at once, each as a radio.

--update installs the newest KAT-GUI from its GitHub releases, as the program
offers by itself when there is one. Where only an administrator may write, it
has to be run by one.";

/// Where recordings of the radio go: a folder KAT among the user's documents.
fn recordings() -> Option<PathBuf> {
    dirs::document_dir().or_else(dirs::home_dir).map(|d| d.join("KAT"))
}

/// The folder with the user's own keys, which is KAT's.
fn keys() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".config").join("KAT"))
}

fn main() -> eframe::Result {
    // SoapySDR radios are read by a second copy of this program (kat-radio's module soapy).
    if std::env::args_os().nth(1).is_some_and(|a| a == kat_radio::SOAPY_HELPER_FLAG) {
        std::process::exit(kat_radio::soapy_helper_main(std::env::args_os().skip(2).map(|a| a.to_string_lossy().into_owned())));
    }
    let mut start = app::Start { dir: notes::data_dir(), recordings: recordings(), keys: keys(), updates: Some(news::GITHUB), ..Default::default() };
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--play") => match args.next() {
                Some(file) => start.radio.play.push(PathBuf::from(file)),
                None => {
                    eprintln!("kat-gui: --play needs a recording");
                    std::process::exit(2);
                }
            },
            Some("-h" | "--help") => {
                println!("{HELP}");
                return Ok(());
            }
            Some("-V" | "--version") => {
                println!("kat-gui {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("--update") => std::process::exit(update::run_cli()),
            _ => start.files.push(PathBuf::from(arg)),
        }
    }
    update::remove_old_files();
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
    let shown = eframe::run_native("KAT-GUI", options, Box::new(move |cc| Ok(Box::new(app::App::new(&cc.egui_ctx, start)))));
    if let Err(e) = &shown {
        // Of a program that was started from a menu, nobody sees what it writes.
        let why = format!("KAT-GUI could not open its window. {e}\n\nIt draws with OpenGL 2.0 or later, which the driver of the graphics card brings.");
        rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("KAT-GUI").set_description(why).show();
    }
    shown
}
