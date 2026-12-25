//! Bits: from pulses to bits to fields. Every step can be set by hand, and every burst of the signal shows at once whether it
//! was right.

use crate::bench::{Bench, Field, Is, Topic};
use crate::capture;
use crate::doc::Doc;
use crate::lanes;
use crate::layout::Kind as Laid;
use crate::theme::{self, bold, mono, mono_bold, table, wide, Flavour, Palette};
use eframe::egui::{self, Align2, Button, CentralPanel, Color32, ColorImage, ComboBox, CursorIcon, DragValue, Margin, Panel, Pos2, Rect, RichText, ScrollArea, Sense, Slider, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui};
use kat_core::analysis::reverse::{Before, Code, LineUp};
use kat_core::recording::Kind;

/// The steps stand side by side when each has this much room.
const STEP: f32 = 200.0;
const STEP_HIGH: f32 = 198.0;
const NAMES: f32 = 104.0;
const FIELDS: f32 = 34.0;
const CHANGES: f32 = 44.0;
/// The height of a burst's row of bits.
const ROW: std::ops::RangeInclusive<f32> = 5.0..=20.0;

/// What a button of the screen leads to.
#[derive(Debug, Clone, PartialEq)]
pub enum Go {
    /// The place in the recording (µs) to be seen in Waveform.
    Waveform(u64),
    /// The bits, as a file.
    Export(String),
}

/// The drawn bits, kept from one frame to the next.
#[derive(Default)]
pub struct Picture {
    shows: Option<(u64, Flavour, String)>,
    texture: Option<TextureHandle>,
}

pub fn show(ui: &mut Ui, doc: &mut Doc, p: &Palette, flavour: Flavour, picture: &mut Picture) -> Option<Go> {
    let mut go = None;
    let topic = if doc.rec.kind == Kind::Key { None } else { doc.topic(ui.ctx()) };
    let taken = topic.and_then(|t| doc.take_bench(ui.ctx(), t));
    let (mut bench, mut changed) = (taken.flatten(), false);
    if let Some(b) = &mut bench {
        b.look_for_checks(ui.ctx());
    }
    let working = topic.is_none() || topic.is_some_and(|t| !matches!(t, Topic::Stretch(..))) && bench.is_none();
    Panel::right("reverse-side").exact_size(292.0).resizable(false).frame(egui::Frame::new().fill(p.mantle).inner_margin(Margin::same(16))).show(ui, |ui| {
        if let Some(b) = &mut bench {
            go = side(ui, doc, b, p, &mut changed);
        }
    });
    CentralPanel::default().frame(egui::Frame::new().fill(p.base)).show(ui, |ui| {
        if doc.rec.kind == Kind::Key {
            capture::saved_key(ui, doc, p);
            return;
        }
        egui::Frame::new().inner_margin(Margin { left: 16, right: 16, top: 12, bottom: 16 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(10.0, 12.0);
            kinds(ui, doc, p, topic);
            let Some(b) = &mut bench else {
                let words = if working { "Reading the bursts" } else { "There are no pulses in this stretch." };
                ui.painter().text(ui.available_rect_before_wrap().center(), Align2::CENTER_CENTER, words, theme::body(16.0), p.subtext);
                return;
            };
            if b.slices.is_empty() {
                pause(ui, doc, b, &mut changed);
                ui.label(RichText::new("No burst is left: every one has a pause of this length in it, or is a tone of one length.").color(p.subtext));
                return;
            }
            steps(ui, doc, b, p, &mut changed);
            if let Some(g) = bits(ui, doc, b, p, flavour, picture) {
                go = Some(g);
            }
        });
    });
    if let (Some(t), Some(b)) = (topic, bench) {
        doc.put_back(t, b, changed);
    }
    go
}

