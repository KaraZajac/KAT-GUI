//! Waveform: one recording's carrier with its bits, bytes and frames in lanes under it, and another press lined up below; and
//! beside it what the press is, in words.

use crate::app::Screen;
use crate::bench::Is;
use crate::doc::{Doc, Subject};
use crate::lanes::{self, cell, NAMES, RULER};
use crate::layout::Kind as Laid;
use crate::library::Library;
use crate::naming;
use crate::protocols;
use crate::reverse::colored;
use crate::session;
use crate::story;
use crate::theme::{self, bold, facts, mono, mono_bold, tag, warning, Palette};
use crate::time::{length, seconds, View};
use crate::versus::{self, Other, Shelf, With};
use crate::wave;
use crate::words;
use eframe::egui::{self, Align2, Button, CentralPanel, Color32, CursorIcon, Key, Margin, Panel, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, Ui};
use kat_core::analysis::reverse::Bit;
use kat_core::lines::Line;
use kat_core::parts::Part;
use kat_core::recording::Kind;
use std::rc::Rc;

/// Bits get a box each when they are at least this wide (points), and their value written in it a
/// little later.
const BIT_BOX: f64 = 7.0;
const LANE: f32 = 44.0;
/// Room for the whole session under the lanes.
const OVERVIEW: f32 = 78.0;

/// What a button of the screen leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Go {
    /// See it on another screen.
    See(Screen),
    /// Save it to a file of its own.
    Save,
    /// Read about this protocol.
    Protocol(String),
    /// Say which buttons the presses from this one on were.
    Name(usize),
}

/// `saves`: there is a folder to save to. `others`: the other recordings that are open.
pub fn show(ui: &mut Ui, doc: &mut Doc, others: &[Shelf], library: &Library, p: &Palette, saves: bool) -> Option<Go> {
    let mut go = None;
    Panel::right("capture-side")
        .exact_size(292.0)
        .resizable(false)
        .frame(egui::Frame::new().fill(p.mantle).inner_margin(Margin::same(16)))
        .show(ui, |ui| side(ui, doc, library, p, &mut go));
    CentralPanel::default().frame(egui::Frame::new().fill(p.base)).show(ui, |ui| {
        if doc.rec.kind == Kind::Key {
            saved_key(ui, doc, p);
            egui::Frame::new().inner_margin(Margin::symmetric(24, 0)).show(ui, |ui| {
                if ui.add_enabled(saves, Button::new("Save it as")).on_hover_text("As a .fob of KAT, or as a Flipper key").clicked() {
                    go = Some(Go::Save);
                }
            });
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        keys(ui, doc);
        go = tools(ui, doc, others, p, saves).or(go.take());
        lanes(ui, doc, p);
        overview(ui, doc, p);
    });
    go
}

/// A saved key has a frame and no signal to draw.
pub fn saved_key(ui: &mut Ui, doc: &Doc, p: &Palette) {
    let Some(f) = doc.rec.frames.first() else { return };
    let bits = f.signal.data_count_bit;
    let mut rows = vec![("Protocol", f.protocol.clone())];
    rows.extend(f.remote().map(|r| ("Remote", r)));
    rows.extend(f.signal.button.map(|_| ("Button", f.button_label())));
    rows.extend(f.counter().map(|c| ("Counter", c)));
    rows.extend([
        ("Frequency", format!("{:.3} MHz", f64::from(doc.rec.frequency) / 1e6)),
        ("Bits", bits.to_string()),
        ("Data", format!("{:0w$X}", f.signal.data, w = bits.min(64).div_ceil(4))),
    ]);
    egui::Frame::new().inner_margin(Margin::same(24)).show(ui, |ui| {
        ui.label(RichText::new("A saved key").font(bold(22.0)));
        ui.add(egui::Label::new(RichText::new("This file holds a frame without the signal it is sent in, so there is no carrier to draw.").color(p.subtext)).wrap());
        ui.add_space(8.0);
        facts(ui, p, "key", &rows);
        if kat_core::protocols::gate_buttons::is_gate(&f.protocol) {
            ui.add_space(8.0);
            ui.add(egui::Label::new(RichText::new("A receiver learns it like any remote: put the receiver into its learning mode, then send the code on Edit and send.").color(p.subtext)).wrap());
        }
    });
}

fn keys(ui: &mut Ui, doc: &mut Doc) {
    if ui.memory(|m| m.focused().is_some()) {
        return;
    }
    let total = doc.total();
    let (closer, further) = ui.input(|i| (i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals), i.key_pressed(Key::Minus)));
    if closer {
        doc.view.zoom(0.5, 0.5, total);
    }
    if further {
        doc.view.zoom(2.0, 0.5, total);
    }
}

