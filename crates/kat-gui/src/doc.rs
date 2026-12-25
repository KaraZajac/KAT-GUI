//! An open recording and how it is being looked at.

use crate::bench::{Bench, Topic};
use crate::edit::Attempt;
use crate::library::{remotes_in, Remote};
use crate::notes::Notes;
use crate::theme::Flavour;
use crate::time::{seconds, View};
use crate::tx::{self, Actions};
use crate::versus::{Other, Shelf, With};
use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions};
use crate::widths::Widths;
use kat_core::capture::Capture;
use kat_core::export::{flipper, fob, has_extension};
use kat_core::lines::Line;
use kat_core::parts::{self, Measured, Part};
use kat_core::protocols::ProtocolRegistry;
use kat_core::recording::{check, open_as, unreadable, IqSettings, Kind, Recording};
use kat_core::spectrum::{spectrogram, Spectrogram};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Notes are written this long after the last change.
const SAVE_AFTER: Duration = Duration::from_millis(800);
/// A view up to this wide (µs) shows one burst; a jump to a press keeps such a view's width.
const CLOSE_UP: f64 = 120_000.0;
/// The spectrogram's size: steps of time, steps of frequency.
const COLUMNS: usize = 1_600;
const BINS: usize = 512;

/// A recording read from disk, its notes, and the name they are kept under.
pub struct Loaded {
    pub rec: Recording,
    pub id: String,
    pub notes: Notes,
    /// The notes hold something that is not on disk yet.
    pub changed: bool,
    /// What it holds, if that has been worked out, and the remotes in it.
    pub parts: Option<Vec<Part>>,
    pub remotes: Option<Vec<Remote>>,
    /// A saved key, with everything its file says of how it is sent.
    pub saved: Option<Capture>,
}

/// Read and decode a recording (slow: call it off the interface's thread). `set`: read an IQ file with
/// these settings from now on.
pub fn load(path: &Path, notes_dir: Option<&Path>, set: Option<IqSettings>) -> Result<Loaded, String> {
    check(path)?;
    let mut file = std::fs::File::open(path).map_err(unreadable)?;
    let (mut hash, mut buf) = (Sha256::new(), vec![0u8; 1 << 20]);
    loop {
        match file.read(&mut buf).map_err(unreadable)? {
            0 => break,
            n => hash.update(&buf[..n]),
        }
    }
    let id: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let mut notes = notes_dir.map(|d| Notes::load(d, &id)).unwrap_or_default();
    notes.iq = set.or(notes.iq);
    let mut rec = open_as(path, notes.iq)?;
    decrypt_psa(&mut rec);
    let parts = parts::parts(&rec);
    let remotes = Some(remotes_in(&rec, &id, &parts));
    let saved = if rec.kind == Kind::Key { saved_key(path) } else { None };
    Ok(Loaded { rec, id, notes, changed: set.is_some(), parts: Some(parts), remotes, saved })
}

/// The key in a file, as KAT takes it: with the preset it is sent by, how often, and the pulses that a few carry.
fn saved_key(path: &Path) -> Option<Capture> {
    if has_extension(path, "fob") {
        return fob::import_fob(path, 0).ok();
    }
    match flipper::read_sub(path).ok()? {
        flipper::SubContent::Key(key) => flipper::capture_from_key(&key, &ProtocolRegistry::new(), 0).ok(),
        flipper::SubContent::Raw(_) => None,
    }
}

/// Decrypt the Peugeot / Citroën (PSA) presses in a recording, as desktop KAT's `autobf` does: a frame KAT could not
/// decrypt (a TEA frame with no serial) gets ProtoPirate's key search, and once a remote's key is found its other presses
/// are read at once ([`kat_core::protocols::psa_tea_decrypt_with_serial`]). The frame then shows its serial, button and
/// counter. The search is a fraction of a second per remote and runs here, off the interface's thread (in [`load`]).
fn decrypt_psa(rec: &mut Recording) {
    use kat_core::protocols::{self, DecodedSignal, PsaFields};
    // Serials already known, to read a remote's other presses for free.
    let mut serials: Vec<u32> = rec.frames.iter().filter(|f| f.protocol == "PSA").filter_map(|f| f.signal.serial).collect();
    let fields_to_signal = |from: &DecodedSignal, f: PsaFields| DecodedSignal {
        serial: Some(f.serial),
        button: Some(f.button),
        // PSA counters are up to 28 bits; the capture keeps the low 16, as the decoder does.
        counter: Some(f.counter as u16),
        crc_valid: true,
        encoder_capable: true,
        protocol_display_name: None,
        ..from.clone()
    };
    for i in 0..rec.frames.len() {
        let s = &rec.frames[i].signal;
        if !protocols::psa_needs_key_search(&rec.frames[i].protocol, s.serial, s.data, s.extra) {
            continue;
        }
        let (data, extra) = (s.data, s.extra.unwrap_or(0));
        let decoded = serials
            .iter()
            .find_map(|&serial| protocols::psa_tea_decrypt_with_serial(data, extra as u32, serial).map(|(f, _)| fields_to_signal(s, f)))
            .or_else(|| match protocols::psa_recover_key(data, extra, &protocols::PsaBruteForceControl::default()) {
                protocols::PsaBruteForceOutcome::Found(hit) => Some(protocols::psa_with_recovered_fields(s, &hit)),
                _ => None,
            });
        if let Some(sig) = decoded {
            if let Some(serial) = sig.serial.filter(|serial| !serials.contains(serial)) {
                serials.push(serial);
            }
            let f = &mut rec.frames[i];
            f.button = protocols::frame_button_name(&f.protocol, &sig);
            f.check = protocols::check_of(&f.protocol, &sig);
            f.signal = sig;
        }
    }
}

