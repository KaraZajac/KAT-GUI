//! The Session screen: a whole recording laid out in time, with its spectrum, bursts, remotes and
//! notes in lanes, a range to measure, and every press in a list.

use crate::doc::{Doc, Spectrum};
use crate::lanes::{self, cell, NAMES, RULER};
use crate::notes::Mark;
use crate::theme::{self, body as text, bold, facts, mono, mono_bold, warning, Flavour, Palette};
use crate::time::{length, seconds, ticks, View};
use crate::{capture, wave};
use eframe::egui::{self, Align2, Button, CentralPanel, CursorIcon, Margin, Panel, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui};
use kat_core::recording::{IqInfo, IqSettings, Kind, Recording};

const BURSTS: f32 = 42.0;
const REMOTE: f32 = 46.0;
const LEVEL: f32 = 52.0;
/// At most this many remotes get a lane of their own.
const REMOTES: usize = 4;
/// Room for the measurements and the list under the lanes.
const BELOW: f32 = 300.0;

/// Whether a press was double-clicked, to be seen in Capture.
pub fn show(ui: &mut Ui, doc: &mut Doc, p: &Palette, flavour: Flavour) -> bool {
    let mut closer = false;
    play(ui, doc);
    Panel::right("session-side")
        .exact_size(292.0)
        .resizable(false)
        .frame(egui::Frame::new().fill(p.mantle).inner_margin(Margin::same(16)))
        .show(ui, |ui| side(ui, doc, p));
    CentralPanel::default().frame(egui::Frame::new().fill(p.base)).show(ui, |ui| {
        if doc.rec.kind == Kind::Key {
            capture::saved_key(ui, doc, p);
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        tools(ui, doc, p);
        closer = lanes(ui, doc, p, flavour);
        egui::Frame::new().inner_margin(Margin { left: 16, right: 16, top: 14, bottom: 14 }).show(ui, |ui| {
            let height = ui.available_height();
            ui.columns(2, |c| {
                card(&mut c[0], p, height, |ui| measured(ui, doc, p));
                card(&mut c[1], p, height, |ui| events(ui, doc, p));
            });
        });
    });
    closer
}

/// Move the play position on while playing.
fn play(ui: &Ui, doc: &mut Doc) {
    if !doc.playing {
        return;
    }
    doc.head += f64::from(ui.input(|i| i.stable_dt).min(0.2)) * 1e6 * doc.speed;
    if doc.head >= doc.total() {
        doc.head = doc.total();
        doc.playing = false;
    }
    ui.ctx().request_repaint();
}

fn tools(ui: &mut Ui, doc: &mut Doc, p: &Palette) {
    egui::Frame::new().inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.horizontal_wrapped(|ui| {
            let label = if doc.playing { "Pause" } else { "Play" };
            if ui.add(Button::new(RichText::new(label).font(bold(14.0))).min_size(egui::vec2(72.0, 0.0))).clicked() {
                doc.playing = !doc.playing;
                if doc.playing && doc.head >= doc.total() {
                    doc.head = 0.0;
                }
            }
            let speed = if doc.speed < 1.0 { "0.5x".to_string() } else { format!("{:.0}x", doc.speed) };
            if ui.add(Button::new(speed).min_size(egui::vec2(44.0, 0.0))).on_hover_text("Playing speed").clicked() {
                doc.speed = if doc.speed >= 8.0 { 0.5 } else { doc.speed * 2.0 };
            }
            if ui.button("Add note here").clicked() {
                doc.notes.marks.push(Mark { at_us: doc.head as u64, text: String::new() });
                doc.mark = Some(doc.notes.marks.len() - 1);
                doc.touch();
            }
            if ui.button("Select all").clicked() {
                doc.range = (0.0, doc.total());
            }
            if let Some(i) = doc.mark.filter(|&i| i < doc.notes.marks.len()) {
                ui.separator();
                let edit = egui::TextEdit::singleline(&mut doc.notes.marks[i].text).hint_text(RichText::new("What happens here?").color(p.subtext)).desired_width(230.0);
                let response = ui.add(edit).accessible_name("Note");
                if response.changed() {
                    doc.touch();
                }
                let done = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Delete note").clicked() {
                    doc.notes.marks.remove(i);
                    doc.mark = None;
                    doc.touch();
                } else if done || ui.button("Done").clicked() {
                    doc.mark = None;
                }
            }
            lanes::at_the_end(ui, p, &format!("{} of {}", seconds(doc.head), seconds(doc.total())));
        });
    });
}