/// A button for each kind of signal in the recording, where there are several: the presses of one are looked at together.
pub fn kinds(ui: &mut Ui, doc: &mut Doc, p: &Palette, topic: Option<Topic>) {
    let (Some(kinds), Some(parts)) = (doc.kinds(ui.ctx()), doc.parts(ui.ctx())) else { return };
    if kinds.len() < 2 {
        return;
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new("Presses of").color(p.subtext));
        ScrollArea::horizontal().id_salt("kinds").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let mut chosen = None;
                for (k, of) in kinds.iter().enumerate() {
                    let first = &parts[of[0]];
                    let frame = first.press.and_then(|i| doc.rec.press_frame(i));
                    let name = frame.map_or_else(|| "Not read".to_string(), |f| f.remote().unwrap_or_else(|| f.protocol.clone()));
                    let on = topic == Some(Topic::Kind(k));
                    let accent = if frame.is_some() { p.mauve } else { p.peach };
                    let button = Button::new(RichText::new(format!("{name}, {}", of.len())).font(theme::body(13.0))).fill(if on { p.tint(accent, 0.26) } else { p.base }).stroke(Stroke::new(1.0, if on { accent } else { p.surface1 }));
                    let about = frame.map_or_else(|| "A signal nothing reads".to_string(), |f| f.protocol.clone());
                    let count = format!("{about}, {} time{}", of.len(), if of.len() == 1 { "" } else { "s" });
                    if ui.add(button).on_hover_text(count).clicked() && !on {
                        chosen = Some(first.clone());
                    }
                }
                if let Some(part) = chosen {
                    doc.look_at(&part);
                }
            });
        });
    });
}

/// One step on the way, in a card of its own.
fn step(ui: &mut Ui, fill: Color32, title: &str, value: &str, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(fill).corner_radius(12.0).inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
        ui.set_min_height(STEP_HIGH - 24.0);
        ui.set_max_height(STEP_HIGH - 24.0);
        ui.set_width(ui.available_width());
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 7.0;
            ui.horizontal(|ui| {
                ui.set_min_height(20.0);
                ui.label(RichText::new(title).font(bold(14.0)));
                if !value.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(value).font(mono_bold(13.0))));
                }
            });
            add(ui);
        });
    });
}

/// The pause that ends a burst.
fn pause(ui: &mut Ui, doc: &Doc, b: &mut Bench, changed: &mut bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let label = ui.label("A pause over");
        let mut ms = f64::from(b.pause_us) / 1e3;
        let drag = DragValue::new(&mut ms).range(0.5..=200.0).speed(0.1).fixed_decimals(1).suffix(" ms");
        if ui.add(drag).labelled_by(label.id).on_hover_text("Drag to the side, or click to type").changed() {
            b.pause_us = (ms * 1e3).round() as u32;
            b.cut(&doc.rec);
            *changed = true;
        }
    });
    ui.label("ends a burst");
}

/// Draws one of the cards; whether something on the bench was changed goes into its last argument.
type Step<'a> = Box<dyn FnOnce(&mut Ui, &mut Bench, &mut bool) + 'a>;

