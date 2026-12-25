//! Colours ([Catppuccin](https://catppuccin.com) Mocha and Latte), fonts, and the few widgets drawn
//! the same everywhere.

use eframe::egui::{self, Button, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Response, RichText, Stroke, Theme, Ui, Visuals};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Flavour {
    #[default]
    Mocha,
    Latte,
}

/// The colours of one flavour, by Catppuccin's own names.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub crust: Color32,
    pub mantle: Color32,
    pub base: Color32,
    pub surface0: Color32,
    pub surface1: Color32,
    pub surface2: Color32,
    pub subtext: Color32,
    pub text: Color32,
    pub mauve: Color32,
    pub blue: Color32,
    pub green: Color32,
    pub peach: Color32,
    pub yellow: Color32,
    pub red: Color32,
    pub teal: Color32,
    /// Text on a filled accent.
    pub on_accent: Color32,
    /// The spectrum's colours, from the noise floor up.
    pub heat: &'static [(f32, Color32)],
}

const fn c(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

const MOCHA: Palette = Palette {
    crust: c(0x11111b),
    mantle: c(0x181825),
    base: c(0x1e1e2e),
    surface0: c(0x313244),
    surface1: c(0x45475a),
    surface2: c(0x585b70),
    subtext: c(0xbac2de),
    text: c(0xcdd6f4),
    mauve: c(0xcba6f7),
    blue: c(0x89b4fa),
    green: c(0xa6e3a1),
    peach: c(0xfab387),
    yellow: c(0xf9e2af),
    red: c(0xf38ba8),
    teal: c(0x94e2d5),
    on_accent: c(0x11111b),
    heat: &[(0.0, c(0x11111b)), (0.42, c(0x313244)), (0.62, c(0x89b4fa)), (0.78, c(0xcba6f7)), (0.9, c(0xf5c2e7)), (1.0, c(0xf5e0dc))],
};

const LATTE: Palette = Palette {
    crust: c(0xdce0e8),
    mantle: c(0xe6e9ef),
    base: c(0xeff1f5),
    surface0: c(0xccd0da),
    surface1: c(0xbcc0cc),
    surface2: c(0xacb0be),
    subtext: c(0x5c5f77),
    text: c(0x4c4f69),
    mauve: c(0x8839ef),
    blue: c(0x1e66f5),
    green: c(0x40a02b),
    peach: c(0xfe640b),
    yellow: c(0xdf8e1d),
    red: c(0xd20f39),
    teal: c(0x179299),
    on_accent: c(0xffffff),
    heat: &[(0.0, c(0xeff1f5)), (0.42, c(0xccd0da)), (0.62, c(0x7287fd)), (0.8, c(0x8839ef)), (1.0, c(0x4c4f69))],
};

impl Flavour {
    pub fn palette(self) -> &'static Palette {
        match self {
            Flavour::Mocha => &MOCHA,
            Flavour::Latte => &LATTE,
        }
    }

    pub fn other(self) -> Self {
        match self {
            Flavour::Mocha => Flavour::Latte,
            Flavour::Latte => Flavour::Mocha,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Flavour::Mocha => "Mocha",
            Flavour::Latte => "Latte",
        }
    }

    fn theme(self) -> Theme {
        match self {
            Flavour::Mocha => Theme::Dark,
            Flavour::Latte => Theme::Light,
        }
    }
}

/// `share` of `a` in `b`.
pub fn mix(a: Color32, b: Color32, share: f32) -> Color32 {
    let m = |x: u8, y: u8| (f32::from(x) * share + f32::from(y) * (1.0 - share)).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

impl Palette {
    /// A quiet fill of an accent, for text to stand on.
    pub fn tint(&self, accent: Color32, share: f32) -> Color32 {
        mix(accent, self.base, share)
    }

    /// The spectrum's colour for a level from 0 (noise floor) to 1.
    pub fn heat(&self, v: f32) -> Color32 {
        let v = v.clamp(0.0, 1.0);
        let i = self.heat.partition_point(|s| s.0 <= v).clamp(1, self.heat.len() - 1);
        let (a, b) = (self.heat[i - 1], self.heat[i]);
        mix(b.1, a.1, ((v - a.0) / (b.0 - a.0)).clamp(0.0, 1.0))
    }
}

const BOLD: &str = "bold";
const MONO_BOLD: &str = "mono-bold";

pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

pub fn mono_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MONO_BOLD.into()))
}

fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::empty();
    let all: [(&str, &'static [u8]); 4] = [
        ("inter", include_bytes!("../assets/fonts/Inter-Regular.ttf")),
        ("inter-bold", include_bytes!("../assets/fonts/Inter-SemiBold.ttf")),
        ("jetbrains", include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf")),
        ("jetbrains-bold", include_bytes!("../assets/fonts/JetBrainsMono-SemiBold.ttf")),
    ];
    for (name, bytes) in all {
        f.font_data.insert(name.to_string(), Arc::new(FontData::from_static(bytes)));
    }
    // The other face stands in for a letter one of them lacks.
    let families = [
        (FontFamily::Proportional, ["inter", "jetbrains"]),
        (FontFamily::Monospace, ["jetbrains", "inter"]),
        (FontFamily::Name(BOLD.into()), ["inter-bold", "jetbrains-bold"]),
        (FontFamily::Name(MONO_BOLD.into()), ["jetbrains-bold", "inter-bold"]),
    ];
    for (family, names) in families {
        f.families.insert(family, names.iter().map(|n| n.to_string()).collect());
    }
    f
}

fn visuals(flavour: Flavour) -> Visuals {
    let p = flavour.palette();
    let mut v = if flavour == Flavour::Mocha { Visuals::dark() } else { Visuals::light() };
    v.override_text_color = Some(p.text);
    v.weak_text_color = Some(p.subtext);
    v.hyperlink_color = p.blue;
    v.panel_fill = p.base;
    v.window_fill = p.mantle;
    v.window_stroke = Stroke::new(1.0, p.surface1);
    v.extreme_bg_color = p.base;
    v.text_edit_bg_color = Some(p.base);
    v.faint_bg_color = p.mantle;
    v.selection.bg_fill = p.tint(p.mauve, 0.35);
    v.selection.stroke = Stroke::new(1.0, p.text);
    v.warn_fg_color = p.peach;
    v.error_fg_color = p.red;
    let radius = CornerRadius::same(8);
    let w = &mut v.widgets;
    for (state, fill, line) in [
        (&mut w.noninteractive, p.base, p.surface0),
        (&mut w.inactive, p.base, p.surface1),
        (&mut w.hovered, p.surface0, p.surface2),
        (&mut w.active, p.surface1, p.mauve),
        (&mut w.open, p.surface0, p.surface2),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, line);
        state.fg_stroke = Stroke::new(1.0, p.text);
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    v
}

/// Set the fonts, both flavours' colours and the spacing; call once.
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    for flavour in [Flavour::Mocha, Flavour::Latte] {
        ctx.set_visuals_of(flavour.theme(), visuals(flavour));
    }
    ctx.all_styles_mut(|s| {
        use egui::TextStyle::{Body, Button, Heading, Monospace, Small};
        s.text_styles = [(Small, body(12.0)), (Body, body(14.0)), (Button, body(14.0)), (Heading, bold(16.0)), (Monospace, mono(13.0))].into();
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
    });
}

pub fn apply(ctx: &egui::Context, flavour: Flavour) {
    ctx.set_theme(flavour.theme());
}

/// The one button on a screen that matters most.
pub fn primary(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    ui.add(Button::new(RichText::new(text).font(bold(14.0)).color(p.on_accent)).fill(p.mauve).stroke(Stroke::NONE))
}

