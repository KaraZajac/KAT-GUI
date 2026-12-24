//! The Capture screen: one recording's carrier with its bits, bytes and frames in lanes under it, and
//! the next press lined up below.

use crate::bench::Is;
use crate::doc::Doc;
use crate::lanes::{self, cell, NAMES, RULER};
use crate::library::Library;
use crate::protocols;
use crate::reverse::colored;
use crate::session;
use crate::theme::{body, bold, facts, mono, mono_bold, tag, warning, Palette};
use crate::time::{length, seconds, View};
use crate::wave;
use eframe::egui::{self, Align2, Button, CentralPanel, Color32, CursorIcon, Key, Margin, Panel, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, Ui};
use kat_core::lines::Line;
use kat_core::recording::Kind;
use std::rc::Rc;

/// Bits get a box each when they are at least this wide (points), and their value written in it a
/// little later.
const BIT_BOX: f64 = 7.0;
const LANE: f32 = 44.0;
/// Room for the whole session under the lanes.
const OVERVIEW: f32 = 118.0;

/// What a button of the screen leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Go {
    /// Change the press in view, and send it.
    Edit,
    /// Save it to a file of its own.
    Save,
    /// Read about this protocol.
    Protocol(String),
}

/// `saves`: there is a folder to save to.
pub fn show(ui: &mut Ui, doc: &mut Doc, library: &Library, p: &Palette, saves: bool) -> Option<Go> {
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
        go = tools(ui, doc, p, saves).or(go.take());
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
            ui.add(egui::Label::new(RichText::new("A receiver learns it like any remote: put the receiver into its learning mode, then send the code on Edit.").color(p.subtext)).wrap());
        }
    });
}

fn keys(ui: &mut Ui, doc: &mut Doc) {
    if ui.memory(|m| m.focused().is_some()) {
        return;
    }
    let total = doc.total();
    let (closer, further, before, after) = ui.input(|i| {
        (i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals), i.key_pressed(Key::Minus), i.key_pressed(Key::ArrowLeft), i.key_pressed(Key::ArrowRight))
    });
    if closer {
        doc.view.zoom(0.5, 0.5, total);
    }
    if further {
        doc.view.zoom(2.0, 0.5, total);
    }
    if let Some(press) = doc.press() {
        if before && press > 0 {
            doc.go_to(press - 1);
        }
        if after && press + 1 < doc.rec.presses.len() {
            doc.go_to(press + 1);
        }
    }
}

fn tools(ui: &mut Ui, doc: &mut Doc, p: &Palette, saves: bool) -> Option<Go> {
    let total = doc.total();
    let mut go = None;
    egui::Frame::new().inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.horizontal_wrapped(|ui| {
            let press = doc.press();
            if ui.button("Zoom out").clicked() {
                doc.view.zoom(2.0, 0.5, total);
            }
            if ui.button("Zoom in").clicked() {
                doc.view.zoom(0.5, 0.5, total);
            }
            if ui.add_enabled(press.is_some(), Button::new("One burst")).clicked() {
                doc.show_burst(press.unwrap_or(0));
            }
            if ui.add_enabled(press.is_some(), Button::new("One press")).clicked() {
                doc.show_press(press.unwrap_or(0));
            }
            if ui.button("Everything").clicked() {
                doc.view = View::all(total);
            }
            let fill = if doc.compare { p.tint(p.peach, 0.28) } else { p.base };
            if ui.add_enabled(doc.rec.presses.len() > 1, Button::new("Compare with next press").fill(fill)).clicked() {
                doc.compare = !doc.compare;
            }
            if ui.button("Change and send").on_hover_text("Change its bits, or send it as it is").clicked() {
                go = Some(Go::Edit);
            }
            if ui.add_enabled(saves, Button::new("Save press")).on_hover_text("To a file of its own: a .fob of KAT, or a .sub for a Flipper").clicked() {
                go = Some(Go::Save);
            }
            lanes::at_the_end(ui, p, &format!("{} shown", length(doc.view.width)));
        });
    });
    go
}

/// The frame of the next press that stands where `frame` does in its own, and how much later it is.
struct Partner {
    press: usize,
    frame: usize,
    later: f64,
}

fn partner(doc: &mut Doc) -> Option<Partner> {
    let press = doc.press()?;
    let last = doc.rec.presses.len() - 1;
    let other = if press < last { press + 1 } else { press.checked_sub(1)? };
    let frame = doc.frame_in_view(press)?;
    let place = doc.rec.presses[press].frames.iter().position(|&i| i == frame)?;
    let there = &doc.rec.presses[other].frames;
    let partner = *there.get(place).or(there.last())?;
    // Line up the first bits when both are known, else the frames.
    let start = |doc: &mut Doc, i: usize| {
        let bits = doc.line(i).and_then(|l| l.frame().first().map(|s| s.start_us));
        (bits, doc.rec.frames[i].start_us)
    };
    let (a, b) = (start(doc, frame), start(doc, partner));
    let later = match (a.0, b.0) {
        (Some(a), Some(b)) => b as f64 - a as f64,
        _ => b.1 as f64 - a.1 as f64,
    };
    Some(Partner { press: other, frame: partner, later })
}

