//! The Protocols screen: what KAT knows of every protocol it reads, the remotes heard that use it, and the weaknesses that
//! were published of cars of its make.

use crate::analysis::coding;
use crate::layout::{self, Kind, Word};
use crate::library::{Library, Remote};
use crate::pages::{self, Reading, To};
use crate::theme::{self, body, bold, choice, facts, mono, Palette};
use eframe::egui::{self, Align2, Button, CentralPanel, Margin, Panel, Pos2, Rect, RichText, ScrollArea, Sense, TextEdit, Ui, WidgetInfo};
use kat_core::capture::RfModulation;
use kat_core::protocols::catalogue::{catalogue, is_from_rtl_433, Entry};
use kat_core::protocols::protocol_info;
use kat_core::vuln_db::{VulnEntry, VULN_DB};

const ENTRY: f32 = 50.0;
const KINDS: [&str; 3] = ["All", "Cars", "Others"];

/// What the screen shows.
#[derive(Default)]
pub struct Shelf {
    /// Every protocol, once it was asked for.
    all: Vec<Entry>,
    find: String,
    kind: usize,
    chosen: Option<String>,
    reveal: bool,
    /// KAT's page on it is read, in place of what is said in short; and a page that is of no protocol, which one led to, or the
    /// screen Cars.
    full: bool,
    aside: Option<String>,
    from_cars: bool,
    reading: Reading,
}

/// What a button of the screen leads to.
#[derive(Debug, Clone, PartialEq)]
pub enum Go {
    /// This remote, by its key.
    Remote(String),
    /// Back to where a page was asked for.
    Cars,
}

impl Shelf {
    /// Read a page that is of no protocol, asked for on the screen Cars.
    pub fn read(&mut self, page: &str) {
        (self.aside, self.full, self.from_cars) = (Some(page.to_string()), true, true);
    }

    /// Show the protocol that is called so, or that a frame is shown by.
    pub fn choose(&mut self, name: &str) {
        let Some(info) = protocol_info(name) else { return };
        (self.chosen, self.kind, self.reveal, self.full, self.aside) = (Some(info.name.to_string()), 0, true, false, None);
        self.find.clear();
    }

    /// A link on a page was clicked.
    fn follow(&mut self, ui: &Ui, to: To) {
        match to {
            To::Page(page) => match self.all.iter().find(|e| page_of(e) == page).map(|e| e.info.name.to_string()) {
                Some(name) => {
                    self.choose(&name);
                    self.full = true;
                }
                None => (self.aside, self.from_cars) = (Some(page), false),
            },
            To::Web(url) => pages::open(ui, &url),
            To::Here => {}
        }
    }

    fn shown(&self) -> Vec<usize> {
        let fits = |e: &Entry| match self.kind {
            1 => e.is_car(),
            2 => !e.is_car(),
            _ => true,
        };
        (0..self.all.len()).filter(|&i| fits(&self.all[i]) && self.all[i].has(&self.find)).collect()
    }
}

/// The file of a protocol's page.
fn page_of(e: &Entry) -> String {
    e.url().rsplit('/').next().unwrap_or_default().trim_end_matches(".html").to_string()
}

pub fn show(ui: &mut Ui, shelf: &mut Shelf, library: &Library, p: &Palette) -> Option<Go> {
    if shelf.all.is_empty() {
        shelf.all = catalogue();
    }
    Panel::left("protocols-list").exact_size(270.0).resizable(false).frame(egui::Frame::new().fill(p.mantle).inner_margin(Margin::symmetric(12, 14))).show(ui, |ui| list(ui, shelf, p));
    let i = shelf.all.iter().position(|e| shelf.chosen.as_deref() == Some(e.info.name)).unwrap_or(0);
    let mut go = None;
    let name = shelf.aside.clone().unwrap_or_else(|| page_of(&shelf.all[i]));
    let mut follow = None;
    CentralPanel::default().frame(egui::Frame::new().fill(p.base).inner_margin(Margin { left: 24, right: 8, top: 16, bottom: 8 })).show(ui, |ui| {
        let wide = (ui.available_width() - 16.0).min(980.0);
        ui.allocate_ui(egui::vec2(wide, 34.0), |ui| {
            if ways(ui, shelf, i, &name, p) {
                go = Some(Go::Cars);
            }
        });
        ui.add_space(6.0);
        ScrollArea::vertical().id_salt(("protocol", i, shelf.full, &shelf.aside)).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(wide);
            if shelf.full && pages::has(&name) {
                follow = shelf.reading.show(ui, p, &name);
                ui.add_space(24.0);
            } else {
                page(ui, &shelf.all[i], library, p, &mut go);
            }
        });
    });
    if let Some(to) = follow {
        shelf.follow(ui, to);
    }
    go
}

