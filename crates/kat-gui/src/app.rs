//! The program: which recordings are open, which screen is shown, and opening files.

use crate::codes::{Codes, From};
use crate::create::{self, Making};
use crate::recover;
use crate::doc::{load, Doc, Loaded, Subject};
use crate::library::{self, Library, Remote};
use crate::notes::Mark;
use crate::keep::{Done, Keeping};
use crate::news::{self, News};
use crate::radio::{How, Tuning};
#[cfg(test)]
use crate::radio::Radio;
use crate::radios::{left_in, Radios, Saved};
use crate::receiver::{self, Go};
use crate::theme::{self, bold, Flavour, Palette};
use crate::{analysis, capture, edit, live, protocols, remotes, reverse, session, settings, waterfall};
use eframe::egui::{self, Button, CentralPanel, Context, Margin, Panel, Pos2, RichText, ScrollArea, Sense, Shape, Stroke, Ui};
use kat_core::recording::{IqSettings, Kind, Recording};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Live,
    Waterfall,
    Session,
    Capture,
    Analysis,
    Reverse,
    Edit,
    Remotes,
    Protocols,
    Settings,
}

impl Screen {
    /// It shows what the radio hears.
    fn is_live(self) -> bool {
        matches!(self, Screen::Live | Screen::Waterfall)
    }

    /// It shows one of the open recordings.
    fn is_opened(self) -> bool {
        !self.is_live() && !matches!(self, Screen::Remotes | Screen::Protocols | Screen::Settings)
    }
}

const SCREENS: [(Screen, &str); 9] = [
    (Screen::Live, "Live"),
    (Screen::Waterfall, "Waterfall"),
    (Screen::Session, "Session"),
    (Screen::Capture, "Capture"),
    (Screen::Analysis, "Analysis"),
    (Screen::Reverse, "Reverse"),
    (Screen::Edit, "Edit"),
    (Screen::Remotes, "Remotes"),
    (Screen::Protocols, "Protocols"),
];

/// Below this width of the window the open recordings have a line of their own.
const NARROW: f32 = 1_200.0;

/// What is remembered from one run to the next.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    flavour: Flavour,
    /// The radio used last, by name, and how it was set; and those that were used beside it.
    tuning: Tuning,
    radio: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    more: Vec<Saved>,
    /// The time the live screens show (s), and the waterfall's colours.
    window: f64,
    brightness: f32,
    contrast: f32,
    /// Ask at every start whether there is a newer KAT-GUI.
    updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { flavour: Flavour::default(), tuning: Tuning::default(), radio: String::new(), more: Vec::new(), window: 10.0, brightness: 1.0, contrast: 1.0, updates: true }
    }
}

/// What the program starts with.
#[derive(Default)]
pub struct Start {
    pub files: Vec<PathBuf>,
    /// Where settings and notes are kept; None keeps nothing.
    pub dir: Option<PathBuf>,
    /// Where recordings are put; None: none are made.
    pub recordings: Option<PathBuf>,
    /// The folder with the user's own keys; None: KAT's are used alone.
    pub keys: Option<PathBuf>,
    pub radio: How,
    /// Where newer versions come from; None: none are looked for.
    pub updates: Option<news::Source>,
}

/// A line for the user, until it is closed.
struct Note {
    text: String,
    bad: bool,
}

struct Load {
    name: String,
    path: PathBuf,
    /// Its place among everything opened in this run: the tabs keep it.
    order: usize,
    /// Show it as soon as it is there (the first of the files opened together), and this press of it on that screen.
    show: bool,
    press: Option<(usize, Screen)>,
    /// A remote that was made just now: what it is to be called.
    call: Option<String>,
    result: Receiver<Result<Loaded, String>>,
}

/// What files are asked for.
#[derive(Clone, Copy, PartialEq)]
enum For {
    Opening,
    /// The library; a folder of them.
    Library { folder: bool },
}

pub struct App {
    flavour: Flavour,
    pub screen: Screen,
    pub docs: Vec<Doc>,
    pub active: usize,
    /// Bring the active recording's tab into view.
    reveal: bool,
    /// How many files were opened in this run.
    count: usize,
    loads: Vec<Load>,
    /// The files a dialog is asking for.
    chosen: Option<(For, Receiver<Vec<PathBuf>>)>,
    told: Vec<Note>,
    dir: Option<PathBuf>,
    recordings: Option<PathBuf>,
    /// The settings as they were last written.
    written: Settings,
    pub radios: Radios,
    /// What radios heard in an earlier run, in files that nobody has saved.
    left: Vec<PathBuf>,
    /// Analysis: the levels whose pulses are not drawn (on, off).
    hidden: [bool; 2],
    /// Reverse: the bits as they are drawn.
    picture: reverse::Picture,
    /// Remotes: all there are, and what is looked at.
    pub library: Library,
    pub desk: remotes::Desk,
    pub shelf: protocols::Shelf,
    pub keys: settings::Desk,
    /// The press that is being saved to a file of its own.
    pub keeping: Option<Keeping>,
    /// A remote that is being made; and the names of those that were, by their files' checksums, until the library has them.
    pub making: Option<Making>,
    called: Vec<(String, String)>,
    /// The last codes that were sent.
    pub codes: Codes,
    /// The folder with the user's keys, where a recovered one is saved.
    keys_dir: Option<PathBuf>,
    /// A key search that is running; one at a time.
    pub recovery: Option<recover::Recovery>,
    /// Whether there is a newer KAT-GUI.
    news: News,
}