/// A value on a quiet fill of its kind's colour.
pub fn tag(ui: &mut Ui, p: &Palette, text: &str, accent: Color32) -> Response {
    egui::Frame::new()
        .fill(p.tint(accent, 0.24))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(9, 3))
        .show(ui, |ui| ui.label(RichText::new(text).font(mono_bold(14.0))))
        .inner
}

/// A small button that is a picture; `name` is what it is called, `tip` what it does.
pub fn icon(ui: &mut Ui, p: &Palette, name: &str, tip: &str, on: bool, draw: impl FnOnce(&egui::Painter, egui::Rect, Color32)) -> Response {
    let response = ui.add(Button::new("").min_size(egui::vec2(34.0, 30.0)).fill(if on { p.surface0 } else { p.base }));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    draw(ui.painter(), egui::Rect::from_center_size(response.rect.center(), egui::Vec2::splat(16.0)), p.text);
    response.on_hover_text(tip)
}

/// Three sliders: settings.
pub fn sliders(painter: &egui::Painter, r: egui::Rect, color: Color32) {
    for (k, share) in [0.68, 0.3, 0.56].into_iter().enumerate() {
        let y = r.top() + 2.5 + k as f32 * 5.5;
        painter.hline(r.x_range(), y, Stroke::new(1.5, color));
        painter.circle_filled(egui::pos2(r.left() + r.width() * share, y), 2.6, color);
    }
}

/// A disc with one half filled: light and dark.
pub fn halves(painter: &egui::Painter, r: egui::Rect, color: Color32) {
    let (c, radius) = (r.center(), 7.0);
    painter.circle_stroke(c, radius, Stroke::new(1.5, color));
    let edge = (0..=24).map(|i| c + radius * egui::Vec2::angled(std::f32::consts::PI * (0.5 + i as f32 / 24.0)));
    painter.add(egui::Shape::convex_polygon(edge.collect(), color, Stroke::NONE));
}

/// A transmitter: a dot, and waves on either side of it.
fn waves(painter: &egui::Painter, at: egui::Pos2, color: Color32) {
    painter.circle_filled(at, 1.9, color);
    for side in [-1.0, 1.0] {
        for radius in [4.4, 7.4] {
            let arc = (-6..=6).map(|i| at + radius * egui::vec2(side * (i as f32 * 0.12).cos(), (i as f32 * 0.12).sin()));
            painter.add(egui::Shape::line(arc.collect(), Stroke::new(1.4, color)));
        }
    }
}

/// A button that puts something on the air, and looks like it. The one that matters most is `filled`; `wide`: it takes
/// all the room there is.
pub fn transmit(ui: &mut Ui, p: &Palette, text: &str, filled: bool, on: bool, wide: bool) -> Response {
    const MARK: f32 = 16.0;
    let ink = if filled { p.on_accent } else { p.text };
    // (A widget, so that a row of them is broken where it is full.)
    ui.add_enabled(on, |ui: &mut Ui| {
        let words = ui.painter().layout_no_wrap(text.to_string(), bold(if filled { 15.0 } else { 14.0 }), ink);
        let own = MARK + 8.0 + words.size().x;
        let size = egui::vec2(if wide { ui.available_width() } else { own + 22.0 }, if filled { 42.0 } else { 32.0 });
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text));
        let fill = match (filled, response.is_pointer_button_down_on(), response.hovered()) {
            (true, false, false) => p.peach,
            (true, ..) => mix(p.peach, p.text, 0.88),
            (false, true, _) => p.tint(p.peach, 0.4),
            (false, _, true) => p.tint(p.peach, 0.22),
            _ => p.base,
        };
        ui.painter().rect(rect, 8.0, fill, if filled { Stroke::NONE } else { Stroke::new(1.0, p.peach) }, egui::StrokeKind::Inside);
        let left = rect.center().x - own / 2.0;
        waves(ui.painter(), egui::pos2(left + MARK / 2.0, rect.center().y), ink);
        let at = egui::pos2(left + MARK + 8.0, rect.center().y - words.size().y / 2.0);
        ui.painter().galley(at, words, ink);
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    })
}

