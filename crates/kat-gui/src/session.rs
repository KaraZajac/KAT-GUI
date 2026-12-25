//! Overview: a whole recording laid out in time, with its spectrum, bursts, remotes and notes in lanes, a range to measure,
//! every press in a list, and what it all is, in words.

use crate::doc::{Doc, Spectrum};
use crate::lanes::{self, NAMES, RULER};
use crate::library::Library;
use crate::notes::Mark;
use crate::story;
use crate::theme::{self, body as text, bold, card, facts, mono, mono_bold, warning, Flavour, Palette};
use crate::time::{length, seconds, View};
use crate::{capture, wave, words};
use eframe::egui::{self, Align2, Button, CentralPanel, CursorIcon, Margin, Panel, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui};
use kat_core::recording::{IqSettings, Kind, Recording};

const BURSTS: f32 = 42.0;
const REMOTE: f32 = 46.0;
const LEVEL: f32 = 52.0;
/// At most this many remotes get a lane of their own.
const REMOTES: usize = 4;
/// Room for the cards under the lanes; the words take more of it than the list and the figures.
const BELOW: f32 = 300.0;
const WORDS: f32 = 362.0;
/// With this much room there are three cards beside each other, the words among them.
const THREE: f32 = 900.0;

/// What a button of the screen leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Go {
    /// A press was double-clicked, to be seen up close.
    Closer,
    /// Write a report on the recording.
    Report,
}

/// `saves`: there is a folder for a report.
pub fn show(ui: &mut Ui, doc: &mut Doc, library: &Library, p: &Palette, flavour: Flavour, saves: bool) -> Option<Go> {
    let (mut closer, mut report) = (false, false);
    play(ui, doc);
    Panel::right("session-side")
        .exact_size(292.0)
        .resizable(false)
        .frame(egui::Frame::new().fill(p.mantle).inner_margin(Margin::same(16)))
        .show(ui, |ui| side(ui, doc, library, p));
    CentralPanel::default().frame(egui::Frame::new().fill(p.base)).show(ui, |ui| {
        if doc.rec.kind == Kind::Key {
            capture::saved_key(ui, doc, p);
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        report = tools(ui, doc, p, saves);
        closer = lanes(ui, doc, library, p, flavour);
        egui::Frame::new().inner_margin(Margin { left: 16, right: 16, top: 14, bottom: 14 }).show(ui, |ui| {
            let (height, three) = (ui.available_height(), ui.available_width() >= THREE);
            ui.spacing_mut().item_spacing.x = 12.0;
            // The words need the most room, the figures the least.
            let shares: &[f32] = if three { &[0.42, 0.31, 0.27] } else { &[0.0, 0.5, 0.5] };
            let room = ui.available_width() - 12.0 * if three { 2.0 } else { 1.0 };
            ui.horizontal_top(|ui| {
                for (k, share) in shares.iter().enumerate().filter(|(_, share)| **share > 0.0) {
                    ui.allocate_ui(egui::vec2(room * share, height), |ui| {
                        card(ui, p, height, |ui| match k {
                            0 => in_words(ui, doc, library, p),
                            1 => events(ui, doc, p),
                            _ => measured(ui, doc, p),
                        });
                    });
                }
            });
        });
    });
    if report { Some(Go::Report) } else { closer.then_some(Go::Closer) }
}

/// Move the play position on while playing.
fn play(ui: &Ui, doc: &mut Doc) {
    if !doc.playing {
        return;
    }
    let head = doc.head + f64::from(ui.input(|i| i.stable_dt).min(0.2)) * 1e6 * doc.speed;
    if head >= doc.total() {
        doc.playing = false;
    }
    // The press it passes is the one that is looked at.
    doc.look_near(head.min(doc.total()));
    ui.ctx().request_repaint();
}

/// The row over the lanes; whether a report is asked for.
fn tools(ui: &mut Ui, doc: &mut Doc, p: &Palette, saves: bool) -> bool {
    let mut report = false;
    egui::Frame::new().inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.horizontal_wrapped(|ui| {
            let label = if doc.playing { "Pause" } else { "Play" };
            if ui.add(Button::new(RichText::new(label).font(bold(14.0))).min_size(egui::vec2(72.0, 0.0))).on_hover_text("Go through the recording as it was sent, press by press. There is no sound").clicked() {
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
            report = ui.add_enabled(saves, Button::new("Create report")).on_hover_text("A page with pictures that any browser shows and prints: what is in this recording, every remote taken apart, and every press").clicked();
            lanes::at_the_end(ui, p, &format!("{} of {}", seconds(doc.head), seconds(doc.total())));
        });
    });
    report
}

