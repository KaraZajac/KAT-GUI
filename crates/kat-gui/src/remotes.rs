//! The Remotes screen: every remote that was heard, with all its presses from all recordings: which button and which
//! counter, the frames lined up under each other, and how it sends.

use crate::codes::Codes;
use crate::keep;
use crate::library::{self, At, Library, Press, Remote};
use crate::protocols;
use crate::theme::{self, body, bold, card, choice, facts, mono, mono_bold, tag, Palette};
use crate::time::{length, seconds};
use crate::wave;
use eframe::egui::{self, Align2, Button, CentralPanel, Key, Margin, Panel, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, WidgetInfo};
use std::path::PathBuf;

/// The panels beside the presses; below this width of the window they are narrower.
const NARROW: f32 = 1_200.0;
const ENTRY: f32 = 58.0;
/// A list longer than this can be searched.
const FEW: usize = 8;
/// With less room than this the name has a line of its own.
const TITLE: f32 = 620.0;
/// The presses by button: the names, a row for each button, and the cells in it.
const NAMES: f32 = 116.0;
const STEP: f32 = 30.0;
const CELL: f32 = 24.0;
const WIDEST: f32 = 110.0;
/// More buttons than this share the last row.
const BUTTONS: usize = 8;
/// The frames: the line of headings, a row, and the columns before the bytes.
const HEAD: f32 = 26.0;
const ROW: f32 = 32.0;
const COLUMNS: [(&str, f32); 3] = [("Press", 56.0), ("Button", 128.0), ("Counter", 76.0)];

/// What a button of the screen leads to.
#[derive(Debug, Clone, PartialEq)]
pub enum Go {
    /// See press `n` of a recording in Capture, or change it in Edit.
    Press { id: String, path: PathBuf, n: usize, edit: bool },
    /// Write a report on a remote of the list.
    Report(usize),
    /// Read about this protocol.
    Protocol(String),
    /// Choose recordings to import, or a folder of them.
    Import { folder: bool },
    /// Forget what is kept of a remote of the list.
    Forget(usize),
    /// Make a new remote.
    Make,
}

/// What is chosen, and how it is shown.
#[derive(Default)]
pub struct Desk {
    /// The remote, by its key, and the press, by its recording and its place in it.
    remote: Option<String>,
    press: Option<(String, usize)>,
    as_bits: bool,
    find: String,
    /// Bring the chosen press into view, and the chosen remote.
    reveal: bool,
    reveal_remote: bool,
    rows: Option<Rows>,
}

impl Desk {
    /// Show this remote, and this press of it.
    pub fn choose(&mut self, remote: String, press: Option<(String, usize)>) {
        self.remote = Some(remote);
        self.press = press;
        (self.reveal, self.reveal_remote) = (true, true);
    }
}

/// The presses of the remote on screen, put in order.
struct Rows {
    /// The remote and the state of the library they were made from.
    of: (String, u64),
    order: Vec<At>,
    /// The buttons in the order they were first pressed, and which each press is of.
    buttons: Vec<String>,
    button: Vec<usize>,
    /// The press before each that its bits can be compared with.
    before: Vec<Option<usize>>,
    /// Bytes in the longest frame, and the bits of its last one.
    bytes: usize,
    last: usize,
    as_sent: bool,
}

impl Rows {
    fn new(of: (String, u64), remote: &Remote) -> Self {
        let order = remote.order();
        let presses: Vec<&Press> = order.iter().filter_map(|at| remote.get(*at)).collect();
        let mut buttons: Vec<String> = Vec::new();
        for p in &presses {
            if !buttons.contains(&p.button) {
                buttons.push(p.button.clone());
            }
        }
        if buttons.len() > BUTTONS {
            buttons.truncate(BUTTONS - 1);
            buttons.push("Others".into());
        }
        let button = presses.iter().map(|p| buttons.iter().position(|b| *b == p.button).unwrap_or(buttons.len() - 1)).collect();
        let before = presses.iter().enumerate().map(|(i, p)| (0..i).rev().take(40).find(|&k| presses[k].is_like(p))).collect();
        let bits = presses.iter().map(|p| p.bits).max().unwrap_or(0);
        // Of a shorter frame the last byte can be the one with fewer bits.
        let last = presses.iter().map(|p| p.bits % 8).max().unwrap_or(0);
        Self { of, buttons, button, before, bytes: bits.div_ceil(8), last, as_sent: !presses.is_empty() && presses.iter().all(|p| p.as_sent), order }
    }
}