/// In short or in full, and the same page in the browser. Whether the user wants to go back to Cars.
fn ways(ui: &mut Ui, shelf: &mut Shelf, i: usize, name: &str, p: &Palette) -> bool {
    let mut cars = false;
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let url = pages::url(name);
            if ui.button("In the browser").on_hover_text(format!("The same page on KAT's website, {url}")).clicked() {
                pages::open(ui, &url);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if shelf.aside.is_some() {
                    let to = if shelf.from_cars { "Cars" } else { shelf.all[i].info.name };
                    if ui.button(format!("Back to {to}")).clicked() {
                        (shelf.aside, cars) = (None, std::mem::take(&mut shelf.from_cars));
                        // What is there is of a protocol nobody asked about.
                        shelf.full &= !cars;
                    }
                } else if pages::has(name) {
                    if let Some(k) = choice(ui, p, &["In short".to_string(), "In full".to_string()], usize::from(shelf.full)) {
                        shelf.full = k == 1;
                    }
                }
            });
        });
    });
    cars
}

fn list(ui: &mut Ui, shelf: &mut Shelf, p: &Palette) {
    ui.spacing_mut().item_spacing.y = 8.0;
    let find = TextEdit::singleline(&mut shelf.find).hint_text(RichText::new("Name, make or kind of code").color(p.subtext)).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 6));
    ui.add(find).widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, "Find a protocol"));
    if let Some(k) = ui.horizontal(|ui| choice(ui, p, &KINDS.map(String::from), shelf.kind)).inner {
        shelf.kind = k;
    }
    let shown = shelf.shown();
    if shown.is_empty() {
        ui.label(RichText::new("No protocol is called so").color(p.subtext));
    }
    // The one that is chosen stays, whatever is typed; else the first.
    let on = shelf.chosen.clone().or_else(|| shelf.all.first().map(|e| e.info.name.to_string()));
    ui.spacing_mut().item_spacing.y = 2.0;
    let mut area = ScrollArea::vertical().id_salt("protocols").auto_shrink([false, false]);
    if std::mem::take(&mut shelf.reveal) {
        if let Some(k) = shown.iter().position(|&i| Some(shelf.all[i].info.name) == on.as_deref()) {
            area = area.vertical_scroll_offset(((k as f32 + 0.5) * (ENTRY + 2.0) - ui.available_height() / 2.0).max(0.0));
        }
    }
    let mut picked = None;
    area.show_rows(ui, ENTRY, shown.len(), |ui, range| {
        for &i in &shown[range] {
            let e = &shelf.all[i];
            let on = on.as_deref() == Some(e.info.name);
            let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ENTRY), Sense::click());
            response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, format!("{}, {}", e.info.name, e.info.make)));
            let painter = ui.painter_at(rect);
            if on || response.hovered() {
                painter.rect_filled(rect, 10.0, if on { p.surface0 } else { theme::mix(p.surface0, p.mantle, 0.5) });
            }
            let inner = rect.shrink2(egui::vec2(10.0, 0.0));
            painter.with_clip_rect(inner).text(inner.left_center() - egui::vec2(0.0, 9.0), Align2::LEFT_CENTER, e.info.name, bold(14.0), p.text);
            painter.with_clip_rect(inner).text(inner.left_center() + egui::vec2(0.0, 10.0), Align2::LEFT_CENTER, e.info.make, body(13.0), p.subtext);
            if response.clicked() {
                picked = Some(e.info.name.to_string());
            }
        }
    });
    if picked.is_some() {
        (shelf.chosen, shelf.aside) = (picked, None);
    }
}

