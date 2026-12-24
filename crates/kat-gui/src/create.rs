//! The window that makes a new remote for a gate, a garage door or a barrier, as KAT's `:new` does: one with a number of
//! its own, which is taught to its receiver like any other. The types are those of the Flipper firmwares' "Add Manually".

use crate::keep::{line, plain};
use crate::theme::{self, body, bold, facts, mono, warning, Palette};
use eframe::egui::{self, Align2, Button, Context, Id, Key, Margin, Modal, RichText, ScrollArea, Sense, TextEdit, Ui, WidgetInfo};
use kat_core::export::flipper::capture_from_key;
use kat_core::protocols::add_manually::{self as types, Field, Gen, Rng, TYPES};
use kat_core::protocols::ProtocolRegistry;
use std::path::{Path, PathBuf};

const ROW: f32 = 30.0;
const HIGH: f32 = 470.0;

/// A remote that is being made.
pub struct Making {
    find: String,
    /// Of every type whether KAT can make it, or why not.
    able: Vec<Result<(), String>>,
    chosen: usize,
    gen: Gen,
    /// Its numbers as they are typed, in hex, and how many bytes each has.
    fields: Vec<(Field, String, usize)>,
    /// What it is to be called; None: after its type.
    name: Option<String>,
    trouble: Option<String>,
    /// Bring the chosen type into view.
    reveal: bool,
}

pub enum Done {
    Closed,
    /// It is in this file, and is called so.
    Made { path: PathBuf, name: String },
}

/// A line of the list: a heading, or a type by its place among all.
enum Row {
    Heading(&'static str),
    Type(usize),
}

impl Making {
    pub fn new() -> Self {
        let able: Vec<Result<(), String>> = TYPES.iter().map(types::availability).collect();
        let first = able.iter().position(Result::is_ok).unwrap_or(0);
        let mut m = Self { find: String::new(), able, chosen: first, gen: draw(first), fields: Vec::new(), name: None, trouble: None, reveal: true };
        m.choose(first);
        m
    }

    /// Take a type, with numbers nobody has had yet.
    fn choose(&mut self, i: usize) {
        (self.chosen, self.gen, self.trouble) = (i, draw(i), None);
        self.fields = self.gen.info.fields().into_iter().map(|(f, v, bytes)| (f, format!("{v:0w$X}", w = bytes * 2), bytes)).collect();
    }

    fn rows(&self) -> Vec<Row> {
        let (mut rows, mut group) = (Vec::new(), None);
        for i in types::find(&self.find) {
            if group != Some(TYPES[i].group) {
                group = Some(TYPES[i].group);
                rows.push(Row::Heading(TYPES[i].group.label()));
            }
            rows.push(Row::Type(i));
        }
        rows
    }

    /// Its type and its number: what tells it from the others until it has a name.
    fn suggested(&self) -> String {
        let number = self.fields.iter().find(|(f, ..)| matches!(f, Field::Serial | Field::Key)).map(|(_, v, _)| v.trim_start_matches('0').to_string());
        [Some(own_name(self.chosen).to_string()), number].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
    }

