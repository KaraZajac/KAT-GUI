//! A signal on the workbench: all bursts of one kind, the rules they are read by, and what comes out. The Reverse
//! screen shows it.

use crate::notes::{FieldNote, Reading};
use kat_core::analysis::compare::Class;
use kat_core::analysis::reverse::{self, Bit, Burst, Code, Columns, Fit, Rules, Table};
use kat_core::parts::{self, Part, Slice};
use kat_core::protocols::protocol_info;
use kat_core::recording::Recording;
use std::collections::HashMap;
use std::sync::Arc;

/// What is on the bench: a kind of signal by its place among the recording's kinds, or a stretch of the recording
/// (µs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Topic {
    Kind(usize),
    Stretch(u64, u64),
}

pub struct Bench {
    /// What it is called in the notes.
    key: String,
    parts: Arc<Vec<Part>>,
    /// The parts it is made of, and the button of each press.
    of: Vec<usize>,
    names: HashMap<usize, String>,
    pub pause_us: u32,
    pub rules: Rules,
    /// The rules that were found, to go back to.
    found: Rules,
    clock: Option<(f64, f64)>,
    pub slices: Vec<Slice>,
    bursts: Vec<Burst>,
    pub table: Table,
    pub columns: Columns,
    pub fit: Fit,
    /// The first and the last column of the picked field.
    pub picked: Option<(usize, usize)>,
    pub naming: String,
    pub fields: Vec<FieldNote>,
    /// Protocols with pulses like these, and the one that reads it.
    pub similar: Vec<String>,
    pub protocol: Option<String>,
    /// Counts up whenever the bits change, for whoever draws them.
    pub version: u64,
}

impl Bench {
    /// Put a kind of signal on the bench. `saved`: how it was read before.
    pub fn new(rec: &Recording, parts: Arc<Vec<Part>>, of: Vec<usize>, saved: &[Reading]) -> Option<Self> {
        let first = parts.get(*of.first()?)?;
        let frame = first.press.and_then(|i| rec.press_frame(i));
        let measured = parts::measure(rec, first);
        let clock = measured.clock.as_ref().map(|c| (c.tick_us, c.skew_us)).or(measured.report.te().map(|t| (t.te_us, t.skew_us)));
        let key = match frame {
            Some(f) => format!("{} {}", f.protocol, f.remote().unwrap_or_default()).trim().to_string(),
            None => format!("unread {:.0}", clock.map_or(0.0, |c| c.0)),
        };
        let names = of.iter().filter_map(|&i| Some((i, rec.press_frame(parts.get(i)?.press?)?.button_label()))).collect();
        let hint = match frame {
            Some(f) => protocol_info(&f.protocol).and_then(|i| Code::of(i.encoding)),
            None => Code::guessed(&measured.report.timing.coding),
        };
        let usual = parts::usual_pause(rec, &parts, &of);
        let saved = saved.iter().find(|r| r.signal == key);
        let start = Rules { code: Code::Levels, flip: false, clock_us: clock.map_or(500.0, |c| c.0), skew_us: 0.0, beside: reverse::Beside::Fixed(0.0), line_up: reverse::LineUp::Shared, shift: 0 };
        let mut bench = Self {
            key,
            of,
            names,
            pause_us: saved.map_or(usual, |r| r.pause_us),
            rules: start,
            found: start,
            clock,
            slices: Vec::new(),
            bursts: Vec::new(),
            table: reverse::read(&[], &start),
            columns: reverse::columns(&reverse::read(&[], &start), &[], |_| None),
            fit: Fit { bits: 0, bad: 0, covered: 0.0, alike: 1.0 },
            picked: None,
            naming: String::new(),
            fields: saved.map_or(Vec::new(), |r| r.fields.clone()),
            similar: measured.similar.iter().map(|k| k.name.to_string()).collect(),
            protocol: frame.map(|f| f.protocol.clone()),
            version: 0,
            parts,
        };
        bench.cut(rec);
        bench.found = bench.as_decoded(rec, reverse::guess(&bench.bursts, hint, clock).unwrap_or(start));
        bench.rules = saved.map_or(bench.found, |r| r.rules);
        bench.read();
        // Something to look at in the panel beside it: what changes.
        let varies = bench.columns.fields.iter().find(|f| f.class != Class::Fixed);
        bench.picked = varies.map(|f| (f.start, f.start + f.len - 1));
        Some(bench)
    }

