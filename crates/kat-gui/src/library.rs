//! The remotes that were heard: in the open recordings, by the radio, and the ones the user keeps. A kept remote is a
//! file of its own in KAT-GUI's data folder, with its presses: it can be looked at when no recording is open.

use crate::analysis::{coding, keying};
use crate::doc;
use kat_core::parts::{self, Part, Reading};
use kat_core::protocols;
use kat_core::recording::{can_open, Recording};
use kat_core::save::About;
use kat_core::vuln_db::{match_vulns, VulnEntry};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Kept remotes are written this long after the last change.
const SAVE_AFTER: Duration = Duration::from_millis(800);
/// The most pulses of a burst that are kept to draw it.
const PULSES: usize = 3_000;
/// The radio's time line and that of the file it is saved to are this close (µs).
const SAME_TIME: u64 = 100_000;

/// One press, as its first frame was read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Press {
    /// Its place among the presses of the recording, and when in it.
    pub n: usize,
    pub at_us: u64,
    pub button: String,
    pub counter: Option<u16>,
    /// Whether the frame's check holds; None: the protocol has none.
    pub check: Option<bool>,
    /// The frame's bits in hex, the first one sent highest, and how many there are. The last digit is filled up with
    /// zeros.
    pub frame: String,
    pub bits: usize,
    /// They are the bits on the air: the decoder's own are others.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub as_sent: bool,
}

impl Press {
    /// Byte `i` of the frame and how many bits it has.
    pub fn byte(&self, i: usize) -> Option<(u8, usize)> {
        let bits = self.bits.checked_sub(i * 8).filter(|n| *n > 0)?.min(8);
        let digits = self.frame.get(i * 2..(i * 2 + 2).min(self.frame.len()))?;
        let value = u8::from_str_radix(digits, 16).ok()? << (4 * (2 - digits.len()));
        Some((value, bits))
    }

    /// Whether the bits of the two can be compared one by one.
    pub fn is_like(&self, other: &Press) -> bool {
        (self.bits, self.as_sent) == (other.bits, other.as_sent)
    }
}

/// A recording a remote is in, or a time the radio heard it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    /// The recording's checksum.
    pub id: String,
    pub name: String,
    /// Empty: the radio heard it, and there is no file.
    pub path: PathBuf,
    pub presses: Vec<Press>,
}

impl Source {
    pub fn is_live(&self) -> bool {
        self.path.as_os_str().is_empty()
    }
}

/// How a remote sends.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct How {
    pub frequency_hz: u32,
    pub signal: String,
    pub coding: String,
    /// Its short and long pulses (µs).
    pub short_us: u32,
    pub long_us: u32,
    pub bits: usize,
    /// How often a press sends the frame.
    pub times: usize,
    /// The pulses of a burst (µs): on above 0, off below.
    pub burst: Vec<i32>,
}

/// The car a remote is of, as the user says it, or a `.fob` file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Car {
    pub year: String,
    pub make: String,
    pub model: String,
    /// Where it was sold: NA, EU.
    pub region: String,
}

impl Car {
    fn of(about: &About) -> Self {
        Self { year: about.year.map_or(String::new(), |y| y.to_string()), make: about.make.clone(), model: about.model.clone(), region: about.region.clone() }
    }

    pub fn is_empty(&self) -> bool {
        [&self.year, &self.make, &self.model, &self.region].iter().all(|s| s.trim().is_empty())
    }

    /// Year, make and model, as far as they are known.
    pub fn title(&self) -> String {
        [&self.year, &self.make, &self.model].iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
    }

    /// What is written about it in a `.fob` file.
    pub fn about(&self, button: &str, notes: &str) -> About {
        let own = |s: &str| s.trim().to_string();
        About { year: self.year.trim().parse().ok(), make: own(&self.make), model: own(&self.model), region: own(&self.region), command: own(button), notes: own(notes) }
    }

    /// The published weaknesses of it, each once. None: too little is known of the car to look them up.
    pub fn weaknesses(&self) -> Option<Vec<&'static VulnEntry>> {
        let known = |s: &str| !s.trim().is_empty();
        if !(known(&self.year) && known(&self.make) && known(&self.model)) {
            return None;
        }
        let mut found = match_vulns(Some(self.year.trim()), Some(self.make.trim()), Some(self.model.trim()), Some(self.region.trim()));
        let mut seen = HashSet::new();
        found.retain(|v| seen.insert(v.cve));
        Some(found)
    }
}

/// A remote and everything known of it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Remote {
    pub protocol: String,
    /// The number it sends, in hex.
    pub number: Option<String>,
    /// What the user calls it, and says of it.
    pub name: String,
    pub note: String,
    #[serde(skip_serializing_if = "Car::is_empty")]
    pub car: Car,
    pub how: How,
    pub sources: Vec<Source>,
    /// How many presses [`Remote::order`] lists, once it is in [`Library::remotes`].
    #[serde(skip)]
    pub presses: usize,
}