fn lanes(ui: &mut Ui, doc: &mut Doc, p: &Palette, flavour: Flavour) -> bool {
    let remotes = doc.rec.remotes();
    let shown = &remotes[..remotes.len().min(REMOTES)];
    let iq = matches!(doc.rec.kind, Kind::Iq(_));
    let level = if iq { LEVEL } else { 0.0 };
    let fixed = RULER + level + BURSTS * 2.0 + REMOTE * shown.len() as f32;
    let main = (ui.available_height() - BELOW - fixed).clamp(110.0, 420.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), fixed + main), Sense::hover());
    let body = Rect::from_min_max(Pos2::new(rect.left() + NAMES, rect.top()), rect.max);
    let view = View::all(doc.total());
    let mut top = rect.top() + RULER;
    let mut lane = |h: f32| {
        let r = Rect::from_min_max(Pos2::new(rect.left(), top), Pos2::new(rect.right(), top + h));
        top += h;
        r
    };
    let picture = lane(main);
    let loud = iq.then(|| lane(level));
    let bursts = lane(BURSTS);
    let rows: Vec<Rect> = shown.iter().map(|_| lane(REMOTE)).collect();
    let marks = lane(BURSTS);

    let response = ui.interact(body, ui.scope_id().with("range"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Text);
    if let (true, Some(from), Some(to)) = (response.dragged(), ui.input(|i| i.pointer.press_origin()), response.interact_pointer_pos()) {
        let at = |x: f32| view.time(x.clamp(body.left(), body.right()), body);
        doc.range = (at(from.x).min(at(to.x)), at(from.x).max(at(to.x)));
    } else if response.clicked() {
        if let Some(at) = response.interact_pointer_pos() {
            doc.head = view.time(at.x, body).clamp(0.0, doc.total());
        }
    }

    let painter = ui.painter_at(rect);
    let mut all = vec![picture, bursts, marks];
    all.extend(loud);
    all.extend(&rows);
    lanes::frame(&painter, p, &view, rect, &all);
    lanes::name(&painter, p, picture, if iq { "Spectrum" } else { "Carrier" }, if iq { "MHz" } else { "" });
    lanes::name(&painter, p, bursts, "Bursts", "");
    lanes::name(&painter, p, marks, "Notes", "");
    let draw = painter.with_clip_rect(body.intersect(ui.clip_rect()));
    let inside = |r: Rect| Rect::from_x_y_ranges(body.x_range(), r.y_range());
    if let Kind::Iq(info) = &doc.rec.clone().kind {
        let area = inside(picture).shrink2(egui::vec2(0.0, 1.0));
        frequencies(&painter, p, info, area);
        match doc.picture(ui.ctx(), flavour).map(|t| t.id()) {
            Some(id) => {
                draw.image(id, area, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), egui::Color32::WHITE);
            }
            None => {
                let words = if let Spectrum::Failed(e) = &doc.spectrum { e.clone() } else { "Working out the spectrum".into() };
                draw.text(area.center(), Align2::CENTER_CENTER, words, text(14.0), p.subtext);
            }
        }
    } else {
        wave::draw(&draw, &doc.rec, &view, inside(picture).shrink2(egui::vec2(0.0, main * 0.22)), p.mauve, 1.4);
    }
    if let Some(r) = loud {
        lanes::name(&painter, p, r, "Level", "dB");
        if let Spectrum::Ready(s) = &doc.spectrum {
            loudness(&draw, &painter, p, &s.level_db, inside(r).shrink2(egui::vec2(0.0, 5.0)));
        }
    }
    for b in &doc.rec.bursts {
        let (a, z) = (view.x(b.start_us as f64, body), view.x(b.end_us as f64, body));
        let r = Rect::from_x_y_ranges(a..=z.max(a + 5.0), bursts.top() + 11.0..=bursts.bottom() - 11.0);
        if b.frame.is_some() {
            draw.rect_filled(r, 2.0, p.mauve);
        } else {
            draw.rect(r, 2.0, p.base, Stroke::new(1.5, p.peach), StrokeKind::Inside);
        }
    }

    if let (Kind::Iq(info), Some(at)) = (&doc.rec.kind, response.hover_pos().filter(|at| picture.y_range().contains(at.y) && !response.dragged())) {
        let hz = frequency_at(info, inside(picture), at.y);
        lanes::pointed(&draw, p, at + egui::vec2(12.0, 12.0), body, format!("{:.3} MHz at {}", hz / 1e6, seconds(view.time(at.x, body))));
    }

    // The range, then what can be clicked on top of it.
    let (a, z) = (view.x(doc.range.0, body), view.x(doc.range.1, body));
    let whole = doc.range.0 <= 0.0 && doc.range.1 >= doc.total();
    if !whole {
        draw.rect_filled(Rect::from_x_y_ranges(a..=z, body.y_range()), 0.0, p.mauve.gamma_multiply(0.13));
        for x in [a, z] {
            draw.vline(x, body.y_range(), Stroke::new(2.0, p.mauve));
        }
    }
    let at_head = doc.rec.presses.iter().rposition(|q| q.start_us as f64 <= doc.head + 1.0);
    let (mut go, mut closer) = (None, false);
    for ((protocol, number, presses), r) in shown.iter().zip(&rows) {
        let who = number.clone().unwrap_or_else(|| protocol.clone());
        painter.text(Pos2::new(rect.left() + 16.0, r.center().y), Align2::LEFT_CENTER, who, mono_bold(13.0), p.text);
        // The button with its counter, or whichever of the two there is room for.
        let chips: Vec<(Rect, [String; 3])> = presses
            .iter()
            .enumerate()
            .map(|(n, &i)| {
                let x = view.x(doc.rec.presses[i].start_us as f64, body);
                let end = presses.get(n + 1).map_or(body.right(), |&k| view.x(doc.rec.presses[k].start_us as f64, body));
                let chip = Rect::from_x_y_ranges(x..=(end - 4.0).min(x + 128.0).min(body.right()).max(x + 3.0), r.top() + 7.0..=r.bottom() - 7.0);
                let f = doc.rec.press_frame(i);
                let (button, counter) = (f.map(|f| f.button_label()).unwrap_or_default(), f.and_then(|f| f.counter()));
                let short = counter.clone().unwrap_or_else(|| (i + 1).to_string());
                (chip, [format!("{button} {}", counter.unwrap_or_default()).trim().to_string(), button, short])
            })
            .collect();
        let font = bold(12.0);
        let wording = lanes::wording(&draw, &font, 8.0, &chips);
        for (&i, (chip, words)) in presses.iter().zip(&chips) {
            let on = at_head == Some(i);
            let click = ui.interact(*chip, ui.scope_id().with(("press", i)), Sense::click()).on_hover_text(format!("{}\nDouble-click to see it in Capture", words[0]));
            click.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Go to press {}: {}", i + 1, words[1])));
            if lanes::fits(&draw, &font, 8.0, *chip, &words[wording]) {
                draw.rect_filled(*chip, 6.0, p.base);
                cell(&draw, p, *chip, if on || click.hovered() { p.mauve } else { p.surface2 }, &words[wording], font.clone());
            } else {
                draw.rect_filled(*chip, 2.0, if on { p.mauve } else { p.surface2 });
            }
            closer |= click.double_clicked();
            if click.clicked() {
                go = Some(i);
            }
        }
    }
    let mut order: Vec<usize> = (0..doc.notes.marks.len()).collect();
    order.sort_by_key(|&i| doc.notes.marks[i].at_us);
    // Notes close together stand side by side; the line above each marks its place.
    let mut free = body.left();
    for i in order {
        let m = &doc.notes.marks[i];
        let words = if m.text.trim().is_empty() { "Note" } else { m.text.trim() };
        let galley = draw.layout_no_wrap(words.to_string(), bold(13.0), p.text);
        let x = view.x(m.at_us as f64, body);
        let chip = Rect::from_min_size(Pos2::new(x.max(free).min(body.right() - galley.size().x - 18.0).max(body.left()), marks.top() + 8.0), galley.size() + egui::vec2(16.0, 9.0));
        free = chip.right() + 4.0;
        let click = ui.interact(chip, ui.scope_id().with(("mark", i)), Sense::click());
        click.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Note: {words}")));
        draw.rect(chip, 6.0, p.tint(p.peach, 0.28), Stroke::new(1.0, if doc.mark == Some(i) { p.peach } else { p.base }), StrokeKind::Inside);
        draw.galley(chip.min + egui::vec2(8.0, 4.5), galley, p.text);
        draw.vline(x, marks.top()..=marks.top() + 8.0, Stroke::new(1.5, p.peach));
        if click.clicked() {
            doc.mark = Some(i);
            doc.head = doc.notes.marks[i].at_us as f64;
        }
    }
    if let Some(i) = go {
        doc.go_to(i);
    }
    draw.vline(view.x(doc.head, body), body.y_range(), Stroke::new(2.0, p.red));
    closer
}