fn tools(ui: &mut Ui, doc: &mut Doc, others: &[Shelf], p: &Palette, saves: bool) -> Option<Go> {
    let total = doc.total();
    let mut go = None;
    egui::Frame::new().inner_margin(Margin::symmetric(16, 9)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.horizontal_wrapped(|ui| {
            let part = doc.part(ui.ctx());
            if ui.button("Zoom out").on_hover_text("Or the minus key, or the wheel").clicked() {
                doc.view.zoom(2.0, 0.5, total);
            }
            if ui.button("Zoom in").on_hover_text("Or the plus key, or the wheel").clicked() {
                doc.view.zoom(0.5, 0.5, total);
            }
            for (name, about, whole) in [("One burst", "One copy of what the remote sends with a press", false), ("One press", "Every copy it sends with this press", true)] {
                if !ui.add_enabled(part.is_some(), Button::new(name)).on_hover_text(about).clicked() {
                    continue;
                }
                match part.as_ref().map(|p| (p, p.press)) {
                    Some((_, Some(press))) if whole => doc.show_press(press),
                    Some((_, Some(press))) => doc.show_burst(press),
                    Some((part, None)) => doc.show_part(part, whole),
                    None => {}
                }
            }
            if ui.button("Everything").on_hover_text("The whole recording").clicked() {
                doc.view = View::all(total);
            }
            compare(ui, doc, others, p);
            if ui.add_enabled(saves, Button::new("Save press")).on_hover_text("To a file of its own: a .fob of KAT, or a .sub for a Flipper").clicked() {
                go = Some(Go::Save);
            }
            lanes::at_the_end(ui, p, &format!("{} shown", length(doc.view.width)));
        });
    });
    go
}

/// The button that draws another press below this one, and the list to choose it from.
fn compare(ui: &mut Ui, doc: &mut Doc, others: &[Shelf], p: &Palette) {
    let Some(own) = doc.shelf(ui.ctx()) else { return };
    let on = !matches!(doc.with, With::Nothing);
    let fill = if on { p.tint(p.peach, 0.28) } else { p.base };
    let any = own.parts.len() > 1 || others.iter().any(|o| !o.parts.is_empty());
    let button = ui.add_enabled(on || any, Button::new("Compare").fill(fill)).on_hover_text("Draw another press below this one, and see what is different");
    if button.on_disabled_hover_text("There is no other press, here or in another open recording").clicked() {
        doc.with = if on { With::Nothing } else { With::Next };
    }
    if !on {
        return;
    }
    let name = doc.compared(ui.ctx()).map_or_else(|| "with ...".to_string(), |o| format!("with {}", o.name));
    let part = doc.part(ui.ctx());
    let place = part.and_then(|part| own.parts.iter().position(|o| *o == part));
    let with = doc.with.clone();
    let picked = ui.menu_button(name, |ui| versus::choose(ui, &with, &own, others, place));
    picked.response.on_hover_text("Choose another press, of this recording or of another open one");
    if let Some(with) = picked.inner.flatten() {
        doc.with = with;
    }
}

/// The press that is compared with the one on screen, as it is drawn below it.
struct Below {
    other: Rc<Other>,
    /// The bits of both, where a decoder reads them: of the one on screen, and of the other.
    lines: Option<(Rc<Line>, Rc<Line>)>,
    /// How much later the other is than this one (µs).
    later: f64,
}

/// The copy of the other press that comes in the place the one in view has among its own.
fn below(ui: &Ui, doc: &mut Doc) -> Option<Below> {
    let other = doc.compared(ui.ctx())?;
    let part = doc.part(ui.ctx())?;
    let (mine, theirs) = (versus::copies(&doc.rec, &part), versus::copies(&other.rec, &other.part));
    let place = doc.copy_in_view(&mine)?;
    let (a, b) = (&mine[place], theirs.get(place).or(theirs.last())?);
    let (line_a, line_b) = (a.1.and_then(|i| doc.line(i)), b.1.and_then(|i| other.line(i)));
    let later = versus::later((&doc.rec, &a.0, line_a.as_deref()), (&other.rec, &b.0, line_b.as_deref()));
    Some(Below { lines: line_a.zip(line_b), later, other })
}