fn steps(ui: &mut Ui, doc: &Doc, b: &mut Bench, p: &Palette, changed: &mut bool) {
    let gap = ui.spacing().item_spacing.x;
    let columns = (((ui.available_width() + gap) / (STEP + gap)) as usize).clamp(2, 5);
    let presses = b.columns.presses.len();
    let mut cards: Vec<Step> = vec![
        Box::new(move |ui, b, changed| {
            step(ui, p.mantle, "1. Slice", "", |ui| {
                pause(ui, doc, b, changed);
                let many = |n: usize, one: &str, more: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {more}") };
                let of = if b.protocol.is_some() { many(presses, "press", "presses") } else { many(presses, "signal", "signals") };
                bottom(ui, |ui| ui.label(RichText::new(format!("{}, {of}", many(b.slices.len(), "burst", "bursts"))).font(bold(14.0))));
            });
        }),
        Box::new(move |ui, b, changed| {
            let clocked = b.rules.code.is_clocked();
            let title = if clocked { "2. Clock" } else { "2. Short or long" };
            step(ui, p.mantle, title, &format!("{:.1} µs", b.rules.clock_us), |ui| {
                ui.spacing_mut().slider_width = ui.available_width();
                let mut clock_us = b.rules.clock_us;
                let slider = ui.add(Slider::new(&mut clock_us, b.clocks()).show_value(false)).accessible_name(if clocked { "Clock in microseconds" } else { "Border in microseconds" });
                let about = match b.rules.code {
                    Code::Levels => "The time one bit takes",
                    _ if clocked => "The time half a bit takes",
                    _ => "What is longer than this is long",
                };
                ui.add(egui::Label::new(RichText::new(about).color(p.subtext)).wrap());
                let find = bottom(ui, |ui| wide(ui, true, Button::new("Find it for me"), 30.0));
                if find.clicked() {
                    b.find_clock();
                    *changed = true;
                } else if slider.changed() {
                    b.rules.clock_us = (clock_us * 10.0).round() / 10.0;
                    b.read();
                    *changed = true;
                }
            });
        }),
        Box::new(move |ui, b, changed| {
            step(ui, p.mantle, "3. Line code", "", |ui| {
                // Six codes and the box below them: as many as there is room for.
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.spacing_mut().interact_size.y = 20.0;
                ui.spacing_mut().button_padding.y = 1.0;
                for code in Code::ALL {
                    let on = b.rules.code == code;
                    // One line each, shortened where the card is narrow: its words are told when pointed at.
                    let button = Button::selectable(on, RichText::new(code_name(code)).font(theme::body(13.0))).fill(if on { p.surface0 } else { Color32::TRANSPARENT }).stroke(Stroke::NONE).wrap_mode(egui::TextWrapMode::Truncate);
                    if ui.add(button.min_size(egui::vec2(ui.available_width(), 0.0))).on_hover_text(code_words(code)).clicked() && !on {
                        b.choose(code);
                        *changed = true;
                    }
                }
                if bottom(ui, |ui| ui.checkbox(&mut b.rules.flip, RichText::new("Swap 0 and 1").font(theme::body(13.0)))).changed() {
                    b.read();
                    *changed = true;
                }
            });
        }),
        Box::new(move |ui, b, changed| {
            step(ui, p.mantle, "4. Start of the bits", "", |ui| {
                ui.horizontal(|ui| {
                    let side = egui::vec2(38.0, 0.0);
                    if ui.add(Button::new("-").min_size(side)).accessible_name("One bit earlier").clicked() {
                        b.rules.shift -= 1;
                        b.read();
                        *changed = true;
                    }
                    let words = match b.rules.shift {
                        0 => "right there".to_string(),
                        n => format!("{n:+} bit{}", if n.abs() == 1 { "" } else { "s" }),
                    };
                    ui.allocate_ui_with_layout(egui::vec2(ui.available_width() - 48.0, 28.0), egui::Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| ui.label(RichText::new(words).font(mono_bold(13.0))));
                    if ui.add(Button::new("+").min_size(side)).accessible_name("One bit later").clicked() {
                        b.rules.shift += 1;
                        b.read();
                        *changed = true;
                    }
                });
                let before = match b.table.before {
                    Before::Nothing => "at the first pulse".to_string(),
                    Before::Pause(us) => format!("after the {:.1} ms pause", us / 1e3),
                    Before::Pulse(us) => format!("after the {:.1} ms pulse", us / 1e3),
                    Before::WakeUp(n) => format!("after a wake-up of {n} bits"),
                };
                ui.label(RichText::new(before).color(p.subtext));
                bottom(ui, |ui| {
                    let mut line_up = b.rules.line_up;
                    ComboBox::from_id_salt("line-up").width(ui.available_width()).selected_text(line_up_name(line_up)).show_ui(ui, |ui| {
                        for way in [LineUp::Shared, LineUp::Starts, LineUp::Ends] {
                            ui.selectable_value(&mut line_up, way, line_up_name(way));
                        }
                    });
                    if line_up != b.rules.line_up {
                        b.rules.line_up = line_up;
                        b.read();
                        *changed = true;
                    }
                });
            });
        }),
        Box::new(move |ui, b, changed| {
            let share = b.fit.bad as f64 / b.fit.bits.max(1) as f64;
            let unlike = b.table.rows.iter().filter(|r| r.bits.is_empty()).count();
            // Nothing but the last pulse of each: many remotes end a frame with one that is no bit.
            let ends = b.table.rows.iter().all(|r| r.bits.iter().rev().skip(1).all(Option::is_some));
            let (color, verdict) = match (b.fit.is_good(), share) {
                (_, s) if b.fit.bits == 0 || s > 0.15 => (p.red, "Something is off: try another setting."),
                (true, _) if unlike > 0 => (p.green, "These settings fit. Bursts drawn in red are unlike the others."),
                (true, 0.0) => (p.green, "These settings fit the signal."),
                (true, _) if ends => (p.green, "These settings fit. The last pulse of a burst is its end, and no bit."),
                (true, _) => (p.green, "These settings fit. The rest is damaged."),
                _ => (p.yellow, "Nearly right, or many are damaged."),
            };
            step(ui, p.tint(color, 0.22), "Bits that make no sense", "", |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(RichText::new(b.fit.bad.to_string()).font(mono_bold(28.0)));
                    ui.label(RichText::new(format!("of {}", b.fit.bits)).font(mono(13.0)));
                });
                ui.add(egui::Label::new(verdict).wrap());
                if b.is_changed() && bottom(ui, |ui| wide(ui, true, Button::new("Start over"), 30.0)).on_hover_text("Back to what was found automatically").clicked() {
                    b.start_over(&doc.rec);
                    *changed = true;
                }
            });
        }),
    ];
    // In a window that is not tall enough for two rows of them and the bits below, they stand in one row that is scrolled.
    if cards.len() > columns && ui.available_height() < 2.0 * STEP_HIGH + 360.0 {
        // So wide that a part of the next one shows at the right: there is more there. (Its bar shows that too.)
        let wide = ((ui.available_width() - columns as f32 * gap) / (columns as f32 + 0.4)).clamp(170.0, STEP);
        ScrollArea::horizontal().id_salt("steps").auto_shrink([false, true]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                for card in cards {
                    ui.allocate_ui(egui::vec2(wide, STEP_HIGH), |ui| {
                        ui.set_width(wide);
                        card(ui, b, changed);
                    });
                }
            });
        });
        return;
    }
    while !cards.is_empty() {
        let row: Vec<_> = cards.drain(..columns.min(cards.len())).collect();
        ui.columns(row.len(), |c| {
            for (ui, card) in c.iter_mut().zip(row) {
                card(ui, b, changed);
            }
        });
    }
}

