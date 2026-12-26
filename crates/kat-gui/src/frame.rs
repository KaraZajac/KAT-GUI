//! A frame that is being changed, and the widget it is changed in: its bytes in hex and in bits, under the names of its
//! fields.

use crate::bench::Field;
use crate::lanes;
use crate::theme::{self, body, bold, mono, mono_bold, Palette};
use eframe::egui::{self, Align2, Color32, CursorIcon, Event, EventFilter, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, WidgetInfo};
use kat_core::analysis::check::{fix_bits, Check};
use kat_core::analysis::reverse::Bit;

/// The width of a bit, and the room between two bytes.
const BIT: std::ops::RangeInclusive<f32> = 11.0..=17.0;
const GAP: f32 = 10.0;
/// A line: the fields' names, the digits, the bits, and the bits' numbers.
const NAMES: f32 = 22.0;
const DIGITS: f32 = 28.0;
const BITS: f32 = 26.0;
const NUMBERS: f32 = 16.0;
const LINE: f32 = NAMES + DIGITS + BITS + NUMBERS + 8.0;
/// Changes that can be taken back.
const STEPS: usize = 500;

/// A frame, and what has been done to it.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    /// The row of the table it was made from, and its bits. None: no bit, as it was recorded.
    pub row: usize,
    pub was: Vec<Bit>,
    pub bits: Vec<Bit>,
    before: Vec<Vec<Bit>>,
    after: Vec<Vec<Bit>>,
    /// The first and the last bit that are picked, and whether digits or bits are typed there.
    pub picked: (usize, usize),
    pub in_hex: bool,
    /// Its checksums are put right with every change.
    pub keep: bool,
    /// Counts up with every change.
    pub version: u64,
}

impl Draft {
    pub fn new(row: usize, bits: Vec<Bit>) -> Self {
        Self { row, was: bits.clone(), bits, keep: true, ..Self::default() }
    }

    pub fn is_changed(&self) -> bool {
        self.bits != self.was
    }

    /// How many bits are not what they were.
    pub fn changes(&self) -> usize {
        self.bits.iter().zip(&self.was).filter(|(a, b)| a != b).count() + self.bits.len().abs_diff(self.was.len())
    }

    fn step_to(&mut self, bits: Vec<Bit>) {
        self.before.push(std::mem::replace(&mut self.bits, bits));
        if self.before.len() > STEPS {
            self.before.remove(0);
        }
        self.after.clear();
        self.version += 1;
        self.within();
    }

    /// The picked bits are among those there are.
    fn within(&mut self) {
        let last = self.bits.len().saturating_sub(1);
        self.picked = (self.picked.0.min(last), self.picked.1.min(last));
    }

    /// The frame is to have these bits. The checksums follow, unless they were changed themselves.
    pub fn change(&mut self, mut bits: Vec<Bit>, checks: &[Check]) {
        if bits == self.bits {
            return;
        }
        let own = |i: usize| checks.iter().any(|c| (c.at..c.at + c.bits).contains(&i));
        let touched = bits.len() == self.bits.len() && (0..bits.len()).any(|i| bits[i] != self.bits[i] && own(i));
        if touched && !checks.is_empty() {
            self.keep = false;
        }
        if self.keep {
            fix_bits(checks, &mut bits);
        }
        self.step_to(bits);
    }

    /// Give the frame the checksums it should have, now and with every change.
    pub fn put_right(&mut self, checks: &[Check]) {
        self.keep = true;
        let mut bits = self.bits.clone();
        fix_bits(checks, &mut bits);
        if bits != self.bits {
            self.step_to(bits);
        }
    }

    pub fn flip(&mut self, i: usize, checks: &[Check]) {
        let mut bits = self.bits.clone();
        if let Some(b) = bits.get_mut(i) {
            // A place that is no bit becomes one.
            *b = Some(!b.unwrap_or(true));
            self.change(bits, checks);
        }
    }

    /// Write over the bits from `first` on.
    pub fn put(&mut self, first: usize, values: &[bool], checks: &[Check]) {
        let mut bits = self.bits.clone();
        for (b, v) in bits.iter_mut().skip(first).zip(values) {
            *b = Some(*v);
        }
        self.change(bits, checks);
    }

    /// The value of the bits `first..=last`, if every one is known.
    pub fn value(&self, first: usize, last: usize) -> Option<Vec<bool>> {
        self.bits.get(first..=last)?.iter().copied().collect()
    }