/// The colour of a button of a remote, the same on every screen: the usual ones have one of their own, the others take
/// turns by their place `k` among the names.
pub fn of_button(p: &Palette, name: &str, k: usize) -> Color32 {
    let name = name.to_lowercase();
    let own = [("start", p.teal), ("unlock", p.green), ("open", p.green), ("lock", p.blue), ("close", p.blue), ("trunk", p.yellow), ("boot", p.yellow), ("tailgate", p.yellow), ("panic", p.red)];
    own.into_iter().find(|(word, _)| name.contains(word)).map_or([p.mauve, p.peach, p.teal, p.yellow][k % 4], |(_, c)| c)
}

/// Something the user should know about what they see.
pub fn warning(ui: &mut Ui, p: &Palette, text: &str) {
    egui::Frame::new().fill(p.tint(p.yellow, 0.22)).corner_radius(10.0).inner_margin(11.0).show(ui, |ui| {
        ui.add(egui::Label::new(text).wrap());
    });
}

/// A button as wide as there is room, its words in the middle.
pub fn wide(ui: &mut Ui, on: bool, button: Button, height: f32) -> Response {
    let size = egui::vec2(ui.available_width(), height);
    ui.allocate_ui_with_layout(size, egui::Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| ui.add_enabled(on, button)).inner
}

/// A panel of its own among others on a screen, `height` tall.
pub fn card(ui: &mut Ui, p: &Palette, height: f32, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(p.mantle).corner_radius(12.0).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
        ui.set_min_height((height - 32.0).max(0.0));
        ui.set_max_height((height - 32.0).max(0.0));
        ui.set_width(ui.available_width());
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            add(ui);
        });
    });
}

/// A button that shows and hides what is drawn in `color`; whether it was clicked.
pub fn toggle(ui: &mut Ui, p: &Palette, name: &str, color: Color32, on: bool) -> bool {
    let button = ui.add(Button::new(format!("     {name}")));
    button.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, name));
    let mark = egui::Rect::from_center_size(button.rect.left_center() + egui::vec2(17.0, 0.0), egui::vec2(10.0, 10.0));
    ui.painter().rect(mark, 3.0, if on { color } else { p.base }, Stroke::new(2.0, color), egui::StrokeKind::Inside);
    button.clicked()
}

/// One of several choices side by side; the one that was clicked.
pub fn choice(ui: &mut Ui, p: &Palette, names: &[String], on: usize) -> Option<usize> {
    let mut picked = None;
    egui::Frame::new().fill(p.crust).corner_radius(9.0).inner_margin(3.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.spacing_mut().button_padding.y = 4.0;
        ui.spacing_mut().interact_size.y = 26.0;
        // From left to right, also at the right end of a line.
        let mut order: Vec<(usize, &String)> = names.iter().enumerate().collect();
        if ui.layout().prefer_right_to_left() {
            order.reverse();
        }
        for (i, name) in order {
            let button = Button::selectable(i == on, name.as_str()).fill(if i == on { p.surface0 } else { p.crust }).stroke(Stroke::NONE);
            if ui.add(button).clicked() {
                picked = Some(i);
            }
        }
    });
    picked
}

/// A cell of a [`table`]: its words, and whether they are figures.
pub type Cell = (String, bool);