/// At the lower end of a card.
fn bottom<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), add).inner
}

fn code_name(code: Code) -> &'static str {
    match code {
        Code::Manchester => "Manchester",
        Code::Differential => "Differential Manchester",
        Code::PulseWidth => "A long pulse is 1",
        Code::GapLength => "A long gap is 1",
        Code::Levels => "One level per bit",
        Code::Miller => "Miller",
    }
}

fn code_words(code: Code) -> &'static str {
    match code {
        Code::Manchester => "Every bit is on for one half and off for the other: on first is 1",
        Code::Differential => "The level changes between bits, and in the middle of a 1 too",
        Code::PulseWidth => "Pulse width code (PWM): each bit is a pulse, long or short",
        Code::GapLength => "Pulse distance code (PPM): the pulses are alike, the gap behind each tells the bit",
        Code::Levels => "On is 1 and off is 0 (NRZ)",
        Code::Miller => "Delay modulation: the level changes in the middle of a 1, and between two 0s. Only the changes count",
    }
}

fn line_up_name(way: LineUp) -> &'static str {
    match way {
        LineUp::Shared => "By what they share",
        LineUp::Starts => "By their starts",
        LineUp::Ends => "By their ends",
    }
}

/// The colour of the named fields, one after the other.
fn field_color(p: &Palette, i: usize) -> Color32 {
    [p.teal, p.blue, p.yellow, p.peach][i % 4]
}

