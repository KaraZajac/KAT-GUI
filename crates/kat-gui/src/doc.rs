//! An open recording and how it is being looked at.

use crate::notes::Notes;
use crate::theme::Flavour;
use crate::time::View;
use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions};
use kat_core::lines::Line;
use kat_core::recording::{check, open_as, unreadable, IqSettings, Kind, Recording};
use kat_core::spectrum::{spectrogram, Spectrogram};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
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
    let rec = open_as(path, notes.iq)?;
    Ok(Loaded { rec, id, notes, changed: set.is_some() })
}

/// The spectrum of an IQ recording, once it has been worked out.
pub enum Spectrum {
    /// The recording holds no IQ.
    None,
    Working(Receiver<Result<Option<Spectrogram>, String>>),
    Ready(Box<Spectrogram>),
    Failed(String),
}

/// Which decoded lanes are shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lanes {
    pub bits: bool,
    pub bytes: bool,
    pub frame: bool,
}

pub struct Doc {
    pub rec: Arc<Recording>,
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
        let mut doc = Self {
            order,
            notes: loaded.notes,
            id: loaded.id,
            changed: loaded.changed.then(Instant::now),
            lines: HashMap::new(),
            view: View::all(total),
            lanes: Lanes { bits: true, bytes: true, frame: true },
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

    /// Bring press `press` on screen at the zoom in use: close up its frame's first bits, further out
    /// the press in the middle.
    pub fn go_to(&mut self, press: usize) {
        let Some(p) = self.rec.presses.get(press).cloned() else { return };
        self.head = p.start_us as f64;
        let (width, total) = (self.view.width, self.total());
        if width > CLOSE_UP {
            self.view.set((p.start_us + p.end_us) as f64 / 2.0 - width / 2.0, width, total);
            return;
        }
        let first = p.frames[0];
        let bits = self.line(first).and_then(|l| l.frame().first().map(|s| s.start_us));
        let frame = &self.rec.frames[first];
        let whole = (frame.end_us - frame.start_us) as f64;
        // A view that holds the frame shows all of it; a closer one begins at its bits.
        let at = if width >= whole { frame.start_us as f64 - (width - whole) / 2.0 } else { bits.unwrap_or(frame.start_us) as f64 - width * 0.08 };
        self.view.set(at, width, total);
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
