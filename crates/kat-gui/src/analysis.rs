//! The Analysis screen: how long the pulses of a press are, how well they keep a clock, what the receiver did
//! to them, and which protocols send like that. It works the same for a signal nothing reads.

use crate::capture;
use crate::doc::{Doc, Study, Subject};
use crate::theme::{self, bold, card, choice, facts, mono, table, toggle, warning, Palette};
use crate::time::{length, seconds, ticks, View};
use crate::widths::Widths;
use eframe::egui::{self, Align2, Button, CentralPanel, Margin, Panel, Pos2, Rect, RichText, ScrollArea, Sense, Shape, Stroke, Ui};
use kat_core::analysis::clock::Clock;
use kat_core::analysis::signal::Keying;
use kat_core::parts::Reading;
use kat_core::recording::Kind;
use std::sync::Arc;

/// Below this width the cards stand one under the other.
const NARROW: f32 = 860.0;
const AXIS: f32 = 22.0;
/// More edges than this are thinned out: they cover each other anyway.
const DOTS: usize = 3_000;
/// On and off pulses less different than this (µs) are called even.
const EVEN_US: f64 = 6.0;

/// What a button of the screen leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Go {
    Waveform,
    Reverse,
    Report,
}

/// How a screen words the two levels: a carrier that is on and off, or two tones; a pulse of either.
struct Words {
    on: &'static str,
    off: &'static str,
    pulse_on: &'static str,
    pulse_off: &'static str,
    to_on: &'static str,
    to_off: &'static str,
}

fn words(study: &Study) -> Words {
    match study.measured.report.keying {
        Keying::Fsk(_) => Words { on: "High tone", off: "Low tone", pulse_on: "high-tone", pulse_off: "low-tone", to_on: "To the high tone", to_off: "To the low tone" },
        _ => Words { on: "On", off: "Off", pulse_on: "on", pulse_off: "off", to_on: "Switches on", to_off: "Switches off" },
    }
}

/// `hidden`: the levels that are not drawn (on, off).
pub fn show(ui: &mut Ui, doc: &mut Doc, p: &Palette, hidden: &mut [bool; 2]) -> Option<Go> {
    let subject = if doc.rec.kind == Kind::Key { None } else { doc.subject(ui.ctx()) };
    let study = subject.and_then(|s| doc.study(ui.ctx(), s));
    let mut go = None;
    Panel::right("analysis-side").exact_size(292.0).resizable(false).frame(egui::Frame::new().fill(p.mantle).inner_margin(Margin::same(16))).show(ui, |ui| {
        go = side(ui, doc, p, subject, study.as_ref().and_then(|s| s.as_deref()));
    });
    CentralPanel::default().frame(egui::Frame::new().fill(p.base)).show(ui, |ui| {
        if doc.rec.kind == Kind::Key {
            capture::saved_key(ui, doc, p);
            return;
        }
        chips(ui, doc, p, subject);
        match study {
            Some(Some(study)) => cards(ui, doc, p, &study, hidden),
            Some(None) => middle(ui, p, "There are no pulses in this stretch."),
            None => middle(ui, p, "Measuring"),
        }
    });
    go
}

fn middle(ui: &Ui, p: &Palette, words: &str) {
    ui.painter().text(ui.available_rect_before_wrap().center(), Align2::CENTER_CENTER, words, theme::body(16.0), p.subtext);
}

/// What a part is called: the button that was pressed.
fn name_of(doc: &Doc, press: Option<usize>) -> String {
    press.and_then(|i| doc.rec.press_frame(i)).map_or_else(|| "Not read".to_string(), |f| f.button_label())
}