/// Every burst, bit by bit.
fn bits(ui: &mut Ui, doc: &mut Doc, b: &mut Bench, p: &Palette, flavour: Flavour, picture: &mut Picture) -> Option<Go> {
    let mut go = None;
    egui::Frame::new().fill(p.mantle).corner_radius(12.0).inner_margin(Margin { left: 16, right: 16, top: 12, bottom: 12 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
        let (title, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::hover());
        ui.painter().text(title.left_center(), Align2::LEFT_CENTER, "Every burst, bit by bit", bold(16.0), p.text);
        let mut words = "Drag across the bits to pick a field".to_string();
        let columns = b.table.columns.max(1);
        let (head, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), FIELDS), Sense::hover());
        let across = Rect::from_min_max(Pos2::new(head.left() + NAMES, head.top()), head.max);
        let cell = across.width() / columns as f32;
        let x = |c: usize| across.left() + c as f32 * cell;
        let picked_before = b.picked;
        field_row(ui, b, p, across, &x);

        let room = (ui.available_height() - CHANGES).max(60.0);
        let rows = b.table.rows.len();
        let high = (room / rows.max(1) as f32).clamp(*ROW.start(), *ROW.end());
        ScrollArea::vertical().id_salt("bits").max_height(room).auto_shrink([false, high * rows as f32 <= room]).show(ui, |ui| {
            let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), high * rows as f32), Sense::click_and_drag());
            let area = Rect::from_min_max(Pos2::new(across.left(), rect.top()), Pos2::new(across.right(), rect.bottom()));
            picture.update(ui.ctx(), b, p, flavour);
            if let Some(t) = &picture.texture {
                ui.painter().image(t.id(), area, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            press_names(ui, doc, b, p, rect, area, high);
            let at = |pos: Pos2| (((pos.x - area.left()) / cell).floor().clamp(0.0, columns as f32 - 1.0) as usize, (((pos.y - area.top()) / high) as usize).min(rows.saturating_sub(1)));
            ui.interact(area, ui.scope_id().with("all"), Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Every burst"));
            let response = response.on_hover_cursor(CursorIcon::Text);
            if let Some(pos) = response.hover_pos().filter(|pos| area.contains(*pos)) {
                let (c, r) = at(pos);
                let what = match (b.table.rows[r].get(c), b.table.rows[r].bit(c)) {
                    (Some(Some(bit)), _) => u8::from(bit).to_string(),
                    (Some(None), Some(bit)) => format!("damaged, KAT's decoder reads {}", u8::from(bit)),
                    (Some(None), None) => "makes no sense".into(),
                    (None, _) => "nothing".into(),
                };
                let first = b.slices.iter().position(|s| s.part == b.slices[r].part).unwrap_or(r);
                words = format!("Bit {}, {} burst {}: {what}", c + 1, b.name(b.slices[r].part), r - first + 1);
                ui.painter().rect_stroke(Rect::from_min_size(Pos2::new(x(c), area.top() + r as f32 * high), egui::vec2(cell, high)), 0.0, Stroke::new(1.0, p.text), StrokeKind::Outside);
                // To the pulses it is made of.
                if response.double_clicked() {
                    let row = &b.table.rows[r];
                    if let Some(&pulse) = c.checked_sub(row.at).and_then(|i| row.pulses.get(i)) {
                        go = Some(Go::Waveform(doc.rec.starts[(b.slices[r].pulses.start + pulse).min(doc.rec.pulses.len() - 1)]));
                    }
                }
            }
            let clicked = response.interact_pointer_pos().filter(|_| response.clicked()).map(|at| (at, at));
            if let Some((from, to)) = lanes::dragged(ui, &response).or(clicked).filter(|(from, _)| from.x >= area.left()) {
                let (a, z) = (at(from).0, at(to).0);
                b.picked = Some((a.min(z), a.max(z)));
            }
            if let Some((a, z)) = b.picked {
                let r = Rect::from_min_max(Pos2::new(x(a), area.top()), Pos2::new(x(z + 1), area.bottom()));
                ui.painter().rect_stroke(r, 4.0, Stroke::new(2.0, p.text), StrokeKind::Outside);
            }
        });
        // In how many presses each bit is not what it is in most.
        let (foot, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ui.available_height().min(CHANGES)), Sense::hover());
        let painter = ui.painter_at(foot);
        painter.text(Pos2::new(foot.left(), foot.bottom() - 9.0), Align2::LEFT_CENTER, "Changes", theme::body(13.0), p.subtext);
        let most = (b.columns.presses.len() / 2).max(1) as f32;
        for (c, n) in b.columns.odd.iter().enumerate().filter(|(_, n)| **n > 0) {
            let tall = (*n as f32 / most * (foot.height() - 8.0)).max(2.0);
            painter.rect_filled(Rect::from_min_max(Pos2::new(x(c), foot.bottom() - tall), Pos2::new(x(c + 1) - (cell * 0.12).min(1.5), foot.bottom())), 0.0, p.peach);
        }
        ui.painter().text(title.right_center(), Align2::RIGHT_CENTER, words, theme::body(14.0), p.subtext);
        if b.picked != picked_before {
            b.naming = b.picked_field().map_or(String::new(), |i| b.fields[i].name.clone());
        }
    });
    go
}

