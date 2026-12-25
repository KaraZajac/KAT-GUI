//! A signal on the workbench: all bursts of one kind, the rules they are read by, and what comes out. The Reverse
//! screen shows it.

use crate::doc::Work;
use crate::layout;
use crate::notes::{FieldNote, Reading};
use eframe::egui::Context;
use kat_core::analysis::check::{self, Check, Found};
use kat_core::analysis::compare::Class;
use kat_core::analysis::reverse::{self, Bit, Burst, Code, Columns, Fit, Lengths, Rules, Table};
use kat_core::analysis::values::{self, Place};
use kat_core::edit::Read;
use kat_core::parts::{self, Part, Slice};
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

/// A checksum of the frame, and in how many of the presses it holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    pub check: Check,
    pub holds: usize,
    pub of: usize,
}

/// What a field of the frame is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Is {
    /// It was given a name; its place among [`Bench::fields`].
    Named(usize),
    /// Its place among [`Bench::checks`].
    Check(usize),
    /// A number the decoder reads: its place in [`NUMBERS`].
    Number(usize),
    /// What KAT knows to stand there, by its place in [`Bench::laid`].
    Laid(usize),
    /// What its bits do from press to press.
    Plain(Class),
}

/// The numbers a decoder reads in a frame, as the screens call them.
pub const NUMBERS: [&str; 3] = ["Remote", "Button", "Counter"];

/// A field of the frame as it is shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub first: usize,
    pub last: usize,
    pub name: String,
    pub is: Is,
}

/// A field that KAT knows the protocol to have ([`crate::layout`]), where it stands in these frames.
#[derive(Debug, Clone, PartialEq)]
pub struct Laid {
    pub first: usize,
    pub last: usize,
    pub kind: layout::Kind,
    pub name: &'static str,
    pub note: &'static str,
}

pub struct Bench {
    /// What it is called in the notes.
    key: String,
    parts: Arc<Vec<Part>>,
    /// The parts it is made of, and the button of each press.
    of: Vec<usize>,
    names: HashMap<usize, String>,
    /// What the decoder read in each press ([`NUMBERS`]), and where that stands in the frame.
    read: HashMap<usize, [Option<u32>; 3]>,
    known: Vec<(usize, Place)>,
    /// The decoder's data word of each press, and how many bits it has.
    words: HashMap<usize, (u64, usize)>,
    pub laid: Vec<Laid>,
    pub pause_us: u32,
    pub rules: Rules,
    /// The rules that were found, to go back to.
    found: Rules,
    clock: Option<(f64, f64)>,
    pub slices: Vec<Slice>,
    bursts: Vec<Burst>,
    /// Where KAT's decoder says the frame in each begins, and the bits of those frames.
    frames_at: Vec<Option<reverse::FrameAt>>,
    lines: HashMap<usize, Option<kat_core::lines::Line>>,
    pub table: Table,
    pub columns: Columns,
    pub fit: Fit,
    /// The first and the last column of the picked field.
    pub picked: Option<(usize, usize)>,
    pub naming: String,
    pub fields: Vec<FieldNote>,
    /// The checksums of the frame: those that were found, or the ones set by hand. And others that could be.
    pub checks: Vec<Checked>,
    pub perhaps: Vec<Checked>,
    pub by_hand: bool,
    search: Option<(u64, Work<Vec<Found>>)>,
    searched: Option<u64>,
    lengths: Lengths,
    /// When the bits of a row begin and end, once that was asked for.
    placed: HashMap<usize, Arc<Vec<(f64, f64)>>>,
    /// Protocols with pulses like these, and the one that reads it.
    pub similar: Vec<String>,
    pub protocol: Option<String>,
    /// Counts up whenever the bits change, for whoever draws them.
    pub version: u64,
}