/// The spectrum of an IQ recording, once it has been worked out.
pub enum Spectrum {
    /// The recording holds no IQ.
    None,
    Working(Receiver<Result<Option<Spectrogram>, String>>),
    Ready(Box<Spectrogram>),
    Failed(String),
}

/// What is being analysed: a press or an unread signal, or any stretch of the recording (µs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Subject {
    Part(usize),
    Stretch(u64, u64),
}

/// A part of the recording, measured.
pub struct Study {
    pub part: Part,
    pub measured: Measured,
    pub widths: Widths,
}

/// The frame of a press as text, in hex or as bits. `line`: its bits as they were sent, where they are known; else the decoder's.
pub fn frame_text(rec: &Recording, line: Option<&Line>, press: usize, as_bits: bool) -> String {
    let sent = line.map(|l| l.frame().iter().map(|b| b.bit).collect::<Vec<bool>>()).filter(|b| !b.is_empty());
    let bits = sent.unwrap_or_else(|| {
        let f = rec.press_frame(press).or(rec.frames.first().filter(|_| rec.kind == Kind::Key));
        let (data, long) = f.map_or((0, 0), |f| (f.signal.data, f.signal.data_count_bit.min(64)));
        (0..long).rev().map(|i| data >> i & 1 == 1).collect()
    });
    let text = |b: &[bool]| -> String { b.iter().map(|b| if *b { '1' } else { '0' }).collect() };
    if as_bits {
        return text(&bits);
    }
    // In bytes from the first bit on, as they are shown everywhere.
    let byte = |b: &[bool]| b.iter().fold(0u8, |v, bit| v << 1 | u8::from(*bit));
    bits.chunks(8).map(|b| if b.len() == 8 { format!("{:02X}", byte(b)) } else { text(b) }).collect::<Vec<_>>().join(" ")
}

/// Something worked out on a thread of its own.
pub enum Work<T> {
    Running(Receiver<T>),
    Done(T),
    /// The thread ended without a result.
    Failed,
}

impl<T: Send + 'static> Work<T> {
    pub fn start(make: impl FnOnce() -> T + Send + 'static) -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || drop(tx.send(make())));
        Work::Running(rx)
    }

    /// The result, once it is there. Most are within a frame: a moment is waited for them.
    pub fn get(&mut self, ctx: &egui::Context) -> Option<&T> {
        self.wait(ctx, Duration::from_millis(12))
    }

    /// The same without waiting, for what takes longer or is not missed for a moment.
    pub fn look(&mut self, ctx: &egui::Context) -> Option<&T> {
        self.wait(ctx, Duration::ZERO)
    }

    fn wait(&mut self, ctx: &egui::Context, most: Duration) -> Option<&T> {
        if let Work::Running(rx) = self {
            match rx.recv_timeout(most) {
                Ok(v) => *self = Work::Done(v),
                Err(RecvTimeoutError::Timeout) => ctx.request_repaint_after(Duration::from_millis(30)),
                Err(RecvTimeoutError::Disconnected) => *self = Work::Failed,
            }
        }
        if let Work::Done(v) = self { Some(v) } else { None }
    }
}

/// A press, or a signal nothing reads, as the row over the screens names it ([`crate::strip`]).
pub struct Chip {
    pub name: String,
    /// The place of its name among all there are, in the order they come.
    pub kind: usize,
    pub press: Option<usize>,
    /// It is what the remote sends when its button is let go.
    pub is_release: bool,
    /// Its remote, its counter, and when it was sent.
    pub about: String,
}

/// The bits of a burst that KAT's decoder reads: the first and the last by their place in its row on the bench, and how many
/// the decoder says there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Own {
    pub first: usize,
    pub last: usize,
    pub of: usize,
}

impl Own {
    /// The row has them, but for a few that came in damaged. In others the bench has lost its way.
    pub fn is_whole(&self) -> bool {
        (self.last + 1 - self.first) * 4 >= self.of * 3
    }
}

/// Which decoded lanes are shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lanes {
    pub bits: bool,
    pub bytes: bool,
    pub fields: bool,
    pub frame: bool,
}

