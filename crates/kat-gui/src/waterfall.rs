//! The Waterfall screen: the band as it is now, and under it the last seconds of it, the newest on top,
//! with the presses that were read marked where they were sent.

use crate::lanes;
use crate::radio::{Rows, State};
use crate::radios::{Radios, Unit};
use crate::receiver::{self, Go, Sight};
use crate::theme::{body as text, bold, mono, toggle, Flavour, Palette};
use crate::time::{ticks, View};
use eframe::egui::{self, Align2, Button, CentralPanel, CursorIcon, Margin, Panel, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui};
use kat_core::recording::Recording;
use std::path::PathBuf;

const CHART: f32 = 178.0;
const AXIS: f32 = 28.0;
/// The most the band is zoomed.
const ZOOMS: [f64; 4] = [1.0, 2.0, 4.0, 8.0];
const LINES: [&str; 3] = ["Now", "Peaks", "Noise"];

pub fn show(ui: &mut Ui, radios: &mut Radios, p: &Palette, flavour: Flavour, into: Option<&PathBuf>) -> Option<Go> {
    let mut go = None;
    Panel::right("fall-side").exact_size(292.0).resizable(false).frame(egui::Frame::new().fill(p.mantle).inner_margin(Margin::same(16))).show(ui, |ui| {
        go = receiver::side(ui, radios, p, into, true);
    });
    let mut tune = None;
    CentralPanel::default().frame(egui::Frame::new().fill(p.base)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        // Of several radios the one in front is shown.
        if radios.several() {
            egui::Frame::new().inner_margin(Margin { left: 16, right: 16, top: 10, bottom: 0 }).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| receiver::tabs(ui, radios, p));
            });
        }
        let Unit { radio, sight, .. } = radios.front_mut();
        let listens = radio.place();
        let s = radio.shared();
        let on = s.state == State::On;
        let passed = f64::from(ui.input(|i| i.stable_dt).min(0.2));
        let time = sight.time(&s.air, on, passed);
        let Some(rows) = s.air.rows.as_ref().filter(|r| r.count > 0 && s.samples) else {
            let words = match (s.samples, s.found.as_ref().is_some_and(Vec::is_empty)) {
                (false, _) => "A Flipper gives pulses, not a spectrum. Its presses are on Timeline.",
                (_, true) => "No radio is plugged in",
                _ => "Press Start to listen",
            };
            ui.painter().text(ui.available_rect_before_wrap().center(), Align2::CENTER_CENTER, words, text(16.0), p.subtext);
            return;
        };
        let whole = rows.band();
        let width = whole.width / sight.zoom;
        // The radio has been tuned to somewhere else: what is asked for is an eighth of the band above its middle.
        if !(whole.start..whole.end()).contains(&sight.middle) {
            sight.middle = whole.middle() + whole.width / 8.0;
        }
        let middle = if sight.zoom > 1.0 { sight.middle.clamp(whole.start + width / 2.0, whole.end() - width / 2.0) } else { whole.middle() };
        let band = View { start: middle - width / 2.0, width };
        let place = if rows.hops { listens } else { format!("{:.3} MHz", band.middle() / 1e6) };
        let pointed = tools(ui, sight, p, &whole, &place);
        let (chart, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), CHART), Sense::hover());
        draw_chart(ui, sight, p, rows, &band, chart);
        let (axis, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), AXIS), Sense::hover());
        draw_axis(ui, p, &band, axis);
        // The frequency that was asked for: a radio is tuned beside it.
        let asked = s.air.tuned_hz.map(|hz| if rows.hops { 0.0 } else { f64::from(hz) });
        if let Some(hz) = asked.filter(|hz| (band.start..band.end()).contains(hz)) {
            let at = Pos2::new(band.x(hz, axis), axis.top());
            let tip = [at, at + egui::vec2(-5.0, 7.0), at + egui::vec2(5.0, 7.0)];
            ui.painter().add(Shape::convex_polygon(tip.to_vec(), p.mauve, Stroke::NONE));
            ui.painter().vline(at.x, chart.y_range(), Stroke::new(1.0, p.mauve.gamma_multiply(0.35)));
        }
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click());
        let response = response.on_hover_cursor(CursorIcon::Crosshair);
        sight.fall.update(ui.ctx(), rows, sight.look(flavour));
        let painter = ui.painter_at(rect);
        sight.fall.paint(&painter, rows, rect, &time, &band, true);
        let hz = |x: f32| band.time(x, rect);
        let over = marks(ui, &painter, p, sight, s.air.live.recording(), rows, &time, &band, rect, &mut go);
        if let Some(at) = response.hover_pos().filter(|_| !over) {
            let line = Stroke::new(1.0, p.text.gamma_multiply(0.5));
            painter.vline(at.x, rect.y_range(), line);
            painter.hline(rect.x_range(), at.y, line);
            let ago = f64::from((at.y - rect.top()) / rect.height()) * sight.window;
            let there = hz(at.x) + rows.zero_at(time.end() - ago * 1e6);
            ui.ctx().data_mut(|d| d.insert_temp(pointed, format!("{:.4} MHz, {ago:.1} s ago", there / 1e6)));
            if response.double_clicked() {
                tune = Some((there / 1_000.0).round() as u32 * 1_000);
            } else if response.clicked() && sight.zoom > 1.0 {
                sight.middle = hz(at.x);
            }
        } else {
            ui.ctx().data_mut(|d| d.remove::<String>(pointed));
        }
    });
    if let Some(hz) = tune {
        let radio = &mut radios.front_mut().radio;
        (radio.tuning.frequency, radio.tuning.hop) = (hz, false);
        radio.tuned();
    }
    go
}

