//! The Settings screen: what the program is and whether there is a newer one, and the key files it shares with KAT.

use crate::news::News;
use crate::theme::{bold, mono, table, warning, Palette};
use eframe::egui::{self, Button, CentralPanel, Id, Margin, Panel, RichText, ScrollArea, TextEdit, Ui};
use kat_core::keystore::files::{self, Held, KeyFile};
use std::path::{Path, PathBuf};

/// The key files, and what is being done with them.
pub struct Desk {
    /// Where they are; None: none are used.
    dir: Option<PathBuf>,
    /// What was in them when the program read them at its start, and what is in them now.
    then: Vec<Option<Held>>,
    now: Vec<Option<Held>>,
    chosen: usize,
    line: String,
    told: Option<Result<String, String>>,
}

impl Desk {
    /// Use the keys in `dir`, from the start of the program on.
    pub fn new(dir: Option<PathBuf>) -> Self {
        let then = dir.as_deref().map_or(Vec::new(), look);
        Self { now: then.clone(), then, dir, chosen: 0, line: String::new(), told: None }
    }

    fn look_again(&mut self) {
        self.now = self.dir.as_deref().map_or(Vec::new(), look);
    }
}

fn look(dir: &Path) -> Vec<Option<Held>> {
    files::look(dir).into_iter().map(|(_, held)| held).collect()
}

/// Whether the list of the keyboard's keys is to be shown.
pub fn show(ui: &mut Ui, desk: &mut Desk, news: &mut News, p: &Palette) -> bool {
    let mut keys = false;
    Panel::right("settings-side").exact_size(360.0).resizable(false).frame(egui::Frame::new().fill(p.mantle).inner_margin(Margin::same(18))).show(ui, |ui| {
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| side(ui, desk, p));
    });
    CentralPanel::default().frame(egui::Frame::new().fill(p.base).inner_margin(Margin { left: 24, right: 24, top: 16, bottom: 16 })).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(RichText::new("Settings").font(bold(28.0)));
        about(ui, p);
        news.settings(ui, p);
        ui.horizontal(|ui| {
            keys = ui.button("Keyboard shortcuts").clicked();
            ui.label(RichText::new("Or press F1 anywhere").color(p.subtext));
        });
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Key files").font(bold(16.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(desk.dir.is_some(), Button::new("Look again")).on_hover_text("Read the files once more").clicked() {
                    desk.look_again();
                }
                if ui.add_enabled(desk.dir.is_some(), Button::new("Open the folder")).clicked() {
                    if let Some(dir) = &desk.dir {
                        desk.told = open(dir).err().map(Err);
                    }
                }
            });
        });
        let Some(dir) = desk.dir.clone() else {
            ui.label("KAT-GUI was started without a folder for keys.");
            return;
        };
        ui.add(egui::Label::new(RichText::new(format!("KAT and KAT-GUI use the same ones, in {}. With them KAT-GUI reads remotes that KAT has no key for. It reads the files when it starts, and never sends them anywhere.", dir.display())).color(p.subtext)).wrap());
        if desk.now != desk.then {
            warning(ui, p, "The files have changed. The new keys are used when KAT-GUI is started again.");
        }
        let columns = [("What they are for", 0.40), ("File", 0.28), ("Keys", 0.32)];
        let row = |i: usize| {
            let (state, bad) = state(desk.now.get(i).and_then(Option::as_ref));
            (vec![(files::FILES[i].what.to_string(), false), (files::FILES[i].file.to_string(), true), (state, false)], bad.then(|| p.tint(p.yellow, 0.18)))
        };
        if let Some(i) = table(ui, p, "keys", &columns, files::FILES.len(), Some(desk.chosen), row) {
            if desk.chosen != i {
                (desk.chosen, desk.told) = (i, None);
                desk.line.clear();
            }
        }
    });
    keys
}

/// What is in a file, in a few words, and whether something is wrong with it.
fn state(held: Option<&Held>) -> (String, bool) {
    let Some(h) = held else { return ("-".into(), false) };
    let many = if h.keys == 1 { "1 key".to_string() } else { format!("{} keys", h.keys) };
    match (&h.problem, h.wrong.len()) {
        (Some(_), _) => ("Cannot be used".into(), true),
        (None, 0) => (many, false),
        (None, 1) => (format!("{many}, 1 line is wrong"), true),
        (None, n) => (format!("{many}, {n} lines are wrong"), true),
    }
}