pub struct Doc {
    pub rec: Arc<Recording>,
    /// See [`Loaded::saved`].
    pub saved: Option<Arc<Capture>>,
    /// Its place among the open recordings.
    pub order: usize,
    id: String,
    pub notes: Notes,
    changed: Option<Instant>,
    lines: HashMap<usize, Option<Rc<Line>>>,
    /// Capture: the part on screen, and what is shown of it.
    pub view: View,
    pub lanes: Lanes,
    /// What the press on screen is compared with; and the one behind it, by its place, once that was asked for.
    pub with: With,
    next: Option<(usize, Rc<Other>)>,
    /// The press or signal that was chosen, by when it begins and ends (µs): every screen is about it for as long as all of it
    /// is in view.
    chosen: Option<(f64, f64)>,
    chips: Option<Rc<Vec<Chip>>>,
    /// What each remote in it can be sent ([`Doc::can`]).
    can: HashMap<(String, Option<u32>), Work<Actions>>,
    /// What is said of the press that is looked at ([`crate::story::now`]), and what that depends on.
    pub told: Option<(crate::story::About, Rc<Vec<crate::story::Part>>)>,
    /// Session: the play position, the selected range, and playing.
    pub head: f64,
    pub range: (f64, f64),
    pub playing: bool,
    pub speed: f64,
    pub mark: Option<usize>,
    pub spectrum: Spectrum,
    /// The frequency (MHz) and sample rate (kS/s) of an IQ recording while they are being changed, and
    /// what to read it with once they are.
    pub settings: Option<(String, String)>,
    pub read_with: Option<IqSettings>,
    picture: Option<(Flavour, TextureHandle)>,
    stop: Arc<AtomicBool>,
    /// The presses, and the signals nothing reads. The remotes.
    parts: Work<Arc<Vec<Part>>>,
    remotes: Option<Work<Arc<Vec<Remote>>>>,
    /// The remotes have the names that the user gave their buttons.
    is_renamed: bool,
    studies: HashMap<Subject, Work<Option<Arc<Study>>>>,
    /// Reverse: the parts by kind, and each kind that has been put on the bench.
    kinds: Option<Work<Arc<Vec<Vec<usize>>>>>,
    benches: HashMap<Topic, Work<Option<Box<Bench>>>>,
    /// The radio that heard it ([`crate::radios::Unit::number`]), as long as it is in no file.
    pub heard_by: Option<usize>,
    /// Edit: what was changed, by when the press begins (µs).
    pub attempts: HashMap<u64, Attempt>,
    /// Analysis: the selected range instead of a part, and the burst whose edges are shown.
    pub stretch: bool,
    pub burst: usize,
}

impl Doc {
    pub fn new(loaded: Loaded, order: usize) -> Self {
        let rec = Arc::new(loaded.rec);
        let total = rec.length_us() as f64;
        let stop = Arc::new(AtomicBool::new(false));
        let spectrum = match &rec.kind {
            Kind::Iq(info) => {
                let (tx, rx) = channel();
                let (path, info, stop) = (rec.path.clone(), info.clone(), stop.clone());
                // Tuned beside the remote, so that the receiver's spike is not on it.
                let spike = rec.frequency != info.centre_hz;
                std::thread::spawn(move || drop(tx.send(spectrogram(&path, &info, COLUMNS, BINS, spike, &stop))));
                Spectrum::Working(rx)
            }
            _ => Spectrum::None,
        };
        let parts = match loaded.parts {
            Some(parts) => Work::Done(Arc::new(parts)),
            None => {
                let rec = rec.clone();
                Work::start(move || Arc::new(parts::parts(&rec)))
            }
        };
        let mut doc = Self {
            order,
            saved: loaded.saved.map(Arc::new),
            parts,
            remotes: loaded.remotes.map(|r| Work::Done(Arc::new(r))),
            is_renamed: false,
            studies: HashMap::new(),
            kinds: None,
            benches: HashMap::new(),
            heard_by: None,
            attempts: HashMap::new(),
            stretch: false,
            burst: 0,
            notes: loaded.notes,
            id: loaded.id,
            changed: loaded.changed.then(Instant::now),
            lines: HashMap::new(),
            view: View::all(total),
            lanes: Lanes { bits: true, bytes: true, fields: true, frame: true },
            with: With::Nothing,
            next: None,
            chosen: None,
            chips: None,
            can: HashMap::new(),
            told: None,
            head: 0.0,
            range: (0.0, total),
            playing: false,
            speed: 1.0,
            mark: None,
            spectrum,
            settings: None,
            read_with: None,
            picture: None,
            stop,
            rec,
        };
        doc.view.width = CLOSE_UP;
        if let Some(first) = doc.rec.presses.first() {
            doc.chosen = Some((first.start_us as f64, first.end_us as f64));
            doc.show_burst(0);
        } else if let Some(first) = if let Work::Done(parts) = &doc.parts { parts.first().cloned() } else { None } {
            doc.look_at(&first);
        } else {
            doc.view = View::all(total);
        }
        doc
    }