pub fn show(ui: &mut Ui, library: &mut Library, desk: &mut Desk, codes: &Codes, p: &Palette) -> Option<Go> {
    let mut go = None;
    // Enter ends the typing of a name, and only that.
    let typing = ui.memory(|m| m.focused().is_some());
    let small = ui.available_width() < NARROW;
    let panel = egui::Frame::new().fill(p.mantle);
    Panel::left("remotes-list").exact_size(if small { 214.0 } else { 260.0 }).resizable(false).frame(panel.inner_margin(Margin::symmetric(12, 14))).show(ui, |ui| list(ui, library, desk, p, &mut go));
    let chosen = desk.remote.as_ref().and_then(|key| library.remotes.iter().position(|r| r.key() == *key));
    let Some(i) = chosen.or((!library.remotes.is_empty()).then_some(0)) else {
        CentralPanel::default().frame(egui::Frame::new().fill(p.base)).show(ui, |ui| empty(ui, library, p, &mut go));
        return go;
    };
    let key = library.remotes[i].key();
    if desk.remote.as_ref() != Some(&key) {
        (desk.remote, desk.press) = (Some(key.clone()), None);
    }
    Panel::right("remotes-side").exact_size(if small { 250.0 } else { 292.0 }).resizable(false).frame(panel.inner_margin(Margin::same(16))).show(ui, |ui| side(ui, library, i, codes, p));
    let rows = match desk.rows.take() {
        Some(r) if r.of.0 == key && r.of.1 == library.version => r,
        _ => Rows::new((key, library.version), &library.remotes[i]),
    };
    CentralPanel::default().frame(egui::Frame::new().fill(p.base).inner_margin(Margin { left: 20, right: 20, top: 12, bottom: 16 })).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 12.0;
        let remote = &library.remotes[i];
        let at = |(id, n): &(String, usize)| {
            let source = remote.sources.iter().position(|s| s.id == *id)?;
            let press = remote.sources[source].presses.iter().position(|p| p.n == *n)?;
            // One that another recording has too can be listed as that one's.
            let same = |at: &At| remote.get(*at).is_some_and(|p| (&p.button, &p.frame) == (&remote.sources[source].presses[press].button, &remote.sources[source].presses[press].frame));
            rows.order.iter().position(|at| *at == At { source, press }).or_else(|| rows.order.iter().position(same))
        };
        let before = desk.press.as_ref().and_then(at);
        let mut press = before.unwrap_or(0);
        let open = header(ui, library, &rows, press, i, p, &mut go);
        let remote = &library.remotes[i];
        let ladder_high = 32.0 + 28.0 + rows.buttons.len() as f32 * STEP + 20.0;
        let rest = ui.available_height() - ladder_high - 12.0;
        let mut twice = !typing && keys(ui, &mut press, rows.order.len());
        // What is chosen in one of the two is brought into view in the other.
        let mut reveal = std::mem::take(&mut desk.reveal) || before.is_some_and(|b| b != press);
        let mut both = |ui: &mut Ui, high: f32| {
            let old = press;
            card(ui, p, ladder_high, |ui| twice |= ladder(ui, remote, &rows, &mut press, reveal, p));
            reveal |= press != old;
            let old = press;
            card(ui, p, high, |ui| twice |= frames(ui, remote, &rows, &mut press, &mut desk.as_bits, reveal, p));
            desk.reveal = press != old;
        };
        if rest >= 200.0 {
            both(ui, rest);
        } else {
            ScrollArea::vertical().id_salt("cards").auto_shrink([false, false]).show(ui, |ui| both(ui, 300.0));
        }
        let chosen = rows.order.get(press).and_then(|at| Some((&remote.sources[at.source], remote.get(*at)?.n)));
        desk.press = chosen.map(|(s, n)| (s.id.clone(), n));
        if let Some((s, n)) = chosen.filter(|_| open.is_some() || twice) {
            go = Some(Go::Press { id: s.id.clone(), path: s.path.clone(), n, edit: open == Some(true) });
        }
    });
    desk.rows = Some(rows);
    go
}

