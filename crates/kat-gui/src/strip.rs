//! The presses of a recording in a row, the same over each of its screens: what is chosen here is what all of them are
//! about.

use crate::doc::{Doc, Subject};
use crate::naming::USUAL;
use crate::theme::{self, body, bold, of_button, Palette};
use crate::versus::With;
use eframe::egui::{self, Button, CursorIcon, Key, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, WidgetInfo};

const HIGH: f32 = 30.0;
const GAP: f32 = 5.0;
/// Room beside the words of a box.
const ROOM: f32 = 20.0;

/// What a click with the right button leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Go {
    /// Name this press, and those behind it.
    Name(usize),
    /// See it below the one on screen.
    Compare,
}

pub fn show(ui: &mut Ui, doc: &mut Doc, p: &Palette) -> Option<Go> {
    let mut lead = None;
    let mut name: Option<(usize, String)> = None;
    let ctx = ui.ctx().clone();
    let (Some(parts), Some(chips), Some(subject)) = (doc.parts(&ctx), doc.chips(&ctx), doc.subject(&ctx)) else {
        ui.label(RichText::new("Looking for the presses").color(p.subtext));
        return None;
    };
    let on = if let Subject::Part(i) = subject { Some(i) } else { None };
    let mut go = None;
    if !chips.is_empty() {
        let keys = ui.memory(|m| m.focused().is_none());
        for (sign, name, key, to) in [("<", "Press before", Key::ArrowLeft, on.map_or(Some(0), |i| i.checked_sub(1))), (">", "Next press", Key::ArrowRight, on.map_or(Some(0), |i| Some(i + 1).filter(|i| *i < chips.len())))] {
            let button = ui.add_enabled(to.is_some(), Button::new(sign)).on_hover_text(format!("{name}, or the arrow key"));
            let pressed = keys && ui.input(|i| i.key_pressed(key) && i.modifiers.is_none());
            if button.accessible_name(name).clicked() || pressed {
                go = to.or(go);
            }
        }
    }
    range(ui, doc, p, &subject, chips.is_empty());
    if chips.is_empty() {
        ui.label(RichText::new("No press in it").color(p.subtext));
        return None;
    }
    // Brought into view when it was chosen somewhere else.
    let id = ui.scope_id().with("shown");
    let reveal = ui.data(|d| d.get_temp::<(String, Option<usize>)>(id)) != Some((doc.id().to_string(), on));
    ui.data_mut(|d| d.insert_temp(id, (doc.id().to_string(), on)));
    let wide: Vec<f32> = chips.iter().map(|c| ui.painter().layout_no_wrap(c.name.clone(), bold(13.0), p.text).size().x + ROOM).collect();
    let mut left = 0.0;
    let mut begins: Vec<f32> = Vec::with_capacity(wide.len());
    for w in &wide {
        begins.push(left);
        left += w + GAP;
    }
    ui.style_mut().always_scroll_the_only_direction = true;
    ScrollArea::horizontal().id_salt("strip").auto_shrink([false, true]).show_viewport(ui, |ui, view| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2((left - GAP).max(1.0), HIGH), Sense::hover());
        let place = |i: usize| Rect::from_min_size(Pos2::new(rect.left() + begins[i], rect.top()), egui::vec2(wide[i], HIGH));
        let first = begins.partition_point(|x| *x < view.left()).saturating_sub(1);
        for i in (first..chips.len()).take_while(|&i| begins[i] < view.right()) {
            let (c, r, chosen) = (&chips[i], place(i), on == Some(i));
            let response = ui.interact(r, ui.scope_id().with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let what = if c.press.is_some() { "Press" } else { "Signal" };
            response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, chosen, format!("{what} {}: {}", i + 1, c.name)));
            // What nothing reads is outlined as its bursts are, and what is sent when a button is let go is quiet.
            let color = if c.press.is_none() { p.peach } else if c.is_release { p.surface2 } else { of_button(p, &c.name, c.kind) };
            let fill = p.tint(color, if chosen { 0.4 } else if response.hovered() { 0.24 } else if c.press.is_none() { 0.0 } else { 0.12 });
            let line = if chosen { Stroke::new(1.5, color) } else { Stroke::new(1.0, theme::mix(color, p.base, 0.45)) };
            ui.painter().rect(r, 8.0, fill, line, StrokeKind::Inside);
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, &c.name, if chosen { bold(13.0) } else { body(13.0) }, p.text);
            if response.clicked() {
                go = Some(i);
            }
            response.context_menu(|ui| {
                ui.label(RichText::new("Which button was it?").color(p.subtext));
                for usual in USUAL {
                    if ui.selectable_label(c.name == usual, usual).clicked() {
                        name = Some((i, usual.to_string()));
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Several, or another").clicked() {
                    lead = Some(Go::Name(i));
                    ui.close();
                }
                if doc.given(&parts[i]).is_some() && ui.button("Take the name back").clicked() {
                    name = Some((i, String::new()));
                    ui.close();
                }
                ui.separator();
                if !chosen && ui.button("Compare with this one").clicked() {
                    if let Some(other) = doc.shelf(ui.ctx()).and_then(|s| s.press(i, false)) {
                        (doc.with, lead) = (With::This(other), Some(Go::Compare));
                    }
                    ui.close();
                }
                if let Some(press) = c.press {
                    for (words, as_bits) in [("Copy the frame in hex", false), ("Copy its bits", true)] {
                        if ui.button(words).clicked() {
                            ui.ctx().copy_text(doc.frame_text(press, as_bits));
                            ui.close();
                        }
                    }
                }
            });
            response.on_hover_text(format!("{} of {}\n{}\nClick with the right button to name it, to compare it, or to copy its frame", i + 1, chips.len(), c.about));
        }
        if let Some(i) = on.filter(|_| reveal) {
            ui.scroll_to_rect(place(i).expand2(egui::vec2(60.0, 0.0)), None);
        }
    });
    if let Some(part) = go.and_then(|i| parts.get(i)) {
        doc.look_at(part);
    }
    if let Some((i, name)) = name {
        doc.name_parts(i, &[name]);
    }
    lead
}

/// The range that was selected in Overview, or all of a recording without a press.
fn range(ui: &mut Ui, doc: &mut Doc, p: &Palette, subject: &Subject, alone: bool) {
    let whole = doc.range.0 <= 0.0 && doc.range.1 >= doc.total();
    if whole && !alone {
        return;
    }
    let on = matches!(subject, Subject::Stretch(..));
    let words = if whole { "Whole recording" } else { "Selected range" };
    let button = Button::new(RichText::new(words).font(body(13.0))).fill(if on { p.tint(p.teal, 0.26) } else { p.base }).stroke(Stroke::new(1.0, if on { p.teal } else { p.surface1 }));
    if ui.add(button).on_hover_text("Drag across the lanes in Overview to select another").clicked() {
        let (from, to, total) = (doc.range.0, doc.range.1, doc.total());
        (doc.stretch, doc.burst) = (true, 0);
        doc.view.set(from, to - from, total);
    }
}