/// Rows under a heading each, in columns with these shares of the width. The rows can be clicked when there
/// is a `chosen` one. The row that was clicked.
pub fn table(ui: &mut Ui, p: &Palette, id: &str, columns: &[(&str, f32)], rows: usize, chosen: Option<usize>, row: impl Fn(usize) -> (Vec<Cell>, Option<Color32>)) -> Option<usize> {
    const TALL: f32 = 32.0;
    let place = |rect: egui::Rect, i: usize| {
        let before: f32 = columns[..i].iter().map(|c| c.1).sum();
        let left = rect.left() + 10.0 + before * (rect.width() - 20.0);
        egui::Rect::from_min_max(egui::pos2(left, rect.top()), egui::pos2(left + columns[i].1 * (rect.width() - 20.0) - 8.0, rect.bottom()))
    };
    let (head, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::hover());
    for (i, (name, _)) in columns.iter().enumerate() {
        ui.painter_at(head).text(place(head, i).left_center(), egui::Align2::LEFT_CENTER, name, body(13.0), p.subtext);
    }
    ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, p.surface0));
    ui.add_space(3.0);
    let mut clicked = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show_rows(ui, TALL, rows, |ui, shown| {
            for i in shown {
                let sense = if chosen.is_some() { egui::Sense::click() } else { egui::Sense::hover() };
                let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), TALL), sense);
                let (cells, ground) = row(i);
                let words = cells.iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join(", ");
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Row, true, chosen == Some(i), &words));
                let fill = match ground {
                    Some(c) => c,
                    None if chosen == Some(i) => p.surface0,
                    None if response.hovered() && chosen.is_some() => mix(p.surface0, p.mantle, 0.5),
                    None => Color32::TRANSPARENT,
                };
                ui.painter().rect_filled(rect.shrink2(egui::vec2(0.0, 1.0)), 7.0, fill);
                for (k, (text, figures)) in cells.iter().enumerate().take(columns.len()) {
                    let cell = place(rect, k);
                    let painter = ui.painter().with_clip_rect(cell.intersect(ui.clip_rect()));
                    painter.text(cell.left_center(), egui::Align2::LEFT_CENTER, text, if *figures { mono(13.0) } else { body(14.0) }, p.text);
                }
                if response.clicked() {
                    clicked = Some(i);
                }
            }
        });
    });
    clicked
}

/// Label and value lines, the labels in a column of their own.
pub fn facts(ui: &mut Ui, p: &Palette, id: &str, rows: &[(&str, String)]) {
    egui::Grid::new(id).num_columns(2).spacing([14.0, 9.0]).min_row_height(18.0).show(ui, |ui| {
        for (label, value) in rows {
            crate::words::explain(ui.label(RichText::new(*label).color(p.subtext)), label);
            let figures = value.contains(|c: char| c.is_ascii_digit()) || value.len() < 2;
            ui.add(egui::Label::new(RichText::new(value).font(if figures { mono(13.0) } else { body(14.0) })).wrap());
            ui.end_row();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Relative luminance contrast (WCAG).
    fn contrast(a: Color32, b: Color32) -> f32 {
        let l = |c: Color32| {
            let f = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
        };
        let (a, b) = (l(a).max(l(b)), l(a).min(l(b)));
        (a + 0.05) / (b + 0.05)
    }

    #[test]
    fn text_can_be_read_in_both_flavours() {
        for flavour in [Flavour::Mocha, Flavour::Latte] {
            let p = flavour.palette();
            for (what, text, ground) in [
                ("text", p.text, p.base),
                ("text on a panel", p.text, p.mantle),
                ("text on the chosen row", p.text, p.surface0),
                ("quiet text", p.subtext, p.base),
                ("quiet text on a panel", p.subtext, p.mantle),
                ("the main button", p.on_accent, p.mauve),
                ("a remote", p.text, p.tint(p.blue, 0.24)),
                ("a counter", p.text, p.tint(p.green, 0.24)),
                ("a changed byte", p.text, p.tint(p.peach, 0.24)),
            ] {
                assert!(contrast(text, ground) >= 4.5, "{} {what}: {:.2}", flavour.name(), contrast(text, ground));
            }
        }
    }

    #[test]
    fn the_spectrums_colours_run_from_floor_to_peak() {
        let p = Flavour::Mocha.palette();
        assert_eq!((p.heat(-1.0), p.heat(0.0), p.heat(1.0), p.heat(7.0)), (p.crust, p.crust, c(0xf5e0dc), c(0xf5e0dc)));
        assert_eq!(p.heat(0.62), p.blue);
    }
}
