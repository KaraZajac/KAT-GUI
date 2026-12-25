//! The radios KAT-GUI listens with: one, or several at once, each tuned on its own and with a time line of its own.

use crate::doc::Work;
use crate::guide::Guide;
use crate::library::{remotes_in, Remote};
use crate::radio::{Choice, How, Radio, State, Tuning};
use crate::receiver::Sight;
use eframe::egui::Context;
use kat_core::recording::Recording;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// So many at once are enough for every remote there is, and as many as fit on a screen.
pub const MOST: usize = 4;

/// What is heard is written down this often, so that it is not lost with the program.
const KEEP_EVERY: Duration = Duration::from_secs(20);

/// The remotes in what a radio hears.
#[derive(Default)]
struct Heard {
    /// The time of listening they are from, and how many frames had been read by then.
    of: (String, usize),
    work: Option<Work<Arc<Vec<Remote>>>>,
    remotes: Option<(String, Arc<Vec<Remote>>)>,
}

/// A radio, and how what it hears is looked at.
pub struct Unit {
    /// What tells it from the others of this run, also when some are taken away.
    pub number: usize,
    pub radio: Radio,
    pub sight: Sight,
    /// A key being recorded button by button.
    pub guide: Option<Guide>,
    heard: Heard,
    /// What of it has been written down: its time of listening and so many bursts, when, and where.
    kept: (String, usize),
    kept_at: Instant,
    kept_in: Option<PathBuf>,
}

impl Unit {
    /// Its radio in a word, or what is played.
    pub fn name(&self) -> String {
        match self.radio.choice() {
            Some(Choice::Radio(r)) => r.kind.label().to_string(),
            Some(c) => c.name(),
            None => "No radio".into(),
        }
    }

    pub fn state(&self) -> State {
        self.radio.shared().state
    }

    /// The remotes in what it has heard, worked out again whenever it has heard more.
    pub fn remotes(&mut self, ctx: &Context) -> Option<(String, Arc<Vec<Remote>>)> {
        let h = &mut self.heard;
        if let Some(remotes) = h.work.as_mut().and_then(|w| w.get(ctx)).cloned() {
            (h.work, h.remotes) = (None, Some((h.of.0.clone(), remotes)));
        }
        let s = self.radio.shared();
        let now = (s.air.id.clone(), s.air.live.recording().frames.len());
        if h.work.is_none() && h.of != now {
            let mut rec = s.air.live.until(s.air.now_us);
            rec.name = format!("Heard live on {}", s.air.since.format("%-d %b %Y"));
            let id = now.0.clone();
            h.work = Some(Work::start(move || Arc::new(remotes_in(&rec, &id, &kat_core::parts::parts(&rec)))));
            h.of = now;
        }
        h.remotes.clone().filter(|(id, _)| *id == s.air.id)
    }

    /// Write what was heard to a file in `dir` when there is more of it than the last time; `now`: and wait for it.
    fn keep(&mut self, dir: &Path, now: bool) {
        if !now && self.kept_at.elapsed() < KEEP_EVERY {
            return;
        }
        let (rec, name) = {
            let s = self.radio.shared();
            let rec = s.air.live.recording();
            let state = (s.air.id.clone(), rec.bursts.len());
            // (Hours of it are written less often: all of it is, each time.)
            let soon = !now && self.kept_at.elapsed() < Duration::from_millis(rec.pulses.len() as u64 / 50);
            if state.1 == 0 || state == self.kept || soon {
                return;
            }
            let name = format!("{}-{}.sub", s.air.since.format("%Y%m%d-%H%M%S"), self.number);
            self.kept = state;
            (s.air.live.until(s.air.now_us), name)
        };
        self.kept_at = Instant::now();
        let path = dir.join(name);
        self.kept_in = Some(path.clone());
        let write = move || drop(write(&rec, &path));
        if now { write() } else { drop(std::thread::spawn(write)) }
    }