/// The arrow keys go from press to press. Whether Enter was pressed on one.
fn keys(ui: &Ui, press: &mut usize, presses: usize) -> bool {
    if presses == 0 {
        return false;
    }
    let (back, on, enter) = ui.input(|i| {
        let any = |keys: [Key; 2]| keys.iter().any(|k| i.key_pressed(*k));
        (any([Key::ArrowLeft, Key::ArrowUp]), any([Key::ArrowRight, Key::ArrowDown]), i.key_pressed(Key::Enter))
    });
    if back {
        *press = press.saturating_sub(1);
    }
    if on {
        *press = (*press + 1).min(presses - 1);
    }
    enter
}

fn empty(ui: &mut Ui, library: &Library, p: &Palette, go: &mut Option<Go>) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.34);
        let words = if library.is_busy() { "Reading" } else { "No remote was heard yet" };
        ui.label(RichText::new(words).font(bold(26.0)));
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new("The remotes in the recordings you open are listed here, and those the radio hears.").color(p.subtext)).wrap());
        ui.add_space(14.0);
        if library.importing().is_none() && theme::primary(ui, p, "Import recordings").clicked() {
            *go = Some(Go::Import { folder: false });
        }
        make(ui, go);
    });
}

fn list(ui: &mut Ui, library: &mut Library, desk: &mut Desk, p: &Palette, go: &mut Option<Go>) {
    egui::Frame::new().inner_margin(Margin { left: 10, right: 10, top: 0, bottom: 2 }).show(ui, |ui| ui.label(RichText::new("Remotes heard").font(bold(14.0))));
    if library.remotes.len() > FEW {
        let find = TextEdit::singleline(&mut desk.find).hint_text(RichText::new("Find").color(p.subtext)).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 6));
        ui.add(find).widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, "Find a remote"));
    } else {
        desk.find.clear();
    }
    let shown: Vec<usize> = (0..library.remotes.len()).filter(|&i| library.remotes[i].has(&desk.find)).collect();
    let below = 2.0 * (38.0 + 8.0) + if library.importing().is_some() { 38.0 } else { 0.0 };
    let chosen = desk.remote.clone();
    let mut picked = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let room = (ui.available_height() - below).max(ENTRY);
        let mut area = ScrollArea::vertical().id_salt("remotes").max_height(room).auto_shrink([false, false]);
        if std::mem::take(&mut desk.reveal_remote) {
            if let Some(k) = shown.iter().position(|&i| Some(library.remotes[i].key()) == chosen) {
                area = area.vertical_scroll_offset(((k as f32 + 0.5) * (ENTRY + 2.0) - room / 2.0).max(0.0));
            }
        }
        area.show_rows(ui, ENTRY, shown.len(), |ui, range| {
            for &i in &shown[range] {
                let r = &library.remotes[i];
                let on = chosen.as_ref().map_or(i == 0, |k| *k == r.key());
                if entry(ui, r, on, p) {
                    picked = Some(r.key());
                }
            }
        });
    });
    if picked.is_some() {
        (desk.remote, desk.press, desk.reveal) = (picked, None, true);
    }
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
        let size = egui::vec2(ui.available_width(), 38.0);
        ui.allocate_ui_with_layout(size, egui::Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| make(ui, go));
        ui.allocate_ui_with_layout(size, egui::Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| {
            if library.importing().is_some() {
                ui.disable();
            }
            egui::containers::menu::MenuButton::new("Import recordings").ui(ui, |ui| {
                if ui.button("Choose files").clicked() {
                    *go = Some(Go::Import { folder: false });
                }
                if ui.button("Choose a folder").on_hover_text("Every recording in it, and in the folders within it").clicked() {
                    *go = Some(Go::Import { folder: true });
                }
            });
        });
        if let Some((done, total)) = library.importing() {
            ui.horizontal(|ui| {
                let words = if total == 0 { "Looking for recordings".to_string() } else { format!("Read {done} of {total}") };
                ui.label(RichText::new(words).color(p.subtext));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Stop").on_hover_text("Keep what was read so far").clicked() {
                        library.stop_import();
                    }
                });
            });
        }
    });
}

