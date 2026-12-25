//! The Live screen: what a radio hears, as it comes: the spectrum, its level, the bursts and the presses of
//! each remote on a time line that runs along, and two bursts up close. With several radios the time lines run
//! one under the other.

use crate::lanes::{self, Pick, NAMES, RULER};
use crate::library::Library;
use crate::radio::{Air, State};
use crate::radios::{Radios, Unit};
use crate::receiver::{self, Followed, Go, Sight, CLOSE_US, WINDOWS};
use crate::theme::{body as text, bold, mono, Flavour, Palette};
use crate::time::{seconds, View};
use crate::wave;
use eframe::egui::{self, Align2, Button, CentralPanel, CursorIcon, Margin, Panel, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui};
use kat_core::capture::RfModulation;
use std::path::PathBuf;

const LEVEL: f32 = 60.0;
const BURSTS: f32 = 42.0;
const REMOTE: f32 = 46.0;
/// At most this many remotes get a lane, the latest heard first.
const REMOTES: usize = 3;
/// The height of a burst up close.
const CLOSE: f32 = 104.0;
/// One of several radios: the line with its name, and the least height of all of it.
const HEAD: f32 = 30.0;
const LEAST: f32 = 236.0;

pub fn show(ui: &mut Ui, radios: &mut Radios, library: &Library, p: &Palette, flavour: Flavour, into: Option<&PathBuf>) -> Option<Go> {
    let mut go = None;
    Panel::right("live-side").exact_size(292.0).resizable(false).frame(egui::Frame::new().fill(p.mantle).inner_margin(Margin::same(16))).show(ui, |ui| {
        {
            let u = radios.front();
            let s = u.radio.shared();
            let press = u.sight.press(s.air.live.recording());
            receiver::heard(ui, p, &s.air, press, s.state, !s.found.as_ref().is_some_and(Vec::is_empty), library);
        }
        ui.add_space(8.0);
        go = receiver::side(ui, radios, p, into, false);
    });
    CentralPanel::default().frame(egui::Frame::new().fill(p.base)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if tools(ui, radios, p) {
            go = Some(Go::Clear);
        }
        let look = |ui: &mut Ui, u: &mut Unit, high: f32, alone: bool| {
            let Unit { radio, sight, .. } = u;
            let s = radio.shared();
            let air = &s.air;
            let passed = f64::from(ui.input(|i| i.stable_dt).min(0.2));
            let view = sight.time(air, s.state == State::On, passed);
            let sent: Vec<(u64, u64)> = s.sent.iter().map(|s| (s.start_us, s.end_us)).chain(s.sending.iter().map(|(_, _, since)| (air.now_us.saturating_sub(since.elapsed().as_micros() as u64), air.now_us))).collect();
            // (While none was looked for yet there may be one.)
            let empty = if s.found.as_ref().is_some_and(Vec::is_empty) { "No radio is plugged in" } else { "Press Start to listen" };
            let pick = lanes(ui, air, sight, library, p, flavour, &view, s.samples, &sent, high, empty);
            if let Some(pick) = &pick {
                sight.chosen = Some(pick.press);
            }
            if alone {
                close_up(ui, air, sight, p);
            }
            pick
        };
        if !radios.several() {
            let high = ui.available_height() - 2.0 * CLOSE - 44.0;
            if let Some(pick) = look(ui, radios.front_mut(), high, true).filter(|k| k.twice) {
                go = Some(Go::Capture(pick.press));
            }
            return;
        }
        let high = (ui.available_height() / radios.all.len() as f32).max(LEAST);
        let mut show = None;
        egui::ScrollArea::vertical().id_salt("radios").auto_shrink([false, false]).show(ui, |ui| {
            for i in 0..radios.all.len() {
                let on = radios.is_front(i);
                let u = &mut radios.all[i];
                ui.push_id(u.number, |ui| {
                    if head(ui, u, on, p) {
                        show = Some((i, None));
                    }
                    if let Some(pick) = look(ui, u, high - HEAD, false) {
                        show = Some((i, Some(pick).filter(|k| k.twice)));
                    }
                });
            }
        });
        if let Some((i, pick)) = show {
            radios.show(i);
            go = pick.map(|k| Go::Capture(k.press)).or(go);
        }
    });
    go
}