    /// Where a decoder says what the bits are, 0 and 1 are as it has them.
    fn as_decoded(&self, rec: &Recording, rules: Rules) -> Rules {
        let frame = self.of.iter().find_map(|&i| self.parts[i].copies.iter().find_map(|c| c.frame));
        let Some(line) = frame.and_then(|f| rec.line(f)).filter(|l| l.matched) else { return rules };
        let want: Vec<bool> = line.frame().iter().map(|s| s.bit).take(48).collect();
        let table = reverse::read(&self.bursts, &rules);
        let has = |flip: bool| table.rows.iter().take(8).any(|r| r.bits.windows(want.len()).any(|w| w.iter().zip(&want).all(|(a, b)| *a == Some(*b != flip))));
        Rules { flip: !want.is_empty() && !has(false) && has(true), ..rules }
    }

    /// Cut the parts into bursts at the pause.
    pub fn cut(&mut self, rec: &Recording) {
        self.slices = parts::slices(rec, &self.parts, &self.of, self.pause_us);
        self.bursts = self.slices.iter().map(|s| Burst { pulses: parts::stored(rec, s.pulses.clone()), press: s.part }).collect();
        self.read();
    }

    /// Read the bursts by the rules.
    pub fn read(&mut self) {
        self.table = reverse::read(&self.bursts, &self.rules);
        self.fit = reverse::judge(&self.bursts, &self.rules, &self.table);
        let presses: Vec<usize> = self.slices.iter().map(|s| s.part).collect();
        self.columns = reverse::columns(&self.table, &presses, |p| self.names.get(&p).cloned());
        let last = self.table.columns.saturating_sub(1);
        self.picked = self.picked.filter(|(a, _)| *a <= last).map(|(a, z)| (a, z.min(last)));
        self.version += 1;
    }

    /// Read in another line code, with the clock and the place to begin that suit it best.
    pub fn choose(&mut self, code: Code) {
        let fitted = reverse::fit(&self.bursts, code, self.clock);
        self.rules = Rules { flip: false, ..fitted.unwrap_or(Rules { code, shift: 0, ..self.rules }) };
        self.read();
    }

    pub fn find_clock(&mut self) {
        self.rules.clock_us = reverse::find_clock(&self.bursts, &self.rules);
        self.read();
    }

    /// Back to what was found.
    pub fn start_over(&mut self, rec: &Recording) {
        self.pause_us = parts::usual_pause(rec, &self.parts, &self.of);
        self.rules = self.found;
        self.cut(rec);
    }

    /// Whether anything is set otherwise than it was found.
    pub fn is_changed(&self) -> bool {
        self.rules != self.found
    }

    /// The clock that can be set (µs).
    pub fn clocks(&self) -> std::ops::RangeInclusive<f64> {
        let middle = if self.rules.code == self.found.code { self.found.clock_us } else { self.rules.clock_us };
        middle * 0.6..=middle * 1.6
    }

    pub fn part(&self, i: usize) -> Option<&Part> {
        self.parts.get(i)
    }

    /// The button of a press, or "Not read".
    pub fn name(&self, part: usize) -> &str {
        self.names.get(&part).map_or("Not read", String::as_str)
    }

    /// The columns `first..=last` of a row as text: hex where it is whole digits, else the bits.
    pub fn value(&self, row: usize, (first, last): (usize, usize)) -> String {
        let bits: Option<Vec<bool>> = (first..=last).map(|c| self.table.rows.get(row)?.get(c).flatten()).collect();
        bits.map_or("?".into(), |b| written(&b))
    }