/// The buttons over the chart, and which `place` in the band it shows; where the words about the place under the pointer
/// are kept until they are drawn here.
fn tools(ui: &mut Ui, sight: &mut Sight, p: &Palette, whole: &View, place: &str) -> egui::Id {
    let pointed = egui::Id::unique("fall-pointed");
    egui::Frame::new().inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(place).font(bold(16.0)));
            egui::Frame::new().fill(p.crust).corner_radius(9.0).inner_margin(3.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for zoom in ZOOMS {
                    let on = sight.zoom == zoom;
                    let button = Button::new(lanes::width(whole.width / zoom)).fill(if on { p.surface0 } else { p.crust }).stroke(Stroke::NONE);
                    if ui.add(button).on_hover_text("How much of the band is shown. Click in the waterfall to choose the middle").clicked() {
                        // Closer to what is in the middle now, or to the frequency asked for.
                        if sight.zoom == 1.0 {
                            sight.middle = whole.middle() + whole.width / 8.0;
                        }
                        sight.zoom = zoom;
                    }
                }
            });
            for (i, (name, color)) in LINES.iter().zip([p.mauve, p.peach, p.surface2]).enumerate() {
                sight.lines[i] ^= toggle(ui, p, name, color, sight.lines[i]);
            }
            let words = ui.ctx().data(|d| d.get_temp::<String>(pointed));
            lanes::at_the_end(ui, p, &words.unwrap_or_else(|| format!("last {:.0} s", sight.window)));
        });
    });
    pointed
}

fn draw_chart(ui: &Ui, sight: &Sight, p: &Palette, rows: &Rows, band: &View, rect: Rect) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, p.mantle);
    let quiet = rows.quiet_db();
    let most = rows.peak.iter().copied().fold(quiet + 40.0, f32::max);
    let (low, high) = (quiet - 8.0, ((most + 6.0) / 10.0).ceil() * 10.0);
    let y = |db: f32| rect.bottom() - ((db - low) / (high - low)).clamp(0.0, 1.0) * rect.height();
    let levels: Vec<f32> = (0..).map(|i| ((low / 20.0).ceil() + i as f32) * 20.0).take_while(|db| *db < high).collect();
    for &db in &levels {
        painter.hline(rect.x_range(), y(db), Stroke::new(1.0, p.surface0));
    }
    let row = rows.band();
    let bin = |hz: f64| ((hz - row.start) / row.width * rows.bins as f64).max(0.0) as usize;
    let columns = rect.width().max(1.0) as usize;
    for (values, color, width, on) in [(&rows.floor, p.surface2, 1.2, sight.lines[2]), (&rows.peak, p.peach, 1.2, sight.lines[1]), (&rows.now, p.mauve, 1.7, sight.lines[0])] {
        if !on {
            continue;
        }
        let points: Vec<Pos2> = if bin(band.end()) - bin(band.start) < columns {
            // Every frequency is a point.
            let hz = |i: usize| row.start + (i as f64 + 0.5) / rows.bins as f64 * row.width;
            let shown = bin(band.start).saturating_sub(1)..(bin(band.end()) + 2).min(rows.bins);
            shown.map(|i| Pos2::new(band.x(hz(i), rect), y(values[i]))).collect()
        } else {
            // The most of those in one column.
            let hz = |c: usize| band.start + c as f64 / columns as f64 * band.width;
            let most = |c: usize| values.get(bin(hz(c))..bin(hz(c + 1)).max(bin(hz(c)) + 1).min(values.len()))?.iter().copied().reduce(f32::max);
            (0..columns).filter_map(|c| Some(Pos2::new(rect.left() + c as f32 + 0.5, y(most(c)?)))).collect()
        };
        painter.add(Shape::line(points, Stroke::new(width, color)));
    }
    for db in levels {
        let galley = painter.layout_no_wrap(format!("{db:.0} dB"), mono(10.0), p.subtext);
        let ground = Rect::from_min_size(Pos2::new(rect.left(), y(db) - galley.size().y - 2.0), galley.size() + egui::vec2(12.0, 1.0));
        painter.rect_filled(ground, 0.0, p.mantle);
        painter.galley(ground.min + egui::vec2(7.0, 0.5), galley, p.subtext);
    }
}