/// The band an IQ recording holds, as a stretch of Hz.
fn band(info: &IqInfo) -> View {
    let rate = f64::from(info.sample_rate);
    View { start: f64::from(info.centre_hz) - rate / 2.0, width: rate }
}

/// Where `hz` is drawn in the spectrum's lane, and back: the band runs up it.
fn height_of(info: &IqInfo, lane: Rect, hz: f64) -> f32 {
    let band = band(info);
    lane.bottom() - ((hz - band.start) / band.width) as f32 * lane.height()
}

fn frequency_at(info: &IqInfo, lane: Rect, y: f32) -> f64 {
    let band = band(info);
    band.start + f64::from((lane.bottom() - y) / lane.height().max(1.0)) * band.width
}

/// The spectrum's frequencies in MHz, marked at round steps beside it.
fn frequencies(painter: &egui::Painter, p: &Palette, info: &IqInfo, lane: Rect) {
    let (marks, step) = ticks(&band(info), ((lane.height() / 44.0) as usize).max(2));
    let decimals = if step >= 1e6 { 0 } else if step >= 1e5 { 1 } else if step >= 1e4 { 2 } else { 3 };
    for hz in marks {
        let y = height_of(info, lane, hz);
        if y - lane.top() < 9.0 || lane.bottom() - y < 9.0 {
            continue;
        }
        painter.hline(lane.left() - 6.0..=lane.left(), y, Stroke::new(1.0, p.surface2));
        // The lane's name stands at its top.
        if y - lane.top() < 38.0 {
            continue;
        }
        painter.text(Pos2::new(lane.left() - 10.0, y), Align2::RIGHT_CENTER, format!("{:.decimals$}", hz / 1e6), mono(11.0), p.subtext);
    }
}