    pub fn total(&self) -> f64 {
        self.rec.length_us() as f64
    }

    /// Where the bits of frame `i` are; worked out once.
    pub fn line(&mut self, i: usize) -> Option<Rc<Line>> {
        let rec = &self.rec;
        self.lines.entry(i).or_insert_with(|| rec.line(i).map(Rc::new)).clone()
    }

    /// The place (µs) the screens are about: the press that was chosen, while all of it is in view, or else what is in the
    /// middle of the view.
    fn focus(&self) -> f64 {
        match self.chosen {
            Some((from, to)) if from >= self.view.start && to <= self.view.end() => (from + to) / 2.0,
            _ => self.view.middle(),
        }
    }

    /// The press the screens are about, or the one nearest to that.
    pub fn press(&self) -> Option<usize> {
        self.rec.press_near(self.focus().max(0.0) as u64)
    }

    /// Nothing was sent while it was recorded: there is not one pulse.
    pub fn is_silent(&self) -> bool {
        self.rec.kind != Kind::Key && !self.rec.pulses.iter().any(|p| p.level)
    }

    /// Go to a place in the recording (µs), and to the press or signal there, or nearest to it.
    pub fn look_near(&mut self, us: f64) {
        self.head = us;
        self.stretch = false;
        if let Work::Done(parts) = &self.parts {
            let away = |p: &Part| (p.start_us as f64 - us).max(us - p.end_us as f64).max(0.0);
            let near = parts.iter().min_by(|a, b| away(a).total_cmp(&away(b)));
            self.chosen = near.map(|p| (p.start_us as f64, p.end_us as f64));
        }
        let (width, total) = (self.view.width, self.total());
        self.view.set(us - width / 2.0, width, total);
    }

    /// The frame nearest the place in view, among those of press `press`.
    pub fn frame_in_view(&self, press: usize) -> Option<usize> {
        let mid = self.focus();
        let away = |i: &usize| ((self.rec.frames[*i].start_us + self.rec.frames[*i].end_us) as f64 / 2.0 - mid).abs();
        self.rec.presses.get(press)?.frames.iter().copied().min_by(|a, b| away(a).total_cmp(&away(b)))
    }

    /// Fill the view with frame `i`. Of a wake-up that is longer than the bits only the end is shown: it says nothing, and
    /// beside it the bits would be too small to read.
    pub fn show_frame(&mut self, i: usize) {
        let bits = self.line(i).and_then(|l| Some((l.frame().first()?.start_us as f64, l.frame().last()?.end_us as f64)));
        let f = &self.rec.frames[i];
        let (mut a, b) = (f.start_us as f64, f.end_us as f64);
        if let Some((from, to)) = bits.filter(|(from, to)| from - a > (to - from) * 0.8) {
            a = from - (to - from) * 0.25;
        }
        let room = (b - a) * 0.04;
        self.view.set(a - room, b - a + 2.0 * room, self.total());
    }

    /// Fill the view with the first burst of a part, or with all of it.
    pub fn show_part(&mut self, part: &Part, whole: bool) {
        let first = &part.copies[0].pulses;
        let (a, z) = if whole { (part.start_us as f64, part.end_us as f64) } else { (self.rec.starts[first.start] as f64, self.rec.starts[first.end] as f64) };
        self.chosen = Some((part.start_us as f64, part.end_us as f64));
        self.view.set(a - (z - a) * 0.04, (z - a) * 1.08, self.total());
    }

    pub fn show_burst(&mut self, press: usize) {
        if let Some(i) = self.frame_in_view(press) {
            self.show_frame(i);
        }
    }

    pub fn show_press(&mut self, press: usize) {
        if let Some(p) = self.rec.presses.get(press) {
            let (a, b) = (p.start_us as f64, p.end_us as f64);
            let room = ((b - a) * 0.05).max(2_000.0);
            self.view.set(a - room, b - a + 2.0 * room, self.total());
        }
    }

    /// Show the pulses around time `us` (µs), close enough to tell them apart.
    pub fn show_place(&mut self, us: f64) {
        let width = self.view.width.min(12_000.0);
        (self.stretch, self.chosen) = (false, None);
        self.head = us;
        self.view.set(us - width / 2.0, width, self.total());
    }