fn draw_axis(ui: &Ui, p: &Palette, band: &View, rect: Rect) {
    let painter = ui.painter_at(rect);
    painter.hline(rect.x_range(), rect.top(), Stroke::new(1.0, p.surface0));
    painter.hline(rect.x_range(), rect.bottom() - 1.0, Stroke::new(1.0, p.surface0));
    let (marks, step) = ticks(band, ((rect.width() / 110.0) as usize).max(2));
    for hz in marks {
        let x = band.x(hz, rect);
        painter.vline(x, rect.top()..=rect.top() + 5.0, Stroke::new(1.0, p.surface2));
        if x - rect.left() > 30.0 && rect.right() - x > 30.0 {
            painter.text(Pos2::new(x, rect.center().y + 2.0), Align2::CENTER_CENTER, lanes::mark(band, hz, step.min(1e5)), mono(12.0), p.subtext);
        }
    }
}

/// A frame around each press that was read, and its name beside it. Whether the pointer is on a name.
#[allow(clippy::too_many_arguments)]
fn marks(ui: &Ui, painter: &egui::Painter, p: &Palette, sight: &mut Sight, rec: &Recording, rows: &Rows, time: &View, band: &View, rect: Rect, go: &mut Option<Go>) -> bool {
    let y = |us: f64| rect.bottom() - ((us - time.start) / time.width) as f32 * rect.height();
    let mut over = false;
    // Names do not cover each other: from the newest down.
    let mut free = rect.top();
    let chosen = sight.press(rec);
    for i in (0..rec.presses.len()).rev().take_while(|&i| rec.presses[i].end_us as f64 > time.start) {
        let press = &rec.presses[i];
        let on = chosen == Some(i);
        let line = if on { p.mauve } else { p.surface2 };
        let (top, bottom) = (y(press.end_us as f64) - 4.0, y(press.start_us as f64) + 4.0);
        let burst = rec.press_copy(i).and_then(|n| rec.bursts.iter().find(|b| b.frame == Some(n)));
        if let Some((b, hz)) = burst.and_then(|b| Some((b, f64::from(b.carrier_hz?) - rows.zero_at(b.start_us as f64)))) {
            let half = f64::from(b.deviation_hz.unwrap_or(0.0)) + 14_000.0;
            let r = Rect::from_x_y_ranges(band.x(hz - half, rect)..=band.x(hz + half, rect).max(band.x(hz - half, rect) + 12.0), top..=bottom);
            painter.rect_stroke(r, 6.0, Stroke::new(2.0, line), StrokeKind::Outside);
        }
        let Some(f) = rec.press_frame(i) else { continue };
        let name = format!("{} {}", f.button_label(), f.counter().unwrap_or_default());
        let galley = painter.layout_no_wrap(name.trim().to_string(), bold(13.0), p.text);
        let size = galley.size() + egui::vec2(22.0, 10.0);
        let middle = ((top + bottom) / 2.0).max(free + size.y / 2.0 + 3.0);
        if middle > rect.bottom() {
            break;
        }
        free = middle + size.y / 2.0;
        let chip = Rect::from_center_size(Pos2::new(rect.right() - 12.0 - size.x / 2.0, middle), size);
        let click = ui.interact(chip, ui.scope_id().with(("heard", i)), Sense::click()).on_hover_text("Double-click to see its waveform");
        click.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Go to press {}: {}", i + 1, f.button_label())));
        let fill = if on { p.tint(p.mauve, 0.3) } else { p.mantle };
        painter.rect(chip, 8.0, fill, Stroke::new(1.0, if click.hovered() { p.mauve } else { line }), StrokeKind::Inside);
        painter.galley(chip.min + egui::vec2(11.0, 5.0), galley, p.text);
        over |= click.hovered();
        if click.clicked() {
            sight.chosen = Some(i);
            if click.double_clicked() {
                *go = Some(Go::Capture(i));
            }
        }
    }
    over
}