    /// Show it. `into`: the folder files go to. None: it stays open.
    pub fn show(&mut self, ctx: &Context, p: &Palette, into: &Path) -> Option<Done> {
        let mut out = None;
        let frame = egui::Frame::new().fill(p.mantle).corner_radius(14.0).inner_margin(Margin::same(22)).stroke(egui::Stroke::new(1.0, p.surface1));
        let window = Modal::new(Id::unique("make-a-remote")).frame(frame).show(ctx, |ui| {
            ui.set_width(780.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.label(RichText::new("New remote").font(bold(22.0)));
            ui.add(egui::Label::new(RichText::new("For a gate, a garage door or a barrier of yours. It gets a number of its own, and is taught to the receiver like any other remote.").color(p.subtext)).wrap());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                ui.allocate_ui_with_layout(egui::vec2(300.0, HIGH), egui::Layout::top_down(egui::Align::Min), |ui| self.list(ui, p));
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), HIGH), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_min_height(HIGH);
                    out = self.about(ui, p, into);
                });
            });
        });
        if window.should_close() && out.is_none() {
            out = Some(Done::Closed);
        }
        out
    }

    fn list(&mut self, ui: &mut Ui, p: &Palette) {
        ui.set_min_height(HIGH);
        let find = TextEdit::singleline(&mut self.find).hint_text(RichText::new("Find a type").color(p.subtext)).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 6));
        let find = ui.add(find);
        find.widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, "Find a type"));
        let rows = self.rows();
        if find.changed() && !rows.iter().any(|r| matches!(r, Row::Type(i) if *i == self.chosen)) {
            // The first of those that are left.
            if let Some(Row::Type(i)) = rows.iter().find(|r| matches!(r, Row::Type(_))) {
                self.choose(*i);
            }
        }
        if rows.is_empty() {
            ui.label(RichText::new("No type is called so").color(p.subtext));
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = ScrollArea::vertical().id_salt("types").auto_shrink([false, false]);
        if std::mem::take(&mut self.reveal) {
            if let Some(k) = rows.iter().position(|r| matches!(r, Row::Type(i) if *i == self.chosen)) {
                area = area.vertical_scroll_offset(((k as f32 + 0.5) * ROW - ui.available_height() / 2.0).max(0.0));
            }
        }
        let mut picked = None;
        area.show_rows(ui, ROW, rows.len(), |ui, range| {
            for row in &rows[range] {
                let i = match row {
                    Row::Heading(name) => {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), Sense::hover());
                        ui.painter_at(rect).text(rect.left_center() + egui::vec2(2.0, 3.0), Align2::LEFT_CENTER, name, body(13.0), p.subtext);
                        continue;
                    }
                    Row::Type(i) => *i,
                };
                let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), Sense::click());
                let (on, able) = (i == self.chosen, self.able[i].is_ok());
                response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, TYPES[i].name));
                let painter = ui.painter_at(rect);
                if on || response.hovered() {
                    painter.rect_filled(rect.shrink2(egui::vec2(0.0, 1.0)), 8.0, if on { p.surface0 } else { theme::mix(p.surface0, p.mantle, 0.5) });
                }
                painter.text(rect.left_center() + egui::vec2(10.0, 0.0), Align2::LEFT_CENTER, TYPES[i].name, body(14.0), if able { p.text } else { p.subtext });
                if !able {
                    painter.text(rect.right_center() - egui::vec2(10.0, 0.0), Align2::RIGHT_CENTER, "not yet", body(12.0), p.subtext);
                }
                if response.clicked() {
                    picked = Some(i);
                }
            }
        });
        if let Some(i) = picked {
            self.choose(i);
        }
    }

    /// The chosen type, its numbers and its name.
    fn about(&mut self, ui: &mut Ui, p: &Palette, into: &Path) -> Option<Done> {
        let mut out = None;
        let (ty, about) = (&TYPES[self.chosen], types::summary(&TYPES[self.chosen]));
        ui.label(RichText::new(own_name(self.chosen)).font(bold(20.0)));
        facts(ui, p, "type", &[
            ("Protocol", about.protocol),
            ("Frequency", format!("{:.3} MHz", f64::from(about.frequency) / 1e6)),
            ("Signal", if about.preset.starts_with("FM") { "2-FSK (FM)" } else { "On-off keying (AM)" }.to_string()),
            ("In", format!("the menu of {}", ty.menus())),
        ]);
        ui.add_space(4.0);
        if let Err(why) = &self.able[self.chosen] {
            warning(ui, p, &format!("KAT cannot make this one: {why}."));
        } else {
            self.numbers(ui, p);
        }
        let mut name = self.name.clone().unwrap_or_else(|| self.suggested());
        let able = self.able[self.chosen].is_ok();
        if able {
            ui.add_space(4.0);
            if line(ui, p, "Name", "make-name", &mut name) {
                self.name = Some(name.clone()).filter(|n| !n.trim().is_empty());
            }
        }
        let file = format!("{}.sub", plain(&name));
        if able {
            ui.add(egui::Label::new(RichText::new(format!("{file} goes to the folder {}. A Flipper Zero can open it too.", into.display())).color(p.subtext)).wrap());
        }
        if let Some(why) = &self.trouble {
            warning(ui, p, why);
        }
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Max), |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ready = able && self.fields.iter().all(|(_, v, _)| number(v).is_some());
                    let make = Button::new(RichText::new("Make it").font(bold(14.0)).color(p.on_accent)).fill(p.mauve).stroke(egui::Stroke::NONE).min_size(egui::vec2(92.0, 0.0));
                    if ui.add_enabled(ready, make).clicked() || ready && enter {
                        match self.make(&into.join(&file)) {
                            Ok(path) => out = Some(Done::Made { path, name: name.trim().to_string() }),
                            Err(e) => self.trouble = Some(e),
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        out = Some(Done::Closed);
                    }
                });
            });
        });
        out
    }

    /// The numbers it is to have, in hex.
    fn numbers(&mut self, ui: &mut Ui, p: &Palette) {
        let mut again = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Its numbers, in hex").font(bold(14.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                again = ui.button("Draw others").on_hover_text("Another number for the remote").clicked();
            });
        });
        if self.fields.is_empty() {
            ui.label(RichText::new("They are drawn when it is made.").color(p.subtext));
        }
        // Two beside each other.
        for pair in self.fields.chunks_mut(2) {
            ui.horizontal(|ui| {
                for (field, text, bytes) in pair {
                    let label = ui.allocate_ui_with_layout(egui::vec2(58.0, 30.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_width(58.0);
                        ui.label(RichText::new(field.label()).color(p.subtext))
                    });
                    let color = if number(text).is_some() { p.text } else { p.red };
                    let wide = if *bytes > 4 { 180.0 } else { 116.0 };
                    let edit = TextEdit::singleline(text).font(mono(14.0)).text_color(color).char_limit(*bytes * 2).margin(Margin::symmetric(10, 6));
                    if ui.add_sized([wide, 30.0], edit).labelled_by(label.inner.id).changed() {
                        if let Some(v) = number(text) {
                            self.gen.info.set(*field, v);
                        }
                    }
                    ui.add_space(6.0);
                }
            });
        }
        if again {
            self.choose(self.chosen);
        }
    }

    /// Write it to a file, once KAT has read back what is to be in it.
    fn make(&self, path: &Path) -> Result<PathBuf, String> {
        let key = types::generate(&self.gen, &mut Rng::from_entropy())?;
        capture_from_key(&key, &ProtocolRegistry::new(), 0).map_err(|e| format!("KAT does not read what it made: {e:#}"))?;
        let path = kat_core::export::unique_path(path);
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| format!("{} cannot be made: {e}", folder.display()))?;
        }
        std::fs::write(&path, key.to_text()).map_err(|e| format!("{} was not written. {e}", path.display()))?;
        Ok(path)
    }
}