/// The program, its version, and where it is from.
fn about(ui: &mut Ui, p: &Palette) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(format!("KAT-GUI {}, with kat-core {}", env!("CARGO_PKG_VERSION"), kat_core::VERSION)).color(p.subtext));
        for (name, url) in [("Source code", "https://github.com/KaraZajac/KAT-GUI"), ("KAT's documentation", "https://kat.karazajac.io")] {
            ui.hyperlink_to(RichText::new(name).color(p.blue).underline(), url).on_hover_text(url);
        }
    });
}

/// The chosen file: what it does, what is in it, and a line to add to it.
fn side(ui: &mut Ui, desk: &mut Desk, p: &Palette) {
    let file: &KeyFile = &files::FILES[desk.chosen.min(files::FILES.len() - 1)];
    ui.spacing_mut().item_spacing.y = 8.0;
    ui.add(egui::Label::new(RichText::new(file.what).font(bold(20.0))).wrap());
    ui.add(egui::Label::new(format!("{}.", file.does)).wrap());
    if let Some(told) = &desk.told {
        let (color, text) = match told {
            Ok(text) => (p.green, text),
            Err(text) => (p.red, text),
        };
        egui::Frame::new().fill(p.tint(color, 0.2)).corner_radius(10.0).inner_margin(11.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(text).wrap());
        });
    }
    let Some(dir) = desk.dir.clone() else { return };
    ui.add_space(6.0);
    match desk.now.get(desk.chosen).and_then(Option::as_ref) {
        None => {
            ui.label(RichText::new("There is no such file yet.").color(p.subtext));
        }
        Some(h) => {
            if let Some(why) = &h.problem {
                warning(ui, p, why);
            }
            if !h.wrong.is_empty() {
                let lines: Vec<String> = h.wrong.iter().take(12).map(usize::to_string).collect();
                let more = if h.wrong.len() > 12 { " and others" } else { "" };
                warning(ui, p, &format!("{} {}{more} cannot be read.", if h.wrong.len() == 1 { "Line" } else { "Lines" }, lines.join(", ")));
            }
            if !h.names.is_empty() {
                ui.label(RichText::new(if h.names.len() == 1 { "In it".to_string() } else { format!("In it, {}", h.names.len()) }).font(bold(14.0)));
                for name in h.names.iter().take(60) {
                    ui.add(egui::Label::new(if name.is_empty() { "No name" } else { name }).truncate());
                }
                if h.names.len() > 60 {
                    ui.label(RichText::new(format!("and {} more", h.names.len() - 60)).color(p.subtext));
                }
            }
        }
    }
    if !file.has_lines() {
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(format!("The file holds {}. Put it into the folder.", file.line)).color(p.subtext)).wrap());
        return;
    }
    ui.add_space(6.0);
    let title = ui.label(RichText::new("Add a line").font(bold(14.0)));
    ui.add(egui::Label::new(RichText::new(format!("{}.", file.line)).color(p.subtext)).wrap());
    let edit = TextEdit::singleline(&mut desk.line).id(Id::unique("key-line")).font(mono(13.0)).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 7));
    ui.add(edit).labelled_by(title.id);
    if ui.add_enabled(!desk.line.trim().is_empty(), Button::new("Add it")).clicked() {
        desk.told = Some(files::add(&dir, file, &desk.line).map(|()| format!("It is in {} now.", file.file)));
        if desk.told.as_ref().is_some_and(Result::is_ok) {
            desk.line.clear();
        }
        desk.look_again();
    }
}

/// Show a folder in the system's own window for files.
pub fn open(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{} cannot be made: {e}", dir.display()))?;
    show_file(dir)
}

/// Show a file with the program the system has for it.
pub fn show_file(dir: &Path) -> Result<(), String> {
    let program = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    std::process::Command::new(program).arg(dir).spawn().map(drop).map_err(|e| format!("{} did not open: {e}", dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_said_of_a_key_file() {
        let held = |keys, wrong: &[usize], problem: Option<&str>| Held { keys, names: Vec::new(), wrong: wrong.to_vec(), problem: problem.map(String::from) };
        assert_eq!(state(None), ("-".into(), false));
        assert_eq!(state(Some(&held(1, &[], None))), ("1 key".into(), false));
        assert_eq!(state(Some(&held(3, &[7], None))), ("3 keys, 1 line is wrong".into(), true));
        assert_eq!(state(Some(&held(0, &[1, 2], None))), ("0 keys, 2 lines are wrong".into(), true));
        assert_eq!(state(Some(&held(0, &[], Some("no")))), ("Cannot be used".into(), true));
    }
}