    /// Count the number in the bits `first..=last` up or down by one; it goes round.
    pub fn count(&mut self, first: usize, last: usize, up: bool, checks: &[Check]) {
        let Some(mut v) = self.value(first, last) else { return };
        for b in v.iter_mut().rev() {
            *b = !*b;
            // No carry once a 0 became 1, or, counting down, a 1 became 0.
            if *b == up {
                break;
            }
        }
        self.put(first, &v, checks);
    }

    pub fn can_undo(&self) -> bool {
        !self.before.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.after.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(bits) = self.before.pop() {
            self.after.push(std::mem::replace(&mut self.bits, bits));
            self.version += 1;
            self.within();
        }
    }

    pub fn redo(&mut self) {
        if let Some(bits) = self.after.pop() {
            self.before.push(std::mem::replace(&mut self.bits, bits));
            self.version += 1;
            self.within();
        }
    }

    /// As it was recorded.
    pub fn start_over(&mut self) {
        if self.is_changed() {
            self.step_to(self.was.clone());
        }
        self.keep = true;
    }

    /// Make the frame `long` bits long, at its end.
    pub fn resize(&mut self, long: usize, checks: &[Check]) {
        let mut bits = self.bits.clone();
        bits.resize(long.clamp(1, 1_024), Some(false));
        self.change(bits, checks);
    }

    /// The picked bits as text: whole digits in hex, else as bits.
    fn copied(&self) -> String {
        let (a, z) = self.picked;
        match self.value(a, z) {
            Some(v) if v.len().is_multiple_of(4) => hex(&v),
            Some(v) => v.iter().map(|b| if *b { '1' } else { '0' }).collect(),
            None => String::new(),
        }
    }

    /// Something was typed at the picked place.
    fn typed(&mut self, text: &str, checks: &[Check]) {
        for c in text.chars() {
            let first = self.picked.0;
            if self.in_hex {
                let Some(v) = c.to_digit(16) else { continue };
                let first = first / 4 * 4;
                self.put(first, &(0..4).rev().map(|i| v >> i & 1 == 1).collect::<Vec<_>>(), checks);
                self.pick_digit(first + 4);
            } else if let Some(v) = c.to_digit(2) {
                self.put(first, &[v == 1], checks);
                self.pick(first + 1);
            }
        }
    }

    fn pick(&mut self, i: usize) {
        self.in_hex = false;
        self.picked = (i, i);
        self.within();
    }

    fn pick_digit(&mut self, i: usize) {
        self.in_hex = true;
        let first = i.min(self.bits.len().saturating_sub(1)) / 4 * 4;
        self.picked = (first, first + 3);
        self.within();
    }

