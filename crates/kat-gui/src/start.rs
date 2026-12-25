//! The start page: listen to a remote, open a recording, or look around first.

use crate::radio::State;
use crate::radios::Radios;
use crate::theme::{body, bold, card, primary, Palette};
use crate::tx::{build, Order, Want};
use eframe::egui::{self, Align2, Button, CursorIcon, Label, OpenUrl, Pos2, Rect, RichText, Sense, Ui, WidgetInfo};
use kat_core::protocols::DecodedSignal;
use kat_core::radio::flipper_console::tx_sub_text;
use kat_core::radio::preset::TxModulation;
use kat_core::radio::LevelDuration;
use kat_core::recording::{Kind, Recording};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// So many recordings are remembered, and so many of them have room on the page.
pub const MOST: usize = 12;
const SHOWN: usize = 5;
const HIGH: f32 = 384.0;
const ROW: f32 = 40.0;
/// What each radio needs to be used.
const RADIOS: &str = "https://kat.karazajac.io/install.html#radios";
/// What the example is called, and the number of its key. (With some numbers a press of it can be taken for another
/// remote's by chance.)
pub const EXAMPLE: &str = "example_car_key.sub";
const NUMBER: u32 = 0x012_3456;

/// A recording that was opened, and what is in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recent {
    pub path: PathBuf,
    #[serde(default)]
    pub about: String,
}

impl Recent {
    pub fn new(rec: &Recording) -> Self {
        Self { path: rec.path.clone(), about: about(rec) }
    }
}

/// What a recording holds, in a few words.
fn about(rec: &Recording) -> String {
    let many = |n: usize| if n == 1 { "1 press".to_string() } else { format!("{n} presses") };
    match &rec.remotes()[..] {
        [] => "Nothing that KAT reads".into(),
        [(protocol, ..)] if rec.kind == Kind::Key => format!("A saved key, {protocol}"),
        [(protocol, _, presses)] => format!("{protocol}, {}", many(presses.len())),
        more => format!("{} remotes, {}", more.len(), many(rec.presses.len())),
    }
}

/// What a button of the page leads to.
#[derive(Debug, Clone, PartialEq)]
pub enum Go {
    /// Start the radio, or go to where it is shown.
    Listen,
    Open,
    Recent(PathBuf),
    /// Forget which recordings were opened.
    Forget,
    Example,
    Cars,
    Remotes,
    Protocols,
}

pub fn show(ui: &mut Ui, radios: &mut Radios, recent: &[Recent], p: &Palette) -> Option<Go> {
    let mut go = None;
    // One button matters most: the radio's, where there is one.
    let has_radio = radios.is_listening() || radios.front().radio.shared().found.as_ref().is_some_and(|f| !f.is_empty());
    egui::ScrollArea::vertical().id_salt("start").auto_shrink([false, false]).show(ui, |ui| {
        let wide = (ui.available_width() - 40.0).min(1_120.0);
        let left = (ui.available_width() - wide) / 2.0;
        // The words take more lines in a small window.
        let high = if wide < 1_000.0 { HIGH + 50.0 } else { HIGH };
        ui.add_space(((ui.available_height() - high - 96.0) * 0.36).max(18.0));
        ui.horizontal_top(|ui| {
            ui.add_space(left);
            ui.vertical(|ui| {
                ui.set_width(wide);
                ui.label(RichText::new("What would you like to do?").font(bold(28.0)));
                ui.add(Label::new(RichText::new("KAT-GUI shows what car keys, gate remotes and other small transmitters send, and what is in it.").color(p.subtext)).wrap());
                ui.add_space(12.0);
                ui.spacing_mut().item_spacing.x = 14.0;
                ui.columns(3, |c| {
                    card(&mut c[0], p, high, |ui| {
                        listen(ui, radios, p, &mut go);
                        // (Without a radio there is none to set, and what it takes needs the room.)
                        if !has_radio {
                            return;
                        }
                        ui.add_space(8.0);
                        ui.label(RichText::new("On which frequency?").font(bold(14.0)));
                        quiet(ui, p, "That depends on the car. Find it, and the radio is set for its keys.");
                        if ui.button("Find your car").clicked() {
                            go = Some(Go::Cars);
                        }
                    });
                    card(&mut c[1], p, high, |ui| recordings(ui, recent, !has_radio, p, &mut go));
                    card(&mut c[2], p, high, |ui| around(ui, p, &mut go));
                });
            });
        });
    });
    go
}