/// Frequencies as they are said: "315, 433.92 MHz".
pub fn frequencies(all: &[u32]) -> String {
    // (A decoder that is not tied to one says 0.)
    if all.iter().all(|hz| *hz == 0) {
        return "Any".into();
    }
    let one = |hz: &u32| {
        let text = format!("{:.3}", f64::from(*hz) / 1e6);
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    format!("{} MHz", all.iter().map(one).collect::<Vec<_>>().join(", "))
}

/// The weaknesses published of cars of these makes, each once, and the cars it was shown on.
pub fn weaknesses(make: &str) -> Vec<(&'static VulnEntry, Vec<String>)> {
    let makes: Vec<String> = make.split('/').map(|m| m.trim().to_lowercase()).collect();
    let mut out: Vec<(&'static VulnEntry, Vec<String>)> = Vec::new();
    for v in VULN_DB.iter() {
        let Some(of) = v.makes.iter().find(|m| makes.contains(&m.to_lowercase())) else { continue };
        let years = if v.year_start == v.year_end { v.year_start.to_string() } else { format!("{} to {}", v.year_start, v.year_end) };
        let car = format!("{of} {} {years}", v.models.first().copied().unwrap_or_default());
        match out.iter_mut().find(|(o, _)| o.cve == v.cve) {
            Some((_, cars)) => cars.push(car),
            None => out.push((v, vec![car])),
        }
    }
    out
}

/// A weakness: its number, which leads to its page, and what it is.
pub fn weakness(ui: &mut Ui, p: &Palette, v: &VulnEntry, cars: &[String]) {
    egui::Frame::new().fill(p.tint(p.peach, 0.16)).corner_radius(10.0).inner_margin(12.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.hyperlink_to(RichText::new(v.cve).font(bold(14.0)).color(p.blue).underline(), v.url).on_hover_text(v.url);
        ui.add(egui::Label::new(v.description).wrap());
        if !cars.is_empty() {
            ui.add(egui::Label::new(RichText::new(cars.join(", ")).color(p.subtext)).wrap());
        }
    });
}

fn page(ui: &mut Ui, e: &Entry, library: &Library, p: &Palette, go: &mut Option<Go>) {
    let i = e.info;
    ui.spacing_mut().item_spacing.y = 8.0;
    ui.add(egui::Label::new(RichText::new(i.name).font(bold(28.0))).truncate());
    let what = if e.is_car() { "remotes and alarms of cars" } else { "remotes of gates, garages and things at home" };
    ui.label(RichText::new(format!("{}, {what}", i.make)).color(p.subtext));
    if !i.aliases.is_empty() {
        ui.add(egui::Label::new(RichText::new(format!("Also called {}", i.aliases.join(", "))).color(p.subtext)).wrap());
    }
    ui.add_space(10.0);

    section(ui, "How it sends");
    let carrier = match i.rf {
        RfModulation::AM => "On-off keying (AM)",
        RfModulation::FM => "2-FSK (FM)",
        RfModulation::Both => "On-off keying (AM) or 2-FSK (FM)",
        RfModulation::Unknown => "Not known",
    };
    let pulses = if e.te_long > e.te_short { format!("{} and {} µs", e.te_short, e.te_long) } else { format!("{} µs", e.te_short) };
    let sends = match (e.sends, is_from_rtl_433(i.decoder)) {
        (true, _) => "Reads its frames, and makes them again",
        (false, true) => "Reads its frames (the decoder is rtl_433's)",
        (false, false) => "Reads its frames",
    };
    facts(ui, p, "protocol", &[
        ("Frequency", frequencies(&e.frequencies)),
        ("Signal", carrier.to_string()),
        ("Line code", coding(&i.encoding.to_string()).to_string()),
        ("Pulses", pulses),
        ("Frame", format!("{} bits at least", e.bits)),
        ("Code", i.encryption.to_string()),
        ("Checksum", if e.check { "KAT checks it" } else { "None that KAT knows" }.to_string()),
        ("KAT", sends.to_string()),
    ]);

    if let Some(word) = layout::of(i.name) {
        section(ui, "Its frame");
        frame(ui, word, e.bits, p);
    }

    if !e.buttons.is_empty() {
        section(ui, "Its buttons");
        ui.horizontal_wrapped(|ui| {
            for (code, name) in &e.buttons {
                egui::Frame::new().fill(p.mantle).corner_radius(8.0).inner_margin(Margin::symmetric(10, 5)).show(ui, |ui| {
                    ui.label(RichText::new(*name).font(bold(14.0)));
                    ui.label(RichText::new(format!("{code:X}")).font(mono(13.0)).color(p.subtext));
                });
            }
        });
    }

    section(ui, "Remotes heard that use it");
    let mut any = false;
    for r in &library.remotes {
        if protocol_info(&r.protocol).map(|o| o.name) != Some(i.name) {
            continue;
        }
        any = true;
        if remote_row(ui, r, p) {
            *go = Some(Go::Remote(r.key()));
        }
    }
    if !any {
        ui.label(RichText::new("None yet. Those in the recordings you open are listed here.").color(p.subtext));
    }

    let known = if e.is_car() { weaknesses(i.make) } else { Vec::new() };
    if !known.is_empty() {
        section(ui, "Weaknesses published of cars of this make");
        for (v, cars) in &known {
            weakness(ui, p, v, cars);
        }
        ui.add(egui::Label::new(RichText::new("The year and the model decide whether a car is one of them, not the protocol. Enter them with a remote, and its own are shown there.").color(p.subtext)).wrap());
    }
    ui.add_space(16.0);
}

/// A remote that was heard, in a line; whether it was clicked.
pub fn remote_row(ui: &mut Ui, r: &Remote, p: &Palette) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width().min(560.0), 36.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, format!("Show the remote {}", r.title())));
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 9.0, if response.hovered() { p.surface0 } else { p.mantle });
    let many = if r.presses == 1 { "1 press".to_string() } else { format!("{} presses", r.presses) };
    let end = painter.text(rect.right_center() - egui::vec2(12.0, 0.0), Align2::RIGHT_CENTER, many, body(13.0), p.subtext).left();
    let name = Rect::from_min_max(rect.min, Pos2::new(end - 8.0, rect.bottom()));
    painter.with_clip_rect(name).text(rect.left_center() + egui::vec2(12.0, 0.0), Align2::LEFT_CENTER, r.title(), bold(14.0), p.text);
    response.clicked()
}