/// The fields of the frame, each with its colour: those with a name, the checksums, and the decoder's numbers.
pub fn colored(b: &Bench, p: &Palette) -> Vec<(Field, Option<Color32>)> {
    let color = |f: &Field| match f.is {
        Is::Named(i) => Some(field_color(p, i)),
        Is::Check(_) => Some(p.green),
        Is::Number(which) => Some([p.blue, p.yellow, p.teal][which]),
        Is::Laid(i) => match b.laid[i].kind {
            Laid::Serial => Some(p.blue),
            Laid::Button => Some(p.yellow),
            Laid::Counter => Some(p.teal),
            Laid::Check => Some(p.green),
            Laid::Code | Laid::Fixed => None,
        },
        Is::Plain(_) => None,
    };
    b.shown().into_iter().map(|f| (f.clone(), color(&f))).collect()
}

/// The fields over the bits: what the columns do by themselves, quiet, and over it the ones that have a name.
fn field_row(ui: &mut Ui, b: &mut Bench, p: &Palette, across: Rect, x: &dyn Fn(usize) -> f32) {
    let place = |a: usize, z: usize| Rect::from_min_max(Pos2::new(x(a), across.top() + 1.0), Pos2::new((x(z + 1) - 1.5).max(x(a) + 1.0), across.bottom() - 6.0));
    let mut pick = None;
    for (f, color) in colored(b, p) {
        let about = b.does((f.first, f.last)).unwrap_or_default();
        pick = field_button(ui, p, place(f.first, f.last), &f.name, &about, color).then_some((f.first, f.last)).or(pick);
    }
    if pick.is_some() {
        b.picked = pick;
        b.naming = b.picked_field().map_or(String::new(), |i| b.fields[i].name.clone());
    }
}

fn field_button(ui: &Ui, p: &Palette, rect: Rect, name: &str, about: &str, color: Option<Color32>) -> bool {
    let response = ui.interact(rect, ui.scope_id().with(("field", rect.left() as i32, color.is_some())), Sense::click()).on_hover_text(format!("{name}\n{about}"));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Field {name}")));
    let painter = ui.painter_at(rect);
    let (fill, line) = match color {
        Some(c) => (p.tint(c, 0.26), c),
        None => (p.mantle, p.surface1),
    };
    let line = if response.hovered() { p.text } else { line };
    painter.rect(rect, 6.0, fill, Stroke::new(1.0, line), StrokeKind::Inside);
    let galley = painter.layout_no_wrap(name.to_string(), if color.is_some() { bold(12.0) } else { theme::body(12.0) }, if color.is_some() { p.text } else { p.subtext });
    if galley.size().x + 8.0 <= rect.width() {
        painter.galley(rect.center() - galley.size() / 2.0, galley, p.text);
    }
    response.clicked()
}