fn lanes(ui: &mut Ui, doc: &mut Doc, p: &Palette) {
    let height = (ui.available_height() - OVERVIEW).max(260.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::hover());
    let below = below(ui, doc);
    // The carriers share the height the other lanes leave.
    let shown = [("Bits", p.blue, doc.lanes.bits), ("Bytes", p.green, doc.lanes.bytes), ("Fields", p.yellow, doc.lanes.fields), ("Frame", p.teal, doc.lanes.frame)];
    let has_bits = below.as_ref().is_some_and(|b| b.lines.is_some());
    // (Its bytes only where there is room for all of it.)
    let more = if !has_bits { 0 } else if height > 560.0 { 2 } else { 1 };
    let fixed = RULER + LANE * (shown.len() + more) as f32;
    let left = (height - fixed).max(100.0);
    let tall = if below.is_some() { left * 0.55 } else { left };
    let mut top = rect.top() + RULER;
    let mut lane = |h: f32| {
        let r = Rect::from_min_max(Pos2::new(rect.left(), top), Pos2::new(rect.right(), top + h));
        top += h;
        r
    };
    let carrier = lane(tall);
    let decoded: Vec<Rect> = shown.iter().map(|_| lane(LANE)).collect();
    let next = below.as_ref().map(|_| (lane(left - tall), (0..more).map(|_| lane(LANE)).collect::<Vec<_>>()));

    let body = Rect::from_min_max(Pos2::new(rect.left() + NAMES, rect.top()), rect.max);
    let response = ui.interact(body, ui.scope_id().with("carrier"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Crosshair);
    navigate(ui, doc, &response, body);

    let painter = ui.painter_at(rect);
    let mut all = vec![carrier];
    all.extend(&decoded);
    all.extend(next.iter().flat_map(|(a, b)| std::iter::once(*a).chain(b.iter().copied())));
    lanes::frame(&painter, p, &doc.view, rect, &all);
    let part = doc.part(ui.ctx());
    let place = part.as_ref().and_then(|part| doc.parts(ui.ctx())?.iter().position(|o| o == part));
    let which = place.zip(part).map_or_else(String::new, |(i, part)| format!("{} {}", if part.press.is_some() { "press" } else { "signal" }, i + 1));
    lanes::name(&painter, p, carrier, "Carrier", &which);
    words::explain_at(ui, lanes::name_at(carrier), "Carrier");
    if let (Some((a, more)), Some(b)) = (&next, &below) {
        lanes::name(&painter, p, *a, "Carrier", b.other.name.split(',').next().unwrap_or_default());
        for (lane, title) in more.iter().zip(["Bits", "Bytes"]) {
            lanes::name(&painter, p, *lane, title, "");
        }
    }
    for ((title, color, on), r) in shown.iter().zip(&decoded) {
        toggle(ui, doc, p, title, *color, *on, *r);
    }

    let draw = painter.with_clip_rect(body.intersect(ui.clip_rect()));
    let line_of = |lane: Rect| {
        // (Room for the width of a pulse over it, where there is some.)
        let (over, under) = if lane.height() > 96.0 { (46.0, 20.0) } else { (10.0, 9.0) };
        Rect::from_x_y_ranges(body.x_range(), lane.top() + over..=(lane.bottom() - under).max(lane.top() + over + 4.0))
    };
    let trace = line_of(carrier);
    let view = doc.view;
    // The pulse under the pointer, and its width.
    let pointed = response.hover_pos().filter(|_| !response.dragged()).and_then(|at| doc.rec.pulse_at(view.time(at.x, body).max(0.0) as u64));
    if let Some(i) = pointed {
        let (a, b) = (doc.rec.starts[i] as f64, doc.rec.starts[i + 1] as f64);
        let span = Rect::from_x_y_ranges(view.x(a, body)..=view.x(b, body), carrier.y_range());
        if span.width() >= 1.0 {
            draw.rect_filled(span, 0.0, p.mauve.gamma_multiply(0.2));
            let text = format!("{} {}", if doc.rec.pulses[i].level { "on" } else { "off" }, length(b - a));
            lanes::pointed(&draw, p, Pos2::new(span.left(), carrier.top() + 10.0), body, text);
        }
    }
    wave::draw(&draw, &doc.rec, &view, trace, p.mauve, 1.8);
    let more = on_the_bench(ui, &draw, doc, p, &view, body, &decoded, [shown[0].2, shown[1].2, shown[2].2, shown[3].2]);
    decoded_lanes(&draw, doc, p, &view, body, &[decoded[0], decoded[1], decoded[3]], [shown[0].2, shown[1].2, shown[3].2], &more);
    if let (Some((a, more)), Some(b)) = (next, below) {
        let shifted = View { start: view.start + b.later, width: view.width };
        wave::draw(&draw, &b.other.rec, &shifted, line_of(a), p.peach, 1.8);
        if let Some((mine, line)) = &b.lines {
            // What is different is orange, what is not is quiet.
            let same = |i: usize| versus::is_same(mine, line, i) != Some(false);
            if let Some(lane) = more.first() {
                let (all, different) = versus::count(mine, line);
                bits(&draw, p, line, &shifted, body, *lane, &format!("{different} of {all} bits different"), &|i| if same(i) { p.surface2 } else { p.peach });
            }
            if let Some(lane) = more.get(1) {
                let bytes_a: Vec<u8> = mine.bytes().iter().map(|b| b.value).collect();
                // From the end: the first bytes of either can be missing.
                let later = bytes_a.len() as isize - line.bytes().len() as isize;
                let same = |i: usize, v: u8| usize::try_from(i as isize + later).ok().and_then(|k| bytes_a.get(k)) == Some(&v);
                bytes(&draw, p, line, &shifted, body, *lane, &|i, v| if same(i, v) { p.surface2 } else { p.peach });
            }
        }
    }
}

/// Wheel and pinch zoom, dragging moves, a double click fills the view with the burst under it.
fn navigate(ui: &Ui, doc: &mut Doc, response: &egui::Response, body: Rect) {
    let total = doc.total();
    if response.dragged() {
        let moved = f64::from(response.drag_delta().x / body.width()) * doc.view.width;
        doc.view.set(doc.view.start - moved, doc.view.width, total);
    }
    let Some(at) = response.hover_pos() else { return };
    let keep = f64::from((at.x - body.left()) / body.width());
    let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
    let factor = (-f64::from(scroll.y) / 240.0).exp() / f64::from(pinch);
    if (factor - 1.0).abs() > 1e-4 {
        doc.view.zoom(factor, keep, total);
    }
    if scroll.x != 0.0 {
        doc.view.set(doc.view.start - f64::from(scroll.x / body.width()) * doc.view.width, doc.view.width, total);
    }
    if response.double_clicked() {
        let t = doc.view.time(at.x, body) as u64;
        if let Some(i) = doc.rec.frames.iter().position(|f| f.start_us <= t && t < f.end_us) {
            doc.show_frame(i);
        }
    }
}

/// A decoded lane's name, which shows and hides it.
fn toggle(ui: &mut Ui, doc: &mut Doc, p: &Palette, title: &str, color: Color32, on: bool, lane: Rect) {
    let rect = Rect::from_min_size(lane.min + egui::vec2(6.0, 6.0), egui::vec2(NAMES - 12.0, lane.height() - 12.0));
    let response = ui.interact(rect, ui.scope_id().with(("lane", title)), Sense::click()).on_hover_text(format!("{}.\nClick to {} it", words::about(title).unwrap_or(title), if on { "hide" } else { "show" }));
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, format!("{title} lane")));
    let painter = ui.painter_at(lane);
    if response.hovered() {
        painter.rect_filled(rect, 6.0, p.surface0);
    }
    let mark = Rect::from_center_size(rect.left_center() + egui::vec2(15.0, 0.0), egui::vec2(10.0, 10.0));
    painter.rect(mark, 3.0, if on { color } else { p.mantle }, Stroke::new(2.0, color), egui::StrokeKind::Inside);
    painter.text(rect.left_center() + egui::vec2(28.0, 0.0), Align2::LEFT_CENTER, title, bold(13.0), if on { p.text } else { p.subtext });
    if response.clicked() {
        let lanes = &mut doc.lanes;
        let which = match title {
            "Bits" => &mut lanes.bits,
            "Bytes" => &mut lanes.bytes,
            "Fields" => &mut lanes.fields,
            _ => &mut lanes.frame,
        };
        *which = !on;
    }
}

