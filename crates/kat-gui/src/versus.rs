//! Two presses, one under the other: which one is compared with the press on screen, of any recording that is open, and what is
//! different between them.

use crate::doc::Chip;
use crate::layout::{self, Kind};
use crate::theme::{bold, mono, Palette};
use eframe::egui::{self, Label, RichText, ScrollArea, Ui};
use kat_core::lines::Line;
use kat_core::parts::Part;
use kat_core::recording::{Frame, Recording};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

/// What the press on screen is compared with.
#[derive(Default, Clone)]
pub enum With {
    #[default]
    Nothing,
    /// The press behind it, whichever is on screen; of the last one, the one before it.
    Next,
    /// This one.
    This(Rc<Other>),
}

/// A recording that is open, and its presses, to choose one from.
pub struct Shelf {
    pub name: String,
    pub rec: Arc<Recording>,
    pub parts: Arc<Vec<Part>>,
    pub chips: Rc<Vec<Chip>>,
}

impl Shelf {
    /// Press `i` of it. `named`: it is told of which recording it is.
    pub fn press(&self, i: usize, named: bool) -> Option<Rc<Other>> {
        let (part, chip) = (self.parts.get(i)?.clone(), self.chips.get(i)?);
        let what = if chip.press.is_some() { "press" } else { "signal" };
        let name = format!("{what} {}, {}", i + 1, chip.name);
        Some(Rc::new(Other { rec: self.rec.clone(), part, name, button: chip.name.clone(), of: named.then(|| self.name.clone()), lines: RefCell::default() }))
    }
}

/// The press that another is compared with.
pub struct Other {
    pub rec: Arc<Recording>,
    pub part: Part,
    /// "press 2, Unlock", and its button alone.
    pub name: String,
    pub button: String,
    /// The recording it is of, where that is another one.
    pub of: Option<String>,
    lines: RefCell<HashMap<usize, Option<Rc<Line>>>>,
}

impl Other {
    pub fn frame(&self) -> Option<&Frame> {
        self.rec.press_frame(self.part.press?)
    }

    /// Where the bits of frame `i` are; worked out once.
    pub fn line(&self, i: usize) -> Option<Rc<Line>> {
        self.lines.borrow_mut().entry(i).or_insert_with(|| self.rec.line(i).map(Rc::new)).clone()
    }
}

/// The copies of a press that were read, or those of a signal nothing reads: the pulses of each, and its frame.
pub fn copies(rec: &Recording, part: &Part) -> Vec<(Range<usize>, Option<usize>)> {
    match part.press.and_then(|p| rec.presses.get(p)) {
        Some(press) => press.frames.iter().map(|&f| (rec.frames[f].pulses.clone(), Some(f))).collect(),
        None => part.copies.iter().map(|c| (c.pulses.clone(), None)).collect(),
    }
}

/// Where a copy begins (µs): with its first bit, where that is known of both, or with its first pulse.
pub fn later(mine: (&Recording, &Range<usize>, Option<&Line>), other: (&Recording, &Range<usize>, Option<&Line>)) -> f64 {
    let bit = |l: Option<&Line>| l.and_then(|l| l.frame().first()).map(|s| s.start_us as f64);
    match (bit(mine.2), bit(other.2)) {
        (Some(a), Some(b)) => b - a,
        _ => other.0.starts[other.1.start] as f64 - mine.0.starts[mine.1.start] as f64,
    }
}

/// Whether bit `i` of `other` is the same in `mine`. Counted from the end: the first bits of either can be missing. None: `mine`
/// has no such bit.
pub fn is_same(mine: &Line, other: &Line, i: usize) -> Option<bool> {
    let (a, b) = (mine.frame(), other.frame());
    let k = (i + a.len()).checked_sub(b.len())?;
    Some(a.get(k)?.bit == b.get(i)?.bit)
}

/// How many bits both have, and how many of those are different.
pub fn count(mine: &Line, other: &Line) -> (usize, usize) {
    let both: Vec<bool> = (0..other.frame().len()).filter_map(|i| is_same(mine, other, i)).collect();
    (both.len(), both.iter().filter(|same| !**same).count())
}