fn lanes(ui: &mut Ui, doc: &mut Doc, p: &Palette) {
    let height = (ui.available_height() - OVERVIEW).max(260.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::hover());
    let partner = doc.compare.then(|| partner(doc)).flatten();
    // The carriers share the height the other lanes leave.
    let shown = [("Bits", p.blue, doc.lanes.bits), ("Bytes", p.green, doc.lanes.bytes), ("Fields", p.yellow, doc.lanes.fields), ("Frame", p.teal, doc.lanes.frame)];
    let fixed = RULER + LANE * (shown.len() + usize::from(partner.is_some())) as f32;
    let left = (height - fixed).max(100.0);
    let tall = if partner.is_some() { left * 0.55 } else { left };
    let mut top = rect.top() + RULER;
    let mut lane = |h: f32| {
        let r = Rect::from_min_max(Pos2::new(rect.left(), top), Pos2::new(rect.right(), top + h));
        top += h;
        r
    };
    let carrier = lane(tall);
    let decoded: Vec<Rect> = shown.iter().map(|_| lane(LANE)).collect();
    let next = partner.as_ref().map(|_| (lane(left - tall), lane(LANE)));

    let body = Rect::from_min_max(Pos2::new(rect.left() + NAMES, rect.top()), rect.max);
    let response = ui.interact(body, ui.scope_id().with("carrier"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Crosshair);
    navigate(ui, doc, &response, body);

    let painter = ui.painter_at(rect);
    let mut all = vec![carrier];
    all.extend(&decoded);
    all.extend(next.iter().flat_map(|(a, b)| [*a, *b]));
    lanes::frame(&painter, p, &doc.view, rect, &all);
    let press = doc.press();
    let which = |i: Option<usize>| i.map_or_else(String::new, |i| format!("press {}", i + 1));
    lanes::name(&painter, p, carrier, "Carrier", &which(press));
    if let (Some((a, b)), Some(other)) = (next, &partner) {
        lanes::name(&painter, p, a, "Carrier", &which(Some(other.press)));
        lanes::name(&painter, p, b, "Bytes", "");
    }
    for ((title, color, on), r) in shown.iter().zip(&decoded) {
        toggle(ui, doc, p, title, *color, *on, *r);
    }

    let draw = painter.with_clip_rect(body.intersect(ui.clip_rect()));
    let line_of = |lane: Rect| Rect::from_x_y_ranges(body.x_range(), lane.top() + 46.0..=(lane.bottom() - 20.0).max(lane.top() + 60.0));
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
    decoded_lanes(&draw, doc, p, &view, body, &[decoded[0], decoded[1], decoded[3]], [shown[0].2, shown[1].2, shown[3].2]);
    if doc.lanes.fields {
        fields(ui, &draw, doc, p, &view, body, decoded[2]);
    }
    if let (Some((a, b)), Some(other)) = (next, partner) {
        let shifted = View { start: view.start + other.later, width: view.width };
        wave::draw(&draw, &doc.rec, &shifted, line_of(a), p.peach, 1.8);
        let mine: Vec<u8> = press.and_then(|i| doc.frame_in_view(i)).and_then(|i| doc.line(i)).map(|l| l.bytes().iter().map(|b| b.value).collect()).unwrap_or_default();
        if let Some(line) = doc.line(other.frame) {
            // From the end: the first bytes of either can be missing.
            let later = mine.len() as isize - line.bytes().len() as isize;
            let same = |i: usize, v: u8| usize::try_from(i as isize + later).ok().and_then(|k| mine.get(k)) == Some(&v);
            bytes(&draw, p, &line, &shifted, body, b, &|i, v| if same(i, v) { p.green } else { p.peach });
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
    let response = ui.interact(rect, ui.scope_id().with(("lane", title)), Sense::click()).on_hover_text(if on { "Hide" } else { "Show" });
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, title));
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

fn decoded_lanes(draw: &egui::Painter, doc: &mut Doc, p: &Palette, view: &View, body: Rect, rects: &[Rect], on: [bool; 3]) {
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
            parts(draw, p, f, line.as_ref(), view, body, whole(rects[2]));
        }
        let Some(line) = line else { continue };
        if on[0] {
            bits(draw, p, &line, view, body, rects[0]);
        }
        if on[1] {
            bytes(draw, p, &line, view, body, rects[1], &|_, _| p.green);
        }
    }
}