    /// Bring press `press` on screen at the zoom in use: close up its frame's first bits, further out
    /// the press in the middle.
    pub fn go_to(&mut self, press: usize) {
        let Some(p) = self.rec.presses.get(press).cloned() else { return };
        self.stretch = false;
        self.head = p.start_us as f64;
        self.chosen = Some((p.start_us as f64, p.end_us as f64));
        let (width, total) = (self.view.width, self.total());
        if width > CLOSE_UP {
            self.view.set((p.start_us + p.end_us) as f64 / 2.0 - width / 2.0, width, total);
            return;
        }
        let first = self.rec.press_copy(press).unwrap_or(p.frames[0]);
        let bits = self.line(first).and_then(|l| l.frame().first().map(|s| s.start_us));
        let frame = &self.rec.frames[first];
        let whole = (frame.end_us - frame.start_us) as f64;
        // A view that holds the frame shows all of it; a closer one begins at its bits.
        let at = if width >= whole { frame.start_us as f64 - (width - whole) / 2.0 } else { bits.unwrap_or(frame.start_us) as f64 - width * 0.08 };
        self.view.set(at, width, total);
    }

    /// The presses and the unread signals in it, once they are known.
    pub fn parts(&mut self, ctx: &egui::Context) -> Option<Arc<Vec<Part>>> {
        self.parts.get(ctx).cloned()
    }

    /// Which of the parts the screens are about, and what it is. None: they are about the selected range, or it is not known
    /// yet.
    pub fn part(&mut self, ctx: &egui::Context) -> Option<Part> {
        let Subject::Part(i) = self.subject(ctx)? else { return None };
        self.parts(ctx)?.get(i).cloned()
    }

    /// The parts as they are named over the screens.
    pub fn chips(&mut self, ctx: &egui::Context) -> Option<Rc<Vec<Chip>>> {
        if self.chips.is_none() {
            let parts = self.parts(ctx)?;
            let mut names: Vec<String> = Vec::new();
            let mut all = Vec::with_capacity(parts.len());
            for part in parts.iter() {
                let f = part.press.and_then(|i| self.rec.press_frame(i));
                let name = self.name_of(part);
                let kind = names.iter().position(|n| *n == name).unwrap_or_else(|| {
                    names.push(name.clone());
                    names.len() - 1
                });
                let of = f.map(|f| [f.remote().unwrap_or_else(|| f.protocol.clone()), f.counter().map_or(String::new(), |c| format!(", counter {c}"))].concat());
                let mut about = format!("{}\nAt {}", of.unwrap_or_else(|| "A signal no decoder reads".into()), seconds(part.start_us as f64));
                if let (Some(_), Some(f)) = (self.given(part), f) {
                    about += &format!("\nYou named it. KAT reads {}", f.button_label());
                }
                // Where nothing else says whether it came in whole.
                if let Some(copies) = part.press.filter(|_| f.is_some_and(|f| f.check.is_none() && !kat_core::protocols::has_checksum(&f.protocol))).and_then(|i| crate::story::copies(self.rec.copies_alike(i))) {
                    about += &format!("\n{copies}");
                }
                all.push(Chip { name, kind, press: part.press, is_release: f.is_some_and(|f| f.is_release()), about });
            }
            self.chips = Some(Rc::new(all));
        }
        self.chips.clone()
    }

    /// The presses of this recording, for one to be chosen.
    pub fn shelf(&mut self, ctx: &egui::Context) -> Option<Shelf> {
        Some(Shelf { name: self.rec.name.clone(), rec: self.rec.clone(), parts: self.parts(ctx)?, chips: self.chips(ctx)? })
    }

    /// The press that the one on screen is compared with.
    pub fn compared(&mut self, ctx: &egui::Context) -> Option<Rc<Other>> {
        let on = if let Subject::Part(i) = self.subject(ctx)? { i } else { return None };
        match self.with.clone() {
            With::Nothing => None,
            // (Not with itself.)
            With::This(o) => Some(o).filter(|o| !Arc::ptr_eq(&o.rec, &self.rec) || self.parts(ctx).is_none_or(|all| all.get(on) != Some(&o.part))),
            With::Next => {
                let shelf = self.shelf(ctx)?;
                let i = if on + 1 < shelf.parts.len() { on + 1 } else { on.checked_sub(1)? };
                if self.next.as_ref().is_none_or(|n| n.0 != i) {
                    self.next = shelf.press(i, false).map(|o| (i, o));
                }
                self.next.as_ref().map(|n| n.1.clone())
            }
        }
    }

    /// Which of `copies` is nearest the place in view.
    pub fn copy_in_view(&self, copies: &[(std::ops::Range<usize>, Option<usize>)]) -> Option<usize> {
        let mid = self.focus();
        let away = |c: &(std::ops::Range<usize>, Option<usize>)| ((self.rec.starts[c.0.start] + self.rec.starts[c.0.end]) as f64 / 2.0 - mid).abs();
        (0..copies.len()).min_by(|a, b| away(&copies[*a]).total_cmp(&away(&copies[*b])))
    }

    /// What the user calls the button of this part.
    pub fn given(&self, part: &Part) -> Option<&str> {
        self.notes.buttons.iter().find(|b| b.0 == part.start_us).map(|b| b.1.as_str())
    }