/// `more`: how many bits were sent behind those of a frame, by when these end (µs).
#[allow(clippy::too_many_arguments)]
fn decoded_lanes(draw: &egui::Painter, doc: &mut Doc, p: &Palette, view: &View, body: Rect, rects: &[Rect], on: [bool; 3], more: &[(f64, usize)]) {
    let rec = doc.rec.clone();
    let from = rec.frames.partition_point(|f| (f.end_us as f64) < view.start);
    for (i, f) in rec.frames.iter().enumerate().skip(from).take_while(|(_, f)| (f.start_us as f64) < view.end() + 1e6) {
        let (a, b) = (view.x(f.start_us as f64, body), view.x(f.end_us as f64, body));
        if b < body.left() || a > body.right() {
            continue;
        }
        let whole = |lane: Rect| Rect::from_x_y_ranges(a..=b.max(a + 1.0), lane.top() + 7.0..=lane.bottom() - 7.0);
        // Too small for its parts: one box a lane, without reading the bits again.
        if b - a < 60.0 {
            for ((lane, color), _) in rects.iter().zip([p.blue, p.green, p.teal]).zip(on).filter(|(_, on)| *on) {
                cell(draw, p, whole(*lane), color, "", mono(12.0));
            }
            continue;
        }
        let line = doc.line(i);
        if on[2] {
            parts(draw, p, f, line.as_ref(), view, body, whole(rects[2]), more);
        }
        let Some(line) = line else { continue };
        if on[0] {
            bits(draw, p, &line, view, body, rects[0], &format!("{} bits", line.frame().len()), &|_| p.blue);
        }
        if on[1] {
            bytes(draw, p, &line, view, body, rects[1], &|_, _| p.green);
        }
    }
}

/// What the bits are, as the screen Bits has them: the fields with a name, the checksums and whether they hold, and what the
/// others do from press to press. For a signal that no decoder reads as well. And the bits that were sent beside those the
/// decoder reads, quiet, in the lanes `rects` of the bits, the bytes and the fields; and in that of the frame, what no decoder
/// reads. How many are behind each frame, by when that ends (µs).
#[allow(clippy::too_many_arguments)]
fn on_the_bench(ui: &Ui, draw: &egui::Painter, doc: &mut Doc, p: &Palette, view: &View, body: Rect, rects: &[Rect], on: [bool; 4]) -> Vec<(f64, usize)> {
    let mut more = Vec::new();
    let Some(topic) = doc.topic(ui.ctx()) else { return more };
    let Some(taken) = doc.take_bench(ui.ctx(), topic) else { return more };
    let Some(mut b) = taken else { return more };
    b.look_for_checks(ui.ctx());
    let rec = doc.rec.clone();
    let shown = colored(&b, p);
    let at = |lane: Rect, from: f64, to: f64| Rect::from_x_y_ranges(view.x(from, body)..=view.x(to, body), lane.top() + 6.0..=lane.bottom() - 6.0);
    for row in 0..b.slices.len() {
        let pulses = b.slices[row].pulses.clone();
        let (from, to) = (rec.starts[pulses.start] as f64, rec.starts[pulses.end] as f64);
        if to < view.start || from > view.end() {
            continue;
        }
        if at(rects[2], from, to).width() < 60.0 {
            if on[2] {
                cell(draw, p, at(rects[2], from, to), p.surface2, "", mono(12.0));
            }
            continue;
        }
        let own = doc.read_of(&mut b, row);
        let (bits, first) = (b.places(&rec, row), b.table.rows[row].at);
        let known = b.table.rows[row].known();
        if let Some(o) = own.filter(|o| o.last + 1 < bits.len()) {
            more.push((bits[o.last].1, bits.len() - 1 - o.last));
        }
        // What no decoder reads is a frame of all the bits it has.
        if let (true, None, Some(lane), Some(a), Some(z)) = (on[3], &own, rects.get(3), bits.first(), bits.last()) {
            let r = at(*lane, a.0, z.1).shrink2(egui::vec2(0.75, 0.0));
            cell(draw, p, r, p.teal, &format!("Not read, {} bits", bits.len()), bold(13.0));
        }
        let (before, behind) = own.map_or((0..0, 0..bits.len()), |o| (0..o.first, o.last + 1..bits.len()));
        if on[0] {
            for run in [before, behind.clone()] {
                beside(draw, p, &bits[run.clone()], &known[run], view, body, rects[0]);
            }
        }
        if on[1] {
            for i in behind.step_by(8) {
                let end = (i + 8).min(bits.len());
                let r = at(rects[1], bits[i].0, bits[end - 1].1).shrink2(egui::vec2(0.75, 0.0));
                let value: Option<Vec<bool>> = known[i..end].iter().copied().collect();
                cell(draw, p, r, p.surface2, &value.map_or("?".into(), |v| crate::bench::written(&v)), mono_bold(15.0));
            }
        }
        if !on[2] {
            continue;
        }
        let place = |c: usize| c.checked_sub(first).and_then(|i| bits.get(i));
        for (f, color) in &shown {
            let (Some(a), Some(z)) = (place(f.first.max(first)), place(f.last)) else { continue };
            let r = at(rects[2], a.0, z.1).shrink2(egui::vec2(0.75, 0.0));
            if r.right() < body.left() || r.left() > body.right() {
                continue;
            }
            let value = b.value(row, (f.first, f.last));
            // A checksum says whether it holds here: KAT-GUI's own, or as the decoder has it.
            let holds = match f.is {
                Is::Check(i) => b.holds(row, i),
                Is::Laid(i) if b.laid[i].kind == Laid::Check => rec.frames.iter().find(|f| f.pulses.start < pulses.end && f.pulses.end > pulses.start).and_then(|f| f.check),
                _ => None,
            };
            let (color, mark) = match holds {
                Some(true) => (p.green, " holds"),
                Some(false) => (p.red, " fails"),
                None => (color.unwrap_or(p.surface2), ""),
            };
            // As much of it as there is room for.
            let words = [format!("{} {value}{mark}", f.name), format!("{value}{mark}"), value];
            let font = bold(13.0);
            let seen = r.intersect(body);
            let text = words.into_iter().find(|w| lanes::fits(draw, &font, 8.0, seen, w)).unwrap_or_default();
            cell(draw, p, r, color, &text, font);
        }
    }
    doc.put_back(topic, b, false);
    more
}