fn loudness(draw: &egui::Painter, beside: &egui::Painter, p: &Palette, db: &[f32], area: Rect) {
    let (low, high) = db.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    for (y, v) in [(area.top() + 5.0, high), (area.bottom() - 5.0, low)] {
        beside.text(Pos2::new(area.left() - 10.0, y), Align2::RIGHT_CENTER, format!("{v:.0}"), mono(11.0), p.subtext);
    }
    let points: Vec<Pos2> = db
        .iter()
        .enumerate()
        .map(|(i, v)| Pos2::new(area.left() + (i as f32 + 0.5) / db.len() as f32 * area.width(), area.bottom() - (v - low) / (high - low).max(1.0) * area.height()))
        .collect();
    draw.add(egui::Shape::line(points, Stroke::new(1.5, p.teal)));
}

fn card(ui: &mut Ui, p: &Palette, height: f32, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(p.mantle).corner_radius(12.0).inner_margin(Margin::same(16)).show(ui, |ui| {
        ui.set_min_height((height - 32.0).max(0.0));
        ui.set_max_height((height - 32.0).max(0.0));
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;
        add(ui);
    });
}

/// What lies in the selected range.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Measured {
    pub presses: usize,
    pub read: usize,
    pub missed: usize,
    /// The mean time from one press to the next (µs).
    pub every: Option<f64>,
}

/// Count what lies wholly between `from` and `to` (µs).
pub fn measure(rec: &Recording, from: f64, to: f64) -> Measured {
    let within = |a: u64, b: u64| a as f64 >= from && b as f64 <= to;
    let starts: Vec<u64> = rec.presses.iter().filter(|q| within(q.start_us, q.end_us)).map(|q| q.start_us).collect();
    let bursts: Vec<bool> = rec.bursts.iter().filter(|b| within(b.start_us, b.end_us)).map(|b| b.frame.is_some()).collect();
    let every = match starts[..] {
        [first, .., last] => Some((last - first) as f64 / (starts.len() - 1) as f64),
        _ => None,
    };
    let read = bursts.iter().filter(|r| **r).count();
    Measured { presses: starts.len(), read, missed: bursts.len() - read, every }
}