/// The button that makes a new one.
fn make(ui: &mut Ui, go: &mut Option<Go>) {
    if ui.button("New remote").on_hover_text("Make a remote for a gate or a garage door of yours, to be taught to its receiver").clicked() {
        *go = Some(Go::Make);
    }
}

/// One remote of the list; whether it was clicked.
fn entry(ui: &mut Ui, r: &Remote, on: bool, p: &Palette) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ENTRY), Sense::click());
    let many = if r.presses == 1 { "1 press".to_string() } else { format!("{} presses", r.presses) };
    response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, format!("{}, {}", r.title(), r.protocol)));
    let painter = ui.painter_at(rect);
    if on || response.hovered() {
        painter.rect_filled(rect, 10.0, if on { p.surface0 } else { theme::mix(p.surface0, p.mantle, 0.5) });
    }
    let inner = rect.shrink2(egui::vec2(10.0, 0.0));
    let font = if r.name.trim().is_empty() { mono_bold(14.0) } else { bold(15.0) };
    painter.with_clip_rect(inner).text(inner.left_center() + egui::vec2(0.0, -10.0), Align2::LEFT_CENTER, r.title(), font, p.text);
    let end = painter.text(inner.right_center() + egui::vec2(0.0, 12.0), Align2::RIGHT_CENTER, many, body(13.0), p.subtext);
    painter.with_clip_rect(Rect::from_min_max(inner.min, Pos2::new(end.left() - 8.0, inner.bottom()))).text(inner.left_center() + egui::vec2(0.0, 12.0), Align2::LEFT_CENTER, &r.protocol, body(13.0), p.subtext);
    let more = r.sources.iter().map(|s| s.name.as_str()).take(6).collect::<Vec<_>>().join("\n");
    let clicked = response.clicked();
    response.on_hover_text(if r.sources.len() > 6 { format!("{more}\nand {} more", r.sources.len() - 6) } else { more });
    clicked
}

/// Its name, what it is, and what can be done with it. Whether the chosen press is to be seen, or (true) changed.
fn header(ui: &mut Ui, library: &mut Library, rows: &Rows, press: usize, i: usize, p: &Palette, go: &mut Option<Go>) -> Option<bool> {
    let mut open = None;
    let r = &library.remotes[i];
    let kept = library.is_kept(&r.key());
    let source = rows.order.get(press).map(|at| &r.sources[at.source]);
    let (mut name, mut keep, mut forget, mut report, mut read_about) = (r.name.clone(), false, false, false, false);
    let mut buttons = |ui: &mut Ui| {
        report |= theme::primary(ui, p, "Create report").on_hover_text("A page with pictures that any browser shows and prints: everything on this screen").clicked();
        let waveform = ui.add_enabled(source.is_some(), Button::new("Waveform"));
        if waveform.on_hover_text("See the pulses of the chosen press").clicked() {
            open = Some(false);
        }
        if ui.add_enabled(source.is_some(), Button::new("Edit and send")).on_hover_text("Change the bits of the chosen press, or send this remote's codes").clicked() {
            open = Some(true);
        }
        if kept {
            ui.menu_button("Forget", |ui| {
                ui.label("Its name, notes and presses are deleted here.\nThe recordings stay as they are.");
                forget = ui.button("Forget it").clicked();
            });
        } else {
            keep = ui.button("Keep").on_hover_text("List it from now on, also when its recording is closed. A name or a note keeps it too.").clicked();
        }
    };
    let mut rename = |ui: &mut Ui| {
        let hint = RichText::new("Name this remote").font(bold(28.0)).color(p.surface2);
        let edit = ui.add(TextEdit::singleline(&mut name).font(bold(28.0)).hint_text(hint).desired_width(f32::INFINITY).frame(egui::Frame::NONE));
        edit.widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, "Name this remote"));
        edit.changed()
    };
    let small = ui.available_width() < TITLE;
    let renamed = if small {
        rename(ui)
    } else {
        let line = ui.horizontal(|ui| {
            ui.set_min_height(42.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                buttons(ui);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| rename(ui)).inner
            })
            .inner
        });
        line.inner
    };
    ui.horizontal(|ui| {
        read_about = protocols::link(ui, p, &r.protocol);
        if let Some(number) = &r.number {
            tag(ui, p, number, p.blue);
        }
        let from = r.sources.iter().filter(|s| !s.presses.is_empty()).count();
        let words = match r.sources.first() {
            Some(s) if from == 1 => format!("in {}", s.name),
            _ => format!("in {from} recordings"),
        };
        ui.add(egui::Label::new(RichText::new(words).color(p.subtext)).truncate());
    });
    if small {
        ui.horizontal(|ui| buttons(ui));
    }
    if report {
        *go = Some(Go::Report(i));
    }
    if read_about {
        *go = Some(Go::Protocol(r.protocol.clone()));
    }
    if renamed || keep {
        library.edit(i, |r| r.name = name);
    }
    if forget {
        *go = Some(Go::Forget(i));
    }
    open
}