/// A button for each press and each unread signal, and one for the range selected in Session.
fn chips(ui: &mut Ui, doc: &mut Doc, p: &Palette, subject: Option<Subject>) {
    let Some(parts) = doc.parts(ui.ctx()) else { return };
    let whole = doc.range.0 <= 0.0 && doc.range.1 >= doc.total();
    egui::Frame::new().inner_margin(Margin { left: 16, right: 16, top: 10, bottom: 4 }).show(ui, |ui| {
        ScrollArea::horizontal().id_salt("parts").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let mut chosen = None;
                let id = ui.scope_id().with("shown");
                let before = ui.data(|d| d.get_temp::<Option<Subject>>(id)).flatten();
                for (i, part) in parts.iter().enumerate() {
                    let on = subject == Some(Subject::Part(i));
                    let accent = if part.press.is_some() { p.mauve } else { p.peach };
                    let name = name_of(doc, part.press);
                    let button = Button::new(RichText::new(&name).font(theme::body(13.0))).fill(if on { p.tint(accent, 0.26) } else { p.base }).stroke(Stroke::new(1.0, if on { accent } else { p.surface1 }));
                    let counter = part.press.and_then(|i| doc.rec.press_frame(i)).and_then(|f| f.counter()).map_or(String::new(), |c| format!(", counter {c}"));
                    let response = ui.add(button).on_hover_text(format!("At {}{counter}", seconds(part.start_us as f64)));
                    let response = response.accessible_name(format!("Analyse {}: {name}", i + 1));
                    if on && before != subject {
                        response.scroll_to_me(None);
                    }
                    if response.clicked() {
                        chosen = Some(part.clone());
                    }
                }
                if !whole || parts.is_empty() {
                    let on = matches!(subject, Some(Subject::Stretch(..)));
                    let words = if whole { "Whole recording" } else { "Selected range" };
                    let button = Button::new(RichText::new(words).font(theme::body(13.0))).fill(if on { p.tint(p.teal, 0.26) } else { p.base }).stroke(Stroke::new(1.0, if on { p.teal } else { p.surface1 }));
                    if ui.add(button).on_hover_text("Drag across the lanes in Session to select another").clicked() {
                        (doc.stretch, doc.burst) = (true, 0);
                    }
                }
                ui.data_mut(|d| d.insert_temp(id, subject));
                if let Some(part) = chosen {
                    doc.look_at(&part);
                }
            });
        });
    });
}

fn cards(ui: &mut Ui, doc: &mut Doc, p: &Palette, study: &Arc<Study>, hidden: &mut [bool; 2]) {
    let burst = doc.burst.min(study.part.copies.len() - 1);
    egui::Frame::new().inner_margin(Margin { left: 16, right: 16, top: 6, bottom: 16 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing = egui::vec2(14.0, 14.0);
        let (wide, high) = (ui.available_width() >= NARROW, ui.available_height());
        if wide {
            let top = ((high - 14.0) * 0.58).max(230.0);
            let low = (high - 14.0 - top).max(150.0);
            ui.columns(2, |c| {
                card(&mut c[0], p, top, |ui| lengths(ui, p, study, hidden));
                card(&mut c[1], p, top, |ui| edges(ui, doc, p, study, burst));
            });
            ui.columns(2, |c| {
                card(&mut c[0], p, low, |ui| bursts(ui, doc, p, study, burst));
                card(&mut c[1], p, low, |ui| protocols(ui, doc, p, study));
            });
        } else {
            ScrollArea::vertical().id_salt("cards").auto_shrink([false, false]).show(ui, |ui| {
                card(ui, p, 300.0, |ui| lengths(ui, p, study, hidden));
                card(ui, p, 300.0, |ui| edges(ui, doc, p, study, burst));
                card(ui, p, 260.0, |ui| bursts(ui, doc, p, study, burst));
                card(ui, p, 260.0, |ui| protocols(ui, doc, p, study));
            });
        }
    });
}

/// A title, and what stands at the end of its line.
fn heading(ui: &mut Ui, title: &str, end: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        ui.label(RichText::new(title).font(bold(16.0)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), end);
    });
}

fn dashed(painter: &egui::Painter, from: Pos2, to: Pos2, color: egui::Color32) {
    painter.extend(Shape::dashed_line(&[from, to], Stroke::new(1.0, color), 4.0, 5.0));
}