/// The line over the lanes of one of several radios; whether it was clicked, to have it in front.
fn head(ui: &mut Ui, u: &Unit, on: bool, p: &Palette) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), HEAD), Sense::click());
    let (state, name) = (u.state(), u.name());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, format!("Show {name}")));
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, if on { p.tint(p.mauve, 0.2) } else { p.crust });
    receiver::light(ui, p, rect.left_center() + egui::vec2(20.0, 0.0), state);
    let presses = u.radio.shared().air.live.recording().presses.len();
    let many = if presses == 1 { "1 press".to_string() } else { format!("{presses} presses") };
    let end = painter.text(rect.right_center() - egui::vec2(16.0, 0.0), Align2::RIGHT_CENTER, many, text(13.0), p.subtext).left();
    let painter = painter.with_clip_rect(rect.with_max_x(end - 10.0));
    let next = painter.text(rect.left_center() + egui::vec2(34.0, 0.0), Align2::LEFT_CENTER, u.radio.place(), crate::theme::mono_bold(14.0), p.text).right();
    let name = if state == State::Off { format!("{name}, stopped") } else { name };
    painter.text(Pos2::new(next + 14.0, rect.center().y), Align2::LEFT_CENTER, name, text(14.0), p.subtext);
    response.clicked()
}

/// The buttons over the lanes. Whether what was heard is to be forgotten.
fn tools(ui: &mut Ui, radios: &mut Radios, p: &Palette) -> bool {
    let mut clear = false;
    egui::Frame::new().inner_margin(Margin::symmetric(16, 9)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.horizontal_wrapped(|ui| {
            if !radios.several() {
                let radio = &radios.front().radio;
                let rate = radio.shared().air.rows.as_ref().filter(|r| r.count > 0).map(|r| r.rate);
                let wide = rate.map_or(String::new(), |rate| format!(", {} wide", lanes::width(f64::from(rate))));
                ui.label(RichText::new(format!("{}{wide}", radio.place())).font(bold(16.0)));
            }
            // (Of several each has a line of its own below.)
            receiver::add(ui, radios);
            ui.add_space(6.0);
            let window = radios.front().sight.window;
            let at = WINDOWS.iter().position(|w| *w >= window).unwrap_or(WINDOWS.len() - 1);
            let mut wanted = None;
            if ui.add_enabled(at + 1 < WINDOWS.len(), Button::new("Zoom out")).clicked() {
                wanted = Some(WINDOWS[at + 1]);
            }
            if ui.add_enabled(at > 0, Button::new("Zoom in")).clicked() {
                wanted = Some(WINDOWS[at - 1]);
            }
            let latest = ui.button("Latest press").on_hover_text("Follow what comes in").clicked();
            let any = radios.all.iter().any(|u| u.radio.shared().air.now_us > 0);
            clear = ui.add_enabled(any, Button::new("Clear")).on_hover_text("Begin anew. What was heard so far can be had back").clicked();
            for u in &mut radios.all {
                u.sight.window = wanted.unwrap_or(window);
                if latest {
                    u.sight.chosen = None;
                }
            }
            lanes::at_the_end(ui, p, &format!("last {window:.0} s"));
        });
    });
    clear
}