    /// The keys that were pressed while the frame had the keyboard.
    fn keys(&mut self, ui: &Ui, checks: &[Check]) {
        for e in ui.input(|i| i.events.clone()) {
            match e {
                Event::Text(t) => {
                    if t == " " {
                        let (a, z) = self.picked;
                        let turned: Option<Vec<bool>> = self.value(a, z).map(|v| v.iter().map(|b| !b).collect());
                        if let Some(v) = turned {
                            self.put(a, &v, checks);
                        }
                    } else {
                        self.typed(&t, checks);
                    }
                }
                Event::Copy | Event::Cut => ui.ctx().copy_text(self.copied()),
                Event::Paste(t) => {
                    if let Some(v) = pasted(&t, self.in_hex) {
                        self.put(self.picked.0, &v, checks);
                    }
                }
                Event::Key { key, pressed: true, modifiers, .. } => {
                    let step = if self.in_hex { 4 } else { 1 };
                    let (a, z) = self.picked;
                    match key {
                        Key::Z if modifiers.command && modifiers.shift => self.redo(),
                        Key::Z if modifiers.command => self.undo(),
                        Key::Y if modifiers.command => self.redo(),
                        Key::A if modifiers.command => self.picked = (0, self.bits.len().saturating_sub(1)),
                        Key::ArrowRight if modifiers.shift => self.picked.1 = (z + step).min(self.bits.len().saturating_sub(1)),
                        Key::ArrowLeft if modifiers.shift => self.picked.1 = z.saturating_sub(step).max(a),
                        Key::ArrowRight if self.in_hex => self.pick_digit(z + 1),
                        Key::ArrowRight => self.pick(z + 1),
                        Key::ArrowLeft | Key::Backspace if self.in_hex => self.pick_digit(a.saturating_sub(4)),
                        Key::ArrowLeft | Key::Backspace => self.pick(a.saturating_sub(1)),
                        Key::ArrowUp => self.pick_digit(a),
                        Key::ArrowDown => self.pick(a),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }
}

pub fn hex(bits: &[bool]) -> String {
    let digit = |c: &[bool]| c.iter().fold(0, |v, b| v << 1 | u32::from(*b));
    // A number whose digits are not all whole begins with the one that is not.
    let lead = bits.len() % 4;
    let whole = bits[lead..].chunks(4).map(digit);
    (lead > 0).then(|| digit(&bits[..lead])).into_iter().chain(whole).filter_map(|d| char::from_digit(d, 16)).map(|c| c.to_ascii_uppercase()).collect()
}

/// A number as it is typed for `bits` bits: hex, or bits behind "0b". None: it is none, or too big.
pub fn number(text: &str, bits: usize) -> Option<Vec<bool>> {
    let t: String = text.trim().chars().filter(|c| !c.is_whitespace() && *c != '_').collect::<String>().to_lowercase();
    let v: Vec<bool> = if let Some(b) = t.strip_prefix("0b") {
        b.chars().map(|c| c.to_digit(2).map(|d| d == 1)).collect::<Option<_>>()?
    } else {
        let digits = t.strip_prefix("0x").unwrap_or(&t);
        digits.chars().map(|c| c.to_digit(16)).collect::<Option<Vec<u32>>>()?.into_iter().flat_map(|d| (0..4).rev().map(move |i| d >> i & 1 == 1)).collect()
    };
    if v.is_empty() {
        return None;
    }
    let cut = v.len().saturating_sub(bits);
    if v[..cut].iter().any(|b| *b) {
        return None;
    }
    Some(std::iter::repeat_n(false, bits.saturating_sub(v.len())).chain(v[cut..].iter().copied()).collect())
}

/// Pasted digits, each four bits, or bits.
fn pasted(text: &str, in_hex: bool) -> Option<Vec<bool>> {
    let t: String = text.chars().filter(|c| !c.is_whitespace() && !",:;-_".contains(*c)).collect();
    let t = t.strip_prefix("0x").unwrap_or(&t);
    if t.is_empty() {
        return None;
    }
    if !in_hex && t.chars().all(|c| c == '0' || c == '1') {
        return Some(t.chars().map(|c| c == '1').collect());
    }
    t.chars().map(|c| c.to_digit(16)).collect::<Option<Vec<u32>>>().map(|d| d.into_iter().flat_map(|d| (0..4).rev().map(move |i| d >> i & 1 == 1)).collect())
}

/// Where the bits stand.
struct Places {
    origin: Pos2,
    bit: f32,
    /// Bytes in a line.
    bytes: usize,
}

impl Places {
    fn new(origin: Pos2, width: f32, bits: usize) -> Self {
        let bytes = bits.div_ceil(8).max(1);
        let size = |bytes: usize| (width - (bytes - 1) as f32 * GAP) / (bytes * 8) as f32;
        // All in one line, or as many as a line holds, of the round numbers.
        let bytes = if size(bytes) >= *BIT.start() { bytes } else { [16, 12, 8, 6, 4, 3, 2].into_iter().find(|&n| n < bytes && size(n) >= *BIT.start()).unwrap_or(1) };
        Self { origin, bit: size(bytes).clamp(*BIT.start(), *BIT.end()), bytes }
    }

    fn lines(&self, bits: usize) -> usize {
        bits.div_ceil(self.bytes * 8).max(1)
    }

    fn x(&self, i: usize) -> f32 {
        let i = i % (self.bytes * 8);
        self.origin.x + i as f32 * self.bit + (i / 8) as f32 * GAP
    }

    fn top(&self, i: usize) -> f32 {
        self.origin.y + (i / (self.bytes * 8)) as f32 * LINE
    }

    /// The box of a bit.
    fn of(&self, i: usize) -> Rect {
        Rect::from_min_size(Pos2::new(self.x(i), self.top(i) + NAMES + DIGITS), egui::vec2(self.bit, BITS))
    }

    /// The box of the digit that begins with bit `i`.
    fn digit(&self, i: usize) -> Rect {
        Rect::from_min_size(Pos2::new(self.x(i), self.top(i) + NAMES), egui::vec2(self.bit * 4.0, DIGITS))
    }

    /// The boxes the bits `first..=last` fill, one for each line, over the height `y` in it.
    fn span(&self, first: usize, last: usize, y: std::ops::Range<f32>) -> Vec<Rect> {
        let line = self.bytes * 8;
        (first / line..=last / line)
            .map(|l| {
                let (a, z) = (first.max(l * line), last.min(l * line + line - 1));
                let top = self.origin.y + l as f32 * LINE;
                Rect::from_min_max(Pos2::new(self.x(a), top + y.start), Pos2::new(self.x(z) + self.bit, top + y.end))
            })
            .collect()
    }

    /// The bit at a place, or nearest to it.
    fn at(&self, pos: Pos2, bits: usize) -> usize {
        let line = (((pos.y - self.origin.y) / LINE).floor().max(0.0) as usize).min(self.lines(bits) - 1);
        let byte = (((pos.x - self.origin.x) / (self.bit * 8.0 + GAP)).floor().max(0.0) as usize).min(self.bytes - 1);
        let in_byte = ((pos.x - self.origin.x - byte as f32 * (self.bit * 8.0 + GAP)) / self.bit).clamp(0.0, 7.0) as usize;
        ((line * self.bytes + byte) * 8 + in_byte).min(bits.saturating_sub(1))
    }
}

/// The frame to look at and to change. `fields`: with the colour each is shown in.
pub fn show(ui: &mut Ui, draft: &mut Draft, fields: &[(Field, Option<Color32>)], checks: &[Check], p: &Palette) {
    let n = draft.bits.len();
    let width = ui.available_width();
    let size = egui::vec2(width, Places::new(Pos2::ZERO, width, n).lines(n) as f32 * LINE - 8.0);
    let (rect, area) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let area = area.on_hover_cursor(CursorIcon::Text);
    area.widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, "The frame"));
    let at = Places::new(rect.min, width, n);
    let painter = ui.painter_at(rect.expand(2.0));
    let has_keys = area.has_focus();
    let picked = draft.picked.0.min(draft.picked.1)..=draft.picked.0.max(draft.picked.1);
    let mut wish: Option<Wish> = None;

    // The names of the fields.
    for (k, (f, color)) in fields.iter().enumerate().filter(|(_, (f, _))| f.first < n) {
        for (part, r) in at.span(f.first, f.last.min(n - 1), 0.0..NAMES - 4.0).into_iter().enumerate() {
            let r = r.shrink2(egui::vec2(0.5, 0.0));
            let response = ui.interact(r, area.id.with(("field", k, part)), Sense::click()).on_hover_text(&f.name).on_hover_cursor(CursorIcon::PointingHand);
            let (fill, line) = color.map_or((p.mantle, p.surface1), |c| (p.tint(c, 0.26), c));
            painter.rect(r, 5.0, fill, Stroke::new(1.0, if response.hovered() { p.text } else { line }), StrokeKind::Inside);
            let galley = painter.layout_no_wrap(f.name.clone(), if color.is_some() { bold(12.0) } else { body(12.0) }, if color.is_some() { p.text } else { p.subtext });
            if galley.size().x + 6.0 <= r.width() {
                painter.galley(r.center() - galley.size() / 2.0, galley, p.text);
            }
            if response.clicked() {
                wish = Some(Wish::Pick(f.first, f.last.min(n - 1)));
            }
        }
    }
    let new = |i: usize| draft.was.get(i) != Some(&draft.bits[i]);
    // The digits.
    for first in (0..n).step_by(4) {
        let r = at.digit(first);
        let bits: Vec<Bit> = draft.bits[first..(first + 4).min(n)].to_vec();
        if first % 8 == 0 {
            painter.text(Pos2::new(r.left() + 1.0, at.of(first).bottom() + NUMBERS / 2.0), Align2::LEFT_CENTER, (first + 1).to_string(), mono(11.0), p.subtext);
        }
        if bits.len() < 4 {
            continue;
        }
        let value = bits.iter().try_fold(0, |v, b| b.map(|b| v << 1 | u32::from(b))).and_then(|d| char::from_digit(d, 16));
        let response = ui.interact(r, area.id.with(("digit", first)), Sense::click()).on_hover_cursor(CursorIcon::Text);
        let text = value.map_or('·', |c| c.to_ascii_uppercase());
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, format!("Digit {}: {text}", first / 4 + 1)));
        let changed = (first..first + 4).any(new);
        if response.hovered() {
            painter.rect_filled(r.shrink2(egui::vec2(1.0, 2.0)), 5.0, p.surface0);
        }
        painter.text(r.center(), Align2::CENTER_CENTER, text, if changed { mono_bold(19.0) } else { mono(18.0) }, if changed { p.peach } else { p.text });
        if response.clicked() {
            wish = Some(Wish::Digit(first));
        }
    }
    // The bits.
    let lit = theme::mix(p.blue, p.base, 0.42);
    for (i, &bit) in draft.bits.iter().enumerate().take(n) {
        let r = at.of(i);
        let response = ui.interact(r, area.id.with(("bit", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let value = bit.map_or("no bit".to_string(), |b| u8::from(b).to_string());
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, format!("Bit {}: {value}", i + 1)));
        let fill = match (bit, new(i)) {
            (_, true) => theme::mix(p.peach, p.base, if bit == Some(true) { 0.62 } else { 0.3 }),
            (Some(true), _) => lit,
            (Some(false), _) => p.base,
            (None, _) => p.surface0,
        };
        let r = r.shrink2(egui::vec2(0.5, 1.0));
        painter.rect_filled(r, 2.0, fill);
        if response.hovered() {
            painter.rect_stroke(r, 2.0, Stroke::new(1.0, p.text), StrokeKind::Inside);
        }
        let text = bit.map_or("·", |b| if b { "1" } else { "0" });
        painter.text(r.center(), Align2::CENTER_CENTER, text, if new(i) { mono_bold(13.0) } else { mono(12.5) }, p.text);
        if response.clicked() {
            wish = Some(Wish::Flip(i));
        }
    }
    // What is picked: the digits or the bits that keys go to.
    if n > 0 {
        let y = if draft.in_hex { NAMES + 1.0..NAMES + DIGITS - 1.0 } else { NAMES + DIGITS..NAMES + DIGITS + BITS };
        for r in at.span(*picked.start(), (*picked.end()).min(n - 1), y) {
            painter.rect_stroke(r, 4.0, Stroke::new(if has_keys { 2.0 } else { 1.0 }, if has_keys { p.text } else { p.subtext }), StrokeKind::Outside);
        }
    }

    if let Some((from, to)) = lanes::dragged(ui, &area) {
        let (a, z) = (at.at(from, n), at.at(to, n));
        draft.picked = (a.min(z), a.max(z));
        draft.in_hex = from.y - at.top(a) < NAMES + DIGITS;
        area.request_focus();
    }
    if let Some(wish) = wish {
        match wish {
            Wish::Flip(i) => {
                draft.pick(i);
                draft.flip(i, checks);
            }
            Wish::Digit(i) => draft.pick_digit(i),
            Wish::Pick(a, z) => (draft.picked, draft.in_hex) = ((a, z), false),
        }
        area.request_focus();
    }
    if has_keys {
        ui.memory_mut(|m| m.set_focus_lock_filter(area.id, EventFilter { horizontal_arrows: true, vertical_arrows: true, ..EventFilter::default() }));
        draft.keys(ui, checks);
    }
}

/// What a click on the frame asks for.
enum Wish {
    Flip(usize),
    Digit(usize),
    Pick(usize, usize),
}

#[cfg(test)]
mod tests {
    use super::*;
    use kat_core::analysis::check::Kind;