/// How large the digits of bit cells are, by the narrowest of them on screen: one size for a whole row, so that no cell has a
/// digit where its neighbour has none (a 0 of pulse width code is half as wide as a 1). None: too narrow for any, and a filled
/// cell is a 1.
fn digits(narrowest: f32) -> Option<f32> {
    if narrowest >= 9.0 {
        Some(13.0)
    } else if narrowest >= 6.5 {
        Some(10.0)
    } else {
        None
    }
}

/// Bits that are not the decoder's: `places` is when each begins and ends (µs).
fn beside(draw: &egui::Painter, p: &Palette, places: &[(f64, f64)], bits: &[Bit], view: &View, body: Rect, lane: Rect) {
    let (Some(first), Some(last)) = (places.first(), places.last()) else { return };
    let y = lane.top() + 8.0..=lane.bottom() - 8.0;
    let at = |from: f64, to: f64| Rect::from_x_y_ranges(view.x(from, body)..=view.x(to, body), y.clone());
    let all = at(first.0, last.1);
    if f64::from(all.width()) / (places.len() as f64) < BIT_BOX {
        cell(draw, p, all.shrink2(egui::vec2(0.75, 0.0)), p.surface2, &format!("{} bit{}", places.len(), if places.len() == 1 { "" } else { "s" }), mono(13.0));
        return;
    }
    let shown = |r: &Rect| r.right() >= body.left() && r.left() <= body.right();
    let size = digits(places.iter().map(|p| at(p.0, p.1)).filter(shown).map(|r| r.width()).fold(f32::INFINITY, f32::min));
    for (place, bit) in places.iter().zip(bits) {
        let r = at(place.0, place.1);
        if !shown(&r) {
            continue;
        }
        if *bit == Some(true) {
            draw.rect_filled(r, 0.0, p.tint(p.surface2, 0.4));
        }
        draw.vline(r.left(), r.y_range(), Stroke::new(1.0, p.surface2));
        if let Some(size) = size {
            draw.text(r.center(), Align2::CENTER_CENTER, match bit { Some(true) => "1", Some(false) => "0", None => "?" }, mono(size), p.subtext);
        }
    }
    draw.vline(all.right(), y, Stroke::new(1.0, p.surface2));
}