fn quiet(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add(Label::new(RichText::new(text).color(p.subtext)).wrap());
}

fn listen(ui: &mut Ui, radios: &mut Radios, p: &Palette, go: &mut Option<Go>) {
    ui.label(RichText::new("Listen to a remote").font(bold(18.0)));
    quiet(ui, p, "Press a button on it near the antenna, and see what it sends as it comes.");
    ui.add_space(6.0);
    let (looking, names, problems) = {
        let s = radios.front().radio.shared();
        let names: Vec<String> = s.found.iter().flatten().map(|c| c.name()).collect();
        (s.looking || s.found.is_none(), names, s.problems.clone())
    };
    if radios.is_listening() {
        light(ui, p, State::On, &format!("Listening on {}", radios.front().radio.place()));
        if primary(ui, p, "Go to Live").clicked() {
            *go = Some(Go::Listen);
        }
        return;
    }
    if !names.is_empty() {
        for name in names.iter().take(3) {
            light(ui, p, State::Off, name);
        }
        if primary(ui, p, "Start listening").on_hover_text(format!("On {}", radios.front().radio.place())).clicked() {
            *go = Some(Go::Listen);
        }
        return;
    }
    if looking {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(16.0));
            ui.label(RichText::new("Looking for radios").color(p.subtext));
        });
        return;
    }
    light(ui, p, State::Off, "No radio is plugged in").on_hover_text(problems.join("\n"));
    // What is wrong with one that is there. That each of the others is not goes without saying.
    let missing = |why: &str| why.split_once(": ").is_some_and(|(_, w)| w.starts_with("not found") || w.starts_with("not installed"));
    for why in problems.iter().filter(|why| !missing(why)).take(2) {
        quiet(ui, p, why);
    }
    quiet(ui, p, "It takes a HackRF, an RTL-SDR, a Flipper Zero on USB, or a radio that SoapySDR drives.");
    quiet(ui, p, "One that is plugged in and not found lacks a permission or a driver.");
    ui.horizontal_wrapped(|ui| {
        if ui.button("Look again").clicked() {
            radios.front().radio.find();
        }
        if ui.button("What each radio needs").on_hover_text(RADIOS).clicked() {
            ui.ctx().open_url(OpenUrl::new_tab(RADIOS));
        }
    });
}

fn light(ui: &mut Ui, p: &Palette, state: State, words: &str) -> egui::Response {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 18.0), Sense::hover());
        crate::receiver::light(ui, p, rect.center(), state);
        ui.add(Label::new(words).truncate())
    }).inner
}

fn recordings(ui: &mut Ui, recent: &[Recent], first: bool, p: &Palette, go: &mut Option<Go>) {
    ui.label(RichText::new("Open a recording").font(bold(18.0)));
    quiet(ui, p, "A .sub of a Flipper Zero, a .fob of KAT, or IQ (.cs8, .cu8, .cf32, .C8, .C16).");
    ui.add_space(4.0);
    let choose = if first { primary(ui, p, "Choose a file") } else { ui.button("Choose a file") };
    if choose.clicked() {
        *go = Some(Go::Open);
    }
    if recent.is_empty() {
        if crate::app::takes_drops() {
            quiet(ui, p, "Or drop it on this window.");
        }
        return;
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new("Opened last").font(bold(14.0)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let forget = Button::new(RichText::new("Clear the list").font(body(12.0)).color(p.subtext)).frame(false);
            if ui.add(forget).on_hover_text("The recordings stay where they are").clicked() {
                *go = Some(Go::Forget);
            }
        });
    });
    ui.spacing_mut().item_spacing.y = 4.0;
    for r in recent.iter().take(SHOWN) {
        if ui.available_height() < ROW {
            break;
        }
        let name = r.path.file_name().map_or_else(|| r.path.display().to_string(), |n| n.to_string_lossy().into_owned());
        let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, format!("Open {name}, {}", r.about)));
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 8.0, if response.hovered() { p.surface0 } else { p.base });
        let inner = painter.with_clip_rect(Rect::from_min_max(rect.min, Pos2::new(rect.right() - 8.0, rect.bottom())));
        inner.text(rect.left_top() + egui::vec2(10.0, 12.0), Align2::LEFT_CENTER, &name, body(14.0), p.text);
        inner.text(rect.left_top() + egui::vec2(10.0, 29.0), Align2::LEFT_CENTER, &r.about, body(12.0), p.subtext);
        if response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(r.path.display().to_string()).clicked() {
            *go = Some(Go::Recent(r.path.clone()));
        }
    }
}