/// What two frames say, thing by thing: its name, and what it is in either.
fn things(a: (&Frame, &str), b: (&Frame, &str)) -> Vec<(String, String, String)> {
    let none = || "none".to_string();
    let mut out = vec![("Protocol".to_string(), a.0.protocol.clone(), b.0.protocol.clone())];
    let mut add = |name: &str, a: Option<String>, b: Option<String>| {
        if a.is_some() || b.is_some() {
            out.push((name.to_string(), a.unwrap_or_else(none), b.unwrap_or_else(none)));
        }
    };
    add("Remote", a.0.remote(), b.0.remote());
    add("Button", Some(a.1.to_string()), Some(b.1.to_string()));
    add("Counter", a.0.counter(), b.0.counter());
    let word = layout::of(&a.0.protocol).filter(|_| a.0.protocol == b.0.protocol && a.0.signal.data_count_bit == b.0.signal.data_count_bit);
    match word {
        Some(w) => {
            let told = |k: Kind, f: &Frame| match k {
                Kind::Serial => f.signal.serial.is_some(),
                Kind::Button => f.signal.button.is_some(),
                Kind::Counter => f.signal.counter.is_some(),
                _ => false,
            };
            for f in w.fields.iter().filter(|f| !told(f.kind, a.0)) {
                let value = |of: &Frame| Some(format!("{:0w$X}", f.read(of.signal.data), w = f.width.div_ceil(4)));
                add(&f.name, value(a.0), value(b.0));
            }
        }
        None => {
            let value = |f: &Frame| Some(format!("{:0w$X}", f.signal.data, w = f.signal.data_count_bit.clamp(1, 64).div_ceil(4)));
            add("Data", value(a.0), value(b.0));
        }
    }
    out
}

/// How many bits of the number, the button and the counter are different.
fn named(a: &Frame, b: &Frame) -> usize {
    let (a, b) = (&a.signal, &b.signal);
    let apart = |a: u64, b: u64| (a ^ b).count_ones() as usize;
    let word = |s: Option<u32>| u64::from(s.unwrap_or_default());
    apart(word(a.serial), word(b.serial)) + apart(word(a.button.map(u32::from)), word(b.button.map(u32::from))) + apart(word(a.counter.map(u32::from)), word(b.counter.map(u32::from)))
}

/// How much further the counter of `b` is, where both are of one remote.
fn ahead(a: &Frame, b: &Frame) -> Option<String> {
    if a.protocol != b.protocol || a.signal.serial != b.signal.serial {
        return None;
    }
    let by = i64::from(b.signal.counter?) - i64::from(a.signal.counter?);
    match by {
        0 => None,
        1.. => Some(format!("{by} later")),
        _ => Some(format!("{} earlier", -by)),
    }
}

/// What is different, in words. `mine`: the frame on screen, and what its button is called. `bits`: how many both have, and how
/// many of those are different.
pub fn show(ui: &mut Ui, p: &Palette, mine: Option<(&Frame, &str)>, other: &Other, bits: Option<(usize, usize)>) {
    let quiet = |ui: &mut Ui, t: String| ui.add(Label::new(RichText::new(t).color(p.subtext)).wrap());
    egui::Frame::new().fill(p.tint(p.peach, 0.13)).corner_radius(10.0).inner_margin(12.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.add(Label::new(RichText::new(format!("Compared with {}", other.name)).font(bold(14.0))).wrap());
        if let Some(of) = &other.of {
            quiet(ui, format!("Of {of}"));
        }
        let (Some(mine), Some(frame)) = (mine, other.frame()) else {
            quiet(ui, "KAT does not read both of them, so there are only the pulses to compare.".into());
            return;
        };
        let (same, different): (Vec<_>, Vec<_>) = things(mine, (frame, &other.button)).into_iter().partition(|t| t.1 == t.2);
        for (name, a, b) in &different {
            let more = if name == "Counter" { ahead(mine.0, frame).map_or(String::new(), |t| format!(", {t}")) } else { String::new() };
            ui.label(RichText::new(format!("{name}{more}")).color(p.subtext));
            ui.add(Label::new(RichText::new(format!("{a} → {b}")).font(mono(13.0))).wrap());
        }
        if different.is_empty() {
            quiet(ui, "Both say the same: it is one code, sent twice.".into());
        } else if !same.is_empty() {
            quiet(ui, format!("The same in both: {}.", same.iter().map(|t| t.0.to_lowercase()).collect::<Vec<_>>().join(", ")));
        }
        if let Some((all, count)) = bits.filter(|b| b.0 > 0) {
            // Two frames that say different things have different checksums, wherever these stand.
            let checked = !different.is_empty() && mine.0.check == Some(true) && frame.check == Some(true);
            let more = if checked && count > named(mine.0, frame) { ", the checksum's among them" } else { "" };
            quiet(ui, format!("{count} of {all} bits are different{more}."));
        }
    });
}

