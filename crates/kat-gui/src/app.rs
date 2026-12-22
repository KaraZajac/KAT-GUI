//! The program: which recordings are open, which screen is shown, and opening files.

use crate::doc::{load, Doc, Loaded};
use crate::notes::Mark;
use crate::radio::{How, Radio, State, Tuning};
use crate::receiver::{self, Go, Sight};
use crate::theme::{self, bold, Flavour, Palette};
use crate::{capture, live, session, waterfall};
use eframe::egui::{self, Button, CentralPanel, Context, Margin, Panel, Pos2, RichText, ScrollArea, Sense, Shape, Stroke, Ui};
use kat_core::recording::{IqSettings, Kind, Recording};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Live,
    Waterfall,
    Session,
    Capture,
}

impl Screen {
    /// It shows what the radio hears, not an opened recording.
    fn is_live(self) -> bool {
        matches!(self, Screen::Live | Screen::Waterfall)
    }
}

const SCREENS: [(Screen, &str); 4] = [(Screen::Live, "Live"), (Screen::Waterfall, "Waterfall"), (Screen::Session, "Session"), (Screen::Capture, "Capture")];
/// Designed, not built yet.
const LATER: [&str; 3] = ["Analysis", "Reverse", "Remotes"];

/// What is remembered from one run to the next.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    flavour: Flavour,
    tuning: Tuning,
    /// The radio used last, by name.
    radio: String,
    /// The time the live screens show (s), and the waterfall's colours.
    window: f64,
    brightness: f32,
    contrast: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { flavour: Flavour::default(), tuning: Tuning::default(), radio: String::new(), window: 10.0, brightness: 1.0, contrast: 1.0 }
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
    pub radio: How,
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
    /// Show it as soon as it is there (the first of the files opened together).
    show: bool,
    result: Receiver<Result<Loaded, String>>,
}

pub struct App {
    flavour: Flavour,
    pub screen: Screen,
    pub docs: Vec<Doc>,
    pub active: usize,
    /// Bring the active recording's tab into view.
    reveal: bool,
    /// How many files were opened in this run.
    opened: usize,
    loads: Vec<Load>,
    /// The files a dialog is asking for.
    chosen: Option<Receiver<Vec<PathBuf>>>,
    told: Vec<Note>,
    dir: Option<PathBuf>,
    recordings: Option<PathBuf>,
    /// The settings as they were last written.
    written: Settings,
    pub radio: Radio,
    pub sight: Sight,
}