fn measured(ui: &mut Ui, doc: &Doc, p: &Palette) {
    let (from, to) = doc.range;
    let whole = from <= 0.0 && to >= doc.total();
    let title = if whole { "Whole recording".to_string() } else { format!("Selected: {} to {}", seconds(from), seconds(to)) };
    ui.label(RichText::new(title).font(bold(16.0)));
    let m = measure(&doc.rec, from, to);
    ScrollArea::vertical().id_salt("measured").auto_shrink([false, false]).show(ui, |ui| {
        facts(ui, p, "measured", &[
            ("Length", length(to - from)),
            ("Presses", m.presses.to_string()),
            ("Bursts read", m.read.to_string()),
            ("Bursts not read", m.missed.to_string()),
            ("Time between presses", m.every.map_or("-".to_string(), length)),
        ]);
        if whole {
            ui.add_space(4.0);
            ui.label(RichText::new("Drag across the lanes to measure a part.").color(p.subtext));
        }
    });
}

fn events(ui: &mut Ui, doc: &mut Doc, p: &Palette) {
    ui.label(RichText::new("Presses").font(bold(16.0)));
    if doc.rec.presses.is_empty() {
        ui.label(RichText::new("None of KAT's decoders reads this recording.").color(p.subtext));
        return;
    }
    let at_head = doc.rec.presses.iter().rposition(|q| q.start_us as f64 <= doc.head + 1.0);
    let mut go = None;
    ScrollArea::vertical().id_salt("events").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for i in 0..doc.rec.presses.len() {
            if capture::row(ui, doc, p, i, at_head == Some(i)) {
                go = Some(i);
            }
        }
    });
    if let Some(i) = go {
        doc.go_to(i);
    }
}

/// An IQ recording's frequency and sample rate: a warning when the file does not say them, and a way to
/// change them.
pub fn settings(ui: &mut Ui, doc: &mut Doc, p: &Palette) {
    let Kind::Iq(info) = &doc.rec.kind else { return };
    let (centre, rate) = (f64::from(info.centre_hz) / 1e6, f64::from(info.sample_rate) / 1e3);
    let late = "If the rate is wrong, every time here is wrong.";
    match (info.centre_stated, info.rate_stated) {
        (true, true) => {}
        (false, true) => warning(ui, p, &format!("The file does not say its frequency. {centre} MHz is assumed.")),
        (true, false) => warning(ui, p, &format!("The file does not say its sample rate. {rate} kS/s is assumed. {late}")),
        (false, false) => warning(ui, p, &format!("The file does not say its frequency or sample rate. {centre} MHz and {rate} kS/s are assumed. {late}")),
    }
    let Some((mhz, ksps)) = &mut doc.settings else {
        if ui.button("Change frequency or rate").clicked() {
            doc.settings = Some((centre.to_string(), rate.to_string()));
        }
        return;
    };
    egui::Grid::new("settings").num_columns(2).spacing([14.0, 8.0]).show(ui, |ui| {
        for (label, text) in [("Centre, MHz", &mut *mhz), ("Rate, kS/s", &mut *ksps)] {
            let label = ui.label(RichText::new(label).color(p.subtext));
            ui.add(egui::TextEdit::singleline(text).font(mono(13.0)).desired_width(130.0)).labelled_by(label.id);
            ui.end_row();
        }
    });
    let set = parse_settings(mhz, ksps);
    if set.is_none() {
        let (low, high) = (IqSettings::RATES.start() / 1_000, IqSettings::RATES.end() / 1_000);
        ui.add(egui::Label::new(RichText::new(format!("1 to 4200 MHz, {low} to {high} kS/s")).color(p.subtext)).wrap());
    }
    ui.horizontal(|ui| {
        if ui.add_enabled_ui(set.is_some(), |ui| theme::primary(ui, p, "Read again")).inner.clicked() {
            doc.read_with = set;
            doc.settings = None;
        }
        if ui.button("Cancel").clicked() {
            doc.settings = None;
        }
    });
}