#[allow(clippy::too_many_arguments)]
fn lanes(ui: &mut Ui, air: &Air, sight: &mut Sight, library: &Library, p: &Palette, flavour: Flavour, view: &View, samples: bool, sent: &[(u64, u64)], high: f32, empty: &str) -> Option<Pick> {
    let rec = air.live.recording();
    // The remotes heard within the time on screen, the latest first; a remote's lane stays while it is there.
    let mut remotes: Vec<_> = rec.remotes().into_iter().filter(|r| r.2.last().is_some_and(|&i| rec.presses[i].end_us as f64 > view.start)).collect();
    remotes.sort_by_key(|r| std::cmp::Reverse(r.2.last().map(|&i| rec.presses[i].start_us)));
    // With little room the level makes way first, then all remotes but the latest.
    let tight = high < 400.0;
    remotes.truncate(if tight { 1.max(((high - LEAST) / REMOTE) as usize + 1).min(REMOTES) } else { REMOTES });
    remotes.sort_by_key(|r| r.2.first().copied());
    let with_level = samples && !tight;
    let fixed = RULER + if with_level { LEVEL } else { 0.0 } + BURSTS + REMOTE * remotes.len().max(1) as f32;
    let main = (high - fixed).max(if tight { 60.0 } else { 110.0 });
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), fixed + main), Sense::hover());
    let body = Rect::from_min_max(Pos2::new(rect.left() + NAMES, rect.top()), rect.max);
    let mut top = rect.top() + RULER;
    let mut lane = |h: f32| {
        let r = Rect::from_min_max(Pos2::new(rect.left(), top), Pos2::new(rect.right(), top + h));
        top += h;
        r
    };
    let picture = lane(main);
    let level = with_level.then(|| lane(LEVEL));
    let bursts = lane(BURSTS);
    let rows: Vec<Rect> = (0..remotes.len().max(1)).map(|_| lane(REMOTE)).collect();

    let painter = ui.painter_at(rect);
    let mut all = vec![picture, bursts];
    all.extend(level);
    all.extend(&rows);
    lanes::frame(&painter, p, view, rect, &all);
    let draw = painter.with_clip_rect(body.intersect(ui.clip_rect()));
    let inside = |r: Rect| Rect::from_x_y_ranges(body.x_range(), r.y_range());
    lanes::name(&painter, p, bursts, "Bursts", "");
    for (lane, term) in [(Some(picture), if samples { "Spectrum" } else { "Carrier" }), (level, "Level"), (Some(bursts), "Bursts")] {
        if let Some(lane) = lane {
            crate::words::explain_at(ui, lanes::name_at(lane), term);
        }
    }
    if remotes.is_empty() {
        lanes::name(&painter, p, rows[0], "Remotes", "");
    }
    match (&air.rows, samples) {
        (Some(spectrum), true) if spectrum.count > 0 => {
            lanes::name(&painter, p, picture, "Spectrum", if spectrum.hops { "± MHz" } else { "MHz" });
            let area = inside(picture).shrink2(egui::vec2(0.0, 1.0));
            let band = spectrum.band();
            sight.fall.update(ui.ctx(), spectrum, sight.look(flavour));
            sight.fall.paint(&draw, spectrum, area, view, &band, false);
            lanes::frequencies(&painter, p, &band, area);
            if let Some(r) = level {
                lanes::name(&painter, p, r, "Level", "dB");
                loudness(&draw, &painter, p, spectrum, view, inside(r).shrink2(egui::vec2(0.0, 6.0)));
            }
            let pointer = ui.interact(area, ui.scope_id().with("spectrum"), Sense::hover()).on_hover_cursor(CursorIcon::Crosshair);
            if let Some(at) = pointer.hover_pos() {
                let us = view.time(at.x, body);
                let hz = lanes::frequency_at(&band, area, at.y) + spectrum.zero_at(us);
                lanes::pointed(&draw, p, at + egui::vec2(12.0, 12.0), body, format!("{:.3} MHz at {}", hz / 1e6, seconds(us)));
            }
        }
        (_, false) if air.now_us > 0 => {
            lanes::name(&painter, p, picture, "Carrier", "");
            wave::draw(&draw, rec, view, inside(picture).shrink2(egui::vec2(0.0, main * 0.25)), p.mauve, 1.4);
        }
        _ => {
            lanes::name(&painter, p, picture, "Spectrum", "MHz");
            if let Some(r) = level {
                lanes::name(&painter, p, r, "Level", "dB");
            }
            draw.text(inside(picture).center(), Align2::CENTER_CENTER, empty, text(16.0), p.subtext);
        }
    }
    lanes::bursts(&draw, p, rec, view, body, bursts);
    // While something was sent nothing was heard.
    for &(a, z) in sent.iter().filter(|(a, z)| (*a as f64) < view.end() && *z as f64 > view.start) {
        let r = Rect::from_x_y_ranges(view.x(a as f64, body)..=view.x(z as f64, body).max(view.x(a as f64, body) + 5.0), bursts.top() + 7.0..=bursts.bottom() - 7.0);
        lanes::cell(&draw, p, r, p.peach, "Sent", bold(13.0));
    }
    let chosen = sight.press(rec);
    let mut out = None;
    for ((protocol, number, presses), r) in remotes.iter().zip(&rows) {
        let place = Pos2::new(rect.left() + 16.0, r.center().y);
        match library.name_of(protocol, number.as_deref(), &air.id) {
            // Cut where the lane begins.
            Some(name) => painter.with_clip_rect(Rect::from_min_max(r.min, Pos2::new(body.left() - 6.0, r.bottom()))).text(place, Align2::LEFT_CENTER, name, bold(13.0), p.text),
            None => painter.text(place, Align2::LEFT_CENTER, number.as_ref().unwrap_or(protocol), crate::theme::mono_bold(13.0), p.text),
        };
        out = out.or(lanes::presses(ui, &draw, p, rec, presses, view, body, *r, chosen));
    }
    out
}

/// The whole band's level over time.
fn loudness(draw: &egui::Painter, beside: &egui::Painter, p: &Palette, rows: &crate::radio::Rows, view: &View, area: Rect) {
    let shown: Vec<_> = rows.kept().rev().map(|n| rows.row(n).0).take_while(|a| a.end_us as f64 > view.start).collect();
    let (low, high) = shown.iter().fold((f32::MAX, f32::MIN), |(a, b), r| (a.min(r.level_db), b.max(r.level_db)));
    if shown.is_empty() {
        return;
    }
    // At least 20 dB high, so that quiet noise stays quiet.
    let high = high.max(low + 20.0);
    let points: Vec<Pos2> = shown
        .iter()
        .map(|r| {
            let x = view.x((r.start_us + r.end_us) as f64 / 2.0, area);
            Pos2::new(x, area.bottom() - (r.level_db - low) / (high - low) * area.height())
        })
        .collect();
    draw.add(Shape::line(points, Stroke::new(1.5, p.teal)));
    lanes::between(beside, p, area, low, high);
}