    /// Begin anew. What was heard up to now and is saved nowhere goes to a file in `dir` first, which is then the caller's.
    pub fn begin_anew(&mut self, dir: Option<&Path>) -> Option<PathBuf> {
        let (rec, now, since) = {
            let s = self.radio.shared();
            (s.air.live.until(s.air.now_us), (s.air.id.clone(), s.air.live.recording().bursts.len()), s.air.since)
        };
        let is_saved = self.kept_in.is_none() && self.kept == now;
        let aside = dir.filter(|_| now.1 > 0 && !is_saved).map(|d| d.join(format!("{}-{}-cleared.sub", since.format("%Y%m%d-%H%M%S"), self.number)));
        let aside = aside.filter(|path| write(&rec, path).is_ok() && path.exists());
        self.radio.clear();
        self.sight.forget();
        self.is_done_with();
        aside
    }

    /// What it has heard up to now is saved elsewhere, or not wanted.
    pub fn is_done_with(&mut self) {
        if let Some(path) = self.kept_in.take() {
            let _ = std::fs::remove_file(path);
        }
        let s = self.radio.shared();
        self.kept = (s.air.id.clone(), s.air.live.recording().bursts.len());
    }
}

/// In one step, so that a crash leaves the old file or the new. Nothing is written when all it heard was noise.
fn write(rec: &Recording, path: &Path) -> Result<(), String> {
    if rec.presses.is_empty() && kat_core::parts::parts(rec).is_empty() {
        return Ok(());
    }
    let part = path.with_extension("part");
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
    rec.save_sub(&part)?;
    std::fs::rename(&part, path).map_err(|e| e.to_string())
}

/// What radios heard in an earlier run and nobody has saved, the oldest first.
pub fn left_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(files) = std::fs::read_dir(dir) else { return Vec::new() };
    let (mut all, broken): (Vec<PathBuf>, Vec<PathBuf>) = files.flatten().map(|f| f.path()).partition(|p| p.extension().is_some_and(|e| e == "sub"));
    // One that was being written when the program ended.
    for p in broken.iter().filter(|p| p.extension().is_some_and(|e| e == "part")) {
        let _ = std::fs::remove_file(p);
    }
    all.sort();
    all
}

/// A radio as it is remembered from one run to the next.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub radio: String,
    pub tuning: Tuning,
}

/// All of them; there is always one.
pub struct Radios {
    pub all: Vec<Unit>,
    /// The one the screens and the panel beside them are about.
    front: usize,
    ctx: Context,
    how: How,
    /// How many there have been in this run.
    count: usize,
    /// The ones remembered from the last run are taken away again if they are not plugged in.
    unsure: bool,
    /// The car the radios were last set for, as Cars named it.
    pub car: String,
}

impl Radios {
    /// `look`: the time the live screens show, and the waterfall's brightness and contrast.
    pub fn new(ctx: &Context, saved: Vec<Saved>, look: (f64, f32, f32), how: How) -> Self {
        let mut all = Self { all: Vec::new(), front: 0, ctx: ctx.clone(), unsure: saved.len() > 1, how, count: 0, car: String::new() };
        // What is to be played has a radio for each.
        let saved = if all.how.play.is_empty() { saved } else { vec![saved.first().cloned().unwrap_or_default(); all.how.play.len()] };
        for s in saved.into_iter().take(MOST) {
            all.push(s, look);
        }
        if all.all.is_empty() {
            all.push(Saved::default(), look);
        }
        all
    }

    fn push(&mut self, saved: Saved, (window, brightness, contrast): (f64, f32, f32)) {
        let play = self.how.play.get(self.all.len()).cloned();
        let how = How { play: play.into_iter().collect(), ..self.how.clone() };
        self.count += 1;
        self.all.push(Unit { number: self.count, radio: Radio::new(&self.ctx, saved.tuning, saved.radio, how), sight: Sight::new(window, brightness, contrast), guide: None, heard: Heard::default(), kept: Default::default(), kept_at: Instant::now(), kept_in: None });
    }

    pub fn front(&self) -> &Unit {
        &self.all[self.front]
    }

    pub fn front_mut(&mut self) -> &mut Unit {
        &mut self.all[self.front]
    }

    pub fn is_front(&self, i: usize) -> bool {
        self.front == i
    }

    pub fn show(&mut self, i: usize) {
        self.front = i.min(self.all.len() - 1);
    }