    /// The button of a part: what the user calls it, or as the decoder has it.
    pub fn name_of(&self, part: &Part) -> String {
        let read = || part.press.and_then(|i| self.rec.press_frame(i)).map_or_else(|| "Not read".to_string(), |f| f.button_label());
        self.given(part).map_or_else(read, str::to_string)
    }

    /// The same of press `i` of the recording.
    pub fn name_of_press(&self, i: usize) -> String {
        let part = if let Work::Done(parts) = &self.parts { parts.iter().find(|p| p.press == Some(i)) } else { None };
        part.map_or_else(|| self.rec.press_frame(i).map(|f| f.button_label()).unwrap_or_default(), |p| self.name_of(p))
    }

    /// The frame of a press as text: the bits the decoder reads, or as they were sent where those are others.
    pub fn frame_text(&mut self, press: usize, as_bits: bool) -> String {
        let line = self.rec.press_copy(press).and_then(|n| self.line(n));
        frame_text(&self.rec, line.as_deref(), press, as_bits)
    }

    /// Whether KAT says which button this part was: it needs no other name.
    pub fn is_named(&self, part: &Part) -> bool {
        self.given(part).is_some() || part.press.and_then(|i| self.rec.press_frame(i)).is_some_and(|f| f.button.is_some())
    }

    /// The user says which buttons the parts from the `from`th on were; an empty name takes back what was said.
    pub fn name_parts(&mut self, from: usize, names: &[String]) {
        let Work::Done(parts) = &self.parts else { return };
        for (part, name) in parts.iter().skip(from).zip(names) {
            self.notes.buttons.retain(|b| b.0 != part.start_us);
            if !name.trim().is_empty() {
                self.notes.buttons.push((part.start_us, name.trim().to_string()));
            }
        }
        self.notes.buttons.sort();
        // Everything that goes by the names is worked out anew.
        self.benches.clear();
        (self.chips, self.told, self.remotes, self.next) = (None, None, None, None);
        self.touch();
    }

    /// These parts, by their place, were these buttons (a key recorded button by button).
    pub fn name_these(&mut self, names: &[(usize, String)]) {
        let Work::Done(parts) = &self.parts else { return };
        for (i, name) in names {
            let Some(part) = parts.get(*i) else { continue };
            self.notes.buttons.retain(|b| b.0 != part.start_us);
            self.notes.buttons.push((part.start_us, name.clone()));
        }
        self.notes.buttons.sort();
        self.benches.clear();
        (self.chips, self.told, self.remotes, self.next) = (None, None, None, None);
        self.touch();
    }

    /// The remotes by the names the user gave their buttons.
    fn renamed(&self, mut remotes: Vec<Remote>) -> Vec<Remote> {
        if !self.notes.buttons.is_empty() {
            for press in remotes.iter_mut().flat_map(|r| &mut r.sources).flat_map(|s| &mut s.presses) {
                press.button = self.name_of_press(press.n);
            }
        }
        remotes
    }

    /// What the remote of a press can be sent, once that has been worked out.
    pub fn can(&mut self, ctx: &egui::Context, press: usize) -> Option<Actions> {
        let f = self.rec.press_frame(press)?;
        let key = (f.protocol.clone(), f.signal.serial);
        let work = self.can.entry(key).or_insert_with(|| {
            let (protocol, signal) = (f.protocol.clone(), f.signal.clone());
            Work::start(move || tx::actions(&protocol, &signal))
        });
        work.look(ctx).cloned()
    }

    /// The name it is kept under: its checksum.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The remotes in it, once they are known.
    pub fn remotes(&mut self, ctx: &egui::Context) -> Option<Arc<Vec<Remote>>> {
        if self.remotes.is_none() {
            let (rec, parts, id) = (self.rec.clone(), self.parts(ctx)?, self.id.clone());
            self.remotes = Some(Work::start(move || Arc::new(remotes_in(&rec, &id, &parts))));
            self.is_renamed = false;
        }
        let remotes = self.remotes.as_mut()?.get(ctx).cloned()?;
        if !std::mem::replace(&mut self.is_renamed, true) && !self.notes.buttons.is_empty() {
            let renamed = Arc::new(self.renamed(remotes.to_vec()));
            self.remotes = Some(Work::Done(renamed.clone()));
            return Some(renamed);
        }
        Some(remotes)
    }

    /// What is analysed: the selected range, or the part in the middle of the view.
    pub fn subject(&mut self, ctx: &egui::Context) -> Option<Subject> {
        let parts = self.parts(ctx)?;
        let mid = self.focus();
        let away = |p: &Part| (p.start_us as f64 - mid).max(mid - p.end_us as f64).max(0.0);
        let nearest = (0..parts.len()).min_by(|&a, &b| away(&parts[a]).total_cmp(&away(&parts[b])));
        Some(match nearest {
            Some(i) if !self.stretch => Subject::Part(i),
            _ => Subject::Stretch(self.range.0 as u64, self.range.1 as u64),
        })
    }