/// How many pulses there are of each length.
fn lengths(ui: &mut Ui, p: &Palette, study: &Study, hidden: &mut [bool; 2]) {
    let (w, words): (&Widths, Words) = (&study.widths, words(study));
    heading(ui, "Pulse widths", |ui| {
        for (i, (name, color)) in [(words.off, p.peach), (words.on, p.mauve)].into_iter().enumerate().map(|(i, x)| (1 - i, x)) {
            hidden[i] ^= toggle(ui, p, name, color, !hidden[i]);
        }
    });
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
    let painter = ui.painter_at(rect);
    let area = Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.bottom() - AXIS));
    let view = View { start: w.from_us, width: w.to_us() - w.from_us };
    if let Some(c) = &study.measured.clock {
        for n in 1..64 {
            let x = view.x(f64::from(n) * c.tick_us, area);
            if x > area.right() {
                break;
            }
            if x > area.left() {
                dashed(&painter, Pos2::new(x, area.top()), Pos2::new(x, area.bottom()), p.surface2);
            }
        }
    }
    let shown: Vec<(&Vec<u32>, egui::Color32)> = [(&w.on, p.mauve), (&w.off, p.peach)].into_iter().zip(*hidden).filter(|(_, h)| !h).map(|(s, _)| s).collect();
    let slot = area.width() / w.on.len() as f32;
    let bar = (slot / shown.len().max(1) as f32 - 0.75).max(1.0);
    for (k, (counts, color)) in shown.iter().enumerate() {
        for (i, n) in counts.iter().enumerate().filter(|(_, n)| **n > 0) {
            let left = area.left() + i as f32 * slot + k as f32 * (bar + 0.5);
            let high = (*n as f32 / w.most() as f32 * (area.height() - 10.0)).max(1.5);
            painter.rect_filled(Rect::from_min_max(Pos2::new(left, area.bottom() - high), Pos2::new(left + bar, area.bottom())), 0.0, *color);
        }
    }
    axis(&painter, p, &view, rect, area, |us| format!("{us:.0}"), "µs");
    if let Some(at) = response.hover_pos().filter(|at| area.contains(*at)) {
        let i = (((at.x - area.left()) / slot) as usize).min(w.on.len() - 1);
        let from = w.from_us + i as f64 * w.step_us;
        response.on_hover_text_at_pointer(format!("{from:.0} to {:.0} µs\n{} {}, {} {}", from + w.step_us, w.on[i], words.on.to_lowercase(), w.off[i], words.off.to_lowercase()));
    }
}

/// The line under a chart, with figures at round places and the unit after the last.
fn axis(painter: &egui::Painter, p: &Palette, view: &View, rect: Rect, area: Rect, write: impl Fn(f64) -> String, unit: &str) {
    painter.hline(area.x_range(), area.bottom(), Stroke::new(1.0, p.surface1));
    let (marks, _) = ticks(view, ((area.width() / 64.0) as usize).max(2));
    let marks: Vec<f64> = marks.into_iter().filter(|us| (area.left() + 14.0..area.right() - 24.0).contains(&view.x(*us, area))).collect();
    for (i, us) in marks.iter().enumerate() {
        let x = view.x(*us, area);
        painter.vline(x, area.bottom()..=area.bottom() + 4.0, Stroke::new(1.0, p.surface2));
        let text = if i + 1 == marks.len() { format!("{} {unit}", write(*us)) } else { write(*us) };
        painter.text(Pos2::new(x, rect.bottom()), Align2::CENTER_BOTTOM, text, mono(12.0), p.subtext);
    }
}

/// How far from the middle to the edge of the drawing (µs): a round number that holds nearly all of them.
fn reach(clock: &Clock) -> f64 {
    let mut off: Vec<f64> = clock.edges.iter().map(|e| e.off_us.abs()).collect();
    off.sort_by(f64::total_cmp);
    let most = off.get(off.len() * 99 / 100).copied().unwrap_or(0.0) * 1.15;
    [10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1_000.0, 2_000.0].into_iter().find(|r| *r >= most).unwrap_or(5_000.0)
}