/// The presses beside their bursts: a click brings one in view, on the other screens too.
fn press_names(ui: &mut Ui, doc: &mut Doc, b: &Bench, p: &Palette, rect: Rect, area: Rect, high: f32) {
    let painter = ui.painter_at(rect);
    let (mut from, mut free) = (0, f32::MIN);
    let shown = doc.press();
    let mut look = None;
    while from < b.slices.len() {
        let part = b.slices[from].part;
        let to = from + b.slices[from..].iter().take_while(|s| s.part == part).count();
        let (top, bottom) = (rect.top() + from as f32 * high, rect.top() + to as f32 * high);
        if from > 0 {
            painter.hline(rect.x_range(), top, Stroke::new(if high * (to - from) as f32 > 12.0 { 2.0 } else { 1.0 }, p.mantle));
        }
        let middle = (top + bottom) / 2.0;
        // As many names as there is room for, each beside its own bursts.
        if middle - 8.5 >= free {
            let place = Rect::from_min_max(Pos2::new(rect.left(), middle - 9.0), Pos2::new(area.left() - 6.0, middle + 9.0));
            let click = ui.interact(place, ui.scope_id().with(("press", part)), Sense::click());
            click.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Bursts of {}: {}", part + 1, b.name(part))));
            let on = b.part(part).is_some_and(|q| q.press.is_some() && q.press == shown);
            let color = if on || click.hovered() { p.text } else { p.subtext };
            painter.with_clip_rect(place).text(place.left_center(), Align2::LEFT_CENTER, b.name(part), if on { bold(13.0) } else { theme::body(13.0) }, color);
            free = middle + 8.5;
            if click.clicked() {
                look = b.part(part).cloned();
            }
        }
        from = to;
    }
    if let Some(part) = look {
        // The range that is on the bench is not a part of the recording's own.
        if !doc.stretch {
            doc.look_at(&part);
        }
    }
}

impl Picture {
    fn update(&mut self, ctx: &egui::Context, b: &Bench, p: &Palette, flavour: Flavour) {
        let shows = (b.version, flavour, format!("{} {}", b.key(), b.table.rows.len()));
        if self.shows.as_ref() == Some(&shows) {
            return;
        }
        let (columns, rows) = (b.table.columns.max(1), b.table.rows.len().max(1));
        // No graphics card takes a picture of any size: more bursts than this share a line.
        let every = rows.div_ceil(2_048);
        let mut pixels = Vec::with_capacity(columns * rows.div_ceil(every));
        for row in b.table.rows.iter().step_by(every) {
            // A burst that says nothing by these rules.
            if row.bits.is_empty() {
                pixels.extend(std::iter::repeat_n(theme::mix(p.red, p.mantle, 0.25), columns));
                continue;
            }
            for c in 0..columns {
                pixels.push(match row.get(c) {
                    Some(Some(true)) => p.mauve,
                    Some(Some(false)) => p.base,
                    Some(None) => p.red,
                    None => p.mantle,
                });
            }
        }
        if pixels.is_empty() {
            pixels = vec![p.base; columns];
        }
        let image = ColorImage::new([columns, pixels.len() / columns], pixels);
        self.texture = Some(ctx.load_texture("bits", image, TextureOptions::NEAREST));
        self.shows = Some(shows);
    }
}