/// What the bits are, as Reverse has them: the fields with a name, the checksums and whether they hold, and what the others
/// do from press to press. For a signal that no decoder reads as well.
fn fields(ui: &Ui, draw: &egui::Painter, doc: &mut Doc, p: &Palette, view: &View, body: Rect, lane: Rect) {
    let Some(topic) = doc.topic(ui.ctx()) else { return };
    let Some(taken) = doc.take_bench(ui.ctx(), topic) else { return };
    let Some(mut b) = taken else { return };
    b.look_for_checks(ui.ctx());
    let rec = doc.rec.clone();
    let shown = colored(&b, p);
    let y = lane.top() + 6.0..=lane.bottom() - 6.0;
    let at = |from: f64, to: f64| Rect::from_x_y_ranges(view.x(from, body)..=view.x(to, body), y.clone());
    for row in 0..b.slices.len() {
        let pulses = b.slices[row].pulses.clone();
        let (from, to) = (rec.starts[pulses.start] as f64, rec.starts[pulses.end] as f64);
        if to < view.start || from > view.end() {
            continue;
        }
        if at(from, to).width() < 60.0 {
            cell(draw, p, at(from, to), p.surface2, "", mono(12.0));
            continue;
        }
        let (bits, first) = (b.places(&rec, row), b.table.rows[row].at);
        let place = |c: usize| c.checked_sub(first).and_then(|i| bits.get(i));
        for (f, color) in &shown {
            let (Some(a), Some(z)) = (place(f.first.max(first)), place(f.last)) else { continue };
            let r = at(a.0, z.1).shrink2(egui::vec2(0.75, 0.0));
            if r.right() < body.left() || r.left() > body.right() {
                continue;
            }
            let value = b.value(row, (f.first, f.last));
            // A checksum says whether it holds here.
            let holds = if let Is::Check(i) = f.is { b.holds(row, i) } else { None };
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
}

fn bits(draw: &egui::Painter, p: &Palette, line: &Line, view: &View, body: Rect, lane: Rect) {
    let all = line.frame();
    let (Some(first), Some(last)) = (all.first(), all.last()) else { return };
    let y = lane.top() + 8.0..=lane.bottom() - 8.0;
    let wide = (last.end_us - first.start_us) as f64 / all.len() as f64 / view.width * f64::from(body.width());
    if wide < BIT_BOX {
        let r = Rect::from_x_y_ranges(view.x(first.start_us as f64, body)..=view.x(last.end_us as f64, body), y);
        cell(draw, p, r, p.blue, &format!("{} bits", all.len()), mono(13.0));
        return;
    }
    for s in all {
        let r = Rect::from_x_y_ranges(view.x(s.start_us as f64, body)..=view.x(s.end_us as f64, body), y.clone());
        if r.right() < body.left() || r.left() > body.right() {
            continue;
        }
        if s.bit {
            draw.rect_filled(r, 0.0, p.tint(p.blue, 0.32));
        }
        draw.vline(r.left(), r.y_range(), Stroke::new(1.0, p.blue));
        if r.width() >= 9.0 {
            draw.text(r.center(), Align2::CENTER_CENTER, if s.bit { "1" } else { "0" }, mono(13.0), p.text);
        }
    }
    draw.vline(view.x(last.end_us as f64, body), y, Stroke::new(1.0, p.blue));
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
fn parts(draw: &egui::Painter, p: &Palette, f: &kat_core::recording::Frame, line: Option<&Rc<Line>>, view: &View, body: Rect, whole: Rect) {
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
    if f.end_us > last + 1_000 {
        part(last, f.end_us, p.surface2, "");
    }
}

/// The whole recording, with the part on screen marked, and a button for each press.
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

        let chosen = doc.press();
        let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 42.0), Sense::hover());
        // Each press by its button's name, or all of them by number where the names have no room.
        let chips: Vec<(Rect, [String; 2])> = (0..doc.rec.presses.len())
            .map(|i| {
                let x = all.x(doc.rec.presses[i].start_us as f64, row);
                let end = doc.rec.presses.get(i + 1).map_or(row.right(), |n| all.x(n.start_us as f64, row));
                let chip = Rect::from_min_max(Pos2::new(x, row.top() + 10.0), Pos2::new((end - 5.0).min(x + 130.0).min(row.right()), row.bottom()));
                (chip, [doc.rec.press_frame(i).map(|f| f.button_label()).unwrap_or_default(), (i + 1).to_string()])
            })
            .collect();
        let font = body(13.0);
        let wording = lanes::wording(ui.painter(), &font, 8.0, &chips);
        let mut go = None;
        for (i, (chip, words)) in chips.iter().enumerate() {
            let on = Some(i) == chosen;
            // Presses too close for a button are reached from the list on the right.
            if !lanes::fits(ui.painter(), &font, 8.0, *chip, &words[wording]) {
                painter_tick(ui, p, *chip, on);
                continue;
            }
            let button = Button::new(RichText::new(&words[wording]).font(font.clone())).fill(if on { p.tint(p.mauve, 0.28) } else { p.base }).stroke(Stroke::new(1.0, if on { p.mauve } else { p.surface1 }));
            let response = ui.scope(|ui| { ui.spacing_mut().button_padding.x = 2.0; ui.put(*chip, button) }).inner;
            let response = response.accessible_name(format!("Go to press {}: {}", i + 1, words[0]));
            if response.on_hover_text(&words[0]).clicked() {
                go = Some(i);
            }
        }
        if let Some(i) = go {
            doc.go_to(i);
        }
    });
}