    /// What a field does from press to press, in words.
    pub fn does(&self, (first, last): (usize, usize)) -> Option<String> {
        let f = self.columns.fields.iter().find(|f| f.start <= first && last < f.start + f.len)?;
        Some(match f.class {
            Class::Fixed => "The same in every press.".into(),
            Class::Counter(n) => {
                let c = self.columns.counters.get(n)?;
                let way = if c.down { "down" } else { "up" };
                let step = if c.steps.0 == c.steps.1 { c.steps.0.to_string() } else { format!("{} to {}", c.steps.0, c.steps.1) };
                format!("Bits {} to {} {} {way} by {step} from press to press.", c.start + 1, c.start + c.len, if c.sure { "count" } else { "seem to count" })
            }
            Class::Group { sure } => format!("{} the button that is pressed.", if sure { "Follows" } else { "Seems to follow" }),
            Class::Rare => "Changes now and then.".into(),
            Class::EveryTime => "Changes with every press.".into(),
            Class::Varies => "Changes without a pattern.".into(),
        })
    }

    /// Give the picked columns a name; a field that lies under them makes way.
    pub fn add_field(&mut self) {
        let (Some((first, last)), name) = (self.picked, self.naming.trim().to_string()) else { return };
        if name.is_empty() {
            return;
        }
        self.fields.retain(|f| f.last < first || f.first > last);
        self.fields.push(FieldNote { name, first, last });
        self.fields.sort_by_key(|f| f.first);
        self.naming.clear();
    }

    /// The named field that is picked.
    pub fn picked_field(&self) -> Option<usize> {
        let picked = self.picked?;
        self.fields.iter().position(|f| (f.first, f.last) == picked)
    }

    /// What is kept of it in the notes; None: nothing was changed by hand.
    pub fn reading(&self) -> Option<Reading> {
        (self.is_changed() || !self.fields.is_empty()).then(|| Reading { signal: self.key.clone(), pause_us: self.pause_us, rules: self.rules, fields: self.fields.clone() })
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    /// Every burst's bits and named fields, a line each, separated by commas.
    pub fn as_csv(&self, rec: &Recording) -> String {
        let quoted = |s: &str| if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
        let mut out = String::from("press,button,burst,starts_s,bits");
        for f in &self.fields {
            out += &format!(",{}", quoted(&f.name));
        }
        out.push('\n');
        let (mut press, mut burst, mut before) = (0, 0, None);
        for (i, s) in self.slices.iter().enumerate() {
            if before != Some(s.part) {
                (press, burst, before) = (press + 1, 0, Some(s.part));
            }
            burst += 1;
            let bits: String = (0..self.table.columns).map(|c| text(self.table.rows[i].get(c))).collect();
            out += &format!("{press},{},{burst},{:.4},{bits}", quoted(self.name(s.part)), rec.starts[s.pulses.start] as f64 / 1e6);
            for f in &self.fields {
                out += &format!(",{}", self.value(i, (f.first, f.last)));
            }
            out.push('\n');
        }
        out
    }
}

/// A place in the table as a letter: a bit, one that makes no sense, or none at all.
fn text(place: Option<Bit>) -> char {
    match place {
        Some(Some(true)) => '1',
        Some(Some(false)) => '0',
        Some(None) => '?',
        None => ' ',
    }
}

/// Bits as people read them: up to 16 of them as they are, whole digits and longer ones in hex.
pub fn written(bits: &[bool]) -> String {
    if bits.len() <= 4 || bits.len() <= 16 && !bits.len().is_multiple_of(4) {
        return bits.iter().map(|b| if *b { '1' } else { '0' }).collect();
    }
    let lead = bits.len() % 4;
    let digit = |c: &[bool]| char::from_digit(c.iter().fold(0, |v, b| v << 1 | u32::from(*b)), 16).unwrap_or('?').to_ascii_uppercase();
    let first = (lead > 0).then(|| digit(&bits[..lead]));
    first.into_iter().chain(bits[lead..].chunks(4).map(digit)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_in_writing() {
        let bits = |s: &str| s.chars().map(|c| c == '1').collect::<Vec<bool>>();
        assert_eq!(written(&bits("101")), "101");
        assert_eq!(written(&bits("1010")), "1010");
        assert_eq!(written(&bits("10101111")), "AF");
        assert_eq!(written(&bits("1010111")), "1010111");
        assert_eq!(written(&bits("110101111000011110000")), "1AF0F0");
    }
}
