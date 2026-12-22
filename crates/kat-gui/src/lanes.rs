//! What both screens draw their lanes with.

use crate::theme::{body, bold, mono, mono_bold, Palette};
use crate::time::{place, ticks, View};
use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, RichText, Stroke, StrokeKind, Ui};

/// The width of the lanes' names.
pub const NAMES: f32 = 132.0;
pub const RULER: f32 = 30.0;

/// A lane's name, with a second line under it.
pub fn name(painter: &Painter, p: &Palette, rect: Rect, title: &str, under: &str) {
    let at = rect.left_top() + eframe::egui::vec2(16.0, 13.0);
    painter.text(at, Align2::LEFT_TOP, title, bold(13.0), p.text);
    if !under.is_empty() {
        painter.text(at + eframe::egui::vec2(0.0, 18.0), Align2::LEFT_TOP, under, body(13.0), p.subtext);
    }
}

/// The ground behind the names, the lines between the lanes, and the ruler's marks through them.
pub fn frame(painter: &Painter, p: &Palette, view: &View, rect: Rect, lanes: &[Rect]) {
    let names = Rect::from_min_max(rect.min, Pos2::new(rect.left() + NAMES, rect.bottom()));
    painter.rect_filled(names, 0.0, p.mantle);
    let line = Stroke::new(1.0, p.surface0);
    let body = Rect::from_min_max(Pos2::new(names.right(), rect.top()), rect.max);
    let marks = painter.with_clip_rect(body);
    let (times, step) = ticks(view, ((body.width() / 105.0) as usize).max(2));
    for t in times {
        let x = view.x(t, body);
        marks.vline(x, body.y_range(), line);
        marks.text(Pos2::new(x + 6.0, body.top() + RULER / 2.0), Align2::LEFT_CENTER, place(t, step), mono(11.0), p.subtext);
    }
    for lane in lanes {
        painter.hline(rect.x_range(), lane.top(), line);
    }
    painter.vline(names.right(), rect.y_range(), line);
}

/// One box of a decoded lane. The text is left out when it does not fit.
pub fn cell(painter: &Painter, p: &Palette, rect: Rect, accent: Color32, text: &str, font: FontId) {
    let visible = rect.intersect(painter.clip_rect());
    if visible.width() <= 0.0 {
        return;
    }
    let fill = p.tint(accent, 0.22);
    if rect.width() < 4.0 {
        painter.rect_filled(rect, 0.0, accent);
        return;
    }
    painter.rect(rect, 6.0, fill, Stroke::new(1.0, accent), StrokeKind::Inside);
    let galley = painter.layout_no_wrap(text.to_string(), font, p.text);
    if galley.size().x + 6.0 <= visible.width() {
        painter.galley(visible.center() - galley.size() / 2.0, galley, p.text);
    }
}

/// Whether `text` fits into `rect` with `room` (points) to spare.
pub fn fits(painter: &Painter, font: &FontId, room: f32, rect: Rect, text: &str) -> bool {
    painter.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE).size().x + room <= rect.width()
}

/// Which wording a row of boxes uses, so that they all say the same kind of thing: the first that fits
/// three quarters of them, else the last. Each box has its wordings, the fullest first.
pub fn wording<const N: usize>(painter: &Painter, font: &FontId, room: f32, boxes: &[(Rect, [String; N])]) -> usize {
    let fitting = |n: usize| boxes.iter().filter(|(rect, words)| fits(painter, font, room, *rect, &words[n])).count();
    (0..N).find(|&n| fitting(n) * 4 >= boxes.len() * 3).unwrap_or(N.saturating_sub(1))
}

/// What the pointer is on, written on a filled ground at `at` and kept inside `within`.
pub fn pointed(painter: &Painter, p: &Palette, at: Pos2, within: Rect, text: String) {
    let galley = painter.layout_no_wrap(text, mono_bold(13.0), p.on_accent);
    let size = galley.size() + eframe::egui::vec2(16.0, 7.0);
    let x = at.x.min(within.right() - size.x - 4.0).max(within.left() + 4.0);
    let ground = Rect::from_min_size(Pos2::new(x, at.y), size);
    painter.rect_filled(ground, 6.0, p.mauve);
    painter.galley(ground.min + eframe::egui::vec2(8.0, 3.5), galley, p.on_accent);
}

/// A quiet word at the right end of a toolbar, where there is room for it.
pub fn at_the_end(ui: &mut Ui, p: &Palette, text: &str) {
    let text = RichText::new(text).font(mono(13.0)).color(p.subtext);
    if ui.available_size_before_wrap().x > 150.0 {
        ui.with_layout(eframe::egui::Layout::right_to_left(eframe::egui::Align::Center), |ui| ui.label(text));
    }
}