fn draw(i: usize) -> Gen {
    types::fill(&TYPES[i], &mut Rng::from_entropy())
}

/// The type without the mark of its group.
fn own_name(i: usize) -> &'static str {
    TYPES[i].name.trim_start_matches("KL: ")
}

fn number(text: &str) -> Option<u64> {
    u64::from_str_radix(text.trim(), 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codes::Codes;
    use crate::tx;

    /// Every type KAT can make opens as a key whose codes can be sent, and a rolling one goes on from the code in its file.
    #[test]
    fn every_type_is_made_and_can_be_sent() {
        let dir = std::env::temp_dir().join(format!("kat-gui-types-{}", std::process::id()));
        kat_core::protocols::keys::load_keystore_from_embedded();
        let mut m = Making::new();
        assert_eq!(m.able.len(), TYPES.len());
        let (mut made, mut rolling) = (0, 0);
        for i in (0..TYPES.len()).filter(|&i| m.able[i].is_ok()).collect::<Vec<_>>() {
            m.choose(i);
            let name = TYPES[i].name;
            assert!(!m.suggested().contains(':') && m.fields.iter().all(|(_, v, bytes)| v.len() == bytes * 2 && number(v).is_some()), "{name}: {}", m.suggested());
            let path = m.make(&dir.join(format!("{}.sub", plain(&m.suggested())))).unwrap_or_else(|e| panic!("{name}: {e}"));
            let loaded = crate::doc::load(&path, None, None).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(loaded.saved.is_some(), "{name}");
            let f = loaded.rec.press_frame(0).unwrap();
            let can = tx::actions(&f.protocol, &f.signal);
            assert!(can.encodes, "{name}: {can:?}");
            let base = Codes::default().base(&loaded.rec, 0, &loaded.id).unwrap_or_else(|| panic!("{name}: check {:?}, {:?}", f.check, f.signal));
            let order = tx::Order { protocol: &f.protocol, from: &base.signal, like: Some(&f.signal), recorded: &[], repeat: None };
            let built = tx::build(&order, tx::Want::Next).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(!built.upload.is_empty() && built.advanced == can.rolls, "{name}");
            made += 1;
            rolling += usize::from(can.rolls);
        }
        // (The keys KAT carries decide how many.)
        assert!(made >= 80 && rolling >= 50, "{made} types were made, {rolling} of them with a rolling code");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_type_is_found_by_its_words() {
        let mut m = Making::new();
        assert!(m.rows().len() > TYPES.len() && matches!(m.rows()[0], Row::Heading("Rolling code")));
        m.find = "nice one".into();
        let named: Vec<&str> = m.rows().iter().filter_map(|r| if let Row::Type(i) = r { Some(TYPES[*i].name) } else { None }).collect();
        assert!(named.contains(&"Nice One 433MHz") && !named.contains(&"FAAC SLH 868MHz"), "{named:?}");
        m.find = "no such thing".into();
        assert!(m.rows().is_empty());
    }
}