impl Bench {
    /// Put a kind of signal on the bench. `saved`: how it was read before. `given`: what the user calls the button of a part.
    pub fn new(rec: &Recording, parts: Arc<Vec<Part>>, of: Vec<usize>, saved: &[Reading], given: &HashMap<usize, String>) -> Option<Self> {
        let first = parts.get(*of.first()?)?;
        let frame = first.press.and_then(|i| rec.press_frame(i));
        let measured = parts::measure(rec, first);
        let clock = measured.clock.as_ref().map(|c| (c.tick_us, c.skew_us)).or(measured.report.te().map(|t| (t.te_us, t.skew_us)));
        let key = match frame {
            Some(f) => format!("{} {}", f.protocol, f.remote().unwrap_or_default()).trim().to_string(),
            None => format!("unread {:.0}", clock.map_or(0.0, |c| c.0)),
        };
        let label = |i: usize| given.get(&i).cloned().or_else(|| Some(rec.press_frame(parts.get(i)?.press?)?.button_label()));
        let names = of.iter().filter_map(|&i| Some((i, label(i)?))).collect();
        let numbers = |i: usize| {
            let s = &rec.press_frame(parts.get(i)?.press?)?.signal;
            Some((i, [s.serial, s.button.map(u32::from), s.counter.map(u32::from)]))
        };
        let read = of.iter().filter_map(|&i| numbers(i)).collect();
        // (One that came in damaged says nothing of where the fields are.)
        let word = |i: usize| {
            let f = rec.press_frame(parts.get(i)?.press?).filter(|f| f.check != Some(false))?;
            Some((i, (f.signal.data, f.signal.data_count_bit.min(64))))
        };
        let words = of.iter().filter_map(|&i| word(i)).collect();
        let usual = parts::usual_pause(rec, &parts, &of);
        let saved = saved.iter().find(|r| r.signal == key);
        let start = Rules { code: Code::Levels, flip: false, clock_us: clock.map_or(500.0, |c| c.0), skew_us: 0.0, beside: reverse::Beside::Fixed(0.0), line_up: reverse::LineUp::Shared, shift: 0 };
        let mut bench = Self {
            key,
            of,
            names,
            read,
            frames_at: Vec::new(),
            lines: HashMap::new(),
            known: Vec::new(),
            words,
            laid: Vec::new(),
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
            checks: Vec::new(),
            perhaps: Vec::new(),
            by_hand: false,
            search: None,
            searched: None,
            lengths: Lengths::of(&[], &start),
            placed: HashMap::new(),
            similar: measured.similar.iter().map(|k| k.name.to_string()).collect(),
            protocol: frame.map(|f| f.protocol.clone()),
            version: 0,
            parts,
        };
        bench.cut_with(rec, false);
        bench.found = parts::rules(rec, &bench.parts, &bench.of, &bench.bursts, clock).unwrap_or(start);
        bench.rules = saved.map_or(bench.found, |r| r.rules);
        bench.cut(rec);
        if let Some(checks) = saved.and_then(|r| r.checks.clone()) {
            bench.set_checks(checks);
        }
        // Something to look at in the panel beside it: what changes.
        let varies = bench.columns.fields.iter().find(|f| f.class != Class::Fixed);
        bench.picked = varies.map(|f| (f.start, f.start + f.len - 1));
        Some(bench)
    }

    /// Cut the parts into bursts: at the pause, and where the frame begins again without one.
    pub fn cut(&mut self, rec: &Recording) {
        self.cut_with(rec, true);
    }

    fn cut_with(&mut self, rec: &Recording, repeats: bool) {
        self.slices = parts::slices(rec, &self.parts, &self.of, self.pause_us);
        if repeats {
            self.slices = parts::cut_repeats(rec, std::mem::take(&mut self.slices), &self.rules);
        }
        self.bursts = self.slices.iter().map(|s| Burst { pulses: parts::stored(rec, s.pulses.clone()), press: s.part }).collect();
        self.frames_at = parts::frames_at(rec, &self.parts, &self.slices, &mut self.lines);
        self.read();
    }

    /// Read the bursts by the rules.
    pub fn read(&mut self) {
        self.table = reverse::read_by(&self.bursts, &self.rules, &self.frames_at);
        self.fit = reverse::judge(&self.bursts, &self.rules, &self.table);
        self.lengths = Lengths::of(&self.bursts, &self.rules);
        self.columns = reverse::columns(&self.table, &self.presses(), |p| self.names.get(&p).cloned());
        let last = self.table.columns.saturating_sub(1);
        self.picked = self.picked.filter(|(a, _)| *a <= last).map(|(a, z)| (a, z.min(last)));
        self.placed.clear();
        self.find_numbers();
        self.version += 1;
    }