impl App {
    pub fn new(ctx: &Context, start: Start) -> Self {
        let Start { files, dir, recordings, keys, radio: how, updates } = start;
        let keys_dir = keys.clone();
        // Before anything is read with them.
        if let Some(dir) = &keys {
            kat_core::keystore::files::load(dir);
        }
        let settings: Settings = dir
            .as_ref()
            .and_then(|d| std::fs::read(d.join("settings.json")).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        theme::install(ctx);
        theme::apply(ctx, settings.flavour);
        let mut app = Self {
            flavour: settings.flavour,
            // To a recording that is given, or to playing one; else to the radio.
            screen: if files.is_empty() { Screen::Live } else { Screen::Capture },
            docs: Vec::new(),
            active: 0,
            reveal: false,
            count: 0,
            loads: Vec::new(),
            chosen: None,
            told: Vec::new(),
            library: Library::new(dir.clone()),
            desk: remotes::Desk::default(),
            left: dir.as_ref().map_or(Vec::new(), |d| left_in(&d.join("heard"))),
            shelf: protocols::Shelf::default(),
            keys: settings::Desk::new(keys),
            keeping: None,
            making: None,
            called: Vec::new(),
            codes: Codes::new(dir.as_deref()),
            keys_dir,
            recovery: None,
            news: News::new(ctx, updates, settings.updates),
            dir,
            recordings,
            radios: {
                let first = Saved { radio: settings.radio.clone(), tuning: settings.tuning.clone() };
                let all = std::iter::once(first).chain(settings.more.iter().cloned()).collect();
                Radios::new(ctx, all, (settings.window, settings.brightness, settings.contrast), how)
            },
            hidden: [false; 2],
            picture: reverse::Picture::default(),
            written: settings,
        };
        app.open(&files);
        app
    }

    /// Read recordings in the background and show the first of them when it is there.
    pub fn open(&mut self, files: &[PathBuf]) {
        for (i, file) in files.iter().enumerate() {
            // One name for a file, however it was given.
            let path = std::fs::canonicalize(file).unwrap_or_else(|_| file.clone());
            if let Some(open) = self.docs.iter().position(|d| d.rec.path == path) {
                if i == 0 {
                    (self.active, self.reveal) = (open, true);
                }
                continue;
            }
            if self.loads.iter().any(|l| l.path == path) {
                continue;
            }
            self.start(path, self.count, i == 0, None);
            self.count += 1;
        }
    }

    fn start(&mut self, path: PathBuf, order: usize, show: bool, set: Option<IqSettings>) {
        let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        let (tx, result) = channel();
        let (from, dir) = (path.clone(), self.dir.clone());
        std::thread::spawn(move || drop(tx.send(load(&from, dir.as_deref(), set))));
        self.loads.push(Load { name, path, order, show, press: None, call: None, result });
    }

    /// A recording has been read: show it, in place of its last reading if there is one.
    fn arrive(&mut self, mut loaded: Loaded, order: usize, show: bool) {
        let place = self.docs.partition_point(|d| d.order < order);
        if let Some(old) = self.docs.get(place).filter(|d| d.order == order) {
            // The notes as they are on screen; another sample rate moves their places.
            let rate = |rec: &Recording| if let Kind::Iq(i) = &rec.kind { f64::from(i.sample_rate) } else { 1.0 };
            let slower = rate(&old.rec) / rate(&loaded.rec);
            loaded.notes.text = old.notes.text.clone();
            loaded.notes.marks = old.notes.marks.iter().map(|m| Mark { at_us: (m.at_us as f64 * slower) as u64, text: m.text.clone() }).collect();
            // What a radio heard is in a file now: its notes have a place to be kept, and it is still
            // looked at as before.
            loaded.changed |= !loaded.notes.is_empty();
            let same = old.is_live().then_some((old.view, old.head, old.range));
            let attempts = std::mem::take(&mut self.docs[place].attempts);
            self.docs[place] = Doc::new(loaded, order);
            if let Some((view, head, range)) = same {
                let doc = &mut self.docs[place];
                (doc.view, doc.head, doc.range, doc.attempts) = (view, head, range, attempts);
            }
            return;
        }
        self.docs.insert(place, Doc::new(loaded, order));
        if show || self.docs.len() == 1 {
            (self.active, self.reveal) = (place, true);
        } else if place <= self.active {
            self.active += 1;
        }
    }

    pub fn loading(&self) -> bool {
        !self.loads.is_empty()
    }

    /// Something is being read: recordings to open or to import, or the kept remotes.
    pub fn is_busy(&self) -> bool {
        self.loading() || self.library.is_busy()
    }

    /// Open what the user chose, and show it.
    fn take(&mut self, files: &[PathBuf]) {
        if self.screen.is_live() && !files.is_empty() {
            self.screen = Screen::Capture;
        }
        self.open(files);
    }

    fn arrivals(&mut self, ctx: &Context) {
        match self.chosen.as_ref().map(|(what, rx)| (*what, rx.try_recv())).map(|(what, files)| files.map(|f| (what, f))) {
            Some(Ok((what, files))) => {
                self.chosen = None;
                match what {
                    For::Opening => self.take(&files),
                    For::Library { .. } => self.library.import(files),
                }
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.chosen = None;
                self.complain("The file dialog did not open. Name the recording on the command line instead: kat-gui recording.sub".to_string());
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        let mut i = 0;
        while i < self.loads.len() {
            let result = match self.loads[i].result.try_recv() {
                Err(TryRecvError::Empty) => {
                    i += 1;
                    continue;
                }
                Ok(r) => r,
                Err(TryRecvError::Disconnected) => Err("It could not be read".to_string()),
            };
            let Load { name, order, show, press, call, .. } = self.loads.remove(i);
            match result {
                Ok(loaded) => {
                    self.called.extend(call.map(|c| (loaded.id.clone(), c)));
                    self.arrive(loaded, order, show);
                    if let (Some((press, screen)), Some(doc)) = (press, self.docs.iter_mut().find(|d| d.order == order)) {
                        doc.go_to(press);
                        self.screen = screen;
                    }
                }
                Err(e) => self.complain(format!("{name} did not open. {e}")),
            }
        }
        if let Some((text, good)) = self.library.arrivals() {
            self.told.push(Note { text, bad: !good });
        }
        if self.is_busy() {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
    }

    /// Give the library the remotes that are heard now: in the open recordings, and by the radios while the screen
    /// shows them.
    fn gather(&mut self, ctx: &Context) {
        let live = matches!(self.screen, Screen::Remotes | Screen::Protocols);
        let heard: Vec<_> = if live { self.radios.all.iter_mut().filter_map(|u| u.remotes(ctx)).collect() } else { Vec::new() };
        let mut open: Vec<(String, Arc<Vec<Remote>>)> = Vec::new();
        for doc in &mut self.docs {
            // A look at what a radio heard so far is part of that.
            if heard.iter().any(|(id, _)| id == doc.id()) {
                continue;
            }
            if let Some(remotes) = doc.remotes(ctx) {
                open.push((doc.id().to_string(), remotes));
            }
        }
        open.extend(heard.into_iter().filter(|(_, remotes)| !remotes.is_empty()));
        self.library.update(open);
        // One that was made here is kept, by the name it was given.
        for (id, name) in std::mem::take(&mut self.called) {
            match self.library.remotes.iter().position(|r| r.sources.iter().any(|s| s.id == id)) {
                Some(i) => self.library.edit(i, |r| r.name = name),
                None => self.called.push((id, name)),
            }
        }
    }

    /// Show the remote that is on screen now, when the user goes to Remotes.
    fn bring_remote(&mut self) {
        let of = |rec: &Recording, id: &str, press: usize| {
            let f = rec.press_frame(press)?;
            Some((library::key(&f.protocol, f.remote().as_deref(), id), (id.to_string(), press)))
        };
        let shown = if self.screen.is_live() {
            let u = self.radios.front();
            let s = u.radio.shared();
            let rec = s.air.live.recording();
            u.sight.press(rec).and_then(|press| of(rec, &s.air.id, press))
        } else {
            self.docs.get(self.active).and_then(|d| of(&d.rec, d.id(), d.press()?))
        };
        if let Some((key, press)) = shown {
            self.desk.choose(key, Some(press));
        }
    }

    /// Show press `n` of a recording on a screen, and open it first if it is not.
    fn show_press(&mut self, id: &str, path: &Path, n: usize, screen: Screen) {
        if let Some(i) = self.docs.iter().position(|d| d.id() == id && n < d.rec.presses.len()) {
            self.docs[i].go_to(n);
            (self.active, self.reveal, self.screen) = (i, true, screen);
        } else if let Some(i) = self.radios.of(id) {
            self.radios.show(i);
            self.look_closer(Go::Capture(n));
            self.screen = screen;
        } else if path.as_os_str().is_empty() {
            self.told.push(Note { text: "The radio heard this press, and no recording of it was saved.".into(), bad: true });
        } else if !path.exists() {
            self.complain(format!("{} is not there any more.", path.display()));
        } else {
            self.open(&[path.to_path_buf()]);
            match self.loads.iter_mut().find(|l| l.path == path) {
                Some(load) => load.press = Some((n, screen)),
                // It is open, and has been changed since.
                None => self.screen = screen,
            }
        }
    }

    /// The radio in front.
    #[cfg(test)]
    pub fn radio(&self) -> &Radio {
        &self.radios.front().radio
    }

    #[cfg(test)]
    pub fn radio_mut(&mut self) -> &mut Radio {
        &mut self.radios.front_mut().radio
    }

    /// What the user is being told.
    #[cfg(test)]
    pub fn told(&self) -> Vec<String> {
        self.told.iter().map(|t| t.text.clone()).collect()
    }

    fn complain(&mut self, text: String) {
        self.told.push(Note { text, bad: true });
    }

    fn save_notes(&mut self, now: bool) {
        let failed: Vec<String> = self.docs.iter_mut().filter_map(|d| d.save(self.dir.as_ref(), now).err()).collect();
        for e in failed {
            self.complain(e);
        }
    }

    fn save_library(&mut self, now: bool) {
        if let Err(e) = self.library.save(now) {
            self.complain(e);
        }
    }

    pub fn set_flavour(&mut self, ctx: &Context, flavour: Flavour) {
        self.flavour = flavour;
        theme::apply(ctx, flavour);
    }

    /// Write the settings if they have changed.
    fn save_settings(&mut self) {
        let mut radios = self.radios.saved();
        let first = radios.remove(0);
        let sight = &self.radios.front().sight;
        let now = Settings { flavour: self.flavour, tuning: first.tuning, radio: first.radio, more: radios, window: sight.window, brightness: sight.brightness, contrast: sight.contrast, updates: self.news.at_start };
        if now == self.written {
            return;
        }
        self.written = now;
        let Some(dir) = &self.dir else { return };
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(dir)?;
            std::fs::write(dir.join("settings.json"), serde_json::to_vec_pretty(&self.written)?)
        };
        if let Err(e) = write() {
            self.complain(format!("The settings could not be saved: {e}"));
        }
    }

    /// What the radios have to tell, and the recordings they have finished.
    fn hear_from_radios(&mut self) {
        let several = self.radios.several();
        let (mut finished, mut sent) = (Vec::new(), Vec::new());
        for u in &self.radios.all {
            let (trouble, recorded) = {
                let mut s = u.radio.shared();
                sent.append(&mut s.codes);
                (std::mem::take(&mut s.trouble), std::mem::take(&mut s.recorded))
            };
            for t in trouble {
                let text = if several { format!("{}: {t}", u.name()) } else { t };
                // The same once more says nothing new.
                if self.told.iter().all(|o| o.text != text) {
                    self.told.push(Note { text, bad: true });
                }
            }
            finished.extend(recorded);
        }
        for code in sent {
            if let Err(e) = self.codes.keep(code) {
                self.complain(e);
            }
        }
        for path in &finished {
            self.told.push(Note { text: format!("Recorded to {}", path.display()), bad: false });
        }
        self.open(&finished);
        self.radios.settle();
    }

    /// Look at what was heard so far as at a recording.
    fn look_closer(&mut self, go: Go) {
        let u = self.radios.front();
        let (mut rec, id) = {
            let s = u.radio.shared();
            (s.air.live.until(s.air.now_us), s.air.id.clone())
        };
        let which = if self.radios.several() { format!(", {:.2} MHz", f64::from(rec.frequency) / 1e6) } else { String::new() };
        rec.name = format!("Heard until {}{which}", chrono::Local::now().format("%H:%M"));
        let number = u.number;
        let loaded = |notes| Loaded { rec, id, notes, changed: false, parts: None, remotes: None, saved: None };
        // It takes the place of the last look at what this radio heard.
        let place = match self.docs.iter().position(|d| d.is_live() && d.heard_by == Some(number)) {
            Some(i) => {
                let (order, notes) = (self.docs[i].order, self.docs[i].notes.clone());
                let attempts = std::mem::take(&mut self.docs[i].attempts);
                self.docs[i] = Doc::new(loaded(notes), order);
                self.docs[i].attempts = attempts;
                i
            }
            None => {
                self.docs.push(Doc::new(loaded(Default::default()), self.count));
                self.count += 1;
                self.docs.len() - 1
            }
        };
        self.docs[place].heard_by = Some(number);
        (self.active, self.reveal) = (place, true);
        self.screen = match go {
            Go::Capture(press) => {
                self.docs[place].go_to(press);
                Screen::Capture
            }
            Go::Session => Screen::Session,
            Go::Edit(press) => {
                let doc = &mut self.docs[place];
                match (press, doc.rec.bursts.last().map(|b| (b.start_us as f64, b.end_us as f64))) {
                    (Some(press), _) => doc.go_to(press),
                    // The signal that was heard last.
                    (None, Some((a, z))) => {
                        let total = doc.total();
                        doc.view.set(a, z - a, total);
                    }
                    _ => {}
                }
                Screen::Edit
            }
        };
    }

    /// What a radio heard before the program was closed: to be kept, or not.
    fn offer_what_is_left(&mut self, ui: &mut Ui, p: &Palette) {
        let when = |p: &PathBuf| {
            let name = p.file_name()?.to_string_lossy().chars().take(15).collect::<String>();
            chrono::NaiveDateTime::parse_from_str(&name, "%Y%m%d-%H%M%S").ok()
        };
        let words = match (self.left.len(), self.left.first().and_then(when)) {
            (1, Some(t)) => format!("What the radio heard on {} was not saved.", t.format("%-d %b %Y at %H:%M")),
            (n, _) => format!("What the radio heard the last times was not saved: {n} recordings."),
        };
        let (mut keep, mut forget) = (false, false);
        Panel::top("left").frame(egui::Frame::new().fill(p.tint(p.yellow, 0.16)).inner_margin(Margin::symmetric(16, 7))).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(words);
                keep = ui.button("Save and open").clicked();
                forget = ui.button("Forget").on_hover_text("Delete it").clicked();
            });
        });
        if forget {
            for f in std::mem::take(&mut self.left) {
                let _ = std::fs::remove_file(f);
            }
        }
        if let (true, Some(into)) = (keep, self.recordings.clone()) {
            let mut open = Vec::new();
            for f in std::mem::take(&mut self.left) {
                let to = kat_core::export::unique_path(&into.join(format!("live_{}", f.file_name().unwrap_or_default().to_string_lossy())));
                // (Another disk takes a copy.)
                let moved = std::fs::create_dir_all(&into).and_then(|()| std::fs::rename(&f, &to).or_else(|_| std::fs::copy(&f, &to).and_then(|_| std::fs::remove_file(&f))));
                match moved {
                    Ok(()) => open.push(to),
                    Err(e) => self.complain(format!("{} could not be moved to {}. {e}", f.display(), into.display())),
                }
            }
            if let [one] = &open[..] {
                self.told.push(Note { text: format!("Saved to {}", one.display()), bad: false });
            }
            self.take(&open);
        }
    }

    fn show_protocol(&mut self, name: &str) {
        self.shelf.choose(name);
        self.screen = Screen::Protocols;
    }

    /// The presses of the remote that sent `protocol` with number `serial`, as the decoders read them, from the open
    /// recordings; `first` (the press the user is looking at) at the front, the rest deduped. A frame with no number is
    /// known only within its own recording.
    fn remote_presses(&self, protocol: &str, serial: Option<u32>, first: Option<&kat_core::recording::Frame>) -> Vec<kat_core::protocols::DecodedSignal> {
        let of = |f: &kat_core::recording::Frame| kat_core::protocols::DecodedSignal { protocol_display_name: Some(f.protocol.clone()), ..f.signal.clone() };
        let mut out: Vec<kat_core::protocols::DecodedSignal> = first.map(of).into_iter().collect();
        for (i, doc) in self.docs.iter().enumerate() {
            // A frame that names no remote is known to be this one only within the recording the user is looking at.
            if serial.is_none() && i != self.active {
                continue;
            }
            for f in &doc.rec.frames {
                if f.protocol == protocol && f.signal.serial == serial && !f.is_release() {
                    let s = of(f);
                    if !out.iter().any(|o| (o.data, o.extra) == (s.data, s.extra)) {
                        out.push(s);
                    }
                }
            }
        }
        out
    }

    /// Search for the key of the remote that sent `protocol` with number `serial`; `shown` is the press on screen. One
    /// search runs at a time.
    pub(crate) fn recover_key(&mut self, protocol: &str, serial: Option<u32>, shown: Option<kat_core::recording::Frame>) {
        if self.recovery.is_some() {
            self.complain("A key search is already running. Wait for it, or stop it, before starting another.".into());
            return;
        }
        let Some(kind) = shown.as_ref().map(|f| &f.signal).and_then(|s| recover::engine_for(protocol, s)) else {
            self.complain(format!("KAT has no key search for {protocol}."));
            return;
        };
        let presses = self.remote_presses(protocol, serial, shown.as_ref());
        let about = self.library.place(protocol, serial.map(|s| format!("{s:X}")).as_deref(), self.docs.get(self.active).map_or("", |d| d.id()))
            .and_then(|i| self.library.remotes.get(i))
            .map_or_else(|| protocol.to_string(), |r| r.title().to_string());
        match recover::start(kind, protocol, serial, &presses, about, self.keys_dir.clone()) {
            Ok(r) => self.recovery = Some(r),
            Err(e) => self.complain(format!("{}: {e}.", kind.what())),
        }
    }

    /// Show how far a key search has got, and take its result when it is done.
    fn poll_recovery(&mut self, ctx: &Context) {
        let Some(done) = self.recovery.as_mut().and_then(|r| r.done()) else { return };
        self.recovery = None;
        self.told.push(Note { text: done.message, bad: !done.found });
        // Read the open recordings again, so they decode with the key.
        if done.redecode {
            self.reload();
        }
        ctx.request_repaint();
    }

    /// Read every open recording again (not what a radio heard), keeping its place among the tabs.
    fn reload(&mut self) {
        let again: Vec<(PathBuf, usize, Option<IqSettings>)> = self
            .docs
            .iter()
            .filter(|d| !d.is_live())
            .map(|d| {
                let set = if let Kind::Iq(i) = &d.rec.kind { Some(IqSettings { centre_hz: i.centre_hz, sample_rate: i.sample_rate }) } else { None };
                (d.rec.path.clone(), d.order, set)
            })
            .collect();
        for (path, order, set) in again {
            self.start(path, order, false, set);
        }
    }

    /// The top panel shown while a key search runs.
    fn recovering(&mut self, ui: &mut Ui, p: &Palette) {
        let Some(r) = &self.recovery else { return };
        let progress = r.progress();
        let mut stop = false;
        Panel::top("recovering").frame(egui::Frame::new().fill(p.tint(p.mauve, 0.18)).inner_margin(Margin::symmetric(16, 8))).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                let left = progress
                    .left
                    .map(|d| {
                        let s = d.as_secs();
                        let t = if s >= 90 { format!("{} min", (s + 30) / 60) } else { format!("{} s", s.max(1)) };
                        format!(", about {t} left")
                    })
                    .unwrap_or_default();
                let about = if progress.about.is_empty() { String::new() } else { format!(" of {}", progress.about) };
                ui.add(egui::Label::new(RichText::new(format!("Recovering the {}{about} on the {} — {}%{left}", progress.what, progress.engine, progress.percent)).color(p.text)).truncate());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    stop = ui.button("Stop").on_hover_text("Stop the search").clicked();
                });
            });
            ui.add(egui::ProgressBar::new(progress.percent as f32 / 100.0).fill(p.mauve).desired_height(6.0));
        });
        if stop {
            r.cancel();
        }
        ui.ctx().request_repaint_after(Duration::from_millis(200));
    }

    /// Ask how the press on screen is to be saved, or the signal nothing reads.
    fn keep_press(&mut self, ctx: &Context) {
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        let subject = doc.subject(ctx);
        let parts = doc.parts(ctx).unwrap_or_default();
        let part = match subject {
            Some(Subject::Part(i)) => parts.get(i).cloned(),
            _ => None,
        };
        // A saved key has a press, and no place on a time line.
        let press = part.as_ref().map_or_else(|| doc.press(), |p| p.press);
        if part.is_none() && press.is_none() {
            self.told.push(Note { text: "There is no signal here to save.".into(), bad: true });
            return;
        }
        let mut capture = kat_core::save::capture(&doc.rec, part.as_ref(), press);
        let mut hint = None;
        if let Some(saved) = &doc.saved {
            // A key file says more than its frame.
            (capture.rf_preset, capture.key_repeat, capture.raw_pairs) = (saved.rf_preset.clone(), saved.key_repeat, saved.raw_pairs.clone());
            // Whoever goes on with the file must not send what was sent already.
            if let Some(base) = self.codes.base(&doc.rec, 0, doc.id()).filter(|b| matches!(b.from, From::Sent(_))) {
                let s = base.signal;
                (capture.button, capture.counter, capture.crc_valid, capture.data, capture.data_count_bit, capture.data_extra) = (s.button, s.counter, s.crc_valid, s.data, s.data_count_bit, s.extra);
                hint = Some(match s.counter {
                    Some(c) => format!("It is saved as it stands now: with the last code sent from here, counter {c:04X}."),
                    None => "It is saved as it stands now: with the last code sent from here.".to_string(),
                });
            }
        }
        let at_us = part.as_ref().map_or(0, |p| p.start_us);
        if let Some(u) = self.radios.of(doc.id()).filter(|_| doc.is_live()) {
            let s = self.radios.all[u].radio.shared();
            capture.timestamp = s.air.time_of(at_us).to_utc();
            // Its raw samples, while they are there.
            let of = |c: &&crate::radio::Close| doc.rec.bursts.get(c.burst).is_some_and(|b| part.as_ref().is_some_and(|p| b.start_us < p.end_us && b.end_us > p.start_us));
            capture.iq = s.air.close.iter().find(of).map(|c| c.iq.clone());
        } else if let Some(p) = &part {
            capture.iq = kat_core::save::samples(&doc.rec, p);
        }
        let button = press.and_then(|i| doc.rec.press_frame(i)).map(|f| f.button_label());
        let stem = Path::new(&doc.rec.name).file_stem().map_or_else(|| "signal".into(), |s| s.to_string_lossy().into_owned());
        let which = press.map_or_else(|| format!("{:.2}s", at_us as f64 / 1e6), |i| format!("press_{}", i + 1));
        let id = doc.id().to_string();
        self.keeping = Some(Keeping::new(capture, button, &id, format!("{stem}_{which}"), &self.library));
        if let Some(k) = &mut self.keeping {
            k.hint = hint;
        }
    }

    /// Open a remote that was made just now, to send its codes.
    fn made(&mut self, path: PathBuf, name: String) {
        self.told.push(Note { text: format!("Saved to {}", path.display()), bad: false });
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        self.open(std::slice::from_ref(&path));
        if let Some(load) = self.loads.iter_mut().find(|l| l.path == path) {
            (load.press, load.call) = (Some((0, Screen::Edit)), Some(name));
        }
    }

    /// Write what a radio heard to a file, and go on with that.
    fn save_live(&mut self, i: usize) {
        let Some(into) = &self.recordings else { return };
        let name = format!("live_{}.sub", chrono::Local::now().format("%Y%m%d-%H%M%S"));
        let path = kat_core::export::unique_path(&into.join(name));
        let doc = &self.docs[i];
        let written = std::fs::create_dir_all(into).map_err(|e| e.to_string()).and_then(|()| doc.rec.save_sub(&path));
        match written {
            Ok(()) => {
                self.told.push(Note { text: format!("Saved to {}", path.display()), bad: false });
                let (order, id) = (doc.order, doc.id().to_string());
                if let Some(u) = self.radios.of(&id) {
                    self.radios.all[u].is_done_with();
                }
                // By the name it has when it is opened: it is the same recording then.
                let path = std::fs::canonicalize(&path).unwrap_or(path);
                self.start(path, order, false, None);
            }
            Err(e) => self.complain(format!("{} was not saved. {e}", path.display())),
        }
    }

    /// Write what was measured of the part that is being analysed to a text file.
    fn save_report(&mut self, ctx: &Context) {
        let Some(doc) = self.docs.get_mut(self.active) else { return };
        let Some(study) = doc.subject(ctx).and_then(|s| doc.study(ctx, s)).flatten() else { return };
        let which = study.part.press.map_or_else(|| format!("{:.2}s", study.part.start_us as f64 / 1e6), |i| format!("press_{}", i + 1));
        let text = analysis::report(doc, &study);
        self.save_text(&format!("{which}.txt"), "Report saved to", &text);
    }

    /// Write what is known of remote `i` to a text file.
    fn save_remote(&mut self, i: usize) {
        let Some(r) = self.library.remotes.get(i) else { return };
        let (name, text) = (if r.name.trim().is_empty() { r.key() } else { r.title().to_string() }, r.report());
        self.write_text(&format!("{name}.txt"), "Report saved to", &text);
    }

    /// Write `text` beside the recordings, under the name of the open one and `end`, and say so.
    fn save_text(&mut self, end: &str, told: &str, text: &str) {
        let Some(doc) = self.docs.get(self.active) else { return };
        let stem = Path::new(&doc.rec.name).file_stem().map_or_else(|| "recording".into(), |s| s.to_string_lossy().into_owned());
        self.write_text(&format!("{stem}_{end}"), told, text);
    }

    fn write_text(&mut self, name: &str, told: &str, text: &str) {
        let Some(into) = &self.recordings else { return };
        // Letters every system takes in a name.
        let name: String = name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '-' } else { c }).collect();
        let path = kat_core::export::unique_path(&into.join(name));
        match std::fs::create_dir_all(into).and_then(|()| std::fs::write(&path, text)) {
            Ok(()) => self.told.push(Note { text: format!("{told} {}", path.display()), bad: false }),
            Err(e) => self.complain(format!("{} was not written. {e}", path.display())),
        }
    }

    /// Ask for files, off the interface's thread so that the window goes on drawing meanwhile.
    fn choose_files(&mut self, ctx: &Context, what: For) {
        if self.chosen.is_some() {
            return;
        }
        let title = match what {
            For::Opening => "Open a recording",
            For::Library { folder: false } => "Import recordings",
            For::Library { folder: true } => "Import a folder of recordings",
        };
        let dialog = rfd::FileDialog::new().set_title(title);
        let (tx, rx) = channel();
        self.chosen = Some((what, rx));
        let ctx = ctx.clone();
        let ask = move || {
            let files = if what == (For::Library { folder: true }) {
                dialog.pick_folders()
            } else {
                dialog.add_filter("Recordings", &kat_core::recording::EXTENSIONS).add_filter("All files", &["*"]).pick_files()
            };
            drop(tx.send(files.unwrap_or_default()));
            ctx.request_repaint();
        };
        // macOS shows its dialogs from the main thread only.
        if cfg!(target_os = "macos") {
            ask();
        } else {
            std::thread::spawn(ask);
        }
    }

    fn bar(&mut self, ui: &mut Ui, p: &Palette) {
        // In a narrow window the open recordings have a line of their own.
        let narrow = ui.available_width() < NARROW;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = if narrow { 8.0 } else { 14.0 };
            logo(ui, p);
            egui::Frame::new().fill(p.crust).corner_radius(10.0).inner_margin(3.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if narrow {
                    ui.spacing_mut().button_padding.x = 8.0;
                }
                for (screen, name) in SCREENS {
                    let fill = if self.screen == screen { p.surface0 } else { p.crust };
                    if ui.add(Button::new(RichText::new(name).font(bold(14.0))).fill(fill).stroke(Stroke::NONE)).clicked() {
                        self.go_to_screen(screen);
                    }
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let open = if self.screen.is_live() {
                    receiver::start_stop(ui, &mut self.radios, p);
                    ui.button("Open")
                } else {
                    let open = theme::primary(ui, p, "Open");
                    // The radio goes on listening behind the other screens.
                    if self.radios.is_listening() {
                        let stop = Button::new("Stop").stroke(Stroke::new(1.0, p.mauve));
                        if ui.add(stop).on_hover_text("The radio is listening").clicked() {
                            self.radios.toggle(true);
                        }
                    }
                    open
                };
                if open.clicked() {
                    self.choose_files(ui.ctx(), For::Opening);
                }
                if theme::icon(ui, p, "Settings", "Settings: new versions, and your key files", self.screen == Screen::Settings, theme::sliders).clicked() {
                    self.screen = Screen::Settings;
                }
                let other = self.flavour.other();
                if theme::icon(ui, p, other.name(), &format!("Change the colours to Catppuccin {}", other.name()), false, theme::halves).clicked() {
                    self.set_flavour(ui.ctx(), other);
                }
                if !narrow {
                    self.opened(ui, p);
                }
            });
        });
        if narrow && !(self.docs.is_empty() && self.loads.is_empty()) {
            ui.add_space(4.0);
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 32.0), egui::Layout::right_to_left(egui::Align::Center), |ui| self.opened(ui, p));
        }
    }

    /// The open recordings, however many there are, in the room that is left, and what is being read.
    fn opened(&mut self, ui: &mut Ui, p: &Palette) {
        for l in &self.loads {
            ui.label(RichText::new(format!("Reading {}", short(&l.name))).color(p.subtext));
            ui.spinner();
        }
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ScrollArea::horizontal().id_salt("open").show(ui, |ui| self.tabs(ui, p));
        });
    }

    fn go_to_screen(&mut self, screen: Screen) {
        // With no recording open there is what the radio heard to look at.
        let (heard, last) = {
            let s = self.radios.front().radio.shared();
            let rec = s.air.live.recording();
            (!rec.bursts.is_empty(), rec.presses.len().checked_sub(1))
        };
        if screen == Screen::Remotes {
            if self.screen != screen {
                self.bring_remote();
            }
        } else if heard && self.docs.is_empty() && !self.screen.is_opened() && screen.is_opened() {
            self.look_closer(match screen {
                Screen::Edit => Go::Edit(last),
                Screen::Capture => last.map_or(Go::Session, Go::Capture),
                _ => Go::Session,
            });
        }
        self.screen = screen;
    }

    fn tabs(&mut self, ui: &mut Ui, p: &Palette) {
        ui.horizontal(|ui| {
            let mut close = None;
            for i in 0..self.docs.len() {
                let on = i == self.active && self.screen.is_opened();
                let name = self.docs[i].rec.name.clone();
                egui::Frame::new().fill(if on { p.tint(p.mauve, 0.22) } else { p.base }).corner_radius(8.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let label = Button::new(short(&name)).fill(egui::Color32::TRANSPARENT).stroke(Stroke::NONE);
                    let tab = ui.add(label).on_hover_text(&name);
                    if tab.clicked() {
                        self.active = i;
                        if !self.screen.is_opened() {
                            self.screen = Screen::Session;
                        }
                    }
                    if i == self.active && std::mem::take(&mut self.reveal) {
                        tab.scroll_to_me(None);
                    }
                    let shut = ui.add(Button::new("×").fill(egui::Color32::TRANSPARENT).stroke(Stroke::NONE));
                    if shut.accessible_name(format!("Close {name}")).clicked() {
                        close = Some(i);
                    }
                });
            }
            if let Some(i) = close {
                self.close(i);
            }
        });
    }

    fn close(&mut self, i: usize) {
        if let Err(e) = self.docs[i].save(self.dir.as_ref(), true) {
            self.complain(e);
        }
        let order = self.docs.remove(i).order;
        self.loads.retain(|l| l.order != order);
        if self.active > i || self.active >= self.docs.len() {
            self.active = self.active.saturating_sub(1);
        }
    }

    fn welcome(&mut self, ui: &mut Ui, p: &Palette) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.34);
            ui.label(RichText::new("Open a recording to start").font(bold(26.0)));
            ui.add_space(6.0);
            ui.label(RichText::new("A Flipper .sub file, a .fob file of KAT, or an IQ recording (.cs8, .cu8, .cf32, .C8, .C16)").color(p.subtext));
            ui.add_space(14.0);
            if theme::primary(ui, p, "Choose a file").clicked() {
                self.choose_files(ui.ctx(), For::Opening);
            }
            if takes_drops() {
                ui.add_space(6.0);
                ui.label(RichText::new("or drop one on this window").color(p.subtext));
            }
        });
    }
}