    /// Bring part `i` on screen, here and in Capture.
    pub fn look_at(&mut self, part: &Part) {
        self.burst = 0;
        if let Some(press) = part.press {
            self.go_to(press);
            return;
        }
        self.stretch = false;
        self.head = part.start_us as f64;
        self.chosen = Some((part.start_us as f64, part.end_us as f64));
        // With more than it on screen all of it stays there.
        if self.view.width > CLOSE_UP {
            let (width, total) = (self.view.width, self.total());
            self.view.set((part.start_us + part.end_us) as f64 / 2.0 - width / 2.0, width, total);
            return;
        }
        self.show_part(part, false);
    }

    /// The bits of a burst on the bench that KAT's decoder reads. What else there is was sent before them or after them. Of a
    /// copy the decoder did not read those that stand under them in another. None: no decoder says where its bits are.
    pub fn read_of(&mut self, b: &mut Bench, row: usize) -> Option<Own> {
        if let Some(own) = self.read_in(b, row) {
            return Some(own);
        }
        let other = (0..b.slices.len()).filter(|&i| i != row).take(40).find_map(|i| Some((i, self.read_in(b, i).filter(Own::is_whole)?)))?;
        let (here, there) = (b.table.rows.get(row)?, b.table.rows.get(other.0)?);
        let first = (there.at + other.1.first).checked_sub(here.at)?;
        let last = (first + other.1.last - other.1.first).min(here.bits.len().checked_sub(1)?);
        (first < last).then_some(Own { first, last, of: other.1.of })
    }

    /// The same of a burst that the decoder did read.
    fn read_in(&mut self, b: &mut Bench, row: usize) -> Option<Own> {
        let rec = self.rec.clone();
        let pulses = b.slices.get(row)?.pulses.clone();
        let from = rec.frames.partition_point(|f| f.pulses.end <= pulses.start);
        let own = (from..rec.frames.len()).take_while(|&i| rec.frames[i].pulses.start < pulses.end).find(|&i| b.protocol.as_ref() == Some(&rec.frames[i].protocol))?;
        let line = self.line(own)?;
        let (begins, ends) = (line.frame().first()?.start_us as f64, line.frame().last()?.end_us as f64);
        // A bit is one of them when its middle is among them.
        let places = b.places(&rec, row);
        let within = |p: &&(usize, f64)| (begins..ends).contains(&p.1);
        let middles: Vec<(usize, f64)> = places.iter().enumerate().map(|(i, p)| (i, (p.0 + p.1) / 2.0)).collect();
        Some(Own { first: middles.iter().find(within)?.0, last: middles.iter().rfind(within)?.0, of: line.frame().len() })
    }

    /// `subject` measured, once that is done. None within: it holds no pulses.
    pub fn study(&mut self, ctx: &egui::Context, subject: Subject) -> Option<Option<Arc<Study>>> {
        if !self.studies.contains_key(&subject) {
            let (rec, parts) = (self.rec.clone(), self.parts(ctx)?);
            self.studies.insert(subject, Work::start(move || {
                let part = match subject {
                    Subject::Part(i) => parts.get(i).cloned(),
                    Subject::Stretch(from, to) => parts::stretch(&rec, from, to),
                }?;
                let measured = parts::measure(&rec, &part);
                Some(Arc::new(Study { widths: Widths::of(&rec, &part, &measured), measured, part }))
            }));
        }
        self.studies.get_mut(&subject)?.get(ctx).cloned()
    }

    /// The parts by kind: the presses of each remote, and the unread signals that are alike.
    pub fn kinds(&mut self, ctx: &egui::Context) -> Option<Arc<Vec<Vec<usize>>>> {
        if self.kinds.is_none() {
            let (rec, parts) = (self.rec.clone(), self.parts(ctx)?);
            self.kinds = Some(Work::start(move || Arc::new(parts::kinds(&rec, &parts))));
        }
        self.kinds.as_mut()?.get(ctx).cloned()
    }

    /// What Reverse is about: the kind of the part in view, or the selected range.
    pub fn topic(&mut self, ctx: &egui::Context) -> Option<Topic> {
        Some(match self.subject(ctx)? {
            Subject::Part(i) => Topic::Kind(self.kinds(ctx)?.iter().position(|of| of.contains(&i))?),
            Subject::Stretch(from, to) => Topic::Stretch(from, to),
        })
    }

    /// The press of `topic` that is on screen, or nearest to it, by its place among the parts, and what it is made of.
    pub fn press_of(&mut self, ctx: &egui::Context, topic: Topic) -> Option<(usize, Part)> {
        match topic {
            Topic::Stretch(from, to) => parts::stretch(&self.rec, from, to).map(|p| (0, p)),
            Topic::Kind(k) => {
                let (parts, of) = (self.parts(ctx)?, self.kinds(ctx)?.get(k)?.clone());
                let mid = self.focus();
                let away = |p: &Part| (p.start_us as f64 - mid).max(mid - p.end_us as f64).max(0.0);
                let i = of.into_iter().min_by(|a, b| away(&parts[*a]).total_cmp(&away(&parts[*b])))?;
                Some((i, parts[i].clone()))
            }
        }
    }