/// Whether these buttons are only numbered: B1, B2.
pub fn is_numbered(all: &[&crate::tx::Button]) -> bool {
    all.iter().all(|b| b.label.strip_prefix('B').is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())))
}

/// Where a press is from, in words.
fn from(remote: &Remote, at: At) -> String {
    let (Some(s), Some(press)) = (remote.sources.get(at.source), remote.get(at)) else { return String::new() };
    let check = match (press.check, press.checked()) {
        (Some(_), c) => format!("\nIts check {c}"),
        (None, c) if !c.is_empty() => format!("\nNo checksum: {c}"),
        _ => String::new(),
    };
    format!("{} at {}{check}", s.name, seconds(press.at_us as f64))
}

/// A row for each button and a column for each press. Whether one was double-clicked.
fn ladder(ui: &mut Ui, remote: &Remote, rows: &Rows, chosen: &mut usize, reveal: bool, p: &Palette) -> bool {
    ui.label(RichText::new("Every press, by button and counter").font(bold(14.0)));
    let high = rows.buttons.len() as f32 * STEP;
    let mut twice = false;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (names, _) = ui.allocate_exact_size(egui::vec2(NAMES, high + 18.0), Sense::hover());
        let painter = ui.painter_at(names.with_max_x(names.right() - 8.0));
        for (k, name) in rows.buttons.iter().enumerate() {
            painter.text(names.left_top() + egui::vec2(0.0, k as f32 * STEP + CELL / 2.0), Align2::LEFT_CENTER, name, body(14.0), p.text);
        }
        painter.text(names.left_bottom() - egui::vec2(0.0, 8.0), Align2::LEFT_CENTER, "Counter", body(12.0), p.subtext);
        let n = rows.order.len();
        let step = (ui.available_width() / n.max(1) as f32).clamp(14.0, WIDEST);
        ScrollArea::horizontal().id_salt("ladder").auto_shrink([false, true]).show_viewport(ui, |ui, view| {
            let (rect, response) = ui.allocate_exact_size(egui::vec2(step * n as f32, high + 18.0), Sense::click());
            response.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, "Every press, by button and counter"));
            let painter = ui.painter();
            let gap = if step > 26.0 { 6.0 } else { 3.0 };
            let column = |i: usize| Rect::from_min_size(Pos2::new(rect.left() + i as f32 * step, rect.top()), egui::vec2(step - gap, high));
            // As many counters as there is room for.
            let every = (38.0 / step).ceil().max(1.0) as usize;
            for i in ((view.left() / step).max(0.0) as usize)..((view.right() / step).ceil() as usize).min(n) {
                let c = column(i);
                for k in 0..rows.buttons.len() {
                    let cell = Rect::from_min_size(c.left_top() + egui::vec2(0.0, k as f32 * STEP), egui::vec2(c.width(), CELL));
                    let on = rows.button[i] == k;
                    painter.rect_filled(cell, 6.0, if on { theme::of_button(p, &rows.buttons[k], k) } else { p.base });
                    if on && i == *chosen {
                        painter.rect_stroke(cell, 6.0, Stroke::new(2.0, p.text), StrokeKind::Inside);
                    }
                }
                let Some(press) = remote.get(rows.order[i]).filter(|_| i % every == 0) else { continue };
                let color = if i == *chosen { p.text } else { p.subtext };
                let galley = painter.layout_no_wrap(library::counter(press.counter), mono(12.0), color);
                let left = (c.center().x - galley.size().x / 2.0).clamp(rect.left(), (rect.right() - galley.size().x).max(rect.left()));
                painter.galley(Pos2::new(left, rect.bottom() - 8.0 - galley.size().y / 2.0), galley, color);
            }
            if reveal {
                ui.scroll_to_rect(column(*chosen).expand2(egui::vec2(step, 0.0)), None);
            }
            let under = |at: Pos2| (((at.x - rect.left()) / step).max(0.0) as usize).min(n.saturating_sub(1));
            if let Some(at) = response.interact_pointer_pos().filter(|_| response.clicked()) {
                *chosen = under(at);
                twice = response.double_clicked();
            }
            if let Some((i, press)) = response.hover_pos().map(under).and_then(|i| Some((i, remote.get(*rows.order.get(i)?)?))) {
                let counter = press.counter.map_or(String::new(), |_| format!(", counter {}", library::counter(press.counter)));
                response.on_hover_text_at_pointer(format!("Press {}: {}{counter}\n{}", i + 1, press.button, from(remote, rows.order[i])));
            }
        });
    });
    twice
}