    fn bits(text: &str) -> Vec<Bit> {
        text.chars().filter(|c| *c != ' ').map(|c| c.to_digit(2).map(|d| d == 1)).collect()
    }

    fn written(d: &Draft) -> String {
        d.bits.iter().map(|b| b.map_or('.', |b| if b { '1' } else { '0' })).collect()
    }

    fn holds(d: &Draft) -> bool {
        XOR.readable(&d.bits).is_some_and(|f| XOR.holds(&f))
    }

    /// The last byte is the XOR of the two before it.
    const XOR: Check = Check { at: 16, bits: 8, from: 0, to: 16, without: None, kind: Kind::Crc { poly: 1, init: 0, xor_out: 0 }, reflect_in: false, reflect_out: false };

    #[test]
    fn a_change_can_be_taken_back_and_the_checksum_follows() {
        let mut d = Draft::new(3, bits("00001111 10100101 10101010"));
        assert!(!d.is_changed() && d.keep && holds(&d));
        d.flip(0, &[XOR]);
        assert_eq!(written(&d), "100011111010010100101010");
        assert_eq!((d.changes(), d.can_undo(), d.can_redo()), (2, true, false));
        // A digit is typed, then two bits.
        d.pick_digit(9);
        d.typed("3", &[XOR]);
        assert_eq!((written(&d).as_str(), d.picked, d.in_hex), ("100011110011010110111010", (12, 15), true));
        d.pick(1);
        d.typed("11x", &[XOR]);
        assert_eq!((&written(&d)[..8], d.picked), ("11101111", (3, 3)));
        for _ in 0..4 {
            d.undo();
        }
        assert!(!d.is_changed() && !d.can_undo());
        d.redo();
        assert_eq!(d.changes(), 2);
        // The checksum itself is changed: it is left as it is from then on, until it is asked for again.
        d.flip(20, &[XOR]);
        assert!(!d.keep && !holds(&d));
        d.flip(3, &[XOR]);
        assert!(!holds(&d));
        d.put_right(&[XOR]);
        assert!(d.keep && holds(&d));
        d.start_over();
        assert!(!d.is_changed());
    }