/// The first two bursts of the press that is told about, a few milliseconds of each.
fn close_up(ui: &mut Ui, air: &Air, sight: &mut Sight, p: &Palette) {
    let rec = air.live.recording();
    let height = ui.available_height();
    if height < CLOSE {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    let shown: Vec<usize> = match sight.press(rec) {
        Some(i) => {
            let press = &rec.presses[i];
            // With the ones around it that nothing read.
            let near = press.start_us.saturating_sub(100_000)..press.end_us + 100_000;
            (0..rec.bursts.len()).filter(|&b| rec.bursts[b].start_us < near.end && rec.bursts[b].end_us > near.start).take(2).collect()
        }
        None => (0..rec.bursts.len()).rev().take(2).rev().collect(),
    };
    let followed: Vec<usize> = shown.into_iter().filter(|&b| sight.follow(air, b).is_some()).collect();
    let title = match (followed.len(), sight.press(rec).is_some()) {
        (0, _) => return,
        (1, true) => "A burst of this press, 8 ms of it",
        (_, true) => "Two bursts of this press, 8 ms of each",
        (1, false) => "The last burst, 8 ms of it",
        (_, false) => "The last two bursts, 8 ms of each",
    };
    painter.text(rect.left_top() + egui::vec2(16.0, 22.0), Align2::LEFT_CENTER, title, bold(16.0), p.text);
    let tall = ((height - 44.0) / 2.0).min(150.0);
    for (n, b) in followed.into_iter().enumerate() {
        let r = Rect::from_min_size(rect.left_top() + egui::vec2(0.0, 44.0 + n as f32 * tall), egui::vec2(rect.width(), tall));
        let burst = rec.bursts[b].clone();
        let Some(f) = sight.follow(air, b) else { continue };
        one(&painter, p, r, f, &burst);
    }
}

fn one(painter: &egui::Painter, p: &Palette, r: Rect, f: &Followed, burst: &kat_core::recording::Burst) {
    let names = Rect::from_min_max(r.min, Pos2::new(r.left() + NAMES, r.bottom()));
    painter.rect_filled(names, 0.0, p.mantle);
    painter.hline(r.x_range(), r.top(), Stroke::new(1.0, p.surface0));
    painter.vline(names.right(), r.y_range(), Stroke::new(1.0, p.surface0));
    let fm = f.path == RfModulation::FM;
    lanes::name(painter, p, r, if fm { "Frequency" } else { "Level" }, if burst.frame.is_some() { "read" } else { "not read" });
    let body = Rect::from_min_max(Pos2::new(names.right(), r.top() + 10.0), Pos2::new(r.right(), r.bottom() - 10.0));
    let view = View { start: f.from, width: CLOSE_US };
    let us = |i: usize| f.start_us + i as f64 * f.trace.step_us;
    let first = ((view.start - f.start_us) / f.trace.step_us).max(0.0) as usize;
    let count = (view.width / f.trace.step_us) as usize + 2;
    let Some(shown) = f.trace.values.get(first..(first + count).min(f.trace.values.len())).filter(|v| v.len() > 1) else { return };
    // Both tones with room around them, or from off to on.
    let (low, high) = if fm {
        let d = burst.deviation_hz.unwrap_or(20_000.0) * 1.7;
        (-d, d)
    } else {
        (-0.08, 1.08)
    };
    let y = |v: f32| body.bottom() - (v.clamp(low, high) - low) / (high - low) * body.height();
    let points: Vec<Pos2> = shown.iter().enumerate().map(|(i, &v)| Pos2::new(view.x(us(first + i), body), y(v))).collect();
    let color = if burst.frame.is_some() { p.mauve } else { p.peach };
    painter.with_clip_rect(body.expand2(egui::vec2(0.0, 8.0))).add(Shape::line(points, Stroke::new(1.5, color)));
    let mut words = burst.carrier_hz.map_or(String::new(), |hz| format!("{:.3} MHz", f64::from(hz) / 1e6));
    if let Some(d) = burst.deviation_hz.filter(|_| fm) {
        words += &format!(" ±{:.1} kHz", d / 1e3);
    }
    let galley = painter.layout_no_wrap(words, mono(12.0), p.text);
    let ground = Rect::from_min_size(Pos2::new(r.right() - galley.size().x - 30.0, r.top() + 8.0), galley.size() + egui::vec2(18.0, 6.0));
    painter.rect_filled(ground, 6.0, p.surface0);
    painter.galley(ground.min + egui::vec2(9.0, 3.0), galley, p.text);
}