fn painter_tick(ui: &Ui, p: &Palette, at: Rect, on: bool) {
    let r = Rect::from_min_size(at.min, egui::vec2(3.0, 18.0));
    ui.painter().rect_filled(r, 1.0, if on { p.mauve } else { p.surface2 });
}

/// The press in view, all presses, and the notes.
fn side(ui: &mut Ui, doc: &mut Doc, library: &Library, p: &Palette, go: &mut Option<Go>) {
    let press = doc.press();
    match press.and_then(|i| doc.rec.press_frame(i).cloned()) {
        Some(f) => {
            ui.label(RichText::new(f.button_label()).font(bold(28.0)));
            if let Some(name) = library.name_of(&f.protocol, f.remote().as_deref(), doc.id()) {
                ui.add(egui::Label::new(RichText::new(name).font(bold(16.0))).truncate());
            }
            egui::Grid::new("press").num_columns(2).spacing([14.0, 9.0]).min_row_height(22.0).show(ui, |ui| {
                let label = |ui: &mut Ui, text: &str| ui.label(RichText::new(text).color(p.subtext));
                if let Some(remote) = f.remote() {
                    label(ui, "Remote");
                    tag(ui, p, &remote, p.blue);
                    ui.end_row();
                }
                if let Some(counter) = f.counter() {
                    label(ui, "Counter");
                    tag(ui, p, &counter, p.green);
                    ui.end_row();
                }
                label(ui, "Check");
                ui.label(match f.check {
                    Some(true) => "Holds",
                    Some(false) => "Fails",
                    None if kat_core::protocols::has_checksum(&f.protocol) => "Not in this frame",
                    None => "This protocol has none",
                });
                ui.end_row();
                label(ui, "Protocol");
                if protocols::link(ui, p, &f.protocol) {
                    *go = Some(Go::Protocol(f.protocol.clone()));
                }
                ui.end_row();
                if let Some(car) = doc.rec.about.as_ref().map(car_of).filter(|c| !c.is_empty()) {
                    label(ui, "Car");
                    ui.add(egui::Label::new(car).wrap());
                    ui.end_row();
                }
            });
        }
        None => {
            ui.label(RichText::new("No remote found").font(bold(22.0)));
            ui.add(egui::Label::new("None of KAT's decoders reads this recording. The carrier is there to look at.").wrap());
        }
    }
    if let Some(note) = doc.rec.note.clone() {
        warning(ui, p, &note);
    }
    if matches!(&doc.rec.kind, Kind::Iq(i) if !(i.centre_stated && i.rate_stated)) {
        session::settings(ui, doc, p);
    }
    if doc.rec.kind == Kind::Key {
        ui.add_space(2.0);
    } else if doc.rec.presses.is_empty() {
        facts(ui, p, "file", &[("Frequency", format!("{:.3} MHz", f64::from(doc.rec.frequency) / 1e6)), ("Length", length(doc.total()))]);
    } else {
        ui.add_space(6.0);
        ui.label(RichText::new("Presses").font(bold(14.0)));
        let room = (ui.available_height() - 150.0).max(120.0);
        let mut go = None;
        ScrollArea::vertical().id_salt("presses").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for i in 0..doc.rec.presses.len() {
                if row(ui, doc, p, i, Some(i) == press) {
                    go = Some(i);
                }
            }
        });
        if let Some(i) = go {
            doc.go_to(i);
        }
    }
    ui.add_space(6.0);
    let title = ui.label(RichText::new("Notes").font(bold(14.0)));
    let size = egui::vec2(ui.available_width(), ui.available_height().max(60.0));
    let edit = egui::TextEdit::multiline(&mut doc.notes.text).hint_text(RichText::new("What did you press, and where was the key?").color(p.subtext)).margin(Margin::same(10));
    if ui.add_sized(size, edit).labelled_by(title.id).changed() {
        doc.touch();
    }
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
    let name = f.button_label();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, format!("Press {}: {name}", i + 1)));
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