/// The list to choose from; the press that was chosen. `own`: the recording on screen.
pub fn choose(ui: &mut Ui, now: &With, own: &Shelf, others: &[Shelf], on: Option<usize>) -> Option<With> {
    let mut picked = None;
    if ui.selectable_label(matches!(now, With::Next), "The next press").clicked() {
        picked = Some(With::Next);
    }
    for (n, shelf) in std::iter::once(own).chain(others).enumerate() {
        let title = if n == 0 { "Another press here".to_string() } else { shelf.name.clone() };
        ui.add_enabled_ui(!shelf.parts.is_empty(), |ui| {
            ui.menu_button(title, |ui| {
                ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    for (i, c) in shelf.chips.iter().enumerate().filter(|(i, _)| n > 0 || on != Some(*i)) {
                        let more = c.about.lines().next().unwrap_or_default();
                        if ui.button(format!("{}. {}, {more}", i + 1, c.name)).clicked() {
                            picked = shelf.press(i, n > 0).map(With::This);
                        }
                    }
                });
            });
        });
    }
    if picked.is_some() {
        ui.close();
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(buttons: &[u8]) -> Recording {
        let dir = std::env::temp_dir().join(format!("kat-gui-versus-{}-{}", std::process::id(), buttons.iter().map(|b| b.to_string()).collect::<String>()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("key.sub");
        std::fs::write(&path, crate::start::presses_of(buttons).unwrap()).unwrap();
        let rec = kat_core::recording::open(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        rec
    }

    /// Two presses of one key: the button, the counter and the checksum are different, and the number is not.
    #[test]
    fn what_is_different_between_two_presses() {
        let rec = heard(&[1, 2, 2]);
        let frame = |i: usize| rec.press_frame(i).unwrap();
        let line = |i: usize| rec.line(rec.press_copy(i).unwrap()).unwrap();
        let differ = |a: usize, b: usize| -> Vec<(String, String, String)> { things((frame(a), &frame(a).button_label()), (frame(b), &frame(b).button_label())).into_iter().filter(|t| t.1 != t.2).collect() };
        let names = |a, b| differ(a, b).into_iter().map(|t| t.0).collect::<Vec<_>>();
        assert_eq!(names(0, 1)[..2], ["Button", "Counter"], "{:?}", differ(0, 1));
        assert_eq!(differ(0, 1)[1], ("Counter".into(), "01A4".into(), "01A5".into()));
        assert_eq!(names(1, 2)[0], "Counter");
        assert!(differ(1, 1).is_empty());
        assert_eq!((ahead(frame(0), frame(2)), ahead(frame(2), frame(0)), ahead(frame(1), frame(1))), (Some("2 later".into()), Some("2 earlier".into()), None));
        // Bit by bit: the same frame has no difference, and the first two have one in the counter, the button and the CRC.
        assert_eq!(count(&line(0), &line(0)).1, 0);
        let (all, different) = count(&line(0), &line(1));
        assert!(all >= 60 && (3..=14).contains(&different), "{different} of {all}");
    }

    /// What nothing reads is laid under the other by its first pulse.
    #[test]
    fn copies_begin_with_their_first_bit_or_pulse() {
        let rec = heard(&[1, 2]);
        let parts = kat_core::parts::parts(&rec);
        let (a, b) = (copies(&rec, &parts[0]), copies(&rec, &parts[1]));
        assert!(!a.is_empty() && a.iter().all(|c| c.1.is_some()));
        let by_pulse = later((&rec, &a[0].0, None), (&rec, &b[0].0, None));
        let (one, two) = (rec.line(a[0].1.unwrap()).unwrap(), rec.line(b[0].1.unwrap()).unwrap());
        let by_bit = later((&rec, &a[0].0, Some(&one)), (&rec, &b[0].0, Some(&two)));
        assert!(by_pulse > 500_000.0 && (by_pulse - by_bit).abs() < 5_000.0, "{by_pulse} {by_bit}");
    }
}