    #[test]
    fn numbers_count_and_go_round() {
        let mut d = Draft::new(0, bits("1010 0111 11"));
        d.count(4, 7, true, &[]);
        assert_eq!(written(&d), "1010100011");
        d.count(4, 7, false, &[]);
        d.count(8, 9, true, &[]);
        assert_eq!(written(&d), "1010011100");
        d.count(8, 9, false, &[]);
        assert_eq!(written(&d), "1010011111");
        d.resize(12, &[]);
        assert_eq!(written(&d), "101001111100");
        d.resize(4, &[]);
        assert_eq!((written(&d).as_str(), d.picked), ("1010", (0, 0)));
        // A place that was no bit cannot be counted, and becomes one with a click.
        let mut d = Draft::new(0, bits("10.0"));
        d.count(0, 3, true, &[]);
        assert!(!d.is_changed() && d.value(0, 3).is_none());
        d.flip(2, &[]);
        assert_eq!(written(&d), "1000");
    }

    #[test]
    fn numbers_as_people_type_them() {
        let text = |v: Option<Vec<bool>>| v.map(|v| v.iter().map(|b| if *b { '1' } else { '0' }).collect::<String>());
        assert_eq!(text(number("5a", 8)).as_deref(), Some("01011010"));
        assert_eq!(text(number("0x5A", 7)).as_deref(), Some("1011010"));
        assert_eq!(text(number(" 0b101", 5)).as_deref(), Some("00101"));
        assert_eq!(text(number("3 FF", 10)).as_deref(), Some("1111111111"));
        assert_eq!((number("400", 10).is_some(), number("400", 11).is_some(), number("", 8), number("xy", 8)), (false, true, None, None));
        assert_eq!((hex(&number("0b1011010", 7).unwrap()), hex(&[true; 8])), ("5A".into(), "FF".into()));
        assert_eq!(text(pasted("0x5A, 0f", true)).as_deref(), Some("0101101000001111"));
        assert_eq!(text(pasted("0101 1", false)).as_deref(), Some("01011"));
        assert_eq!(text(pasted("11", true)).as_deref(), Some("00010001"));
        assert_eq!((pasted("hello", true), pasted(" ", false)), (None, None));
    }

    /// A short frame stands in one line, a long one in lines of 8 bytes, and every bit is found where it is drawn.
    #[test]
    fn every_bit_has_its_place() {
        for (width, bits, bytes) in [(1084.0, 80, 10), (1084.0, 104, 8), (600.0, 80, 6), (400.0, 33, 4), (1084.0, 12, 2)] {
            let at = Places::new(Pos2::new(30.0, 50.0), width, bits);
            assert_eq!(at.bytes, bytes, "{width} {bits}");
            for i in 0..bits {
                assert_eq!(at.at(at.of(i).center(), bits), i, "{width} {bits}");
                assert!(at.of(i).right() <= 30.0 + width + 0.5);
            }
            assert_eq!(at.span(0, bits - 1, 0.0..10.0).len(), at.lines(bits));
        }
    }
}