/// The frames under each other, byte by byte. Whether one was double-clicked.
fn frames(ui: &mut Ui, remote: &Remote, rows: &Rows, chosen: &mut usize, as_bits: &mut bool, reveal: bool, p: &Palette) -> bool {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(k) = choice(ui, p, &["Hex".to_string(), "Bits".to_string()], usize::from(*as_bits)) {
                *as_bits = k == 1;
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let title = if rows.as_sent { "Frames as sent, lined up" } else { "Frames lined up" };
                ui.add(egui::Label::new(RichText::new(format!("{title}; marked bytes changed since the press before")).font(bold(14.0))).truncate());
            });
        });
    });
    let n = rows.order.len();
    let before: f32 = COLUMNS.iter().map(|c| c.1).sum();
    let wide = ((ui.available_width() - before) / rows.bytes.max(1) as f32).clamp(if *as_bits { 76.0 } else { 36.0 }, if *as_bits { 104.0 } else { 64.0 });
    // A byte of fewer than eight bits shows them, which takes more room than two digits.
    let more = if *as_bits { 0.0 } else { (rows.last as f32 * 8.6 + 12.0 - wide).max(0.0) };
    let wide = if more > 0.0 { ((ui.available_width() - before - more) / rows.bytes.max(1) as f32).clamp(36.0, wide) } else { wide };
    let room = |bits: usize| wide + if bits < 8 { more } else { 0.0 };
    let mut twice = false;
    let area = ScrollArea::both().id_salt("frames").auto_shrink([false, false]);
    area.show_viewport(ui, |ui, view| {
        let size = egui::vec2((before + wide * rows.bytes as f32 + more).max(view.width()), HEAD + n as f32 * ROW);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        // What is on screen: the headings stay above the rows, and the first columns beside the bytes.
        let seen = view.translate(rect.min.to_vec2()).intersect(rect);
        let line = |i: usize| Rect::from_min_size(Pos2::new(seen.left(), rect.top() + HEAD + i as f32 * ROW), egui::vec2(seen.width(), ROW));
        let below = Rect::from_min_max(seen.min + egui::vec2(0.0, HEAD), seen.max);
        let right_of = Rect::from_min_max(seen.min + egui::vec2(before, 0.0), seen.max);
        let x = |k: usize| rect.left() + before + k as f32 * wide;
        let painter = ui.painter().with_clip_rect(below.intersect(ui.clip_rect()));
        let bytes = painter.with_clip_rect(below.intersect(right_of).intersect(ui.clip_rect()));
        for i in ((view.top() / ROW).max(0.0) as usize)..(((view.bottom() - HEAD) / ROW).ceil().max(0.0) as usize).min(n) {
            let (at, r) = (rows.order[i], line(i));
            let Some(press) = remote.get(at) else { continue };
            let response = ui.interact(r.intersect(below), ui.scope_id().with(("frame", i)), Sense::click());
            let all = |as_bits: bool| (0..press.bits.div_ceil(8)).filter_map(|k| press.byte(k)).map(|(v, b)| library::byte(v, b, as_bits)).collect::<Vec<_>>().join(" ");
            response.widget_info(|| WidgetInfo::selected(egui::Role::Row, true, i == *chosen, format!("{}, {}, {}, {}", i + 1, press.button, library::counter(press.counter), all(false))));
            let fill = if i == *chosen {
                p.surface0
            } else if response.hovered() {
                theme::mix(p.surface0, p.mantle, 0.5)
            } else {
                p.mantle
            };
            painter.rect_filled(r.shrink2(egui::vec2(0.0, 1.0)), 7.0, fill);
            if i > 0 && rows.order[i - 1].source != at.source {
                painter.hline(r.x_range(), r.top(), Stroke::new(1.0, p.surface1));
            }
            let mut left = r.left() + 10.0;
            for ((_, w), (text, font)) in COLUMNS.iter().zip([((i + 1).to_string(), mono(13.0)), (press.button.clone(), body(14.0)), (library::counter(press.counter), mono(13.0))]) {
                painter.with_clip_rect(Rect::from_x_y_ranges(left..=left + w - 14.0, r.y_range()).intersect(painter.clip_rect())).text(Pos2::new(left, r.center().y), Align2::LEFT_CENTER, text, font, p.text);
                left += w;
            }
            let other = rows.before[i].and_then(|k| remote.get(rows.order[k]));
            for k in 0..press.bits.div_ceil(8) {
                let cell = Rect::from_x_y_ranges(x(k)..=x(k) + room((press.bits - k * 8).min(8)), r.y_range()).shrink2(egui::vec2(2.0, 4.0));
                let Some((value, bits)) = press.byte(k).filter(|_| cell.right() > right_of.left() && cell.left() < seen.right()) else { continue };
                let changed = other.and_then(|o| o.byte(k)).map_or(0, |(v, _)| v ^ value);
                if changed != 0 {
                    bytes.rect_filled(cell, 6.0, theme::mix(p.peach, fill, 0.3));
                }
                let words = library::byte(value, bits, *as_bits);
                if !*as_bits || changed == 0 {
                    bytes.text(cell.center(), Align2::CENTER_CENTER, words, mono(if *as_bits { 12.0 } else { 14.0 }), p.text);
                    continue;
                }
                // The bits that did change stand out in the byte.
                let mut job = egui::text::LayoutJob::default();
                for (b, c) in words.chars().enumerate() {
                    let new = changed >> (7 - b) & 1 == 1;
                    job.append(&c.to_string(), 0.0, egui::TextFormat::simple(if new { mono_bold(12.0) } else { mono(12.0) }, if new { p.text } else { p.subtext }));
                }
                let galley = bytes.layout_job(job);
                bytes.galley(cell.center() - galley.size() / 2.0, galley, p.text);
            }
            if response.clicked() {
                *chosen = i;
                twice |= response.double_clicked();
            }
            response.context_menu(|ui| {
                for (words, as_bits) in [("Copy the frame in hex", false), ("Copy its bits", true)] {
                    if ui.button(words).clicked() {
                        ui.ctx().copy_text(all(as_bits));
                        ui.close();
                    }
                }
            });
            response.on_hover_text(format!("{}\nClick with the right button to copy it", from(remote, at)));
        }
        let head = Rect::from_min_max(seen.min, Pos2::new(seen.right(), seen.top() + HEAD));
        let painter = ui.painter().with_clip_rect(head.expand(1.0).intersect(ui.clip_rect()));
        painter.rect_filled(head, 0.0, p.mantle);
        painter.hline(head.x_range(), head.bottom() - 1.0, Stroke::new(1.0, p.surface0));
        let mut left = head.left() + 10.0;
        for (name, w) in COLUMNS {
            painter.text(Pos2::new(left, head.center().y), Align2::LEFT_CENTER, name, body(13.0), p.subtext);
            left += w;
        }
        let painter = painter.with_clip_rect(head.intersect(right_of).intersect(ui.clip_rect()));
        for k in 0..rows.bytes {
            let wide = if k + 1 == rows.bytes && rows.last > 0 { wide + more } else { wide };
            painter.text(Pos2::new(x(k) + wide / 2.0, head.center().y), Align2::CENTER_CENTER, (k + 1).to_string(), mono(12.0), p.subtext);
        }
        if reveal {
            let r = line(*chosen);
            ui.scroll_to_rect(Rect::from_min_max(r.min - egui::vec2(0.0, HEAD), r.max), None);
        }
    });
    twice
}