    /// Where the numbers stand that the decoder reads, and what else KAT knows of the frame.
    fn find_numbers(&mut self) {
        self.known.clear();
        self.laid.clear();
        let frames = self.frames();
        self.find_layout(&frames);
        // What the layout does not say is found by comparing: the bits that say in every press what the decoder says.
        for which in 0..NUMBERS.len() {
            if self.known.iter().any(|k| k.0 == which) {
                continue;
            }
            let said: Option<Vec<u32>> = frames.iter().map(|f| self.read.get(&f.0)?[which]).collect();
            let Some(said) = said.filter(|s| !s.is_empty()) else { continue };
            let bits: Vec<Vec<bool>> = frames.iter().map(|f| f.2.clone()).collect();
            for place in values::find(&bits, &said) {
                if self.is_free(place.first, place.first + place.bits - 1) {
                    self.known.push((which, place));
                }
            }
        }
    }

    /// Whether nothing is known of these bits yet.
    fn is_free(&self, first: usize, last: usize) -> bool {
        self.known.iter().all(|(_, p)| p.first + p.bits <= first || last < p.first) && self.laid.iter().all(|l| l.last < first || last < l.first)
    }

    /// Where the fields stand that KAT knows the protocol to have: the decoder's data word is found among the bits, at the
    /// same place in every press, or none of them is named. A number is taken only where it says what the decoder reads.
    fn find_layout(&mut self, frames: &[(usize, usize, Vec<bool>)]) {
        let Some(word) = self.protocol.as_deref().and_then(layout::of) else { return };
        // A word that is filled up from the left has bits at its end that are not the frame's.
        for full in [false, true] {
            let mut at: HashMap<(isize, bool), usize> = HashMap::new();
            let mut said: Vec<(u64, usize, [Option<u32>; 3])> = Vec::new();
            for (part, _, bits) in frames {
                let (Some(&(data, long)), Some(&numbers)) = (self.words.get(part), self.read.get(part)) else { continue };
                let more = if full { word.bits.saturating_sub(long) } else { 0 };
                for place in layout::find(bits, data >> more, long) {
                    *at.entry(place).or_default() += 1;
                }
                said.push((data, long + more, numbers));
            }
            // In nearly every press: one in twenty can be odd. (As it is, rather than turned over, where it could be either.)
            let nearly = |n: usize| n > 0 && n * 20 >= said.len() * 19;
            let at = at.into_iter().filter(|(_, n)| nearly(*n)).map(|(place, _)| place).min_by_key(|(d, turned)| (*turned, d.unsigned_abs()));
            let (Some((begins, turned)), Some(&(_, long, _))) = (at, said.first()) else { continue };
            for f in &word.fields {
                let place = f.place(long).and_then(|(a, z)| Some((a.checked_add_signed(begins)?, z.checked_add_signed(begins)?)));
                let Some((first, last)) = place.filter(|(a, z)| *z < self.table.columns && self.is_free(*a, *z)) else { continue };
                let which = [layout::Kind::Serial, layout::Kind::Button, layout::Kind::Counter].iter().position(|k| *k == f.kind);
                let says_it = |which: usize| nearly(said.iter().filter(|(data, _, n)| n[which].is_none_or(|n| u64::from(n) == f.read(*data))).count());
                match which.filter(|&w| f.name == NUMBERS[w] && f.note.is_empty()) {
                    Some(w) if says_it(w) => self.known.push((w, Place { first, bits: f.width, inverted: turned, reversed: f.reversed })),
                    // What is there now and then is not it.
                    Some(_) => {}
                    None => self.laid.push(Laid { first, last, kind: f.kind, name: &f.name, note: &f.note }),
                }
            }
            return;
        }
    }

    /// When each bit of a row begins and ends in the recording (µs).
    pub fn places(&mut self, rec: &Recording, row: usize) -> Arc<Vec<(f64, f64)>> {
        let (slice, burst, r) = (&self.slices[row], &self.bursts[row], &self.table.rows[row]);
        let of = || {
            let start = rec.starts[slice.pulses.start] as f64;
            let all = reverse::places(&burst.pulses, &self.rules);
            Arc::new(all.into_iter().skip(r.first).take(r.bits.len()).map(|b| (start + b.1, start + b.2)).collect())
        };
        self.placed.entry(row).or_insert_with(of).clone()
    }

    /// Whether checksum `i` holds in a row; None: some of the bits it needs are not there.
    pub fn holds(&self, row: usize, i: usize) -> Option<bool> {
        let r = self.table.rows.get(row)?;
        let check = &self.checks.get(i)?.check;
        let bits: Vec<Bit> = (0..self.table.columns).map(|c| r.bit(c)).collect();
        Some(check.holds(&check.readable(&bits)?))
    }