fn lanes(ui: &mut Ui, doc: &mut Doc, library: &Library, p: &Palette, flavour: Flavour) -> bool {
    let remotes = doc.rec.remotes();
    let shown = &remotes[..remotes.len().min(REMOTES)];
    let iq = matches!(doc.rec.kind, Kind::Iq(_));
    let level = if iq { LEVEL } else { 0.0 };
    let fixed = RULER + level + BURSTS * 2.0 + REMOTE * shown.len() as f32;
    let below = if ui.available_width() - 32.0 >= THREE { WORDS } else { BELOW };
    let main = (ui.available_height() - below - fixed).clamp(110.0, 420.0);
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
    if let Some((from, to)) = lanes::dragged(ui, &response) {
        let at = |x: f32| view.time(x.clamp(body.left(), body.right()), body);
        doc.range = (at(from.x).min(at(to.x)), at(from.x).max(at(to.x)));
    } else if response.clicked() {
        if let Some(at) = response.interact_pointer_pos() {
            let us = view.time(at.x, body).clamp(0.0, doc.total());
            doc.look_near(us);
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
    for (lane, term) in [(Some(picture), if iq { "Spectrum" } else { "Carrier" }), (loud, "Level"), (Some(bursts), "Bursts")] {
        if let Some(lane) = lane {
            words::explain_at(ui, lanes::name_at(lane), term);
        }
    }
    let draw = painter.with_clip_rect(body.intersect(ui.clip_rect()));
    let inside = |r: Rect| Rect::from_x_y_ranges(body.x_range(), r.y_range());
    if let Kind::Iq(info) = &doc.rec.clone().kind {
        let area = inside(picture).shrink2(egui::vec2(0.0, 1.0));
        lanes::frequencies(&painter, p, &lanes::band(info.centre_hz, info.sample_rate), area);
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
    lanes::bursts(&draw, p, &doc.rec, &view, body, bursts);
    if let (Kind::Iq(info), Some(at)) = (&doc.rec.kind, response.hover_pos().filter(|at| picture.y_range().contains(at.y) && !response.dragged())) {
        let hz = lanes::frequency_at(&lanes::band(info.centre_hz, info.sample_rate), inside(picture), at.y);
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
    let chosen = doc.part(ui.ctx()).and_then(|part| part.press);
    let (mut go, mut closer) = (None, false);
    for ((protocol, number, presses), r) in shown.iter().zip(&rows) {
        let place = Pos2::new(rect.left() + 16.0, r.center().y);
        // By its name where it has one, cut where the lane begins.
        let names = painter.with_clip_rect(Rect::from_min_max(r.min, Pos2::new(body.left() - 6.0, r.bottom())));
        match library.name_of(protocol, number.as_deref(), doc.id()) {
            Some(name) => names.text(place, Align2::LEFT_CENTER, name, bold(13.0), p.text),
            None => names.text(place, Align2::LEFT_CENTER, number.as_ref().unwrap_or(protocol), mono_bold(13.0), p.text),
        };
        if let Some(pick) = lanes::presses(ui, &draw, p, &doc.rec, presses, &view, body, *r, chosen) {
            go = Some(pick.press);
            closer |= pick.twice;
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

fn loudness(draw: &egui::Painter, beside: &egui::Painter, p: &Palette, db: &[f32], area: Rect) {
    let (low, high) = db.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    lanes::between(beside, p, area, low, high);
    let points: Vec<Pos2> = db
        .iter()
        .enumerate()
        .map(|(i, v)| Pos2::new(area.left() + (i as f32 + 0.5) / db.len() as f32 * area.width(), area.bottom() - (v - low) / (high - low).max(1.0) * area.height()))
        .collect();
    draw.add(egui::Shape::line(points, Stroke::new(1.5, p.teal)));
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
    let chosen = doc.part(ui.ctx()).and_then(|part| part.press);
    let mut go = None;
    ui.spacing_mut().item_spacing.y = 2.0;
    ScrollArea::vertical().id_salt("events").auto_shrink([false, false]).show_rows(ui, 32.0, doc.rec.presses.len(), |ui, shown| {
        for i in shown {
            if capture::row(ui, doc, p, i, chosen == Some(i)) {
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

/// What it is, in words.
fn in_words(ui: &mut Ui, doc: &mut Doc, library: &Library, p: &Palette) {
    let of = doc.part(ui.ctx()).and_then(|part| part.press).and_then(|i| doc.rec.press_frame(i)).map(|f| (f.protocol.clone(), f.remote()));
    let known = of.as_ref().and_then(|(protocol, number)| library.place(protocol, number.as_deref(), doc.id())).and_then(|i| library.remotes.get(i));
    let car = known.map(|r| r.car.title()).filter(|c| !c.is_empty());
    let title = match (&of, known.map(|r| r.name.trim()).filter(|n| !n.is_empty())) {
        (_, Some(name)) => name.to_string(),
        (Some((protocol, number)), None) => format!("{protocol} {}", number.as_deref().unwrap_or_default()).trim().to_string(),
        _ => "In words".to_string(),
    };
    ui.label(RichText::new(title).font(bold(16.0)));
    let told = story::now(ui, doc, car.as_deref());
    ScrollArea::vertical().id_salt("in-words").auto_shrink([false, false]).show(ui, |ui| {
        if told.is_empty() {
            ui.add(egui::Label::new(RichText::new(if doc.is_silent() { "Nothing was sent in this recording: there is only noise." } else { "Nothing here stands out from the noise, as far as KAT can tell." }).color(p.subtext)).wrap());
        }
        story::show(ui, p, &told);
    });
}

fn side(ui: &mut Ui, doc: &mut Doc, library: &Library, p: &Palette) {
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
        warning(ui, p, note);
    }
    settings(ui, doc, p);
    ui.add_space(6.0);
    ui.label(RichText::new("Remotes heard").font(bold(16.0)));
    let on = doc.part(ui.ctx()).and_then(|part| part.press);
    let mut go = None;
    ScrollArea::vertical().id_salt("remotes-heard").max_height(196.0).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (protocol, number, presses) in doc.rec.remotes() {
            let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 46.0), Sense::click());
            let name = library.name_of(&protocol, number.as_deref(), doc.id());
            let title = name.map(str::to_string).or(number).unwrap_or_else(|| "No number".into());
            let chosen = on.is_some_and(|i| presses.contains(&i));
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, format!("Remote {title}")));
            let painter = ui.painter_at(rect);
            if chosen || response.hovered() {
                painter.rect_filled(rect, 8.0, if chosen { p.surface0 } else { theme::mix(p.surface0, p.mantle, 0.5) });
            }
            painter.text(rect.left_top() + egui::vec2(10.0, 14.0), Align2::LEFT_CENTER, title, if name.is_some() { bold(14.0) } else { mono_bold(13.0) }, p.text);
            let many = if presses.len() == 1 { "1 press".to_string() } else { format!("{} presses", presses.len()) };
            painter.text(rect.left_top() + egui::vec2(10.0, 32.0), Align2::LEFT_CENTER, format!("{protocol}, {many}"), text(13.0), p.subtext);
            if response.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Go to its first press").clicked() {
                go = presses.first().copied();
            }
        }
    });
    if let Some(i) = go {
        doc.go_to(i);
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