/// Whether the window hears of files dropped on it: its library does not under Wayland.
fn takes_drops() -> bool {
    !(cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()))
}

/// A file name cut to fit a tab, its end kept: that is where names differ.
fn short(name: &str) -> String {
    let n = name.chars().count();
    if n <= 26 {
        return name.to_string();
    }
    let head: String = name.chars().take(12).collect();
    let tail: String = name.chars().skip(n - 12).collect();
    format!("{head}…{tail}")
}

/// KAT's mark: a carrier going on and off, 26 wide and 16 high.
const MARK: [(f32, f32); 12] = [(0.0, 14.0), (4.0, 14.0), (4.0, 2.0), (10.0, 2.0), (10.0, 14.0), (13.0, 14.0), (13.0, 2.0), (16.0, 2.0), (16.0, 14.0), (22.0, 14.0), (22.0, 2.0), (26.0, 2.0)];

/// The mark on a dark ground, for the window's icon.
pub fn icon() -> egui::IconData {
    const SIDE: usize = 64;
    let p = Flavour::Mocha.palette();
    let at = |(x, y): (f32, f32)| (6.0 + x * 2.0, 16.0 + y * 2.0);
    let mut rgba = Vec::with_capacity(SIDE * SIDE * 4);
    for i in 0..SIDE * SIDE {
        let (x, y) = ((i % SIDE) as f32 + 0.5, (i / SIDE) as f32 + 0.5);
        // On a stroke of the mark: near one of its upright or level parts.
        let on = MARK.windows(2).any(|w| {
            let (a, b) = (at(w[0]), at(w[1]));
            x >= a.0.min(b.0) - 1.5 && x <= a.0.max(b.0) + 1.5 && y >= a.1.min(b.1) - 1.5 && y <= a.1.max(b.1) + 1.5
        });
        // Rounded corners.
        let (dx, dy) = ((12.0 - x).max(x - 52.0).max(0.0), (12.0 - y).max(y - 52.0).max(0.0));
        let color = if on { p.mauve } else { p.base };
        rgba.extend([color.r(), color.g(), color.b(), if dx.hypot(dy) <= 12.0 { 255 } else { 0 }]);
    }
    egui::IconData { rgba, width: SIDE as u32, height: SIDE as u32 }
}