    /// The press each burst is of.
    fn presses(&self) -> Vec<usize> {
        self.slices.iter().map(|s| s.part).collect()
    }

    /// The presses whose frames are whole and can be compared: each with its row and its bits.
    pub fn frames(&self) -> Vec<(usize, usize, Vec<bool>)> {
        reverse::frames(&self.table, &self.presses())
    }

    /// Look for checksums in the frames as they are read now, on a thread of its own. Call it for as long as the bench is
    /// on screen.
    pub fn look_for_checks(&mut self, ctx: &Context) {
        if self.searched == Some(self.version) {
            return;
        }
        if self.search.is_none() {
            let frames = self.to_check();
            self.search = Some((self.version, Work::start(move || check::find_in(&frames))));
        }
        let Some((version, work)) = &mut self.search else { return };
        let (version, Some(found)) = (*version, work.look(ctx).cloned()) else { return };
        self.search = None;
        // The bits are others by now: once more.
        if version != self.version {
            ctx.request_repaint();
            return;
        }
        self.take_checks(&found);
    }

    /// The same at once, for who can wait.
    pub fn look_for_checks_now(&mut self) {
        let found = check::find_in(&self.to_check());
        self.take_checks(&found);
    }

    /// The frames a checksum is looked for in: those of one length together.
    fn to_check(&self) -> Vec<Vec<Vec<bool>>> {
        reverse::frame_sets(&self.table, &self.presses()).into_iter().map(|s| s.into_iter().map(|f| f.2).collect()).collect()
    }

    fn take_checks(&mut self, found: &[Found]) {
        self.searched = Some(self.version);
        let of = |f: &Found| Checked { check: f.check, holds: f.holds, of: f.of };
        let (sure, others): (Vec<&Found>, Vec<&Found>) = found.iter().partition(|f| f.is_sure());
        if self.by_hand {
            let checks = self.checks.iter().map(|c| c.check).collect();
            self.set_checks(checks);
            self.perhaps = found.iter().map(of).filter(|c| self.checks.iter().all(|o| o.check != c.check)).collect();
        } else {
            self.checks = sure.into_iter().map(of).collect();
            self.perhaps = others.into_iter().map(of).collect();
        }
    }

    pub fn is_searching(&self) -> bool {
        self.search.is_some()
    }

    /// How often a checksum holds in the frames.
    pub fn count(&self, check: Check) -> Checked {
        let frames = self.frames();
        Checked { check, holds: frames.iter().filter(|f| check.holds(&f.2)).count(), of: frames.len() }
    }

    /// The frame has these checksums, whatever is found.
    pub fn set_checks(&mut self, checks: Vec<Check>) {
        self.checks = checks.into_iter().map(|c| self.count(c)).collect();
        self.by_hand = true;
    }

    /// The frame has the checksums that are found.
    pub fn found_checks(&mut self) {
        (self.by_hand, self.searched) = (false, None);
    }

    /// The fields of the frame, from the first bit to the last: those with a name, the checksums, and what the bits between
    /// them do.
    pub fn shown(&self) -> Vec<Field> {
        let of = |c: usize| -> Option<Is> {
            let named = self.fields.iter().position(|f| (f.first..=f.last).contains(&c)).map(Is::Named);
            let check = || self.checks.iter().position(|k| (k.check.at..k.check.at + k.check.bits).contains(&c)).map(Is::Check);
            let number = || self.known.iter().find(|(_, p)| (p.first..p.first + p.bits).contains(&c)).map(|(which, _)| Is::Number(*which));
            let laid = || self.laid.iter().position(|l| (l.first..=l.last).contains(&c)).map(Is::Laid);
            let plain = || self.columns.fields.iter().find(|f| (f.start..f.start + f.len).contains(&c)).map(|f| Is::Plain(f.class));
            named.or_else(check).or_else(number).or_else(laid).or_else(plain)
        };
        let mut out: Vec<Field> = Vec::new();
        for c in 0..self.table.columns {
            let Some(is) = of(c) else { continue };
            match out.last_mut() {
                Some(f) if f.last + 1 == c && f.is == is => f.last = c,
                _ => {
                    let name = match is {
                        Is::Named(i) => self.fields[i].name.clone(),
                        Is::Check(i) => self.checks[i].check.name(),
                        Is::Number(which) => NUMBERS[which].to_string(),
                        Is::Laid(i) => self.laid[i].name.to_string(),
                        Is::Plain(class) => class_name(class).to_string(),
                    };
                    out.push(Field { first: c, last: c, name, is });
                }
            }
        }
        out
    }