fn edges(ui: &mut Ui, doc: &mut Doc, p: &Palette, study: &Study, burst: usize) {
    let copies = study.measured.copies.len();
    heading(ui, "How far each edge is off the clock", |ui| {
        if copies < 2 {
        } else if copies <= 5 {
            let names: Vec<String> = (1..=copies).map(|i| if i == 1 { "Burst 1".to_string() } else { i.to_string() }).collect();
            if let Some(i) = choice(ui, p, &names, burst) {
                doc.burst = i;
            }
        } else {
            ui.spacing_mut().item_spacing.x = 6.0;
            if ui.add_enabled(burst + 1 < copies, Button::new("+")).accessible_name("Next burst").clicked() {
                doc.burst = burst + 1;
            }
            ui.label(RichText::new(format!("{} of {copies}", burst + 1)).font(mono(13.0)));
            if ui.add_enabled(burst > 0, Button::new("-")).accessible_name("Burst before").clicked() {
                doc.burst = burst - 1;
            }
        }
    });
    let legend = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ui.available_height() - legend), Sense::hover());
    let painter = ui.painter_at(rect);
    let words = words(study);
    let Some(clock) = study.measured.copies[burst].clock.as_ref().filter(|c| c.edges.len() > 1) else {
        painter.text(rect.center(), Align2::CENTER_CENTER, "Its pulses keep no clock.", theme::body(14.0), p.subtext);
        return;
    };
    let area = Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.bottom() - AXIS));
    let (first, last) = (clock.edges[0].at_us, clock.edges[clock.edges.len() - 1].at_us);
    let view = View { start: first - (last - first) * 0.015, width: (last - first) * 1.03 };
    let reach = reach(clock);
    let y = |us: f64| area.center().y - (us / reach) as f32 * area.height() / 2.0;
    for half in [-0.5, 0.5] {
        dashed(&painter, Pos2::new(area.left(), y(reach * half)), Pos2::new(area.right(), y(reach * half)), p.surface1);
    }
    painter.hline(area.x_range(), y(0.0), Stroke::new(1.0, p.surface2));
    let every = clock.edges.len().div_ceil(DOTS);
    let place = |e: &kat_core::analysis::clock::Edge| Pos2::new(view.x(e.at_us, area), y(e.off_us.clamp(-reach, reach)));
    for e in clock.edges.iter().step_by(every) {
        painter.circle_filled(place(e), 3.0, if e.on { p.mauve } else { p.peach });
    }
    for (half, side) in [(0.5, "late"), (-0.5, "early")] {
        let galley = painter.layout_no_wrap(format!("{:+.0} µs {side}", reach * half), mono(12.0), p.subtext);
        let ground = Rect::from_min_size(Pos2::new(area.left(), y(reach * half) - galley.size().y - 3.0), galley.size() + egui::vec2(8.0, 2.0));
        painter.rect_filled(ground, 3.0, p.mantle);
        painter.galley(ground.min + egui::vec2(4.0, 1.0), galley, p.subtext);
    }
    let step = view.width > 20_000.0;
    axis(&painter, p, &view, rect, area, |us| if step { format!("{:.0}", us / 1e3) } else { format!("{:.1}", us / 1e3) }, "ms");
    if let Some(at) = response.hover_pos() {
        let near = clock.edges.iter().map(|e| (e, place(e).distance(at))).min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((e, _)) = near.filter(|n| n.1 < 14.0) {
            painter.circle_stroke(place(e), 6.0, Stroke::new(1.5, p.text));
            let what = if e.on { words.to_on } else { words.to_off };
            response.on_hover_text_at_pointer(format!("{:.2} ms: {} {:.0} µs {}", e.at_us / 1e3, what.to_lowercase(), e.off_us.abs(), if e.off_us >= 0.0 { "late" } else { "early" }));
        }
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 20.0;
        for (on, name, color) in [(true, words.to_on, p.mauve), (false, words.to_off, p.peach)] {
            let late = clock.late_us(on).unwrap_or(0.0);
            let text = if late.abs() < 0.5 { format!("    {name}, on time") } else { format!("    {name}, {:.0} µs {}", late.abs(), if late > 0.0 { "late" } else { "early" }) };
            let label = ui.label(RichText::new(text).font(theme::body(13.0)));
            ui.painter().circle_filled(label.rect.left_center() + egui::vec2(5.0, 0.0), 4.5, color);
        }
    });
}

/// How a burst reads, in a word or two.
fn reading(r: Reading) -> String {
    match r {
        Reading::Frame(Some(true)) => "Read, check holds".into(),
        Reading::Frame(Some(false)) => "Read, check fails".into(),
        Reading::Frame(None) => "Read".into(),
        Reading::Bits { bits, like: None } => format!("Not read, {bits} bits"),
        Reading::Bits { like: Some((k, 0)), .. } => format!("Same bits as {}", k + 1),
        Reading::Bits { like: Some((k, n)), .. } => format!("{n} bit{} unlike {}", if n == 1 { "" } else { "s" }, k + 1),
        Reading::Even => "Even tone".into(),
        Reading::Unread => "Not read".into(),
    }
}

fn bursts(ui: &mut Ui, doc: &mut Doc, p: &Palette, study: &Study, burst: usize) {
    let title = match (study.part.press, doc.stretch) {
        (Some(_), _) => "Bursts of this press",
        (None, false) => "Bursts of this signal",
        (None, true) => "Bursts in this stretch",
    };
    ui.label(RichText::new(title).font(bold(16.0)));
    let columns = [("Burst", 0.13), ("Starts", 0.21), ("Pulses", 0.15), ("Clock", 0.2), ("Frame", 0.31)];
    let picked = table(ui, p, "bursts", &columns, study.part.copies.len(), Some(burst), |i| {
        let (c, m) = (&study.part.copies[i], &study.measured.copies[i]);
        let after = (doc.rec.starts[c.pulses.start] - study.part.start_us.min(doc.rec.starts[c.pulses.start])) as f64;
        let clock = m.clock.as_ref().map_or("-".to_string(), |c| format!("{:.1} µs", c.tick_us));
        (vec![((i + 1).to_string(), false), (format!("+{:.1} ms", after / 1e3), true), (c.pulses.len().to_string(), true), (clock, true), (reading(m.reading), false)], None)
    });
    if let Some(i) = picked {
        doc.burst = i;
    }
}