/// The bits of a frame, each in its colour; `all_of_them`: what is said where they are too small to be drawn.
#[allow(clippy::too_many_arguments)]
fn bits(draw: &egui::Painter, p: &Palette, line: &Line, view: &View, body: Rect, lane: Rect, all_of_them: &str, color: &dyn Fn(usize) -> Color32) {
    let all = line.frame();
    let (Some(first), Some(last)) = (all.first(), all.last()) else { return };
    let y = lane.top() + 8.0..=lane.bottom() - 8.0;
    let wide = (last.end_us - first.start_us) as f64 / all.len() as f64 / view.width * f64::from(body.width());
    if wide < BIT_BOX {
        let r = Rect::from_x_y_ranges(view.x(first.start_us as f64, body)..=view.x(last.end_us as f64, body), y);
        cell(draw, p, r, p.blue, all_of_them, mono(13.0));
        return;
    }
    let at = |s: &kat_core::lines::Symbol| Rect::from_x_y_ranges(view.x(s.start_us as f64, body)..=view.x(s.end_us as f64, body), y.clone());
    let shown = |r: &Rect| r.right() >= body.left() && r.left() <= body.right();
    let size = digits(all.iter().map(at).filter(shown).map(|r| r.width()).fold(f32::INFINITY, f32::min));
    for (i, s) in all.iter().enumerate() {
        let color = color(i);
        let r = at(s);
        if !shown(&r) {
            continue;
        }
        if s.bit || color == p.peach {
            draw.rect_filled(r, 0.0, p.tint(color, if s.bit { 0.32 } else { 0.16 }));
        }
        draw.vline(r.left(), r.y_range(), Stroke::new(1.0, color));
        if let Some(size) = size {
            draw.text(r.center(), Align2::CENTER_CENTER, if s.bit { "1" } else { "0" }, mono(size), p.text);
        }
    }
    draw.vline(view.x(last.end_us as f64, body), y, Stroke::new(1.0, color(all.len() - 1)));
}

fn bytes(draw: &egui::Painter, p: &Palette, line: &Line, view: &View, body: Rect, lane: Rect, color: &dyn Fn(usize, u8) -> Color32) {
    let all = line.bytes();
    let y = lane.top() + 6.0..=lane.bottom() - 6.0;
    let at = |a: u64, b: u64| Rect::from_x_y_ranges(view.x(a as f64, body)..=view.x(b as f64, body), y.clone());
    let (Some(first), Some(last)) = (all.first(), all.last()) else { return };
    if at(first.start_us, first.end_us).width() < 22.0 {
        cell(draw, p, at(first.start_us, last.end_us), p.green, &format!("{} bytes", all.len()), mono(13.0));
        return;
    }
    for (i, b) in all.iter().enumerate() {
        // A last byte of fewer bits shows the bits.
        let text = if b.bits == 8 { format!("{:02X}", b.value) } else { format!("{:0w$b}", b.value, w = b.bits) };
        cell(draw, p, at(b.start_us, b.end_us).shrink2(egui::vec2(0.75, 0.0)), color(i, b.value), &text, mono_bold(15.0));
    }
}

/// What a frame is made of: the lead-in before its first bit, the bits, and what follows them.
#[allow(clippy::too_many_arguments)]
fn parts(draw: &egui::Painter, p: &Palette, f: &kat_core::recording::Frame, line: Option<&Rc<Line>>, view: &View, body: Rect, whole: Rect, more: &[(f64, usize)]) {
    let name = |bits: usize| format!("{}, {bits} bits", f.protocol);
    let Some((first, last)) = line.and_then(|l| Some((l.frame().first()?.start_us, l.frame().last()?.end_us))) else {
        cell(draw, p, whole, p.teal, &name(f.signal.data_count_bit), bold(13.0));
        return;
    };
    let count = line.map_or(0, |l| l.frame().len());
    let part = |a: u64, b: u64, color: Color32, text: &str| {
        let r = Rect::from_x_y_ranges(view.x(a as f64, body)..=view.x(b as f64, body), whole.y_range());
        if r.width() > 1.0 {
            cell(draw, p, r.shrink2(egui::vec2(0.75, 0.0)), color, text, bold(13.0));
        }
    };
    if first > f.start_us {
        part(f.start_us, first, p.surface2, "Lead-in");
    }
    // Bits that are not the decoder's own are the ones on the air: say so.
    let own = line.is_some_and(|l| l.matched);
    part(first, last, p.teal, &if own { name(count) } else { format!("{} as sent", name(count)) });
    // What the decoder leaves out is no secret: a checksum it does not count among the frame's bits, or the next frame's
    // beginning.
    let behind = more.iter().find(|m| (m.0 - last as f64).abs() < 1_500.0).map(|m| m.1);
    if f.end_us > last + 1_000 || behind.is_some() {
        let words = match behind {
            Some(1) => "1 more bit".to_string(),
            Some(n) => format!("{n} more bits"),
            None => String::new(),
        };
        part(last, f.end_us.max(last + 1), p.surface2, &words);
    }
}

/// The whole recording, with the part on screen marked.
fn overview(ui: &mut Ui, doc: &mut Doc, p: &Palette) {
    let total = doc.total();
    egui::Frame::new().inner_margin(Margin { left: 16, right: 16, top: 14, bottom: 0 }).show(ui, |ui| {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 48.0), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 10.0, p.mantle);
        let all = View::all(total);
        wave::draw(&painter, &doc.rec, &all, rect.shrink2(egui::vec2(0.0, 10.0)), p.surface2, 1.0);
        if let Some(at) = response.interact_pointer_pos() {
            let middle = all.time(at.x, rect);
            doc.view.set(middle - doc.view.width / 2.0, doc.view.width, total);
        }
        let shown = Rect::from_x_y_ranges(all.x(doc.view.start, rect)..=all.x(doc.view.end(), rect), rect.y_range());
        let shown = Rect::from_center_size(shown.center(), egui::vec2(shown.width().max(5.0), shown.height()));
        painter.rect(shown, 6.0, p.mauve.gamma_multiply(0.22), Stroke::new(2.0, p.mauve), egui::StrokeKind::Inside);
        response.on_hover_text("The whole recording. Click to go to a place in it");
    });
}