    /// Everything that is needed to put a press together again.
    pub fn read_as<'a>(&'a self, rec: &'a Recording) -> Read<'a> {
        Read { rec, parts: &self.parts, slices: &self.slices, table: &self.table, rules: &self.rules, lengths: self.lengths }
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
        let bits: Option<Vec<bool>> = (first..=last).map(|c| self.table.rows.get(row)?.bit(c)).collect();
        bits.map_or("?".into(), |b| written(&b))
    }

    /// What a field does from press to press, in words.
    pub fn does(&self, (first, last): (usize, usize)) -> Option<String> {
        if let Some(k) = self.checks.iter().find(|k| (k.check.at, k.check.at + k.check.bits - 1) == (first, last)) {
            let details = Some(k.check.details()).filter(|d| !d.is_empty()).map_or(String::new(), |d| format!(" ({d})"));
            let gap = k.check.without.map_or(String::new(), |(a, z)| format!(" without {} to {z}", a + 1));
            return Some(format!("{}{details} over bits {} to {}{gap}. It holds in {}.", k.check.name(), k.check.from + 1, k.check.to, k.often()));
        }
        if let Some((which, place)) = self.known.iter().find(|(_, p)| (p.first, p.first + p.bits - 1) == (first, last)) {
            let what = ["the remote's number", "the button", "the counter"][*which];
            let how = match (place.reversed, place.inverted) {
                (false, false) => "",
                (false, true) => ", every bit turned over",
                (true, false) => ", the last bit first",
                (true, true) => ", the last bit first and every bit turned over",
            };
            return Some(format!("What KAT reads as {what}{how}."));
        }
        if let Some(l) = self.laid.iter().find(|l| (l.first, l.last) == (first, last)) {
            let what = match l.kind {
                layout::Kind::Check => "KAT's decoder checks the frame with it",
                layout::Kind::Fixed => "The same in every frame KAT knows",
                layout::Kind::Code => "What it says KAT does not know",
                layout::Kind::Serial => "It tells this remote from others",
                layout::Kind::Button => "The button that was pressed",
                layout::Kind::Counter => "It goes on with every press",
            };
            return Some(if l.note.is_empty() { format!("{what}.") } else { format!("{}: {}.", l.name, l.note) });
        }
        let f = self.columns.fields.iter().find(|f| f.start <= first && last < f.start + f.len)?;
        Some(match f.class {
            Class::Fixed => "The same in every press.".into(),
            Class::Counter(n) => {
                let c = self.columns.counters.get(n)?;
                let way = if c.down { "down" } else { "up" };
                let step = if c.steps.0 == c.steps.1 { c.steps.0.to_string() } else { format!("{} to {}", c.steps.0, c.steps.1) };
                let order = if c.low_first { ", the low bit sent first" } else { "" };
                format!("Bits {} to {} {} {way} by {step} from press to press{order}.", c.start + 1, c.start + c.len, if c.sure { "count" } else { "seem to count" })
            }
            Class::Group { sure } => format!("{} the button that is pressed.", if sure { "Follows" } else { "Seems to follow" }),
            Class::Rare => "Changes now and then.".into(),
            Class::EveryTime => "Changes with every press.".into(),
            Class::Varies => self.random(first, last).map_or_else(|| "Changes without a pattern.".into(), |changed| {
                let many = last - first + 1;
                // A decoder that reads the frame knows what is in there: it can be scrambled, and not encrypted.
                let what = if self.protocol.is_some() { "" } else { " Most likely it is encrypted, a rolling code." };
                format!("Changes without a pattern: from one press to the next {changed:.0} of its {many} bits change, as many as when they are random.{what}")
            }),
        })
    }