/// A press in the list of all: its source, and its place among that one's presses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct At {
    pub source: usize,
    pub press: usize,
}

/// What tells a remote from the others. One that sends no number is another one in every recording: `source`.
pub fn key(protocol: &str, number: Option<&str>, source: &str) -> String {
    match number {
        Some(number) => format!("{protocol} {number}"),
        None => format!("{protocol} in {source}"),
    }
}

impl Remote {
    pub fn key(&self) -> String {
        key(&self.protocol, self.number.as_deref(), self.sources.first().map_or("", |s| &s.id))
    }

    /// What the user calls it, else its number.
    pub fn title(&self) -> &str {
        let name = self.name.trim();
        if name.is_empty() { self.number.as_deref().unwrap_or(&self.protocol) } else { name }
    }

    /// Take in what else was heard of it. What a recording is read as now replaces what it was read as before. Whether
    /// that changed anything.
    fn add(&mut self, other: &Remote) -> bool {
        let before = self.sources.len();
        let mut changed = false;
        for s in &other.sources {
            match self.sources.iter_mut().find(|own| own.id == s.id) {
                Some(own) if own == s => {}
                Some(own) => (*own, changed) = (s.clone(), true),
                None => self.sources.push(s.clone()),
            }
        }
        if self.how != other.how && (self.how.burst.is_empty() || self.sources.len() == 1) {
            (self.how, changed) = (other.how.clone(), true);
        }
        // What the user says of it stands; a file can only say more.
        if self.car.is_empty() && !other.car.is_empty() {
            (self.car, changed) = (other.car.clone(), true);
        }
        if self.note.trim().is_empty() && !other.note.trim().is_empty() {
            (self.note, changed) = (other.note.clone(), true);
        }
        changed || self.sources.len() != before
    }

    pub fn get(&self, at: At) -> Option<&Press> {
        self.sources.get(at.source)?.presses.get(at.press)
    }

    /// Every press once, in the order they were sent as far as their counters tell it.
    pub fn order(&self) -> Vec<At> {
        let mut sources: Vec<usize> = (0..self.sources.len()).filter(|&s| !self.sources[s].presses.is_empty()).collect();
        let all = || sources.iter().flat_map(|&s| &self.sources[s].presses).map(|p| p.counter);
        let first = all().next().flatten();
        let rolls = first.is_some() && all().any(|c| c != first);
        // Files first: a press the radio heard and a file has as well is the file's.
        let mut from = sources.clone();
        from.sort_by_key(|&s| self.sources[s].is_live());
        let mut seen: HashMap<(&str, &str, Option<u16>), Vec<At>> = HashMap::new();
        let mut kept: HashSet<At> = HashSet::new();
        for source in from {
            for (press, p) in self.sources[source].presses.iter().enumerate() {
                let same = seen.entry((p.button.as_str(), p.frame.as_str(), p.counter)).or_default();
                // A rolling code is sent once: two recordings that have it are of one press.
                let twice = |at: &At| {
                    let (a, b) = (&self.sources[at.source], &self.sources[source]);
                    let near = a.is_live() != b.is_live() && a.presses[at.press].at_us.abs_diff(p.at_us) < SAME_TIME;
                    at.source != source && (rolls && p.counter.is_some() || near)
                };
                if !same.iter().any(twice) {
                    same.push(At { source, press });
                    kept.insert(At { source, press });
                }
            }
        }
        if rolls && all().all(|c| c.is_some()) {
            // Most counters count up; one that counts down does so within a recording too.
            let steps = |s: &usize| self.sources[*s].presses.windows(2).map(|w| i32::from(w[1].counter > w[0].counter) - i32::from(w[1].counter < w[0].counter)).sum::<i32>();
            let up = sources.iter().map(steps).sum::<i32>() >= 0;
            sources.sort_by_key(|&s| {
                let c = i32::from(self.sources[s].presses[0].counter.unwrap_or(0));
                if up { c } else { -c }
            });
        }
        sources.into_iter().flat_map(|source| (0..self.sources[source].presses.len()).map(move |press| At { source, press })).filter(|at| kept.contains(at)).collect()
    }

    /// Whether any of its words has `text` in it, whatever the case.
    pub fn has(&self, text: &str) -> bool {
        let text = text.trim().to_lowercase();
        if text.is_empty() {
            return true;
        }
        [&self.name, &self.protocol, self.number.as_ref().unwrap_or(&self.protocol), &self.note, &self.car.title()].iter().any(|s| s.to_lowercase().contains(&text))
    }

    /// Its file's name: letters every system takes.
    fn file(&self, dir: &Path) -> PathBuf {
        let name: String = self.key().chars().map(|c| if c.is_alphanumeric() || " -_.()+".contains(c) { c } else { '-' }).collect();
        dir.join("remotes").join(format!("{name}.json"))
    }

    /// Write it in one step, so that a crash leaves the old file or the new.
    fn save(&self, dir: &Path) -> std::io::Result<()> {
        let path = self.file(dir);
        std::fs::create_dir_all(dir.join("remotes"))?;
        let part = path.with_extension("json.part");
        std::fs::write(&part, serde_json::to_vec(self)?)?;
        std::fs::rename(&part, &path)
    }