/// How it sends, one of its bursts, and what the user says of it.
fn side(ui: &mut Ui, library: &mut Library, i: usize, codes: &Codes, p: &Palette) {
    ScrollArea::vertical().id_salt("about-a-remote").auto_shrink([false, false]).show(ui, |ui| about(ui, library, i, codes, p));
}

fn about(ui: &mut Ui, library: &mut Library, i: usize, codes: &Codes, p: &Palette) {
    let r = &library.remotes[i];
    let h = &r.how;
    ui.label(RichText::new("How it sends").font(bold(14.0)));
    let mut lines = vec![("Frequency", format!("{:.3} MHz", f64::from(h.frequency_hz) / 1e6))];
    lines.extend([("Signal", h.signal.clone()), ("Coding", h.coding.clone()), ("Pulses", library::pulses(h)), ("Frame", library::frame(h))].into_iter().filter(|(_, v)| !v.is_empty()));
    // Its counter is further on than any press of it says.
    if let Some(c) = codes.last(&r.key()).filter(|c| !c.chosen) {
        let counter = c.signal().counter.map_or(String::new(), |n| format!("counter {n:04X}, "));
        lines.push(("Sent here", format!("{counter}{}", c.at.format("%-d %b %Y at %H:%M"))));
    }
    facts(ui, p, "how", &lines);
    if !h.burst.is_empty() {
        ui.add_space(8.0);
        let us: f64 = h.burst.iter().map(|d| f64::from(d.unsigned_abs())).sum();
        ui.label(RichText::new(format!("One burst, {}", length(us))).font(bold(14.0)));
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 66.0), Sense::hover());
        ui.painter().rect_filled(rect, 10.0, p.base);
        wave::outline(ui.painter(), &h.burst, rect.shrink2(egui::vec2(8.0, 14.0)), p.mauve);
    }
    ui.add_space(8.0);
    ui.label(RichText::new("Car").font(bold(14.0)));
    // What the name of one of its recordings says, as the library names its files, while nothing has been said.
    let named = r.car.is_empty().then(|| r.sources.iter().find_map(|s| s.path.file_name()?.to_str().and_then(crate::cars::of_file))).flatten();
    let (mut car, key) = (r.car.clone(), r.key());
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        if keep::car(ui, p, &mut car, &key) {
            library.edit(i, |r| r.car = car.clone());
        }
    });
    if let Some((year, make, model)) = named.filter(|_| car.is_empty()) {
        let year = year.map_or(String::new(), |y| y.to_string());
        let title = [year.as_str(), &make, &model].iter().filter(|w| !w.is_empty()).copied().collect::<Vec<_>>().join(" ");
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("Its recording's name says: {title}.")).color(p.subtext));
            if ui.button("Take it").on_hover_text("Fill in the car from the name of its recording").clicked() {
                let car = library::Car { year, make, model, region: String::new() };
                library.edit(i, |r| r.car = car);
            }
        });
    }
    match car.weaknesses() {
        None => {
            ui.add(egui::Label::new(RichText::new("Enter year, make and model, and the weaknesses that were published of it are listed here.").color(p.subtext)).wrap());
        }
        Some(found) if found.is_empty() => {
            ui.add(egui::Label::new(RichText::new("KAT knows of no published weakness of this car.").color(p.subtext)).wrap());
        }
        Some(found) => found.into_iter().for_each(|v| protocols::weakness(ui, p, v, &[])),
    }
    ui.add_space(8.0);
    let title = ui.label(RichText::new("Notes").font(bold(14.0)));
    let mut note = library.remotes[i].note.clone();
    let size = egui::vec2(ui.available_width(), ui.available_height().max(110.0));
    let edit = TextEdit::multiline(&mut note).hint_text(RichText::new("Whose key is it? What did you try?").color(p.subtext)).margin(Margin::same(10));
    if ui.add_sized(size, edit).labelled_by(title.id).changed() {
        library.edit(i, |r| r.note = note);
    }
}