    /// How many bits of `first..=last` change from one press to the next, on average, when that is about half of them, as with
    /// random bits; None for fewer than 16 bits or four presses, or when it is not so.
    fn random(&self, first: usize, last: usize) -> Option<f64> {
        let many = last - first + 1;
        let bits = |row: usize| -> Option<Vec<bool>> { (first..=last).map(|c| self.table.rows.get(row)?.bit(c)).collect() };
        let rows: Vec<Vec<bool>> = self.columns.presses.iter().filter_map(|&(_, row)| bits(row)).collect();
        if many < 16 || rows.len() < 4 {
            return None;
        }
        let changed = rows.windows(2).map(|w| w[0].iter().zip(&w[1]).filter(|(a, b)| a != b).count()).sum::<usize>() as f64 / (rows.len() - 1) as f64;
        (0.35..=0.65).contains(&(changed / many as f64)).then_some(changed)
    }

    /// What was found in the frames, in words and in the order it stands in them: the button, counters, checksums, and a long
    /// part that changes as random bits do. And what says beyond doubt that it is a remote, where something does.
    pub fn found(&self) -> (Vec<String>, Option<&'static str>) {
        let bits = |first: usize, last: usize| if first == last { format!("bit {}", first + 1) } else { format!("bits {} to {}", first + 1, last + 1) };
        let (mut out, mut sure): (Vec<(usize, String)>, Option<&'static str>) = (Vec::new(), None);
        for f in &self.columns.fields {
            let (first, last) = (f.start, f.start + f.len - 1);
            match f.class {
                Class::Group { sure: is } => {
                    out.push((first, format!("{} in {}", if is { "the button" } else { "what seems to be the button" }, bits(first, last))));
                    sure = sure.or(is.then_some("its bits follow the button that is pressed"));
                }
                Class::Counter(n) => {
                    let is = self.columns.counters.get(n).is_some_and(|c| c.sure);
                    out.push((first, format!("{} in {}", if is { "a counter" } else { "what seems to be a counter" }, bits(first, last))));
                    sure = sure.or(is.then_some("it counts from press to press"));
                }
                Class::Varies if self.random(first, last).is_some() && self.protocol.is_none() => out.push((first, format!("{} that change as random ones do, most likely encrypted", bits(first, last)))),
                _ => {}
            }
        }
        out.extend(self.checks.iter().map(|k| (k.check.at, format!("a {} in {} that holds in {}", k.check.name(), bits(k.check.at, k.check.at + k.check.bits - 1), k.often()))));
        out.sort_by_key(|f| f.0);
        // A checksum that holds in every press says the most.
        if self.checks.iter().any(|k| k.holds == k.of && k.of > 1) {
            sure = Some("a checksum holds in every press of it");
        }
        (out.into_iter().map(|f| f.1).collect(), sure)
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
        let checks = self.by_hand.then(|| self.checks.iter().map(|c| c.check).collect());
        (self.is_changed() || !self.fields.is_empty() || self.by_hand).then(|| Reading { signal: self.key.clone(), pause_us: self.pause_us, rules: self.rules, fields: self.fields.clone(), checks })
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
            let row = &self.table.rows[i];
            let bits: String = (0..self.table.columns).map(|c| text(row.bit(c).map(Some).or_else(|| row.get(c)))).collect();
            out += &format!("{press},{},{burst},{:.4},{bits}", quoted(self.name(s.part)), rec.starts[s.pulses.start] as f64 / 1e6);
            for f in &self.fields {
                out += &format!(",{}", self.value(i, (f.first, f.last)));
            }
            out.push('\n');
        }
        out
    }
}

impl Checked {
    pub fn often(&self) -> String {
        often(self.holds, self.of)
    }
}

/// "all 15 presses", "12 of 15 presses".
pub fn often(holds: usize, of: usize) -> String {
    match (holds, of) {
        (_, 1) => if holds == 1 { "the one press there is".into() } else { "none".into() },
        (h, n) if h == n => format!("all {n} presses"),
        (h, n) => format!("{h} of {n} presses"),
    }
}

/// What bits do from press to press, in a word.
pub fn class_name(class: Class) -> &'static str {
    match class {
        Class::Fixed => "Same",
        Class::Counter(_) => "Counts",
        Class::Group { .. } => "Button",
        Class::Rare => "Rarely",
        Class::EveryTime | Class::Varies => "Changes",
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
    // (A few bits are read best one by one; from nine on, as a number: a counter of 11 bits is 3FA.)
    if bits.len() <= 4 || bits.len() <= 8 && !bits.len().is_multiple_of(4) {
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
        assert_eq!(written(&bits("01111111010")), "3FA");
        assert_eq!(written(&bits("110101111000011110000")), "1AF0F0");
    }
}
