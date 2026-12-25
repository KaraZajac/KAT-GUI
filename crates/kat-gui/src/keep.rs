//! The window that saves one press as a file of its own: KAT's `.fob`, a Flipper RAW file, or a Flipper key.

use crate::library::{Car, Library};
use crate::theme::{bold, choice, warning, Palette};
use eframe::egui::{self, Button, Context, Id, Margin, Modal, RichText, TextEdit, Ui};
use kat_core::capture::Capture;
use kat_core::protocols::info::Category;
use kat_core::protocols::protocol_info;
use kat_core::save::{self, Format};
use std::path::{Path, PathBuf};

const FORMATS: [(Format, &str, &str); 3] = [
    (Format::Fob, "KAT .fob", "Everything there is: the pulses, what was read in them, and the car. KAT and KAT-GUI open it."),
    (Format::Pulses, "Flipper RAW", "The pulses as they were recorded. A Flipper Zero opens it, and so does KAT."),
    (Format::Key, "Flipper key", "The frame that was read, without its pulses, as a Flipper Zero saves a key."),
];

/// A press that is being saved.
pub struct Keeping {
    capture: Capture,
    /// Where it is from, to find its remote again: protocol, number, recording.
    remote: Option<(String, Option<String>, String)>,
    title: String,
    /// What its file is called when nothing is known of the car.
    plain: String,
    format: usize,
    /// The file's name as it was typed; None: made of what is known.
    name: Option<String>,
    button: String,
    car: Car,
    notes: String,
    /// What else there is to know of it.
    pub hint: Option<String>,
}

/// What came of it.
pub enum Done {
    Closed,
    /// It is in this file. What is to be told, and of what remote what car was said.
    Saved(PathBuf),
}

impl Keeping {
    /// `source`: the recording, by its checksum. `plain`: what its file is called when nothing is known of the car.
    pub fn new(capture: Capture, button: Option<String>, source: &str, plain: String, library: &Library) -> Self {
        let number = capture.serial.map(|s| format!("{s:X}"));
        let remote = capture.protocol.clone().map(|p| (p, number, source.to_string()));
        let known = remote.as_ref().and_then(|(p, n, s)| library.place(p, n.as_deref(), s)).and_then(|i| library.remotes.get(i));
        let said = |s: &Option<String>| s.clone().unwrap_or_default();
        let own = Car { year: said(&capture.year), make: said(&capture.make), model: said(&capture.model), region: said(&capture.region) };
        let mut car = known.map(|r| r.car.clone()).filter(|c| !c.is_empty()).unwrap_or(own);
        // What the recording's name says, as the library names its files.
        if car.is_empty() {
            if let Some((year, make, model)) = crate::cars::of_file(&plain) {
                car = Car { year: year.map_or(String::new(), |y| y.to_string()), make, model, region: String::new() };
            }
        }
        // A car's protocol that only one make has says which.
        let of_a_car = capture.protocol.as_deref().and_then(protocol_info).filter(|i| i.category == Category::Vehicle && !i.make.contains('/'));
        if let Some(info) = of_a_car.filter(|_| car.make.is_empty()) {
            car.make = info.make.to_string();
        }
        let notes = known.map_or(String::new(), |r| r.note.trim().to_string());
        let title = button.clone().map_or("this signal".to_string(), |b| format!("this press of {b}"));
        Self { remote, title, plain, format: 0, name: None, button: button.unwrap_or_default(), car, notes, capture, hint: None }
    }

    /// The car as it is filled in.
    #[cfg(test)]
    pub fn car_title(&self) -> String {
        self.car.title()
    }

    /// The car and the button where they are known, as KAT names its files.
    fn suggested(&self) -> String {
        if self.car.year.trim().is_empty() && self.car.model.trim().is_empty() { self.plain.clone() } else { save::name(&self.car.about(&self.button, ""), "") }
    }