    pub fn several(&self) -> bool {
        self.all.len() > 1
    }

    pub fn is_listening(&self) -> bool {
        self.all.iter().any(|u| u.state() == State::On)
    }

    /// The one that heard this, by its time of listening.
    pub fn of(&self, id: &str) -> Option<usize> {
        self.all.iter().position(|u| u.radio.shared().air.id == id)
    }

    /// The radios the others are set to, which `i` cannot have as well.
    pub fn taken(&self, i: usize) -> Vec<String> {
        let others = self.all.iter().enumerate().filter(|(k, _)| *k != i);
        others.filter_map(|(_, u)| u.radio.choice()).filter(|c| matches!(c, Choice::Radio(_))).map(|c| c.name()).collect()
    }

    /// Listen with one more, beside the others: one that is plugged in and nobody has.
    pub fn add(&mut self) {
        if self.all.len() >= MOST {
            return;
        }
        let like = self.front();
        let (look, tuning) = ((like.sight.window, like.sight.brightness, like.sight.contrast), like.radio.tuning.clone());
        let found = like.radio.shared().found.clone();
        self.push(Saved { radio: String::new(), tuning }, look);
        let i = self.all.len() - 1;
        let taken = self.taken(i);
        let radio = &mut self.all[i].radio;
        radio.shared().found = found.clone();
        // Its own look round follows: there may be another one by now.
        radio.avoid = taken;
        radio.take_free();
        radio.find();
        self.front = i;
    }

    /// Write down what they have heard.
    pub fn keep(&mut self, dir: &Path, now: bool) {
        self.all.iter_mut().for_each(|u| u.keep(dir, now));
    }

    /// Stop one and take it away. The last one stays.
    pub fn remove(&mut self, i: usize) {
        if self.several() && i < self.all.len() {
            self.all.remove(i).is_done_with();
            if self.front > i || self.front >= self.all.len() {
                self.front -= 1;
            }
        }
    }

    /// Start or stop the one in front, or all: those that listen are stopped, and if none does all are started.
    pub fn toggle(&mut self, all: bool) {
        if !all {
            self.start(self.front);
            return;
        }
        let on = self.is_listening();
        for i in 0..self.all.len() {
            if (self.all[i].state() == State::On) == on {
                self.start(i);
            }
        }
    }

    /// Start one or stop it. Two cannot have the same radio.
    fn start(&mut self, i: usize) {
        let taken = self.taken(i);
        if self.all[i].state() == State::Off && self.all[i].radio.choice().is_some_and(|c| taken.contains(&c.name())) {
            self.all[i].radio.shared().trouble.push("it is in use here already. Choose another one, or plug one in and look again.".into());
            return;
        }
        self.all[i].radio.toggle();
    }

    /// The one to send with: the one in front if it can, else the first that can.
    pub fn sender(&self) -> usize {
        let can = |u: &Unit| u.radio.choice().and_then(|c| c.kind()).is_some_and(|k| k.can_transmit());
        if can(self.front()) { self.front } else { self.all.iter().position(can).unwrap_or(self.front) }
    }

    /// Look for radios where that has not been done yet, and see to what was found.
    pub fn settle(&mut self) {
        for i in 0..self.all.len() {
            let taken = self.taken(i);
            self.all[i].radio.avoid = taken;
            self.all[i].radio.settle();
        }
        if self.unsure && self.all.iter().all(|u| u.radio.shared().found.is_some() && !u.radio.shared().looking) {
            self.unsure = false;
            for i in (1..self.all.len()).rev() {
                let there = self.all[i].radio.choice().is_some_and(|c| c.name() == self.all[i].radio.wanted);
                if !there && self.all[i].state() == State::Off {
                    self.remove(i);
                }
            }
        }
    }

    pub fn find(&self) {
        for u in &self.all {
            if u.radio.shared().found.is_none() {
                u.radio.find();
            }
        }
    }

    /// How they are to be remembered.
    pub fn saved(&self) -> Vec<Saved> {
        self.all.iter().map(|u| Saved { radio: u.radio.wanted.clone(), tuning: u.radio.tuning.clone() }).collect()
    }
}