fn logo(ui: &mut Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(26.0, 16.0), Sense::hover());
    let points = MARK.iter().map(|&(x, y)| rect.min + egui::vec2(x, y)).collect::<Vec<Pos2>>();
    ui.painter().add(Shape::line(points, Stroke::new(2.4, p.mauve)));
    ui.label(RichText::new("KAT").font(bold(17.0)));
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.arrivals(ctx);
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        self.take(&dropped);
        self.save_notes(false);
        self.gather(ctx);
        self.save_library(false);
        self.hear_from_radios();
        self.poll_recovery(ctx);
        if let Some(e) = self.news.arrivals() {
            self.complain(e);
        }
        if let Some(dir) = &self.dir {
            self.radios.keep(&dir.join("heard"), false);
        }
        if !ctx.input(|i| i.pointer.any_down()) {
            self.save_settings();
        }
        if self.docs.iter().any(|d| d.unsaved()) || self.library.has_unsaved() {
            ctx.request_repaint_after(Duration::from_millis(300));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let p = self.flavour.palette();
        Panel::top("bar").frame(egui::Frame::new().fill(p.mantle).inner_margin(Margin::symmetric(16, 9))).show(ui, |ui| self.bar(ui, p));
        if !self.told.is_empty() {
            let color = if self.told.iter().any(|t| t.bad) { p.red } else { p.green };
            Panel::top("told").frame(egui::Frame::new().fill(p.tint(color, 0.2)).inner_margin(Margin::symmetric(16, 8))).show(ui, |ui| {
                let mut done = None;
                for (i, t) in self.told.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Dismiss").clicked() {
                                done = Some(i);
                            }
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(&t.text).wrap()));
                        });
                    });
                }
                if let Some(i) = done {
                    self.told.remove(i);
                }
            });
        }
        self.recovering(ui, p);
        self.news.line(ui, p);
        self.news.window(ui.ctx(), p);
        let (screen, flavour) = (self.screen, self.flavour);
        if screen.is_live() {
            if !self.left.is_empty() && self.recordings.is_some() {
                self.offer_what_is_left(ui, p);
            }
            let into = self.recordings.clone();
            self.radios.find();
            if ui.input(|i| i.key_pressed(egui::Key::Space)) && ui.memory(|m| m.focused().is_none()) && !self.news.is_open() {
                self.radios.toggle(false);
            }
            // The time line runs along.
            if self.radios.is_listening() {
                ui.ctx().request_repaint();
            }
            let go = match screen {
                Screen::Live => live::show(ui, &mut self.radios, &self.library, p, flavour, into.as_ref()),
                _ => waterfall::show(ui, &mut self.radios, p, flavour, into.as_ref()),
            };
            if let Some(go) = go {
                self.look_closer(go);
            }
            return;
        }
        if screen.is_opened() && self.docs.get(self.active).is_some_and(Doc::is_live) && self.recordings.is_some() {
            Panel::top("keep").frame(egui::Frame::new().fill(p.tint(p.yellow, 0.16)).inner_margin(Margin::symmetric(16, 7))).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("What the radio heard up to now. It is not saved.");
                    if ui.button("Save as .sub").clicked() {
                        self.save_live(self.active);
                    }
                });
            });
        }
        let (mut go, mut onward, mut from_edit, mut from_remotes, mut from_capture) = (None, None, None, None, None);
        match self.docs.get_mut(self.active) {
            _ if screen == Screen::Remotes => from_remotes = remotes::show(ui, &mut self.library, &mut self.desk, &self.codes, p),
            _ if screen == Screen::Protocols => {
                if let Some(protocols::Go::Remote(key)) = protocols::show(ui, &mut self.shelf, &self.library, p) {
                    self.desk.choose(key, None);
                    self.screen = Screen::Remotes;
                }
            }
            _ if screen == Screen::Settings => settings::show(ui, &mut self.keys, &mut self.news, p),
            Some(doc) => match screen {
                Screen::Capture | Screen::Live | Screen::Waterfall | Screen::Remotes | Screen::Protocols | Screen::Settings => {
                    from_capture = capture::show(ui, doc, &self.library, p, self.recordings.is_some());
                }
                Screen::Analysis => go = analysis::show(ui, doc, p, &mut self.hidden),
                Screen::Reverse => onward = reverse::show(ui, doc, p, flavour, &mut self.picture),
                Screen::Edit => {
                    let with = self.radios.sender();
                    from_edit = edit::show(ui, doc, &mut self.radios.all[with].radio, &mut self.codes, p, self.recordings.is_some());
                }
                Screen::Session => {
                    if session::show(ui, doc, p, flavour) {
                        self.screen = Screen::Capture;
                    }
                }
            },
            None => {
                CentralPanel::default().frame(egui::Frame::new().fill(p.base)).show(ui, |ui| self.welcome(ui, p));
            }
        }
        match from_capture {
            Some(capture::Go::Edit) => self.screen = Screen::Edit,
            Some(capture::Go::Save) => self.keep_press(ui.ctx()),
            Some(capture::Go::Protocol(name)) => self.show_protocol(&name),
            None => {}
        }
        match go {
            Some(analysis::Go::Waveform) => self.screen = Screen::Capture,
            Some(analysis::Go::Reverse) => self.screen = Screen::Reverse,
            Some(analysis::Go::Report) => self.save_report(ui.ctx()),
            None => {}
        }
        match onward {
            Some(reverse::Go::Analysis) => self.screen = Screen::Analysis,
            Some(reverse::Go::Edit) => self.screen = Screen::Edit,
            Some(reverse::Go::Waveform(us)) => {
                if let Some(doc) = self.docs.get_mut(self.active) {
                    doc.show_place(us as f64);
                }
                self.screen = Screen::Capture;
            }
            Some(reverse::Go::Export(text)) => self.save_text("bits.csv", "The bits are in", &text),
            None => {}
        }
        match from_edit {
            Some(edit::Go::Reverse) => self.screen = Screen::Reverse,
            Some(edit::Go::Save(text, name)) => self.save_text(name, "Saved to", &text),
            Some(edit::Go::Recover) => {
                if let Some((protocol, serial, frame)) = self.docs.get(self.active).and_then(|d| {
                    let f = d.rec.press_frame(d.press()?)?;
                    Some((f.protocol.clone(), f.signal.serial, f.clone()))
                }) {
                    self.recover_key(&protocol, serial, Some(frame));
                }
            }
            None => {}
        }
        match from_remotes {
            Some(remotes::Go::Press { id, path, n, edit }) => self.show_press(&id, &path, n, if edit { Screen::Edit } else { Screen::Capture }),
            Some(remotes::Go::Report(i)) => self.save_remote(i),
            Some(remotes::Go::Protocol(name)) => self.show_protocol(&name),
            Some(remotes::Go::Import { folder }) => self.choose_files(ui.ctx(), For::Library { folder }),
            Some(remotes::Go::Make) => self.making = Some(Making::new()),
            Some(remotes::Go::Forget(i)) => {
                let codes = self.library.remotes.get(i).map(|r| r.key()).map_or(Ok(()), |key| self.codes.forget(&key));
                for e in [self.library.forget(i), codes].into_iter().filter_map(Result::err) {
                    self.complain(e);
                }
            }
            None => {}
        }
        if let (Some(mut keeping), Some(into)) = (self.keeping.take(), self.recordings.clone()) {
            match keeping.show(ui.ctx(), p, &into, &mut self.library) {
                None => self.keeping = Some(keeping),
                Some(Ok(Done::Closed)) => {}
                Some(Ok(Done::Saved(path))) => self.told.push(Note { text: format!("Saved to {}", path.display()), bad: false }),
                Some(Err(e)) => self.complain(e),
            }
        }
        if let (Some(mut making), Some(into)) = (self.making.take(), self.recordings.clone()) {
            match making.show(ui.ctx(), p, &into) {
                None => self.making = Some(making),
                Some(create::Done::Closed) => {}
                Some(create::Done::Made { path, name }) => self.made(path, name),
            }
        }
        if let Some((path, order, set)) = self.docs.get_mut(self.active).and_then(|d| Some((d.rec.path.clone(), d.order, d.read_with.take()?))) {
            self.start(path, order, false, Some(set));
        }
        if ui.input(|i| !i.raw.hovered_files.is_empty()) {
            let rect = ui.max_rect();
            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop")));
            painter.rect_filled(rect, 0.0, p.base.gamma_multiply(0.85));
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Drop to open", bold(26.0), p.text);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // The last code that was sent, if that was only just now.
        self.hear_from_radios();
        if let Some(dir) = &self.dir {
            self.radios.keep(&dir.join("heard"), true);
        }
        self.save_notes(true);
        self.save_library(true);
        self.save_settings();
        self.news.finish();
    }
}