/// The picked field: its value in every press, and a name for it.
fn side(ui: &mut Ui, doc: &mut Doc, b: &mut Bench, p: &Palette, changed: &mut bool) -> Option<Go> {
    let mut go = None;
    let presses = b.columns.presses.clone();
    let Some(picked @ (first, last)) = b.picked else {
        ui.label(RichText::new("No bits picked").font(bold(24.0)));
        ui.add(egui::Label::new(RichText::new("Drag across the bits: their value in every press is shown here.").color(p.subtext)).wrap());
        looks_like(ui, doc, b, p, &mut go);
        return go;
    };
    let title = if first == last { format!("Bit {}", first + 1) } else { format!("Bits {} to {}", first + 1, last + 1) };
    ui.label(RichText::new(title).font(bold(24.0)));
    let values: Vec<String> = presses.iter().map(|(_, row)| b.value(*row, picked)).collect();
    let kinds = values.iter().filter(|v| *v != "?").collect::<std::collections::BTreeSet<_>>().len();
    let many = presses.len();
    let what = if b.protocol.is_some() { "presses" } else { "signals" };
    let summary = match (kinds, many) {
        (_, 1) => "One press says nothing of what changes".to_string(),
        (1, _) => format!("The same in all {many} {what}"),
        _ => format!("{kinds} different values in {many} {what}"),
    };
    ui.label(RichText::new(summary).color(p.subtext));
    if let Some(does) = b.does(picked).filter(|_| many > 1) {
        ui.add(egui::Label::new(does).wrap());
    }
    // Short values leave their room to the buttons' names.
    let long = values.iter().map(|v| v.chars().count()).max().unwrap_or(0).min(14) as f32;
    let share = ((long * 7.9 + 28.0) / ui.available_width()).clamp(0.3, 0.52);
    let below = 296.0;
    let room = (ui.available_height() - below).max(96.0);
    let mut look = None;
    ui.allocate_ui(egui::vec2(ui.available_width(), room), |ui| {
        let shown = doc.press();
        let chosen = presses.iter().position(|(part, _)| b.part(*part).is_some_and(|q| q.press.is_some() && q.press == shown));
        let clicked = table(ui, p, "values", &[("Press", 1.0 - share), ("Value", share)], many, Some(chosen.unwrap_or(usize::MAX)), |i| {
            let v = &values[i];
            let value = if v.chars().count() > 14 { v.chars().take(13).chain(['…']).collect() } else { v.clone() };
            (vec![(format!("{}. {}", i + 1, b.name(presses[i].0)), false), (value, true)], None)
        });
        look = clicked.and_then(|i| b.part(presses[i].0).cloned());
    });
    let named = b.picked_field();
    let label = ui.label(RichText::new("Name this field").font(bold(14.0)));
    let edit = egui::TextEdit::singleline(&mut b.naming).hint_text(RichText::new("for example: button").color(p.subtext)).margin(Margin::symmetric(12, 8)).desired_width(f32::INFINITY);
    let response = ui.add(edit).labelled_by(label.id);
    let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    ui.horizontal(|ui| {
        let ready = !b.naming.trim().is_empty();
        let size = egui::vec2(if named.is_some() { (ui.available_width() - 8.0) / 2.0 } else { ui.available_width() }, 34.0);
        let words = if named.is_some() { "Rename" } else { "Add field" };
        let add = ui.allocate_ui(size, |ui| wide(ui, ready, Button::new(words), 34.0)).inner;
        let remove = named.filter(|_| ui.allocate_ui(size, |ui| wide(ui, true, Button::new("Remove"), 34.0)).inner.clicked());
        if (add.clicked() || enter) && ready {
            b.add_field();
            *changed = true;
        }
        if let Some(i) = remove {
            b.fields.remove(i);
            b.naming.clear();
            *changed = true;
        }
    });
    if let Some(part) = look.filter(|_| !doc.stretch) {
        doc.look_at(&part);
    }
    looks_like(ui, doc, b, p, &mut go);
    go
}

/// What reads the signal, or what is sent like it; and the way to the other screens.
fn looks_like(ui: &mut Ui, doc: &Doc, b: &Bench, p: &Palette, go: &mut Option<Go>) {
    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 38.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            if ui.add_sized(egui::vec2(ui.available_width(), 38.0), Button::new("Export bits")).on_hover_text("Every burst's bits and named fields, as a table for a spreadsheet").clicked() {
                *go = Some(Go::Export(b.as_csv(&doc.rec)));
            }
        });
        let (color, words) = match &b.protocol {
            Some(name) => (p.green, format!("This is {name}: KAT has a decoder that reads it.")),
            None if b.similar.is_empty() => (p.yellow, "KAT has no decoder for this, and knows none with pulses like these.".to_string()),
            None => (p.yellow, format!("KAT has no decoder for this. Its pulses are like those of {}.", b.similar.iter().take(3).cloned().collect::<Vec<_>>().join(", "))),
        };
        // As tall as its words need.
        let room = ui.available_width() - 24.0;
        let tall = ui.painter().layout(words.clone(), theme::body(14.0), p.text, room).size().y;
        egui::Frame::new().fill(p.tint(color, 0.2)).corner_radius(10.0).inner_margin(12.0).show(ui, |ui| {
            ui.allocate_ui_with_layout(egui::vec2(room, tall), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(room);
                ui.add(egui::Label::new(words).wrap());
            });
        });
    });
}