/// The press in view, what there is to say of it, and the notes.
fn side(ui: &mut Ui, doc: &mut Doc, library: &Library, p: &Palette, go: &mut Option<Go>) {
    ScrollArea::vertical().id_salt("about-the-press").auto_shrink([false, false]).show(ui, |ui| {
        let subject = if doc.rec.kind == Kind::Key { None } else { doc.subject(ui.ctx()) };
        let part = doc.part(ui.ctx());
        // (While the parts are not known, and of a saved key, which has none, it is the press.)
        let press = part.as_ref().map_or_else(|| doc.press().filter(|_| !matches!(subject, Some(Subject::Stretch(..)))), |part| part.press);
        let mut car = None;
        if let Some(f) = press.and_then(|i| doc.rec.press_frame(i)).cloned() {
            let known = library.place(&f.protocol, f.remote().as_deref(), doc.id()).and_then(|i| library.remotes.get(i)).map(|r| r.car.title());
            car = known.filter(|c| !c.is_empty()).or_else(|| doc.rec.about.as_ref().map(car_of).filter(|c| !c.is_empty()));
            ui.label(RichText::new(part.as_ref().map_or_else(|| f.button_label(), |p| doc.name_of(p))).font(bold(28.0)));
            if let Some(name) = library.name_of(&f.protocol, f.remote().as_deref(), doc.id()) {
                ui.add(egui::Label::new(RichText::new(name).font(bold(16.0))).truncate());
            }
            let alike = press.and_then(|i| doc.rec.copies_alike(i));
            press_facts(ui, &f, alike, car.as_deref(), p, go);
        } else {
            let (title, words) = match (&part, subject) {
                (Some(part), _) => (doc.name_of(part), None),
                (None, Some(Subject::Stretch(from, to))) if doc.stretch => ("Selected range".to_string(), Some(format!("{} to {}. Timing, Bits and Edit look at all of it.", seconds(from as f64), seconds(to as f64)))),
                _ => ("No signal found".to_string(), Some("Nothing in this recording stands out from the noise, as far as KAT can tell. Its pulses are there to look at.".to_string())),
            };
            ui.label(RichText::new(title).font(bold(26.0)));
            if let Some(words) = words {
                ui.add(egui::Label::new(words).wrap());
            }
            facts(ui, p, "file", &[("Frequency", format!("{:.3} MHz", f64::from(doc.rec.frequency) / 1e6)), ("Length", length(part.as_ref().map_or(doc.total(), |p| (p.end_us - p.start_us) as f64)))]);
        }
        if let Some(b) = below(ui, doc) {
            let name = part.as_ref().map(|part| doc.name_of(part)).unwrap_or_default();
            let mine = press.and_then(|i| doc.rec.press_frame(i)).map(|f| (f, name.as_str()));
            ui.add_space(4.0);
            versus::show(ui, p, mine, &b.other, b.lines.as_ref().map(|(a, b)| versus::count(a, b)));
        }
        if let Some(note) = doc.rec.note.clone() {
            warning(ui, p, &note);
        }
        if matches!(&doc.rec.kind, Kind::Iq(i) if !(i.centre_stated && i.rate_stated)) {
            session::settings(ui, doc, p);
        }
        if let Some(part) = part.as_ref().filter(|part| !doc.is_named(part) || doc.given(part).is_some()) {
            which_button(ui, doc, p, part, go);
        }
        let told = story::now(ui, doc, car.as_deref());
        story::show(ui, p, &told);
        if !told.is_empty() {
            ui.horizontal_wrapped(|ui| {
                let ways: &[(&str, Screen)] = if press.is_some() { &[("Edit and send it", Screen::Edit), ("See its bits", Screen::Reverse)] } else { &[("Take it apart", Screen::Reverse), ("Measure it", Screen::Analysis)] };
                for (name, screen) in ways {
                    if ui.button(*name).clicked() {
                        *go = Some(Go::See(*screen));
                    }
                }
            });
        }
        ui.add_space(8.0);
        let title = ui.label(RichText::new("Notes").font(bold(14.0)));
        let size = egui::vec2(ui.available_width(), ui.available_height().max(84.0));
        let edit = egui::TextEdit::multiline(&mut doc.notes.text).hint_text(RichText::new("What did you press, and where was the key?").color(p.subtext)).margin(Margin::same(10));
        if ui.add_sized(size, edit).labelled_by(title.id).changed() {
            doc.touch();
        }
    });
}

/// Ask which button a press was that KAT does not read: that is how the bits of the button are found.
fn which_button(ui: &mut Ui, doc: &mut Doc, p: &Palette, part: &Part, go: &mut Option<Go>) {
    let Some(place) = doc.parts(ui.ctx()).and_then(|all| all.iter().position(|o| o == part)) else { return };
    ui.add_space(6.0);
    let given = doc.given(part).map(str::to_string);
    ui.label(RichText::new("Which button was it?").font(bold(14.0)));
    told_by_the_name(ui, doc, p);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        ui.spacing_mut().button_padding.x = 9.0;
        for name in &naming::USUAL[..4] {
            let on = given.as_deref() == Some(*name);
            let color = theme::of_button(p, name, 0);
            let button = Button::new(RichText::new(*name).font(theme::body(13.0))).fill(if on { p.tint(color, 0.4) } else { p.base }).stroke(Stroke::new(1.0, if on { color } else { p.surface1 }));
            if ui.add(button).accessible_name(format!("It was {name}")).clicked() {
                doc.name_parts(place, &[if on { String::new() } else { name.to_string() }]);
            }
        }
        if ui.add(Button::new(RichText::new("Several, or another").font(theme::body(13.0)))).on_hover_text("Name this press and those after it as you wrote them down: 3 unlocks, 3 trunks, 1 lock").clicked() {
            *go = Some(Go::Name(place));
        }
    });
}