impl App {
    pub fn new(ctx: &Context, start: Start) -> Self {
        let Start { files, dir, recordings, radio: how } = start;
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
            opened: 0,
            loads: Vec::new(),
            chosen: None,
            told: Vec::new(),
            dir,
            recordings,
            radio: Radio::new(ctx, settings.tuning.clone(), settings.radio.clone(), how),
            sight: Sight::new(settings.window, settings.brightness, settings.contrast),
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
            self.start(path, self.opened, i == 0, None);
            self.opened += 1;
        }
    }

    fn start(&mut self, path: PathBuf, order: usize, show: bool, set: Option<IqSettings>) {
        let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        let (tx, result) = channel();
        let (from, dir) = (path.clone(), self.dir.clone());
        std::thread::spawn(move || drop(tx.send(load(&from, dir.as_deref(), set))));
        self.loads.push(Load { name, path, order, show, result });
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
            self.docs[place] = Doc::new(loaded, order);
            if let Some((view, head, range)) = same {
                let doc = &mut self.docs[place];
                (doc.view, doc.head, doc.range) = (view, head, range);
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

    /// Open what the user chose, and show it.
    fn take(&mut self, files: &[PathBuf]) {
        if self.screen.is_live() && !files.is_empty() {
            self.screen = Screen::Capture;
        }
        self.open(files);
    }

    fn arrivals(&mut self, ctx: &Context) {
        match self.chosen.as_ref().map(Receiver::try_recv) {
            Some(Ok(files)) => {
                self.chosen = None;
                self.take(&files);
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
            let Load { name, order, show, .. } = self.loads.remove(i);
            match result {
                Ok(loaded) => self.arrive(loaded, order, show),
                Err(e) => self.complain(format!("{name} did not open. {e}")),
            }
        }
        if self.loading() {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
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

    pub fn set_flavour(&mut self, ctx: &Context, flavour: Flavour) {
        self.flavour = flavour;
        theme::apply(ctx, flavour);
    }

    /// Write the settings if they have changed.
    fn save_settings(&mut self) {
        let now = Settings {
            flavour: self.flavour,
            tuning: self.radio.tuning.clone(),
            radio: self.radio.wanted.clone(),
            window: self.sight.window,
            brightness: self.sight.brightness,
            contrast: self.sight.contrast,
        };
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

    /// What the radio has to tell, and the recordings it has finished.
    fn hear_from_radio(&mut self) {
        let (trouble, recorded) = {
            let mut s = self.radio.shared();
            (std::mem::take(&mut s.trouble), std::mem::take(&mut s.recorded))
        };
        for t in trouble {
            self.complain(t);
        }
        for path in &recorded {
            self.told.push(Note { text: format!("Recorded to {}", path.display()), bad: false });
        }
        self.open(&recorded);
        self.radio.settle();
    }

    /// Look at what was heard so far as at a recording.
    fn look_closer(&mut self, go: Go) {
        let mut rec = {
            let s = self.radio.shared();
            s.air.live.until(s.air.now_us)
        };
        rec.name = format!("Heard until {}", chrono::Local::now().format("%H:%M"));
        let loaded = |notes| Loaded { rec, id: "live".into(), notes, changed: false };
        // It takes the place of the last look at it.
        let place = match self.docs.iter().position(Doc::is_live) {
            Some(i) => {
                let (order, notes) = (self.docs[i].order, self.docs[i].notes.clone());
                self.docs[i] = Doc::new(loaded(notes), order);
                i
            }
            None => {
                self.docs.push(Doc::new(loaded(Default::default()), self.opened));
                self.opened += 1;
                self.docs.len() - 1
            }
        };
        (self.active, self.reveal) = (place, true);
        self.screen = match go {
            Go::Capture(press) => {
                self.docs[place].go_to(press);
                Screen::Capture
            }
            Go::Session => Screen::Session,
        };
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
                let order = doc.order;
                self.start(path, order, false, None);
            }
            Err(e) => self.complain(format!("{} was not saved. {e}", path.display())),
        }
    }

    /// Ask for files, off the interface's thread so that the window goes on drawing meanwhile.
    fn choose_files(&mut self, ctx: &Context) {
        if self.chosen.is_some() {
            return;
        }
        let dialog = rfd::FileDialog::new()
            .set_title("Open a recording")
            .add_filter("Recordings", &["sub", "cs8", "cu8", "cf32", "C8", "C16", "c8", "c16", "cs16"])
            .add_filter("All files", &["*"]);
        let (tx, rx) = channel();
        self.chosen = Some(rx);
        let ctx = ctx.clone();
        let ask = move || {
            drop(tx.send(dialog.pick_files().unwrap_or_default()));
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
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            logo(ui, p);
            egui::Frame::new().fill(p.crust).corner_radius(10.0).inner_margin(3.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (screen, name) in SCREENS {
                    let fill = if self.screen == screen { p.surface0 } else { p.crust };
                    if ui.add(Button::new(RichText::new(name).font(bold(14.0))).fill(fill).stroke(Stroke::NONE)).clicked() {
                        // With no recording open there is what the radio heard to look at.
                        let (heard, last) = {
                            let s = self.radio.shared();
                            let rec = s.air.live.recording();
                            (!rec.bursts.is_empty(), rec.presses.len().checked_sub(1))
                        };
                        if heard && self.docs.is_empty() && self.screen.is_live() && !screen.is_live() {
                            self.look_closer(last.filter(|_| screen == Screen::Capture).map_or(Go::Session, Go::Capture));
                        }
                        self.screen = screen;
                    }
                }
                for name in LATER {
                    ui.add_enabled(false, Button::new(name).fill(p.crust).stroke(Stroke::NONE)).on_disabled_hover_text("Not built yet");
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let open = if self.screen.is_live() {
                    receiver::start_stop(ui, &mut self.radio, p);
                    ui.button("Open")
                } else {
                    let open = theme::primary(ui, p, "Open");
                    // The radio goes on listening behind the other screens.
                    if self.radio.shared().state == State::On {
                        let stop = Button::new("Stop").stroke(Stroke::new(1.0, p.mauve));
                        if ui.add(stop).on_hover_text("The radio is listening").clicked() {
                            self.radio.toggle();
                        }
                    }
                    open
                };
                if open.clicked() {
                    self.choose_files(ui.ctx());
                }
                let other = self.flavour.other();
                if ui.button(other.name()).on_hover_text(format!("Change the colours to Catppuccin {}", other.name())).clicked() {
                    self.set_flavour(ui.ctx(), other);
                }
                for l in &self.loads {
                    ui.label(RichText::new(format!("Reading {}", short(&l.name))).color(p.subtext));
                    ui.spinner();
                }
                // The rest of the bar is for the open recordings, however many there are.
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ScrollArea::horizontal().id_salt("open").show(ui, |ui| self.tabs(ui, p));
                });
            });
        });
    }

    fn tabs(&mut self, ui: &mut Ui, p: &Palette) {
        ui.horizontal(|ui| {
            let mut close = None;
            for i in 0..self.docs.len() {
                let on = i == self.active && !self.screen.is_live();
                let name = self.docs[i].rec.name.clone();
                egui::Frame::new().fill(if on { p.tint(p.mauve, 0.22) } else { p.base }).corner_radius(8.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let label = Button::new(short(&name)).fill(egui::Color32::TRANSPARENT).stroke(Stroke::NONE);
                    let tab = ui.add(label).on_hover_text(&name);
                    if tab.clicked() {
                        self.active = i;
                        if self.screen.is_live() {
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
            ui.label(RichText::new("A Flipper .sub file, or an IQ recording (.cs8, .cu8, .cf32, .C8, .C16)").color(p.subtext));
            ui.add_space(14.0);
            if theme::primary(ui, p, "Choose a file").clicked() {
                self.choose_files(ui.ctx());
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
        self.hear_from_radio();
        if !ctx.input(|i| i.pointer.any_down()) {
            self.save_settings();
        }
        if self.docs.iter().any(|d| d.unsaved()) {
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
        let (screen, flavour) = (self.screen, self.flavour);
        if screen.is_live() {
            let into = self.recordings.clone();
            if self.radio.shared().found.is_none() {
                self.radio.find();
            }
            if ui.input(|i| i.key_pressed(egui::Key::Space)) && ui.memory(|m| m.focused().is_none()) {
                self.radio.toggle();
            }
            // The time line runs along.
            if self.radio.shared().state == State::On {
                ui.ctx().request_repaint();
            }
            let go = match screen {
                Screen::Live => live::show(ui, &mut self.radio, &mut self.sight, p, flavour, into.as_ref()),
                _ => waterfall::show(ui, &mut self.radio, &mut self.sight, p, flavour, into.as_ref()),
            };
            if let Some(go) = go {
                self.look_closer(go);
            }
            return;
        }
        if self.docs.get(self.active).is_some_and(Doc::is_live) && self.recordings.is_some() {
            Panel::top("keep").frame(egui::Frame::new().fill(p.tint(p.yellow, 0.16)).inner_margin(Margin::symmetric(16, 7))).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("What the radio heard up to now. It is not saved.");
                    if ui.button("Save as .sub").clicked() {
                        self.save_live(self.active);
                    }
                });
            });
        }
        match self.docs.get_mut(self.active) {
            Some(doc) => match screen {
                Screen::Capture | Screen::Live | Screen::Waterfall => capture::show(ui, doc, p),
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
        self.save_notes(true);
        self.save_settings();
    }
}