    /// Take a bench to work on it; [`Doc::put_back`] follows. None: it is still being set up; None within: there is
    /// nothing in it to read.
    pub fn take_bench(&mut self, ctx: &egui::Context, topic: Topic) -> Option<Option<Box<Bench>>> {
        if !self.benches.contains_key(&topic) {
            let (rec, parts, saved) = (self.rec.clone(), self.parts(ctx)?, self.notes.readings.clone());
            let given = parts.iter().enumerate().filter_map(|(i, p)| Some((i, self.given(p)?.to_string()))).collect();
            let of = match topic {
                Topic::Kind(k) => self.kinds(ctx)?.get(k).cloned().unwrap_or_default(),
                Topic::Stretch(..) => vec![0],
            };
            self.benches.insert(topic, Work::start(move || {
                let parts = match topic {
                    Topic::Kind(_) => parts,
                    Topic::Stretch(from, to) => Arc::new(vec![parts::stretch(&rec, from, to)?]),
                };
                Bench::new(&rec, parts, of, &saved, &given).map(Box::new)
            }));
        }
        self.benches.get_mut(&topic)?.get(ctx)?;
        match self.benches.remove(&topic) {
            Some(Work::Done(bench)) => Some(bench),
            _ => None,
        }
    }

    /// Put a bench back; what was `changed` on it by hand is kept in the notes.
    /// The bench of `topic`, once it is made and not on screen; it is not made here.
    pub fn bench_of(&self, topic: Topic) -> Option<&Bench> {
        match self.benches.get(&topic) {
            Some(Work::Done(Some(b))) => Some(b),
            _ => None,
        }
    }

    pub fn put_back(&mut self, topic: Topic, bench: Box<Bench>, changed: bool) {
        if changed {
            self.notes.readings.retain(|r| r.signal != bench.key());
            self.notes.readings.extend(bench.reading());
            self.touch();
        }
        self.benches.insert(topic, Work::Done(Some(bench)));
    }

    /// Something in the notes was changed.
    pub fn touch(&mut self) {
        self.changed = Some(Instant::now());
    }

    /// Write changed notes when the user has paused, or `now`. The error is for the user.
    pub fn save(&mut self, dir: Option<&PathBuf>, now: bool) -> Result<(), String> {
        if !self.changed.is_some_and(|t| now || t.elapsed() >= SAVE_AFTER) {
            return Ok(());
        }
        self.changed = None;
        // Notes are kept under the recording's checksum, which one without a file has not.
        let Some(dir) = dir.filter(|_| !self.is_live()) else { return Ok(()) };
        self.notes.save(dir, &self.id).map_err(|e| format!("The notes could not be saved: {e}"))
    }

    /// It is what a radio heard, and not in a file yet.
    pub fn is_live(&self) -> bool {
        self.rec.path.as_os_str().is_empty()
    }

    pub fn unsaved(&self) -> bool {
        self.changed.is_some()
    }

    /// The spectrogram as a picture, once it is there: time to the right, frequency upwards.
    pub fn picture(&mut self, ctx: &egui::Context, flavour: Flavour) -> Option<&TextureHandle> {
        if let Spectrum::Working(rx) = &self.spectrum {
            match rx.try_recv() {
                Ok(Ok(Some(s))) => self.spectrum = Spectrum::Ready(Box::new(s)),
                Ok(Ok(None)) | Err(TryRecvError::Disconnected) => self.spectrum = Spectrum::Failed("It was stopped".into()),
                Ok(Err(e)) => self.spectrum = Spectrum::Failed(e),
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
            }
        }
        let Spectrum::Ready(s) = &self.spectrum else { return None };
        if self.picture.as_ref().is_none_or(|(f, _)| *f != flavour) {
            let image = paint(s, flavour);
            self.picture = Some((flavour, ctx.load_texture(format!("spectrum-{}", self.id), image, TextureOptions::LINEAR)));
        }
        self.picture.as_ref().map(|(_, t)| t)
    }
}

impl Drop for Doc {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn paint(s: &Spectrogram, flavour: Flavour) -> ColorImage {
    let p = flavour.palette();
    let (low, high) = (s.quantile(0.14), s.quantile(0.999));
    let table: Vec<Color32> = (0..=255).map(|i| p.heat(i as f32 / 255.0)).collect();
    let scale = 255.0 / (high - low).max(1.0);
    let mut pixels = Vec::with_capacity(s.columns * s.bins);
    for row in (0..s.bins).rev() {
        for column in 0..s.columns {
            let v = (s.db[column * s.bins + row] - low) * scale;
            pixels.push(table[v.clamp(0.0, 255.0) as usize]);
        }
    }
    ColorImage::new([s.columns, s.bins], pixels)
}
