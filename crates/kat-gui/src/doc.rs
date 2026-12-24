//! An open recording and how it is being looked at.

use crate::bench::{Bench, Topic};
use crate::edit::Attempt;
use crate::library::{remotes_in, Remote};
use crate::notes::Notes;
use crate::theme::Flavour;
use crate::time::View;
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
    pub compare: bool,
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
            compare: false,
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
        if doc.rec.presses.is_empty() {
            doc.view = View::all(total);
        } else {
            doc.show_burst(0);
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

    /// The press in the middle of the view, or nearest to it.
    pub fn press(&self) -> Option<usize> {
        self.rec.press_near(self.view.middle().max(0.0) as u64)
    }

    /// The frame nearest the middle of the view, among those of press `press`.
    pub fn frame_in_view(&self, press: usize) -> Option<usize> {
        let mid = self.view.middle();
        let away = |i: &usize| ((self.rec.frames[*i].start_us + self.rec.frames[*i].end_us) as f64 / 2.0 - mid).abs();
        self.rec.presses.get(press)?.frames.iter().copied().min_by(|a, b| away(a).total_cmp(&away(b)))
    }

    /// Fill the view with frame `i`.
    pub fn show_frame(&mut self, i: usize) {
        let f = &self.rec.frames[i];
        let (a, b) = (f.start_us as f64, f.end_us as f64);
        let room = (b - a) * 0.04;
        self.view.set(a - room, b - a + 2.0 * room, self.total());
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
        self.stretch = false;
        self.head = us;
        self.view.set(us - width / 2.0, width, self.total());
    }

    /// Bring press `press` on screen at the zoom in use: close up its frame's first bits, further out
    /// the press in the middle.
    pub fn go_to(&mut self, press: usize) {
        let Some(p) = self.rec.presses.get(press).cloned() else { return };
        self.stretch = false;
        self.head = p.start_us as f64;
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

    /// The name it is kept under: its checksum.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The remotes in it, once they are known.
    pub fn remotes(&mut self, ctx: &egui::Context) -> Option<Arc<Vec<Remote>>> {
        if self.remotes.is_none() {
            let (rec, parts, id) = (self.rec.clone(), self.parts(ctx)?, self.id.clone());
            self.remotes = Some(Work::start(move || Arc::new(remotes_in(&rec, &id, &parts))));
        }
        self.remotes.as_mut()?.get(ctx).cloned()
    }

    /// What is analysed: the selected range, or the part in the middle of the view.
    pub fn subject(&mut self, ctx: &egui::Context) -> Option<Subject> {
        let parts = self.parts(ctx)?;
        let mid = self.view.middle();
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
        let first = &part.copies[0].pulses;
        let (a, z) = (self.rec.starts[first.start] as f64, self.rec.starts[first.end] as f64);
        self.view.set(a - (z - a) * 0.04, (z - a) * 1.08, self.total());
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
                let mid = self.view.middle();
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
            let of = match topic {
                Topic::Kind(k) => self.kinds(ctx)?.get(k).cloned().unwrap_or_default(),
                Topic::Stretch(..) => vec![0],
            };
            self.benches.insert(topic, Work::start(move || {
                let parts = match topic {
                    Topic::Kind(_) => parts,
                    Topic::Stretch(from, to) => Arc::new(vec![parts::stretch(&rec, from, to)?]),
                };
                Bench::new(&rec, parts, of, &saved).map(Box::new)
            }));
        }
        self.benches.get_mut(&topic)?.get(ctx)?;
        match self.benches.remove(&topic) {
            Some(Work::Done(bench)) => Some(bench),
            _ => None,
        }
    }

    /// Put a bench back; what was `changed` on it by hand is kept in the notes.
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