/// What the file's name says was pressed, as the library names its recordings: once nothing has been named, all of it at once.
fn told_by_the_name(ui: &mut Ui, doc: &mut Doc, p: &Palette) {
    let file = doc.rec.path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
    let (Some(names), Some(all)) = (naming::of_file(&file).and_then(|t| naming::parse(&t).ok()), doc.parts(ui.ctx())) else { return };
    if !doc.notes.buttons.is_empty() {
        return;
    }
    let read: Vec<usize> = (0..all.len()).filter(|&i| all[i].press.is_some()).collect();
    // Every part, or the presses a decoder reads: whichever there are as many of.
    let which: Option<Vec<usize>> = if names.len() == all.len() { Some((0..all.len()).collect()) } else if names.len() == read.len() { Some(read) } else { None };
    ui.add(egui::Label::new(RichText::new(format!("Its name says: {}.", naming::written(&names))).color(p.subtext)).wrap());
    match which {
        Some(which) => {
            if ui.button("Name them so").on_hover_text("Each press gets its name from the file's, in the order they were sent").clicked() {
                let named: Vec<(usize, String)> = which.into_iter().zip(names).collect();
                doc.name_these(&named);
            }
        }
        None => {
            let here = if all.len() == 1 { "1 press".to_string() } else { format!("{} presses", all.len()) };
            ui.add(egui::Label::new(RichText::new(format!("Those are {}, and it has {here}: name them one by one.", if names.len() == 1 { "1 press".to_string() } else { format!("{} presses", names.len()) })).color(p.subtext)).wrap());
        }
    }
}

/// What a decoder reads in a press, a line each.
/// `alike`: how many of its copies read alike, of how many were read.
fn press_facts(ui: &mut Ui, f: &kat_core::recording::Frame, alike: Option<(usize, usize)>, car: Option<&str>, p: &Palette, go: &mut Option<Go>) {
    egui::Grid::new("press").num_columns(2).spacing([14.0, 9.0]).min_row_height(22.0).show(ui, |ui| {
        let label = |ui: &mut Ui, text: &str, about: &str| ui.label(RichText::new(text).color(p.subtext)).on_hover_text(about);
        if let Some(remote) = f.remote() {
            label(ui, "Remote", "The number this remote sends with every press. No other has the same");
            tag(ui, p, &remote, p.blue);
            ui.end_row();
        }
        if let Some(counter) = f.counter() {
            label(ui, "Counter", "It goes on with every press, so that no code is sent twice");
            tag(ui, p, &counter, p.green);
            ui.end_row();
        }
        label(ui, "Check", "The checksum in the frame says whether every bit came in as it was sent");
        match f.check {
            Some(true) => drop(ui.label("Holds")),
            Some(false) => drop(ui.label("Fails")),
            None if kat_core::protocols::has_checksum(&f.protocol) => drop(ui.label("Not in this frame")),
            None => {
                let copies = story::copies(alike).map_or(String::new(), |c| format!(". {c}"));
                let words = ui.add(egui::Label::new(format!("None{copies}")).wrap());
                words.on_hover_text("This protocol has no checksum. Copies of a press that read the same say that it came in whole");
            }
        }
        ui.end_row();
        label(ui, "Protocol", "How its bits are sent, and what they mean. Click its name to read about it");
        if protocols::link(ui, p, &f.protocol) {
            *go = Some(Go::Protocol(f.protocol.clone()));
        }
        ui.end_row();
        if let Some(car) = car {
            label(ui, "Car", "As you said on Remotes, or as the file says");
            ui.add(egui::Label::new(car).wrap());
            ui.end_row();
        }
    });
}

/// The car a `.fob` names.
fn car_of(about: &kat_core::save::About) -> String {
    let year = about.year.map(|y| y.to_string()).unwrap_or_default();
    [year.as_str(), &about.make, &about.model].iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}

/// One line of the list of presses; whether it was clicked.
pub fn row(ui: &mut Ui, doc: &Doc, p: &Palette, i: usize, on: bool) -> bool {
    let (Some(press), Some(f)) = (doc.rec.presses.get(i), doc.rec.press_frame(i)) else { return false };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), Sense::click());
    let name = doc.name_of_press(i);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Row, true, on, format!("{}, {name}, {}", i + 1, f.counter().unwrap_or_default())));
    let painter = ui.painter_at(rect);
    if on || response.hovered() {
        painter.rect_filled(rect, 8.0, if on { p.surface0 } else { p.base });
    }
    let y = rect.center().y;
    painter.text(Pos2::new(rect.left() + 10.0, y), Align2::LEFT_CENTER, seconds(press.start_us as f64), mono(12.0), p.subtext);
    painter.with_clip_rect(Rect::from_x_y_ranges(rect.left()..=rect.right() - 58.0, rect.y_range())).text(Pos2::new(rect.left() + 78.0, y), Align2::LEFT_CENTER, &name, bold(14.0), p.text);
    painter.text(Pos2::new(rect.right() - 10.0, y), Align2::RIGHT_CENTER, f.counter().unwrap_or_default(), mono(12.0), p.text);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
