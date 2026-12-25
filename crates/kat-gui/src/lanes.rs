//! What both screens draw their lanes with.

use crate::theme::{body, bold, mono, mono_bold, Palette};
use crate::time::{place, ticks, View};
use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Response, RichText, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo};
use kat_core::recording::Recording;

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

/// Where a lane's name stands, to point at.
pub fn name_at(rect: Rect) -> Rect {
    Rect::from_min_size(rect.min, eframe::egui::vec2(NAMES, rect.height().min(44.0)))
}

/// The ground behind the names, the lines between the lanes, and the ruler's marks through them.
pub fn frame(painter: &Painter, p: &Palette, view: &View, rect: Rect, lanes: &[Rect]) {
    let names = Rect::from_min_max(rect.min, Pos2::new(rect.left() + NAMES, rect.bottom()));
    painter.rect_filled(names, 0.0, p.mantle);
    let line = Stroke::new(1.0, p.surface0);
    let body = Rect::from_min_max(Pos2::new(names.right(), rect.top()), rect.max);
    let marks = painter.with_clip_rect(body);
    let (times, step) = ticks(view, ((body.width() / 105.0) as usize).max(2));
    // (What is heard begins at 0, wherever the view does.)
    for t in times.into_iter().filter(|t| *t >= 0.0) {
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

/// The bursts in their lane: filled when something was read in them, outlined when nothing was.
pub fn bursts(draw: &Painter, p: &Palette, rec: &Recording, view: &View, body: Rect, lane: Rect) {
    let from = rec.bursts.partition_point(|b| (b.end_us as f64) < view.start - 1e6);
    for b in rec.bursts[from..].iter().take_while(|b| (b.start_us as f64) < view.end() + 1e6) {
        let (a, z) = (view.x(b.start_us as f64, body), view.x(b.end_us as f64, body));
        let r = Rect::from_x_y_ranges(a..=z.max(a + 5.0), lane.top() + 11.0..=lane.bottom() - 11.0);
        if b.frame.is_some() {
            draw.rect_filled(r, 2.0, p.mauve);
        } else {
            draw.rect(r, 2.0, p.base, Stroke::new(1.5, p.peach), StrokeKind::Inside);
        }
    }
}

/// Where a drag over something began and where it is now, up to where it is let go.
pub fn dragged(ui: &Ui, over: &Response) -> Option<(Pos2, Pos2)> {
    let id = over.id.with("from");
    if over.drag_started() {
        let from = ui.input(|i| i.pointer.press_origin())?;
        ui.data_mut(|d| d.insert_temp(id, from));
    }
    let now = over.interact_pointer_pos().filter(|_| over.dragged() || over.drag_stopped())?;
    ui.data(|d| d.get_temp(id)).map(|from| (from, now))
}

/// A press that was clicked, and whether twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick {
    pub press: usize,
    pub twice: bool,
}

/// One remote's presses as boxes in its lane: each with its button and counter, or whichever of the two
/// there is room for. `on` is the chosen one.
#[allow(clippy::too_many_arguments)]
pub fn presses(ui: &Ui, draw: &Painter, p: &Palette, rec: &Recording, presses: &[usize], view: &View, body: Rect, lane: Rect, on: Option<usize>) -> Option<Pick> {
    let chips: Vec<(usize, Rect, [String; 3])> = presses
        .iter()
        .enumerate()
        .filter_map(|(n, &i)| {
            let x = view.x(rec.presses[i].start_us as f64, body);
            let next = presses.get(n + 1).map_or(f32::MAX, |&k| view.x(rec.presses[k].start_us as f64, body));
            // A box may stand for what came before the time on screen, or reach beyond it.
            let end = (next - 4.0).min(x + 128.0).max(x + 3.0);
            if end < body.left() || x > body.right() {
                return None;
            }
            let chip = Rect::from_x_y_ranges(x..=end.min(body.right()).max(x + 3.0), lane.top() + 7.0..=lane.bottom() - 7.0);
            let f = rec.press_frame(i);
            let (button, counter) = (f.map(|f| f.button_label()).unwrap_or_default(), f.and_then(|f| f.counter()));
            let short = counter.clone().unwrap_or_else(|| (i + 1).to_string());
            Some((i, chip, [format!("{button} {}", counter.unwrap_or_default()).trim().to_string(), button, short]))
        })
        .collect();
    let font = bold(12.0);
    let sizes: Vec<(Rect, [String; 3])> = chips.iter().map(|c| (c.1, c.2.clone())).collect();
    let wording = wording(draw, &font, 8.0, &sizes);
    let mut out = None;
    for (i, chip, words) in chips {
        let click = ui.interact(chip.intersect(body), ui.scope_id().with(("press", i)), Sense::click());
        let click = click.on_hover_text(format!("{}\nDouble-click to see its waveform", words[0]));
        click.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Go to press {}: {}", i + 1, words[1])));
        // One that has no room for these words says less than the others, and not nothing.
        if let Some(words) = words[wording..].iter().find(|w| fits(draw, &font, 8.0, chip, w)) {
            draw.rect_filled(chip, 6.0, p.base);
            cell(draw, p, chip, if on == Some(i) || click.hovered() { p.mauve } else { p.surface2 }, words, font.clone());
        } else {
            draw.rect_filled(chip, 2.0, if on == Some(i) { p.mauve } else { p.surface2 });
        }
        if click.clicked() {
            out = Some(Pick { press: i, twice: click.double_clicked() });
        }
    }
    out
}

/// A band of frequencies (Hz) `rate` wide around `centre_hz`.
pub fn band(centre_hz: u32, rate: u32) -> View {
    let width = f64::from(rate);
    View { start: f64::from(centre_hz) - width / 2.0, width }
}

/// Where `hz` is drawn in a lane whose height is `band`, and back.
pub fn height_of(band: &View, lane: Rect, hz: f64) -> f32 {
    lane.bottom() - ((hz - band.start) / band.width) as f32 * lane.height()
}

pub fn frequency_at(band: &View, lane: Rect, y: f32) -> f64 {
    band.start + f64::from((lane.bottom() - y) / lane.height().max(1.0)) * band.width
}

/// A width in the band: "250 kHz", "2 MHz".
pub fn width(hz: f64) -> String {
    if hz >= 1e6 { format!("{} MHz", hz / 1e6) } else { format!("{} kHz", hz / 1e3) }
}

/// A frequency in MHz, as exact as a scale with steps of `step` Hz needs.
pub fn mhz(hz: f64, step: f64) -> String {
    let decimals = if step >= 1e6 { 0 } else if step >= 1e5 { 1 } else if step >= 1e4 { 2 } else { 3 };
    format!("{:.decimals$}", hz / 1e6)
}

/// A mark on the scale of `band`. While a radio hops the band lies around 0, the frequency it is on.
pub fn mark(band: &View, hz: f64, step: f64) -> String {
    let plus = if band.start < 0.0 && hz > step / 2.0 { "+" } else { "" };
    format!("{plus}{}", mhz(hz, step))
}

/// A spectrum's frequencies in MHz, marked at round steps beside its lane.
pub fn frequencies(painter: &Painter, p: &Palette, band: &View, lane: Rect) {
    let (marks, step) = ticks(band, ((lane.height() / 44.0) as usize).max(2));
    for hz in marks {
        let y = height_of(band, lane, hz);
        if y - lane.top() < 9.0 || lane.bottom() - y < 9.0 {
            continue;
        }
        painter.hline(lane.left() - 6.0..=lane.left(), y, Stroke::new(1.0, p.surface2));
        // The lane's name stands at its top.
        if y - lane.top() < 38.0 {
            continue;
        }
        painter.text(Pos2::new(lane.left() - 10.0, y), Align2::RIGHT_CENTER, mark(band, hz, step), mono(11.0), p.subtext);
    }
}

/// The scale of a lane of levels: its highest and its lowest value.
pub fn between(painter: &Painter, p: &Palette, area: Rect, low: f32, high: f32) {
    for (y, v) in [(area.top() + 5.0, high), (area.bottom() - 5.0, low)] {
        painter.text(Pos2::new(area.left() - 10.0, y), Align2::RIGHT_CENTER, format!("{v:.0}"), mono(11.0), p.subtext);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frequencies as they are, and around the one a hopping radio is on.
    #[test]
    fn a_scale_says_on_which_side_it_is() {
        let around = View { start: -1_250_000.0, width: 2_000_000.0 };
        assert_eq!([-5e5, 0.0, 5e5].map(|hz| mark(&around, hz, 5e5)), ["-0.5", "0.0", "+0.5"]);
        assert_eq!(mark(&band(433_670_000, 2_000_000), 433_900_000.0, 1e5), "433.9");
    }

    #[test]
    fn a_band_runs_up_its_lane() {
        let band = band(434_250_000, 250_000);
        let lane = Rect::from_min_max(Pos2::new(132.0, 136.0), Pos2::new(1148.0, 336.0));
        for (y, hz) in [(136.0, 434_375_000.0), (236.0, 434_250_000.0), (336.0, 434_125_000.0)] {
            assert!((frequency_at(&band, lane, y) - hz).abs() < 1.0 && (height_of(&band, lane, hz) - y).abs() < 0.01);
        }
        assert_eq!((mhz(433_920_000.0, 500_000.0), mhz(434_250_000.0, 50_000.0), mhz(434_250_000.0, 5_000.0)), ("433.9".into(), "434.25".into(), "434.250".into()));
    }
}