fn around(ui: &mut Ui, p: &Palette, go: &mut Option<Go>) {
    ui.label(RichText::new("Look around first").font(bold(18.0)));
    for (title, about, name, to) in [
        ("An example", "The key of a car that never was: eight presses of three buttons, to try every screen on.", "Open the example", Go::Example),
        ("Every kind of remote", "What KAT knows of each protocol it reads: how it sends, its buttons, and published weaknesses.", "Browse the protocols", Go::Protocols),
        ("Your remotes", "All you have heard. Give one a name and it stays. A new one for a gate of yours is made there too.", "Go to the remotes", Go::Remotes),
    ] {
        ui.add_space(4.0);
        ui.label(RichText::new(title).font(bold(14.0)));
        quiet(ui, p, about);
        if ui.button(name).clicked() {
            *go = Some(to);
        }
    }
}

/// A recording of a car key that never was, as the text of a `.sub` file: KAT's own encoder makes what it sends, with a number
/// made up here, and it comes in a little uneven, as over the air.
pub fn example() -> Result<String, String> {
    presses_of(&[1, 1, 2, 2, 2, 4, 1, 2])
}

/// The same key with these buttons pressed: 1 Lock, 2 Unlock, 4 Trunk.
pub fn presses_of(buttons: &[u8]) -> Result<String, String> {
    let mut from = DecodedSignal::new(0, 61);
    (from.serial, from.button, from.counter) = (Some(NUMBER), Some(1), Some(0x01A3));
    (from.encoder_capable, from.crc_valid) = (true, true);
    let mut seed = 0x9E37_79B9u32;
    let mut uneven = move |level: bool, us: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        // A receiver makes what is on a little longer, and what is off as much shorter.
        let us = i64::from(us) + if level { 21 } else { -21 } + i64::from(seed >> 27) - 16;
        LevelDuration::new(level, us.max(40) as u32)
    };
    let mut pulses = vec![LevelDuration::new(false, 300_000)];
    for &button in buttons {
        let made = build(&Order { protocol: "Kia V0", from: &from, like: None, recorded: &[], repeat: None }, Want::Button(button))?;
        pulses.extend(made.upload.iter().map(|l| uneven(l.level, l.duration_us)));
        pulses.push(LevelDuration::new(false, 900_000));
        from = made.sent.ok_or("the example cannot be read")?;
    }
    Ok(tx_sub_text(&pulses, 433_920_000, TxModulation::Ook))
}

/// The example as a file in `dir`, to be opened like any other.
pub fn write_example(dir: &Path) -> Result<PathBuf, String> {
    let path = dir.join(EXAMPLE);
    let write = |text: String| std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&path, text)).map_err(|e| e.to_string());
    example().and_then(write)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Eight presses of one key, each with the code after the last, and in whole; the same whenever it is made.
    #[test]
    fn the_example_is_a_whole_recording() {
        let dir = std::env::temp_dir().join(format!("kat-gui-example-{}", std::process::id()));
        let path = write_example(&dir).unwrap();
        assert_eq!(example().unwrap(), std::fs::read_to_string(&path).unwrap());
        let rec = kat_core::recording::open(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let frames: Vec<_> = (0..rec.presses.len()).filter_map(|i| rec.press_frame(i)).collect();
        assert_eq!(frames.iter().map(|f| f.button_label()).collect::<Vec<_>>(), ["Lock", "Lock", "Unlock", "Unlock", "Unlock", "Trunk", "Lock", "Unlock"]);
        assert!(frames.iter().all(|f| f.check == Some(true) && f.signal.serial == Some(NUMBER)));
        assert_eq!(frames.iter().map(|f| f.signal.counter.unwrap()).collect::<Vec<_>>(), (0x01A4..0x01AC).collect::<Vec<u16>>());
        assert_eq!(about(&rec), "Kia V0, 8 presses");
        // Nothing in it that reads as another remote, or as nothing.
        assert_eq!((rec.remotes().len(), kat_core::parts::parts(&rec).len()), (1, 8));
    }
}