fn parse_settings(mhz: &str, ksps: &str) -> Option<IqSettings> {
    let number = |s: &str| s.trim().replace(',', ".").parse::<f64>().ok();
    let (centre, rate) = (number(mhz)? * 1e6, number(ksps)? * 1e3);
    let set = IqSettings { centre_hz: centre.round() as u32, sample_rate: rate.round() as u32 };
    ((1e6..=4.2e9).contains(&centre) && IqSettings::RATES.contains(&set.sample_rate)).then_some(set)
}

fn side(ui: &mut Ui, doc: &mut Doc, p: &Palette) {
    ui.label(RichText::new("Recording").font(bold(16.0)));
    ui.add(egui::Label::new(RichText::new(&doc.rec.name).font(mono(12.0)).color(p.subtext)).wrap());
    ui.add_space(4.0);
    let mhz = |hz: u32| format!("{:.3} MHz", f64::from(hz) / 1e6);
    let mut rows = Vec::new();
    match &doc.rec.kind {
        Kind::Iq(info) => {
            rows.push(("Centre", mhz(info.centre_hz)));
            rows.push(("Rate", format!("{:.0} kS/s", f64::from(info.sample_rate) / 1e3)));
            rows.push(("Samples", info.samples.to_string()));
            rows.push(("Format", format!("{} IQ", info.format.extension())));
        }
        _ => {
            rows.push(("Frequency", mhz(doc.rec.frequency)));
            rows.push(("Preset", doc.rec.preset.clone().unwrap_or_else(|| "-".into())));
            rows.push(("Pulses", doc.rec.pulses.len().to_string()));
        }
    }
    rows.push(("Length", length(doc.total())));
    facts(ui, p, "recording", &rows);
    if let Some(note) = &doc.rec.note {
        warning(ui, p, &format!("Damaged file: {note}"));
    }
    settings(ui, doc, p);
    ui.add_space(6.0);
    ui.label(RichText::new("Remotes heard").font(bold(16.0)));
    for (protocol, number, presses) in doc.rec.remotes() {
        ui.horizontal(|ui| {
            ui.label(RichText::new(number.unwrap_or_else(|| "No number".into())).font(mono_bold(13.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("{protocol}, {}", presses.len())).color(p.subtext));
            });
        });
    }
    if doc.rec.presses.is_empty() {
        ui.label(RichText::new("None").color(p.subtext));
    }
    ui.add_space(6.0);
    let title = ui.label(RichText::new("Notes").font(bold(16.0)));
    let size = egui::vec2(ui.available_width(), ui.available_height().max(60.0));
    let edit = egui::TextEdit::multiline(&mut doc.notes.text).hint_text(RichText::new("Where was this recorded, and with what?").color(p.subtext)).margin(Margin::same(10));
    if ui.add_sized(size, edit).labelled_by(title.id).changed() {
        doc.touch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kat_core::radio::dsp::IqFormat;

    #[test]
    fn the_band_runs_up_the_lane() {
        let info = IqInfo { format: IqFormat::Cs16, centre_hz: 434_250_000, sample_rate: 250_000, samples: 1, centre_stated: true, rate_stated: true };
        let lane = Rect::from_min_max(Pos2::new(132.0, 136.0), Pos2::new(1148.0, 336.0));
        for (y, hz) in [(136.0, 434_375_000.0), (236.0, 434_250_000.0), (336.0, 434_125_000.0)] {
            assert!((frequency_at(&info, lane, y) - hz).abs() < 1.0 && (height_of(&info, lane, hz) - y).abs() < 0.01);
        }
    }

    #[test]
    fn settings_as_people_type_them() {
        let set = |centre_hz, sample_rate| Some(IqSettings { centre_hz, sample_rate });
        assert_eq!(parse_settings(" 433,92 ", "2000"), set(433_920_000, 2_000_000));
        assert_eq!(parse_settings("434.25", "250"), set(434_250_000, 250_000));
        for (mhz, ksps) in [("", "250"), ("433.92", "2"), ("433920000", "2000"), ("433.92", "2000000"), ("NaN", "250"), ("-1", "250")] {
            assert_eq!(parse_settings(mhz, ksps), None, "{mhz} {ksps}");
        }
    }
}