fn protocols(ui: &mut Ui, doc: &Doc, p: &Palette, study: &Study) {
    ui.label(RichText::new("Protocols with this timing").font(bold(16.0)));
    let similar = &study.measured.similar;
    if similar.is_empty() {
        ui.add(egui::Label::new(RichText::new("No protocol KAT knows is sent with pulses like these.").color(p.subtext)).wrap());
        return;
    }
    let read = study.part.press.and_then(|i| doc.rec.press_frame(i));
    let columns = [("Protocol", 0.36), ("Short / long", 0.32), ("Frame", 0.32)];
    table(ui, p, "protocols", &columns, similar.len(), None, |i| {
        let k = &similar[i];
        let own = i == 0 && read.is_some();
        let fits = match read.filter(|_| own).map(|f| f.check) {
            Some(Some(true)) => "Fits, check holds",
            Some(Some(false)) => "Fits, check fails",
            Some(None) => "Fits",
            None => "No match",
        };
        let name = if own { read.map_or(String::new(), |f| f.protocol.clone()) } else { k.name.to_string() };
        (vec![(name, false), (format!("{} / {} µs", k.te_short, k.te_long), true), (fits.into(), false)], own.then(|| theme::mix(p.green, p.mantle, 0.2)))
    });
}

/// How the data is put on the carrier, in words.
pub fn keying(k: &Keying) -> String {
    match k {
        Keying::Ook => "On-off keying".into(),
        Keying::Fsk(Some(hz)) => format!("2-FSK, ±{:.1} kHz", hz / 1e3),
        Keying::Fsk(None) => "2-FSK".into(),
        Keying::Unknown => "-".into(),
    }
}

/// The line codings in words.
pub fn coding(name: &str) -> &str {
    match name {
        "PWM" => "Pulse width (PWM)",
        "PPM" => "Gap length (PPM)",
        "NRZ" => "One level per bit (NRZ)",
        "Diff. Manchester" => "Differential Manchester",
        "single width" => "None: pulses of one length",
        "other" | "Unknown" => "Not clear",
        other => other,
    }
}