/// What stands where in the data word, drawn, and what there is to say of each field.
/// `bits`: how many the whole frame has at least.
fn frame(ui: &mut Ui, word: &Word, bits: usize, p: &Palette) {
    let color = |k: Kind| match k {
        Kind::Serial => p.blue,
        Kind::Button => p.yellow,
        Kind::Counter => p.teal,
        Kind::Check => p.green,
        Kind::Code => p.mauve,
        Kind::Fixed => p.surface2,
    };
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().min(860.0), 58.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let x = |bit: usize| rect.left() + bit as f32 / word.bits as f32 * rect.width();
    let bar = rect.with_max_y(rect.top() + 36.0);
    painter.rect_filled(bar, 6.0, p.mantle);
    for f in &word.fields {
        let Some((first, last)) = f.place(word.bits) else { continue };
        let r = Rect::from_x_y_ranges(x(first)..=x(last + 1), bar.y_range()).shrink2(egui::vec2(0.75, 0.0));
        crate::lanes::cell(&painter, p, r, color(f.kind), &f.name, bold(13.0));
        painter.text(Pos2::new(r.left() + 1.0, rect.bottom()), Align2::LEFT_BOTTOM, (first + 1).to_string(), mono(11.0), p.subtext);
        let about = if f.note.is_empty() { String::new() } else { format!("\n{}", f.note) };
        ui.interact(r, ui.scope_id().with(("field", first)), Sense::hover()).on_hover_text(format!("{}, bits {} to {}{about}", f.name, first + 1, last + 1));
    }
    let named = word.fields.iter().map(|f| f.width).sum::<usize>();
    let whole = if bits > word.bits { format!("The first {} of the {bits} bits KAT's decoder reads.", word.bits) } else { format!("The {} bits KAT's decoder reads.", word.bits) };
    let rest = if named < word.bits { " What stands between the named ones is not listed here." } else { "" };
    ui.add(egui::Label::new(RichText::new(whole + rest).color(p.subtext)).wrap());
    for f in word.fields.iter().filter(|f| !f.note.is_empty()) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&f.name).font(bold(13.0)));
            ui.add(egui::Label::new(RichText::new(&f.note).color(p.subtext)).wrap());
        });
    }
    if !word.note.is_empty() {
        ui.add(egui::Label::new(RichText::new(&word.note).color(p.subtext)).wrap());
    }
}

pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(title).font(bold(16.0)));
}

/// A button that is the name of a protocol; whether it was clicked, to read about it.
pub fn link(ui: &mut Ui, p: &Palette, name: &str) -> bool {
    if protocol_info(name).is_none() {
        ui.label(name);
        return false;
    }
    let button = Button::new(RichText::new(name).color(p.text).underline()).frame(false).truncate();
    let response = ui.add(button).accessible_name(format!("About the protocol {name}"));
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("What KAT knows of this protocol").clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequencies_in_words() {
        assert_eq!(frequencies(&[315_000_000, 433_920_000, 868_350_000]), "315, 433.92, 868.35 MHz");
        assert_eq!(frequencies(&[0]), "Any");
    }

    /// Those of one make, each once, with every car it was shown on.
    #[test]
    fn weaknesses_of_a_make() {
        let honda = weaknesses("Honda/Acura");
        assert_eq!(honda.iter().map(|(v, _)| v.cve).collect::<Vec<_>>(), ["CVE-2022-27254", "CVE-2022-37418", "CVE-2019-20626"]);
        assert!(honda[1].1.contains(&"Honda Vezel 2016 to 2022".to_string()) && honda[2].1.contains(&"Acura TSX 2009".to_string()));
        assert_eq!(weaknesses("mazda").len(), 1);
        assert!(weaknesses("CAME").is_empty());
    }

    #[test]
    fn a_protocol_is_found_by_any_of_its_names() {
        let mut shelf = Shelf { all: catalogue(), ..Shelf::default() };
        shelf.choose("KeeLoq (DoorHan)");
        assert_eq!(shelf.chosen.as_deref(), Some("KeeLoq"));
        shelf.choose("no such thing");
        assert_eq!(shelf.chosen.as_deref(), Some("KeeLoq"));
        shelf.find = "mazda".into();
        assert!(shelf.shown().len() >= 4);
        shelf.kind = 2;
        assert!(shelf.shown().is_empty());
    }
}