    /// Everything known of it as text.
    pub fn report(&self) -> String {
        let title = self.title();
        let mut out = format!("{title}\n{}\n\n", "=".repeat(title.chars().count().min(100)));
        let mut line = |name: &str, value: String| {
            if !value.is_empty() {
                out += &format!("{name:<11}{value}\n");
            }
        };
        let h = &self.how;
        line("Protocol", self.protocol.clone());
        line("Remote", self.number.clone().unwrap_or_default());
        line("Car", [self.car.title(), self.car.region.trim().to_string()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "));
        line("Frequency", format!("{:.3} MHz", f64::from(h.frequency_hz) / 1e6));
        line("Signal", h.signal.clone());
        line("Coding", h.coding.clone());
        line("Pulses", pulses(h));
        line("Frame", frame(h));
        let order = self.order();
        let pressed: Vec<&Press> = order.iter().filter_map(|at| self.get(*at)).collect();
        let wide = |of: &dyn Fn(&Press) -> usize, least: usize| pressed.iter().map(|p| of(p)).max().unwrap_or(0).max(least) + 2;
        let button = wide(&|p| p.button.chars().count(), 6);
        let spaced = |p: &Press| (0..p.bits.div_ceil(8)).filter_map(|i| p.byte(i)).map(|(v, n)| byte(v, n, false)).collect::<Vec<_>>().join(" ");
        let framed = wide(&|p| spaced(p).len(), 5);
        out += &format!("\n{:<7}{:<button$}{:<9}{:<framed$}{:<7}Recording, time\n", "Press", "Button", "Counter", "Frame", "Check");
        for (i, (at, p)) in order.iter().zip(&pressed).enumerate() {
            let check = match p.check {
                Some(true) => "holds",
                Some(false) => "fails",
                None => "-",
            };
            let row = format!("{:<7}{:<button$}{:<9}{:<framed$}{check:<7}{}, {}", i + 1, p.button, counter(p.counter), spaced(p), self.sources[at.source].name, crate::time::seconds(p.at_us as f64));
            out += row.trim_end();
            out.push('\n');
        }
        if pressed.iter().any(|p| p.as_sent) {
            out += "\nThe bits are written as they were sent: this protocol's decoder turns them into others.\n";
        }
        for v in self.car.weaknesses().unwrap_or_default() {
            out += &format!("\n{}\n{}\n{}\n", v.cve, v.description, v.url);
        }
        if !self.note.trim().is_empty() {
            out += &format!("\nNotes\n{}\n", self.note.trim());
        }
        out
    }
}

pub fn counter(c: Option<u16>) -> String {
    c.map_or_else(|| "-".to_string(), |c| format!("{c:04X}"))
}

/// A byte as it is shown: in hex or as bits. One of fewer than eight bits always shows them.
pub fn byte(value: u8, bits: usize, as_bits: bool) -> String {
    if as_bits || bits < 8 { format!("{:0bits$b}", value >> (8 - bits)) } else { format!("{value:02X}") }
}

/// Its short and long pulses in words.
pub fn pulses(h: &How) -> String {
    if h.short_us == 0 { String::new() } else { format!("{} / {} µs", h.short_us, h.long_us) }
}

/// Its frame in words.
pub fn frame(h: &How) -> String {
    match h.times {
        0 => format!("{} bits", h.bits),
        1 => format!("{} bits, once a press", h.bits),
        2 => format!("{} bits, twice a press", h.bits),
        n => format!("{} bits, {n} times a press", h.bits),
    }
}

/// The bits a frame is shown by, and whether they are the ones on the air instead of the decoder's.
fn bits_of(rec: &Recording, frame: usize) -> (Vec<bool>, bool) {
    if let Some(line) = rec.line(frame) {
        // The first bits can have come in damaged: the decoder knows them, and the frames are lined up with them.
        let signal = &rec.frames[frame].signal;
        let long = signal.data_count_bit.min(64);
        let before = (0..line.missing).map(|k| signal.data >> (long - 1 - k) & 1 == 1);
        return (before.chain(line.frame().iter().map(|s| s.bit)).collect(), !line.matched);
    }
    // A saved key, or a frame whose bits have no reader: the first 64 are known.
    let signal = &rec.frames[frame].signal;
    ((0..signal.data_count_bit.min(64)).rev().map(|i| signal.data >> i & 1 == 1).collect(), false)
}

fn hex(bits: &[bool]) -> String {
    let digit = |c: &[bool]| c.iter().fold(0u32, |v, b| v << 1 | u32::from(*b)) << (4 - c.len());
    bits.chunks(4).filter_map(|c| char::from_digit(digit(c), 16)).map(|c| c.to_ascii_uppercase()).collect()
}

/// The remotes in a recording that is kept under `id`; `parts`: what is in it. (Slow: call it off the interface's
/// thread.)
pub fn remotes_in(rec: &Recording, id: &str, parts: &[Part]) -> Vec<Remote> {
    let of = |(protocol, number, presses): (String, Option<String>, Vec<usize>)| {
        let heard = presses.iter().filter_map(|&n| {
            let f = rec.press_frame(n)?;
            let (bits, as_sent) = bits_of(rec, rec.press_copy(n)?);
            Some(Press {
                n,
                at_us: rec.presses[n].start_us,
                button: if f.button.is_none() && f.signal.button.is_none() { "Press".into() } else { f.button_label() },
                counter: f.signal.counter,
                check: f.check,
                frame: hex(&bits),
                bits: bits.len(),
                as_sent,
            })
        });
        let source = Source { id: id.to_string(), name: rec.name.clone(), path: rec.path.clone(), presses: heard.collect() };
        let (car, note) = rec.about.as_ref().map(|a| (Car::of(a), a.notes.clone())).unwrap_or_default();
        Remote { how: how(rec, parts, &presses), protocol, number, sources: vec![source], car, note, ..Remote::default() }
    };
    rec.remotes().into_iter().map(of).collect()
}

/// How the remote with these presses sends.
fn how(rec: &Recording, parts: &[Part], presses: &[usize]) -> How {
    let mut times: Vec<usize> = presses.iter().map(|&n| rec.presses[n].frames.iter().filter(|&&f| !rec.frames[f].pulses.is_empty()).count()).collect();
    times.sort_unstable();
    let Some(frame) = presses.first().and_then(|&n| rec.press_frame(n)) else { return How::default() };
    let mut how = How {
        frequency_hz: rec.frequency,
        coding: protocols::protocol_info(&frame.protocol).map_or(String::new(), |i| coding(&i.encoding.to_string()).to_string()),
        bits: frame.signal.data_count_bit,
        times: times[times.len() / 2],
        ..How::default()
    };
    // Of the first presses the one that came in best.
    let best = parts.iter().filter(|p| p.press.is_some_and(|n| presses.contains(&n))).take(8).max_by_key(|p| {
        let read = p.copies.iter().filter_map(|c| c.frame);
        (read.clone().filter(|&f| rec.frames[f].check != Some(false)).count(), read.count())
    });
    let Some(part) = best else { return how };
    let m = parts::measure(rec, part);
    how.frequency_hz = m.report.source.frequency;
    how.signal = keying(&m.report.keying);
    how.coding = coding(&m.coding).to_string();
    // A decoder may need two copies to report one.
    let whole = |r: &Reading| matches!(r, Reading::Frame(_)) || matches!(r, Reading::Bits { bits, .. } if *bits == how.bits);
    how.times = how.times.max(m.copies.iter().filter(|c| whole(&c.reading)).count());
    // The protocol's own pulses stand first among those like them.
    if let Some(k) = m.similar.first() {
        (how.short_us, how.long_us) = (k.te_short, k.te_long);
    }
    if let Some(f) = part.copies.iter().find_map(|c| c.frame) {
        let own = &rec.pulses[rec.frames[f].pulses.clone()];
        let on = |i: &usize| own[*i].level;
        if let (Some(a), Some(z)) = ((0..own.len()).find(on), (0..own.len()).rev().find(on)) {
            let signed = |us: u32| i32::try_from(us).unwrap_or(i32::MAX);
            how.burst = own[a..=z].iter().take(PULSES).map(|p| if p.level { signed(p.duration_us) } else { -signed(p.duration_us) }).collect();
        }
    }
    how
}

/// Recordings being read for the library.
struct Import {
    results: Receiver<Imported>,
    stop: Arc<AtomicBool>,
    total: usize,
    done: usize,
    remotes: HashSet<String>,
    fresh: usize,
    failed: Vec<String>,
}

enum Imported {
    /// So many files there are.
    Total(usize),
    Read(Result<Vec<Remote>, String>),
}

/// The remotes there are to show, and the ones among them that are kept.
pub struct Library {
    /// Where kept remotes are; None keeps none from one run to the next.
    dir: Option<PathBuf>,
    kept: Vec<Remote>,
    reading: Option<Receiver<Vec<Remote>>>,
    /// The remotes in what is open, by the recording's checksum.
    open: Vec<(String, Arc<Vec<Remote>>)>,
    /// All of them: first those in what is open, then the others that are kept.
    pub remotes: Vec<Remote>,
    /// Another number whenever [`Library::remotes`] is.
    pub version: u64,
    unsaved: HashSet<String>,
    since: Option<Instant>,
    import: Option<Import>,
}

impl Library {
    pub fn new(dir: Option<PathBuf>) -> Self {
        let reading = dir.clone().map(|d| {
            let (tx, rx) = channel();
            std::thread::spawn(move || drop(tx.send(read_all(&d))));
            rx
        });
        Self { dir, kept: Vec::new(), reading, open: Vec::new(), remotes: Vec::new(), version: 0, unsaved: HashSet::new(), since: None, import: None }
    }

    /// The remotes kept before, once they have been read; `wait` for that.
    fn finish_reading(&mut self, wait: bool) {
        let Some(rx) = &self.reading else { return };
        let read = if wait { rx.recv().map_err(|_| TryRecvError::Disconnected) } else { rx.try_recv() };
        if read == Err(TryRecvError::Empty) {
            return;
        }
        self.reading = None;
        let mine = std::mem::take(&mut self.kept);
        self.kept = read.unwrap_or_default();
        // What was kept while they were read.
        for r in mine {
            self.keep(&r, true);
        }
        self.list();
    }

    /// Look for what the threads have read. A line for the user when an import has ended, and whether it went well.
    pub fn arrivals(&mut self) -> Option<(String, bool)> {
        self.finish_reading(false);
        let import = self.import.as_mut()?;
        let (mut some, mut over) = (Vec::new(), false);
        loop {
            match import.results.try_recv() {
                Ok(Imported::Total(n)) => import.total = n,
                Ok(Imported::Read(Ok(remotes))) => {
                    import.done += 1;
                    some.extend(remotes);
                }
                Ok(Imported::Read(Err(e))) => {
                    import.done += 1;
                    import.failed.push(e);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    over = true;
                    break;
                }
            }
        }
        let mut fresh = 0;
        let keys: Vec<String> = some.iter().map(Remote::key).collect();
        for r in &some {
            fresh += usize::from(self.keep(r, false));
        }
        if !some.is_empty() {
            self.list();
        }
        let import = self.import.as_mut()?;
        import.fresh += fresh;
        import.remotes.extend(keys);
        if !over {
            return None;
        }
        let i = self.import.take()?;
        let many = |n: usize, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
        let mut told = match (i.done, i.remotes.len()) {
            (0, _) => "There is no recording to import.".to_string(),
            (n, 0) => format!("Read {}. KAT's decoders found no remote in {}.", many(n, "recording"), if n == 1 { "it" } else { "them" }),
            (n, m) => format!("Read {}: {}, {} new.", many(n, "recording"), many(m, "remote"), i.fresh),
        };
        if let Some(first) = i.failed.first() {
            told += &match i.failed.len() {
                1 => format!(" One did not open: {first}"),
                n => format!(" {n} did not open, the first of them {first}"),
            };
        }
        Some((told, i.failed.is_empty() && i.done > 0))
    }

    pub fn is_busy(&self) -> bool {
        self.reading.is_some() || self.import.is_some()
    }

    /// The recordings read so far and how many there are, while there is an import.
    pub fn importing(&self) -> Option<(usize, usize)> {
        self.import.as_ref().map(|i| (i.done, i.total))
    }

    pub fn stop_import(&mut self) {
        if let Some(i) = &self.import {
            i.stop.store(true, Ordering::Relaxed);
        }
    }

    /// Read recordings, and all that are in a folder, and keep the remotes in them.
    pub fn import(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() || self.import.is_some() {
            return;
        }
        let (tx, results) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (dir, halt) = (self.dir.clone(), stop.clone());
        std::thread::spawn(move || read_files(paths, dir.as_deref(), &tx, &halt));
        self.import = Some(Import { results, stop, total: 0, done: 0, remotes: HashSet::new(), fresh: 0, failed: Vec::new() });
    }

    /// What is open now: the remotes in it, by the recording's checksum. Those that are kept grow by it.
    pub fn update(&mut self, open: Vec<(String, Arc<Vec<Remote>>)>) {
        let same = open.len() == self.open.len() && open.iter().zip(&self.open).all(|(a, b)| a.0 == b.0 && Arc::ptr_eq(&a.1, &b.1));
        if same {
            return;
        }
        self.open = open;
        self.list();
    }

    /// Put the list together.
    fn list(&mut self) {
        let mut all: Vec<Remote> = Vec::new();
        let mut place: HashMap<String, usize> = HashMap::new();
        for r in self.open.iter().flat_map(|(_, remotes)| remotes.iter()) {
            match place.get(&r.key()) {
                Some(&i) => {
                    all[i].add(r);
                }
                None => {
                    place.insert(r.key(), all.len());
                    all.push(r.clone());
                }
            }
        }
        let mut others: Vec<Remote> = Vec::new();
        for k in &mut self.kept {
            let key = k.key();
            match place.get(&key) {
                Some(&i) => {
                    if k.add(&all[i]) {
                        self.unsaved.insert(key);
                        self.since = Some(Instant::now());
                    }
                    all[i] = k.clone();
                }
                None => others.push(k.clone()),
            }
        }
        // By name, and those without one behind.
        others.sort_by_cached_key(|r| (r.name.trim().is_empty(), r.title().to_lowercase()));
        all.extend(others);
        for r in &mut all {
            r.presses = r.order().len();
        }
        self.remotes = all;
        self.version += 1;
    }

    pub fn is_kept(&self, key: &str) -> bool {
        self.kept.iter().any(|r| r.key() == key)
    }

    /// Keep a remote, or add to the one that is kept; `said`: what it says of the remote is the user's last word. Whether
    /// it is a new one.
    fn keep(&mut self, remote: &Remote, said: bool) -> bool {
        let key = remote.key();
        let (changed, new) = match self.kept.iter_mut().find(|r| r.key() == key) {
            Some(own) => {
                let mut changed = own.add(remote);
                for (own, new) in [(&mut own.name, &remote.name), (&mut own.note, &remote.note)] {
                    if said && !new.is_empty() && own != new {
                        (*own, changed) = (new.clone(), true);
                    }
                }
                if said && !remote.car.is_empty() && own.car != remote.car {
                    (own.car, changed) = (remote.car.clone(), true);
                }
                (changed, false)
            }
            None => {
                self.kept.push(remote.clone());
                (true, true)
            }
        };
        if changed {
            self.unsaved.insert(key);
            self.since = Some(Instant::now());
        }
        new
    }

    /// Change what the user says of remote `i` of the list. From then on it is kept.
    pub fn edit(&mut self, i: usize, change: impl FnOnce(&mut Remote)) {
        let Some(r) = self.remotes.get_mut(i) else { return };
        change(r);
        let (r, key) = (r.clone(), r.key());
        match self.kept.iter_mut().find(|k| k.key() == key) {
            Some(own) => *own = r,
            None => self.kept.push(r),
        }
        self.unsaved.insert(key);
        self.since = Some(Instant::now());
        self.version += 1;
    }

    /// Forget what is kept of remote `i` of the list. Recordings are not touched.
    pub fn forget(&mut self, i: usize) -> Result<(), String> {
        let Some(r) = self.remotes.get(i).cloned() else { return Ok(()) };
        let key = r.key();
        self.kept.retain(|k| k.key() != key);
        self.unsaved.remove(&key);
        self.list();
        let Some(dir) = &self.dir else { return Ok(()) };
        match std::fs::remove_file(r.file(dir)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{} could not be forgotten: {e}", r.title())),
            _ => Ok(()),
        }
    }

    /// The remote that is heard in `source`, by its place in the list.
    pub fn place(&self, protocol: &str, number: Option<&str>, source: &str) -> Option<usize> {
        let key = key(protocol, number, source);
        self.remotes.iter().position(|r| r.key() == key)
    }

    /// What the user calls a remote that is heard in `source`.
    pub fn name_of(&self, protocol: &str, number: Option<&str>, source: &str) -> Option<&str> {
        if self.kept.is_empty() {
            return None;
        }
        let key = key(protocol, number, source);
        self.kept.iter().find(|r| r.key() == key).map(|r| r.name.trim()).filter(|n| !n.is_empty())
    }

    pub fn has_unsaved(&self) -> bool {
        self.since.is_some()
    }

    /// Write what has changed when the user has paused, or `now`. The error is for the user.
    pub fn save(&mut self, now: bool) -> Result<(), String> {
        // Not while an import adds to them all the time.
        let wait = !now && (self.import.is_some() || self.reading.is_some());
        if wait || !self.since.is_some_and(|t| now || t.elapsed() >= SAVE_AFTER) {
            return Ok(());
        }
        // One that is on disk already is added to, not written over.
        self.finish_reading(true);
        self.since = None;
        let unsaved = std::mem::take(&mut self.unsaved);
        let Some(dir) = &self.dir else { return Ok(()) };
        let failed = self.kept.iter().filter(|r| unsaved.contains(&r.key())).filter_map(|r| r.save(dir).err().map(|e| (r, e))).next();
        failed.map_or(Ok(()), |(r, e)| Err(format!("{} could not be kept: {e}", r.title())))
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        self.stop_import();
    }
}

/// Every kept remote; a file that cannot be read is passed over.
fn read_all(dir: &Path) -> Vec<Remote> {
    let Ok(files) = std::fs::read_dir(dir.join("remotes")) else { return Vec::new() };
    let mut paths: Vec<PathBuf> = files.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    paths.sort();
    let read = |p: &PathBuf| std::fs::read(p).ok().and_then(|b| serde_json::from_slice::<Remote>(&b).ok());
    let mut out: Vec<Remote> = Vec::new();
    let mut seen = HashSet::new();
    for r in paths.iter().filter_map(read).filter(|r| !r.protocol.is_empty()) {
        if seen.insert(r.key()) {
            out.push(r);
        }
    }
    out
}

/// The recordings in a folder and in those within it. Links to folders are not followed.
fn files_in(folder: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        let hidden = path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
        if path.is_dir() && !hidden && !path.is_symlink() {
            files_in(&path, out);
        } else if path.is_file() && can_open(&path) {
            out.push(path);
        }
    }
}

/// Read files on several threads, and send what each holds.
fn read_files(paths: Vec<PathBuf>, dir: Option<&Path>, tx: &Sender<Imported>, stop: &AtomicBool) {
    let mut files = Vec::new();
    for p in paths {
        if p.is_dir() { files_in(&p, &mut files) } else { files.push(p) }
    }
    if tx.send(Imported::Total(files.len())).is_err() {
        return;
    }
    let next = AtomicUsize::new(0);
    // Half of the processor, so that the window goes on drawing.
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 6);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(path) = files.get(next.fetch_add(1, Ordering::Relaxed)).filter(|_| !stop.load(Ordering::Relaxed)) {
                    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
                    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
                    let read = std::panic::catch_unwind(|| doc::load(&path, dir, None)).unwrap_or_else(|_| Err("It could not be read".into()));
                    if tx.send(Imported::Read(read.map(|l| l.remotes.unwrap_or_default()).map_err(|e| format!("{name}. {e}")))).is_err() {
                        return;
                    }
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(n: usize, button: &str, counter: Option<u16>, frame: &str) -> Press {
        Press { n, at_us: n as u64 * 1_000_000, button: button.into(), counter, check: Some(true), frame: frame.into(), bits: frame.len() * 4, as_sent: false }
    }

    fn remote(id: &str, live: bool, presses: Vec<Press>) -> Remote {
        let path = if live { PathBuf::new() } else { PathBuf::from(format!("/{id}.sub")) };
        let source = Source { id: id.into(), name: format!("{id}.sub"), path, presses };
        Remote { protocol: "Ford V0".into(), number: Some("ABCD".into()), sources: vec![source], ..Remote::default() }
    }

    fn counters(r: &Remote) -> Vec<u16> {
        r.order().into_iter().filter_map(|at| r.get(at)?.counter).collect()
    }

    #[test]
    fn a_frame_is_read_byte_by_byte() {
        let p = Press { bits: 21, ..press(0, "Lock", None, &hex(&[true, false, true, true, false, false, false, true, true, true, true, true, false, false, false, false, true, false, true, false, true])) };
        assert_eq!(p.frame, "B1F0A8");
        assert_eq!((p.byte(0), p.byte(1), p.byte(2), p.byte(3)), (Some((0xB1, 8)), Some((0xF0, 8)), Some((0xA8, 5)), None));
        assert_eq!((byte(0xB1, 8, false), byte(0xB1, 8, true), byte(0xA8, 5, false)), ("B1".into(), "10110001".into(), "10101".into()));
        let p = Press { bits: 10, ..press(0, "Lock", None, "F3C") };
        assert_eq!((p.byte(1), p.byte(2)), (Some((0xC0, 2)), None));
    }

    #[test]
    fn presses_stand_in_the_order_their_counters_tell() {
        // Three recordings, taken in any order.
        let mut r = remote("c", false, vec![press(0, "Lock", Some(9), "A9"), press(1, "Lock", Some(10), "AA")]);
        r.add(&remote("a", false, vec![press(0, "Unlock", Some(3), "B3")]));
        r.add(&remote("b", false, vec![press(0, "Trunk", Some(5), "C5"), press(1, "Trunk", Some(6), "C6")]));
        assert_eq!(counters(&r), [3, 5, 6, 9, 10]);
        // A recording that has one of them as well, and what the radio heard of it: each press is listed once.
        assert!(r.add(&remote("d", false, vec![press(4, "Trunk", Some(6), "C6"), press(5, "Trunk", Some(7), "C7")])));
        r.add(&remote("live", true, vec![press(0, "Trunk", Some(7), "C7"), press(1, "Lock", Some(8), "A8")]));
        assert_eq!(counters(&r), [3, 5, 6, 7, 8, 9, 10]);
        assert!(r.order().iter().filter(|at| r.sources[at.source].is_live()).count() == 1);
        // The same again changes nothing; read anew, a recording's presses are replaced.
        assert!(!r.add(&remote("a", false, vec![press(0, "Unlock", Some(3), "B3")])));
        assert!(r.add(&remote("a", false, vec![press(0, "Unlock", Some(4), "B4")])));
        assert_eq!(counters(&r), [4, 5, 6, 7, 8, 9, 10]);
        // One that counts down.
        let mut down = remote("x", false, vec![press(0, "Lock", Some(5), "05"), press(1, "Lock", Some(4), "04")]);
        down.add(&remote("y", false, vec![press(0, "Lock", Some(8), "08"), press(1, "Lock", Some(7), "07")]));
        assert_eq!(counters(&down), [8, 7, 5, 4]);
    }

    #[test]
    fn a_fixed_code_can_be_sent_twice() {
        let two = || vec![press(0, "Open", None, "5A"), press(3, "Open", None, "5A")];
        let mut r = remote("a", false, two());
        r.add(&remote("b", false, two()));
        assert_eq!(r.order().len(), 4);
        // But what the radio heard and the file it was saved to are one.
        r.add(&remote("live", true, two()));
        assert_eq!(r.order().len(), 4);
        // A counter that never moves is no rolling code.
        let still = || vec![press(0, "Open", Some(0), "5A")];
        let mut r = remote("a", false, still());
        r.add(&remote("b", false, still()));
        assert_eq!(r.order().len(), 2);
    }

    #[test]
    fn kept_remotes_come_back_and_grow() {
        let dir = std::env::temp_dir().join(format!("kat-gui-library-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ready = |l: &mut Library| {
            while l.is_busy() {
                l.arrivals();
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        let open = |r: Remote| vec![(r.sources[0].id.clone(), Arc::new(vec![r]))];
        let mut l = Library::new(Some(dir.clone()));
        ready(&mut l);
        l.update(open(remote("a", false, vec![press(0, "Lock", Some(1), "01")])));
        assert!(l.remotes.len() == 1 && !l.is_kept("Ford V0 ABCD") && !l.has_unsaved(), "nothing is kept unasked");
        l.edit(0, |r| r.name = "My car".into());
        assert_eq!((l.is_kept("Ford V0 ABCD"), l.name_of("Ford V0", Some("ABCD"), "any")), (true, Some("My car")));
        l.save(true).unwrap();
        // The next time, with nothing open; then another recording of it is opened.
        let mut l = Library::new(Some(dir.clone()));
        ready(&mut l);
        assert_eq!((l.remotes.len(), l.remotes[0].title()), (1, "My car"));
        l.update(open(remote("b", false, vec![press(0, "Unlock", Some(2), "02")])));
        assert!(l.remotes.len() == 1 && counters(&l.remotes[0]) == [1, 2] && l.has_unsaved());
        // Another remote, not kept, stands with it; forgetting leaves what is open.
        l.update(vec![open(remote("b", false, vec![press(0, "Unlock", Some(2), "02")])).remove(0), ("c".into(), Arc::new(vec![Remote { number: Some("77/1".into()), ..remote("c", false, vec![press(0, "Lock", None, "77")]) }]))]);
        assert_eq!(l.remotes.len(), 2);
        l.edit(1, |r| r.note = "Found on the desk".into());
        l.save(true).unwrap();
        assert!(dir.join("remotes/Ford V0 77-1.json").exists());
        l.forget(0).unwrap();
        assert!(l.remotes.len() == 2 && counters(&l.remotes[0]) == [2] && l.remotes[0].name.is_empty());
        std::fs::write(dir.join("remotes/broken.json"), "{").unwrap();
        l.update(Vec::new());
        l.save(true).unwrap();
        let mut l = Library::new(Some(dir.clone()));
        ready(&mut l);
        assert_eq!((l.remotes.len(), l.remotes[0].note.as_str()), (1, "Found on the desk"));
        assert!(l.remotes[0].has("desk") && l.remotes[0].has("ford") && !l.remotes[0].has("opel"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What a `.fob` says of the car comes along, and what the user says stands.
    #[test]
    fn a_car_and_its_weaknesses() {
        let civic = Car { year: "2018".into(), make: "honda".into(), model: " Civic ".into(), region: "NA".into() };
        let found = civic.weaknesses().unwrap();
        assert_eq!(found.iter().map(|v| v.cve).collect::<Vec<_>>(), ["CVE-2022-27254", "CVE-2019-20626"]);
        assert_eq!(Car { year: "2009".into(), ..civic.clone() }.weaknesses().map(|w| w.len()), Some(0));
        assert!(Car { model: String::new(), ..civic.clone() }.weaknesses().is_none(), "too little is known");
        let about = civic.about("Unlock", "mine");
        assert_eq!((about.year, about.model.as_str(), about.command.as_str(), about.notes.as_str()), (Some(2018), "Civic", "Unlock", "mine"));
        assert_eq!(Car::of(&about).title(), "2018 honda Civic");

        let mut r = remote("a", false, vec![press(0, "Lock", Some(1), "01")]);
        let mut fob = remote("b", false, vec![press(0, "Lock", Some(2), "02")]);
        (fob.car, fob.note) = (civic.clone(), "From a file".into());
        assert!(r.add(&fob) && r.car == civic && r.note == "From a file" && r.has("civic"));
        assert!(r.report().contains("Car        2018 honda Civic, NA") && r.report().contains("https://nvd.nist.gov/vuln/detail/CVE-2022-27254"));
        r.car.year = "2019".into();
        r.add(&fob);
        assert_eq!(r.car.year, "2019");
    }

    #[test]
    fn a_report_says_it_all() {
        let mut r = remote("a", false, vec![press(0, "Lock", Some(1), "01AB"), press(1, "Remote start", Some(2), "02AB")]);
        r.name = "2016 Ford Escape".into();
        r.note = "The spare key".into();
        r.how = How { frequency_hz: 314_980_000, signal: "On-off keying".into(), coding: "Manchester".into(), short_us: 250, long_us: 500, bits: 80, times: 4, burst: vec![] };
        let text = r.report();
        for part in ["2016 Ford Escape\n====", "314.980 MHz", "250 / 500 µs", "80 bits, 4 times a press", "2      Remote start  0002     02 AB  holds  a.sub, 1.00 s", "Notes\nThe spare key"] {
            assert!(text.contains(part), "{part:?} is missing in\n{text}");
        }
    }
}