fn side(ui: &mut Ui, doc: &mut Doc, p: &Palette, subject: Option<Subject>, study: Option<&Study>) -> Option<Go> {
    let title = match subject {
        Some(Subject::Stretch(..)) if doc.range.0 <= 0.0 && doc.range.1 >= doc.total() => "Whole recording".to_string(),
        Some(Subject::Stretch(from, to)) => format!("{} to {}", seconds(from as f64), seconds(to as f64)),
        _ => study.map_or(String::new(), |s| name_of(doc, s.part.press)),
    };
    ui.label(RichText::new(title).font(bold(28.0)));
    if let Some(s) = study {
        let m = &s.measured;
        let us = |v: Option<f64>| v.map_or("-".to_string(), |v| format!("{v:.0} µs"));
        let clock = m.clock.as_ref();
        let words = words(s);
        let short = |word: &str| format!("Short {}", word.trim_end_matches("-tone"));
        let (short_on, short_off) = (short(words.pulse_on), short(words.pulse_off));
        facts(ui, p, "analysis", &[
            ("Signal", keying(&m.report.keying)),
            ("Coding", coding(&m.coding).to_string()),
            ("Clock", clock.map_or("None".into(), |c| format!("{:.1} µs", c.tick_us))),
            ("Speed", m.speed.map_or("-".into(), |s| format!("{s:.0} bit/s"))),
            (&short_on, us(clock.and_then(|c| c.short_on_us))),
            (&short_off, us(clock.and_then(|c| c.short_off_us))),
            ("Frame", m.bits.map_or("-".into(), |b| format!("{b} bits"))),
            ("Length", length((s.part.end_us - s.part.start_us) as f64)),
        ]);
        if let Some(c) = clock {
            let (on, off) = (words.pulse_on, words.pulse_off);
            if c.skew_us.abs() < EVEN_US {
                egui::Frame::new().fill(p.tint(p.green, 0.2)).corner_radius(10.0).inner_margin(11.0).show(ui, |ui| {
                    ui.add(egui::Label::new(format!("The {on} and {off} pulses come out even here.")).wrap());
                });
            } else {
                let (long, short) = if c.skew_us > 0.0 { (on, off) } else { (off, on) };
                warning(ui, p, &format!("Every {long} pulse is about {:.0} µs too long, and every {short} pulse as much too short. Receivers do that. The clock above has it taken out.", c.skew_us.abs()));
            }
        }
    } else {
        ui.label(RichText::new(if doc.rec.kind == Kind::Key { "A saved key holds no pulses to analyse." } else { "" }).color(p.subtext));
    }
    ui.add_space(4.0);
    let label = ui.label(RichText::new("Notes").font(bold(14.0)));
    let buttons = 38.0 * 2.0 + 8.0 + 14.0;
    let size = egui::vec2(ui.available_width(), (ui.available_height() - buttons).max(60.0));
    let edit = egui::TextEdit::multiline(&mut doc.notes.text).hint_text(RichText::new("What stands out?").color(p.subtext)).margin(Margin::same(10));
    if ui.add_sized(size, edit).labelled_by(label.id).changed() {
        doc.touch();
    }
    let mut go = None;
    ui.with_layout(egui::Layout::top_down_justified(egui::Align::Center), |ui| {
        ui.columns(2, |c| {
            if theme::wide(&mut c[0], study.is_some(), Button::new("Waveform"), 38.0).on_hover_text("See its pulses in Capture").clicked() {
                go = Some(Go::Waveform);
            }
            if theme::wide(&mut c[1], study.is_some(), Button::new("Reverse"), 38.0).on_hover_text("Work out its bits").clicked() {
                go = Some(Go::Reverse);
            }
        });
        let report = Button::new(RichText::new("Create report").font(bold(14.0)).color(p.on_accent)).fill(p.mauve).stroke(Stroke::NONE);
        if theme::wide(ui, study.is_some(), report, 38.0).on_hover_text("Everything measured here, as a text file").clicked() {
            go = Some(Go::Report);
        }
    });
    go
}

/// Everything measured of a part, as text.
pub fn report(doc: &Doc, study: &Study) -> String {
    let mut out = format!("{}\n{}\n\n", doc.rec.name, "=".repeat(doc.rec.name.chars().count().min(100)));
    let mut line = |name: &str, value: String| out += &format!("{name:<11}{value}\n");
    line("Signal", name_of(doc, study.part.press));
    if let Some(f) = study.part.press.and_then(|i| doc.rec.press_frame(i)) {
        line("Protocol", f.protocol.clone());
        if let Some(remote) = f.remote() {
            line("Remote", remote);
        }
        if let Some(counter) = f.counter() {
            line("Counter", counter);
        }
    }
    line("Frequency", format!("{:.3} MHz", f64::from(study.measured.report.source.frequency) / 1e6));
    line("At", format!("{}, for {}", seconds(study.part.start_us as f64), length((study.part.end_us - study.part.start_us) as f64)));
    if let Some(c) = &study.measured.clock {
        line("Clock", format!("{:.1} µs, on pulses {:+.0} µs", c.tick_us, c.skew_us));
    }
    out += "\nBurst   Starts        Pulses  Clock       Frame\n";
    for (i, (c, m)) in study.part.copies.iter().zip(&study.measured.copies).enumerate() {
        let after = (doc.rec.starts[c.pulses.start] - study.part.start_us.min(doc.rec.starts[c.pulses.start])) as f64 / 1e3;
        let clock = m.clock.as_ref().map_or("-".to_string(), |c| format!("{:.1} µs", c.tick_us));
        out += &format!("{:<8}{:<14}{:<8}{clock:<12}{}\n", i + 1, format!("+{after:.1} ms"), c.pulses.len(), reading(m.reading));
    }
    out.push('\n');
    for l in study.measured.report.render(100) {
        let text: String = l.iter().map(|s| s.text.as_str()).collect();
        out += text.trim_end();
        out.push('\n');
    }
    let similar = study.measured.similar.iter().map(|k| format!("{} ({}/{} µs)", k.name, k.te_short, k.te_long)).collect::<Vec<_>>().join(", ");
    if !similar.is_empty() {
        out += &format!("\nProtocols with this timing: {similar}\n");
    }
    let notes = doc.notes.text.trim();
    if !notes.is_empty() {
        out += &format!("\nNotes\n{notes}\n");
    }
    out
}