    /// Show it. `into`: the folder files go to. None: it stays open.
    pub fn show(&mut self, ctx: &Context, p: &Palette, into: &Path, library: &mut Library) -> Option<Result<Done, String>> {
        let mut out = None;
        let frame = egui::Frame::new().fill(p.mantle).corner_radius(14.0).inner_margin(Margin::same(22)).stroke(egui::Stroke::new(1.0, p.surface1));
        let window = Modal::new(Id::unique("keep-a-press")).frame(frame).show(ctx, |ui| {
            ui.set_width(500.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.label(RichText::new(format!("Save {}", self.title)).font(bold(22.0)));
            let names: Vec<String> = FORMATS.iter().map(|f| f.1.to_string()).collect();
            if let Some(k) = ui.horizontal(|ui| choice(ui, p, &names, self.format)).inner {
                self.format = k;
            }
            let (format, _, what) = FORMATS[self.format];
            ui.add(egui::Label::new(RichText::new(what).color(p.subtext)).wrap());
            if let Some(hint) = &self.hint {
                ui.add(egui::Label::new(hint).wrap());
            }
            let problem = save::problem(&self.capture, format);
            if let Some(why) = &problem {
                warning(ui, p, why);
            }
            if format == Format::Fob {
                car(ui, p, &mut self.car, "keep");
                line(ui, p, "Button", "keep-button", &mut self.button);
                line(ui, p, "Notes", "keep-notes", &mut self.notes);
            }
            let mut name = self.name.clone().unwrap_or_else(|| self.suggested());
            if line(ui, p, "File name", "keep-name", &mut name) {
                self.name = Some(name.clone()).filter(|n| !n.trim().is_empty());
            }
            let file = format!("{}.{}", plain(&name), format.extension());
            ui.add(egui::Label::new(RichText::new(format!("{file} goes to the folder {}", into.display())).color(p.subtext)).wrap());
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let button = Button::new(RichText::new("Save").font(bold(14.0)).color(p.on_accent)).fill(p.mauve).stroke(egui::Stroke::NONE).min_size(egui::vec2(92.0, 0.0));
                    if ui.add_enabled(problem.is_none(), button).clicked() {
                        out = Some(self.save(format, &into.join(&file), library));
                    }
                    if ui.button("Cancel").clicked() {
                        out = Some(Ok(Done::Closed));
                    }
                });
            });
        });
        if window.should_close() && out.is_none() {
            out = Some(Ok(Done::Closed));
        }
        out
    }

    fn save(&self, format: Format, path: &Path, library: &mut Library) -> Result<Done, String> {
        let path = kat_core::export::unique_path(path);
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| format!("{} cannot be made: {e}", folder.display()))?;
        }
        save::save(&self.capture, format, &self.car.about(&self.button, &self.notes), &path).map_err(|e| format!("{} was not saved. {e}", path.display()))?;
        // What was said of the car here is known of the remote from now on, if that is kept.
        let place = self.remote.as_ref().and_then(|(p, n, s)| library.place(p, n.as_deref(), s));
        if let Some(i) = place.filter(|_| format == Format::Fob && !self.car.is_empty()) {
            if library.remotes[i].car != self.car && library.is_kept(&library.remotes[i].key()) {
                library.edit(i, |r| r.car = self.car.clone());
            }
        }
        Ok(Done::Saved(path))
    }
}

/// Letters every system takes in a file's name.
pub fn plain(name: &str) -> String {
    let name: String = name.trim().chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '-' } else { c }).collect();
    if name.is_empty() { "press".into() } else { name }
}

/// A line to type in, its name in front. Whether it was changed.
pub fn line(ui: &mut Ui, p: &Palette, name: &str, id: &str, text: &mut String) -> bool {
    ui.horizontal(|ui| {
        let left = egui::Layout::left_to_right(egui::Align::Center);
        let label = ui.allocate_ui_with_layout(egui::vec2(70.0, 30.0), left, |ui| {
            ui.set_min_width(70.0);
            ui.label(RichText::new(name).color(p.subtext))
        });
        let edit = TextEdit::singleline(text).id(Id::unique(id)).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 6));
        ui.add(edit).labelled_by(label.inner.id).changed()
    })
    .inner
}

/// The four lines that say which car it is. Whether one was changed.
pub fn car(ui: &mut Ui, p: &Palette, car: &mut Car, id: &str) -> bool {
    let mut changed = false;
    for (name, text) in [("Year", &mut car.year), ("Make", &mut car.make), ("Model", &mut car.model), ("Region", &mut car.region)] {
        changed |= line(ui, p, name, &format!("{id}-{name}"), text);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_fit_for_every_system() {
        assert_eq!((plain(" a/b:c "), plain("  ")), ("a-b-c".to_string(), "press".to_string()));
    }
}
