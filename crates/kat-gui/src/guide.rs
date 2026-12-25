//! Record a key, button by button. KAT-GUI asks for one button at a time and takes the presses it hears for it; one that came
//! in damaged is asked for again. At the end what was heard is saved as one recording, named after the car, the key and its
//! buttons as the library names its files, and each press in it is named after the button it was asked for.

use crate::naming::USUAL;
use crate::radio::{Air, Choice, Radio, State};
use crate::receiver::heard_on;
use crate::theme::{body, bold, of_button, primary, warning, Palette};
use eframe::egui::{self, Button, DragValue, RichText, Sense, Stroke, TextEdit, Ui};
use kat_core::parts::Part;
use kat_core::radio::LevelDuration;
use kat_core::recording::Recording;
use std::path::{Path, PathBuf};

/// A press is done when nothing more of it came for so long (µs): kat-core takes copies up to 0.7 s apart into one press.
pub const DONE_US: u64 = 700_000;
/// What the key sends this long (µs) after its last press is still taken along: what it sends when the button is let go.
const AFTER_US: u64 = 1_500_000;
/// A part of the saved recording is a press that was heard live when the two begin this near each other (µs).
const NEAR_US: u64 = 400_000;
/// What follows a press for this long (µs) is still its button's: its copies, and what is sent when it is let go.
const FOLLOWS_US: u64 = 1_500_000;
/// After this long (µs) without a sound the user is told so.
const QUIET_US: u64 = 10_000_000;

/// What is to be recorded.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// Year, make and model, as the user writes them.
    pub car: String,
    /// Which of the car's keys it is.
    pub key: u32,
    /// The buttons, in the order they are asked for.
    pub buttons: Vec<String>,
    /// How often each is pressed.
    pub presses: usize,
    /// The raw samples are recorded too.
    pub samples: bool,
}

impl Plan {
    pub fn new(car: &str) -> Self {
        Self { car: car.to_string(), key: 1, buttons: USUAL[..3].iter().map(|b| b.to_string()).collect(), presses: 3, samples: false }
    }
}

/// A remote, as KAT reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub protocol: String,
    pub number: Option<u32>,
}

/// Something heard: a press of a remote KAT reads, or a signal no decoder reads.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    pub start_us: u64,
    pub end_us: u64,
    /// None: nothing reads it.
    pub remote: Option<Remote>,
    /// Its check failed, or its copies were read otherwise.
    pub damaged: bool,
}

/// What was heard from `since` on (µs on the time line) and is done by `now`, in the order it was sent. What a remote sends
/// by itself when a button is let go is no press.
pub fn heard(rec: &Recording, since: u64, now: u64) -> Vec<Heard> {
    let mut out = Vec::new();
    // (What came before is not looked at: hours of it can have been heard.)
    let first = rec.presses.partition_point(|p| p.start_us < since);
    for (i, press) in rec.presses.iter().enumerate().skip(first) {
        if press.end_us + DONE_US > now {
            continue;
        }
        let Some(f) = rec.press_frame(i).filter(|f| !f.is_release()) else { continue };
        let alike = if f.check.is_none() { rec.copies_alike(i) } else { None };
        let damaged = f.check == Some(false) || alike.is_some_and(|(same, of)| same < of);
        out.push(Heard { start_us: press.start_us, end_us: press.end_us, remote: Some(Remote { protocol: f.protocol.clone(), number: f.signal.serial }), damaged });
    }
    // What nothing reads, apart from the presses: bursts that follow each other closely are one signal.
    // (Presses are in the order they began; one that began a minute before cannot be near.)
    let presses = &rec.presses[rec.presses.partition_point(|p| p.start_us + 60_000_000 < since)..];
    let near_a_press = |start: u64, end: u64| presses.iter().any(|p| start < p.end_us + DONE_US && end + DONE_US > p.start_us);
    let bursts = &rec.bursts[rec.bursts.partition_point(|b| b.start_us < since)..];
    let mut signals: Vec<(u64, u64)> = Vec::new();
    for b in bursts.iter().filter(|b| b.frame.is_none() && !near_a_press(b.start_us, b.end_us)) {
        match signals.last_mut() {
            Some(last) if b.start_us < last.1 + DONE_US => last.1 = last.1.max(b.end_us),
            _ => signals.push((b.start_us, b.end_us)),
        }
    }
    let done = signals.into_iter().filter(|s| s.1 + DONE_US <= now);
    out.extend(done.map(|(start_us, end_us)| Heard { start_us, end_us, remote: None, damaged: false }));
    out.sort_by_key(|h| h.start_us);
    out
}

/// One button: the presses taken for it, and those that came in damaged.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Step {
    pub button: String,
    pub taken: Vec<Heard>,
    pub damaged: Vec<Heard>,
}

impl Step {
    fn count(&self) -> usize {
        self.taken.len() + self.damaged.len()
    }
}

/// What was heard, button by button.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tally {
    /// The key: what was heard first. Some(None): a key no decoder reads.
    pub key: Option<Option<Remote>>,
    pub steps: Vec<Step>,
    /// The button that is asked for; as many as there are steps when all have been pressed.
    pub at: usize,
    /// Presses of other remotes: they do not count.
    pub others: usize,
}

impl Tally {
    pub fn is_done(&self) -> bool {
        self.at >= self.steps.len()
    }

    /// The press heard last of those that count.
    fn last(&self) -> Option<&Heard> {
        self.steps.iter().flat_map(|s| s.taken.iter().chain(&s.damaged)).max_by_key(|h| h.start_us)
    }
}

/// Each press in turn to the button that is asked for: as many as were planned of each that came in whole. `ignored`: presses
/// the user said do not count, by where they begin; `skips`: when buttons were skipped (µs on the time line).
pub fn tally(plan: &Plan, heard: &[Heard], ignored: &[u64], skips: &[u64]) -> Tally {
    let mut t = Tally { steps: plan.buttons.iter().map(|b| Step { button: b.clone(), ..Step::default() }).collect(), ..Tally::default() };
    let mut skips = skips.iter().copied().peekable();
    for h in heard {
        while t.at < t.steps.len() && skips.next_if(|&s| s <= h.start_us).is_some() {
            t.at += 1;
        }
        if t.is_done() {
            break;
        }
        if ignored.contains(&h.start_us) {
            continue;
        }
        if *t.key.get_or_insert_with(|| h.remote.clone()) != h.remote {
            t.others += 1;
            continue;
        }
        let step = &mut t.steps[t.at];
        if h.damaged { step.damaged.push(h.clone()) } else { step.taken.push(h.clone()) }
        if step.taken.len() >= plan.presses {
            t.at += 1;
        }
    }
    for _ in skips {
        t.at = (t.at + 1).min(t.steps.len());
    }
    t
}

/// Lower case, `_` between words, nothing but letters, digits and `-`.
fn slug(text: &str) -> String {
    let words: String = text.to_lowercase().chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
    words.split('_').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("_")
}

/// The name of the recording, without its ending, as the library names its files: the car, the key, and each button with how
/// often it is in the recording: `2016_subaru_brz_key1_l3_u3_t3`.
pub fn name(plan: &Plan, t: &Tally) -> String {
    let short = |button: &str| match button {
        "Lock" => "l".to_string(),
        "Unlock" => "u".to_string(),
        "Trunk" => "t".to_string(),
        "Panic" => "p".to_string(),
        "Remote start" => "rs".to_string(),
        other => slug(other),
    };
    let car = slug(&plan.car);
    let mut words: Vec<String> = Some(car).filter(|c| !c.is_empty()).into_iter().collect();
    words.push(format!("key{}", plan.key));
    words.extend(t.steps.iter().filter(|s| s.count() > 0).map(|s| format!("{}{}", short(&s.button), s.count())));
    words.join("_")
}

/// What is written in its notes: the car and the key, and what was pressed.
pub fn note(plan: &Plan, t: &Tally) -> String {
    let what: Vec<String> = t.steps.iter().filter(|s| s.count() > 0).map(|s| format!("{} {}", s.button, times(s.count()))).collect();
    let car = plan.car.trim();
    let key = if car.is_empty() { format!("Key {}", plan.key) } else { format!("{car}, key {}", plan.key) };
    let damaged: usize = t.steps.iter().map(|s| s.damaged.len()).sum();
    let again = match damaged {
        0 => String::new(),
        1 => " One press came in damaged and was made again.".to_string(),
        n => format!(" {n} presses came in damaged and were made again."),
    };
    format!("{key}, recorded button by button: {}.{again}", list(&what))
}

fn times(n: usize) -> String {
    match n {
        1 => "once".into(),
        2 => "twice".into(),
        n => format!("{n} times"),
    }
}

/// "a, b and c".
fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Which button each part of the saved recording is, by its place among `parts`: the button of the press heard live there, or
/// of the one shortly before it (its copies, and what the key sends when the button is let go). Other remotes' presses, and
/// those the user said do not count, are left alone. `from_us`: where the recording begins on the time line.
pub fn names(t: &Tally, ignored: &[u64], heard: &[Heard], rec: &Recording, parts: &[Part], from_us: u64) -> Vec<(usize, String)> {
    let counted = t.steps.iter().flat_map(|s| s.taken.iter().chain(&s.damaged).map(move |h| (h.start_us, h.end_us, Some(s.button.as_str()))));
    let left_out = heard.iter().filter(|h| ignored.contains(&h.start_us)).map(|h| (h.start_us, h.end_us, None));
    let mut marks: Vec<(u64, u64, Option<&str>)> = counted.chain(left_out).collect();
    marks.sort_by_key(|m| m.0);
    let key = t.key.clone();
    let of_the_key = |part: &Part| match (&key, part.press.and_then(|i| rec.press_frame(i))) {
        (Some(Some(k)), Some(f)) => f.protocol == k.protocol && f.signal.serial == k.number,
        // A key nothing reads: what a decoder reads is another remote.
        (Some(None), Some(_)) => false,
        _ => true,
    };
    let mut out = Vec::new();
    for (i, part) in parts.iter().enumerate().filter(|(_, part)| of_the_key(part)) {
        let at = part.start_us + from_us;
        let Some(mark) = marks.iter().rev().find(|m| m.0 <= at + NEAR_US) else { continue };
        if let (Some(button), true) = (mark.2, at <= mark.1 + FOLLOWS_US) {
            out.push((i, button.to_string()));
        }
    }
    out
}

/// What was heard from `from` to `to` (µs on the time line), as a recording that begins at `from`: its pulses, and the bursts
/// among them. It is only to be saved ([`Recording::save_sub`]): its frames and presses are not worked out again.
fn cut(rec: &Recording, from: u64, to: u64) -> Recording {
    let mut out = rec.clone();
    let to = to.min(rec.length_us());
    (out.pulses, out.starts, out.presses, out.frames) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    if let (Some(first), Some(last)) = (rec.pulse_at(from), rec.pulse_at(to.saturating_sub(1))) {
        let mut at = 0;
        for i in first..=last {
            let (start, end) = (rec.starts[i].max(from), rec.starts[i + 1].min(to));
            if end > start {
                out.pulses.push(LevelDuration::new(rec.pulses[i].level, (end - start) as u32));
                out.starts.push(at);
                at += end - start;
            }
        }
        out.starts.push(at);
    }
    // (Of the bursts only the kind of carrier and its frequency are read; that a frame was read in one, not which.)
    out.bursts.retain(|b| b.start_us >= from && b.end_us <= to);
    out
}

/// Save it in one step, so that a crash leaves no half a file.
fn write(rec: &Recording, path: &Path) -> Result<(), String> {
    let part = path.with_extension("part");
    rec.save_sub(&part)?;
    std::fs::rename(&part, path).map_err(|e| format!("It could not be written: {e}"))
}

/// A name the raw samples get when they are given that of the recording, `stem`: what their own name says of how they were
/// taken, which is how they are read again (`kat_433670000Hz_2000000sps_rx433920000Hz_20261224-213000.cs8`).
pub fn samples_name(recorded: &Path, stem: &str) -> Option<PathBuf> {
    let file = recorded.file_name()?.to_str()?;
    let (body, ending) = file.rsplit_once('.')?;
    let how = body.strip_prefix("kat_")?.rsplit_once('_')?.0;
    Some(kat_core::export::unique_path(&recorded.with_file_name(format!("{stem}_{how}.{ending}"))))
}

/// Where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// What is to be recorded.
    Plan,
    /// The radio hops: one press tells where the key sends.
    Find,
    /// One button after the other.
    Ask,
    /// It was saved, or there was nothing to save.
    Done,
}

/// A recording that was saved, for the program to open and to name the presses in.
#[derive(Debug, Clone)]
pub struct Saved {
    pub path: PathBuf,
    /// Where it begins on the time line (µs).
    pub from_us: u64,
    pub tally: Tally,
    pub heard: Vec<Heard>,
    pub ignored: Vec<u64>,
    /// What is written in its notes.
    pub note: String,
    /// Its presses have been named.
    pub named: bool,
}

/// What a radio does while a key is recorded button by button.
pub struct Guide {
    pub plan: Plan,
    stage: Stage,
    /// From here on the time line (µs) what is heard can be the key.
    since_us: u64,
    ignored: Vec<u64>,
    skips: Vec<u64>,
    /// The raw samples were asked for; and the file they go into, once it is known.
    samples_asked: bool,
    samples: Option<PathBuf>,
    /// When the last button was done, on the time line.
    done_at: Option<u64>,
    pub saved: Option<Saved>,
    /// The raw samples, once they are there, get the recording's name: their file, and that name.
    rename: Option<(PathBuf, String)>,
    /// Where the raw samples are now.
    pub samples_at: Option<PathBuf>,
    /// Why nothing was saved.
    trouble: Option<String>,
}

/// What the program is to do.
pub enum Go {
    /// Close the guide.
    Close,
    /// Begin again, for the next key of the car.
    Again(Plan),
}

impl Guide {
    pub fn new(plan: Plan) -> Self {
        Self { plan, stage: Stage::Plan, since_us: 0, ignored: Vec::new(), skips: Vec::new(), samples_asked: false, samples: None, done_at: None, saved: None, rename: None, samples_at: None, trouble: None }
    }

    /// It records: the frequency stays as it is.
    pub fn is_recording(&self) -> bool {
        matches!(self.stage, Stage::Find | Stage::Ask)
    }

    /// Everything as it was asked for, in a few words, for the summary.
    fn tally(&self, air: &Air) -> (Vec<Heard>, Tally) {
        let heard = heard(air.live.recording(), self.since_us, air.now_us);
        let t = tally(&self.plan, &heard, &self.ignored, &self.skips);
        (heard, t)
    }

    /// The file the radio recorded is these raw samples: their new name, which they are to be given.
    pub fn samples_named(&mut self, recorded: &Path) -> Option<PathBuf> {
        let (of, stem) = self.rename.as_ref()?;
        let same = |a: &Path, b: &Path| std::fs::canonicalize(a).ok().zip(std::fs::canonicalize(b).ok()).is_some_and(|(a, b)| a == b) || a == b;
        if !same(of, recorded) {
            return None;
        }
        let new = samples_name(recorded, stem)?;
        self.rename = None;
        self.samples_at = Some(new.clone());
        Some(new)
    }

    /// The panel. `into`: where recordings go.
    pub fn show(&mut self, ui: &mut Ui, radio: &mut Radio, p: &Palette, into: Option<&PathBuf>) -> Option<Go> {
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(RichText::new("Record a key").font(bold(16.0)));
        match self.stage {
            Stage::Plan => self.plan_it(ui, radio, p, into),
            Stage::Find => {
                self.find(ui, radio, p);
                None
            }
            Stage::Ask => {
                self.ask(ui, radio, p, into);
                None
            }
            Stage::Done => self.done(ui, p),
        }
    }

    /// What is to be recorded: in a window of its own, which has room in a small one too. The panel says where it is.
    fn plan_it(&mut self, ui: &mut Ui, radio: &mut Radio, p: &Palette, into: Option<&PathBuf>) -> Option<Go> {
        ui.add(egui::Label::new(RichText::new("Say what is to be recorded, in the window.").color(p.subtext)).wrap());
        let frame = egui::Frame::new().fill(p.mantle).corner_radius(14.0).inner_margin(egui::Margin::same(22)).stroke(Stroke::new(1.0, p.surface1));
        let mut go = None;
        let window = egui::Modal::new(egui::Id::unique("record-a-key")).frame(frame).show(ui.ctx(), |ui| {
            ui.set_width(460.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.label(RichText::new("Record a key, button by button").font(bold(22.0)));
            go = self.form(ui, radio, p, into);
        });
        if window.should_close() && go.is_none() && self.stage == Stage::Plan {
            go = Some(Go::Close);
        }
        go
    }

    fn form(&mut self, ui: &mut Ui, radio: &mut Radio, p: &Palette, into: Option<&PathBuf>) -> Option<Go> {
        let quiet = |ui: &mut Ui, text: &str| ui.add(egui::Label::new(RichText::new(text).color(p.subtext)).wrap());
        quiet(ui, "KAT-GUI asks for one button at a time and names each press after it. A press that came in damaged is asked for again. At the end it saves one recording, named after the car and the buttons.");
        let plan = &mut self.plan;
        let label = ui.label("Car");
        ui.add(TextEdit::singleline(&mut plan.car).hint_text("For example: 2016 Subaru BRZ").desired_width(f32::INFINITY)).labelled_by(label.id);
        ui.horizontal_wrapped(|ui| {
            let label = ui.label("Which of its keys");
            ui.add(DragValue::new(&mut plan.key).range(1..=9).prefix("Key ")).labelled_by(label.id).on_hover_text("Its keys have numbers of their own. Each is recorded by itself");
            ui.add_space(10.0);
            let label = ui.label("Presses of each");
            ui.add(DragValue::new(&mut plan.presses).range(1..=20)).labelled_by(label.id);
        });
        ui.label("Buttons, in this order");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            for (k, name) in USUAL.iter().enumerate() {
                let on = plan.buttons.iter().any(|b| b == name);
                let color = of_button(p, name, k);
                let button = Button::new(RichText::new(*name).font(body(13.0))).fill(if on { p.tint(color, 0.4) } else { p.base }).stroke(Stroke::new(1.0, if on { color } else { p.surface1 }));
                if ui.add(button).accessible_name(format!("Button {name}")).clicked() {
                    if on {
                        plan.buttons.retain(|b| b != name);
                    } else {
                        plan.buttons.push(name.to_string());
                        // In the order they stand here.
                        plan.buttons.sort_by_key(|b| USUAL.iter().position(|u| u == b));
                    }
                }
            }
        });
        // (One at a time: the choice takes the same lock.)
        let gives = radio.shared().samples;
        let real = matches!(radio.choice(), Some(Choice::Radio(_)));
        if gives && real {
            ui.checkbox(&mut plan.samples, "Also keep the raw samples (IQ)").on_hover_text("A file of hundreds of MB beside the recording, with all there was on the frequency: to read again in other ways later");
        } else {
            plan.samples = false;
        }
        let recording = radio.shared().recording.is_some();
        let why_not = if plan.buttons.is_empty() {
            Some("Choose a button first")
        } else if radio.choice().is_none() {
            Some("There is no radio to listen with")
        } else if recording {
            Some("Stop the recording first")
        } else if into.is_none() {
            Some("There is no folder for recordings")
        } else {
            None
        };
        let mut go = None;
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let start = ui.add_enabled_ui(why_not.is_none(), |ui| primary(ui, p, "Start")).inner.on_disabled_hover_text(why_not.unwrap_or_default());
                if start.clicked() {
                    self.begin(radio);
                }
                if ui.button("Cancel").clicked() {
                    go = Some(Go::Close);
                }
            });
        });
        go
    }

    /// The radio listens, and from now on what is heard can be the key.
    fn begin(&mut self, radio: &mut Radio) {
        if radio.shared().state == State::Off {
            radio.toggle();
        }
        self.since_us = radio.shared().air.now_us;
        self.stage = if radio.hops() { Stage::Find } else { Stage::Ask };
    }

    fn find(&mut self, ui: &mut Ui, radio: &mut Radio, p: &Palette) {
        let first = {
            let s = radio.shared();
            heard(s.air.live.recording(), self.since_us, s.air.now_us).first().map(|h| (h.start_us, heard_on(&s.air, h.start_us, h.end_us), s.air.now_us))
        };
        ui.label(RichText::new("Press any button of the key once").font(bold(20.0)));
        ui.add(egui::Label::new(RichText::new("The radio goes over several frequencies. One press tells where the key sends, and the radio stays there.").color(p.subtext)).wrap());
        match first {
            // The radio stays where it was heard; what it hears from now on counts.
            Some((_, Some(hz), now)) => {
                (radio.tuning.frequency, radio.tuning.hop) = (hz, false);
                (self.since_us, self.stage) = (now, Stage::Ask);
            }
            // It no longer hops: that press counts.
            Some((start, None, _)) if !radio.hops() => (self.since_us, self.stage) = (start, Stage::Ask),
            _ => {}
        }
        if ui.button("Cancel").clicked() {
            self.stage = Stage::Done;
            self.trouble = Some("Nothing was recorded.".into());
        }
    }

    fn ask(&mut self, ui: &mut Ui, radio: &mut Radio, p: &Palette, into: Option<&PathBuf>) {
        // The raw samples, once the radio stays on one frequency.
        if self.plan.samples && !self.samples_asked && !radio.hops() && radio.shared().state == State::On {
            if let Some(into) = into {
                radio.record(into.clone());
                self.samples_asked = true;
            }
        }
        if self.samples_asked && self.samples.is_none() {
            self.samples = radio.shared().recording.as_ref().map(|r| r.path.clone());
        }
        // What was heard was cleared: the time line begins again, and so does the key.
        if radio.shared().air.now_us < self.since_us {
            (self.since_us, self.ignored, self.skips) = (0, Vec::new(), Vec::new());
        }
        let (now, (heard, t)) = {
            let s = radio.shared();
            (s.air.now_us, self.tally(&s.air))
        };
        if t.is_done() {
            let at = *self.done_at.get_or_insert(now);
            if now >= at + AFTER_US {
                self.finish(radio, into);
                return;
            }
            ui.label(RichText::new("That was all").font(bold(20.0)));
            ui.label(RichText::new("Saving it in a moment.").color(p.subtext));
        } else {
            self.done_at = None;
            self.prompt(ui, p, &t);
        }
        // What can be done comes right under what is asked for: a small window has room for little more.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            let last = t.last().map(|h| h.start_us);
            if ui.add_enabled(last.is_some(), Button::new("The last one does not count")).on_hover_text("Leave out the last press: a wrong button, or another remote").clicked() {
                self.ignored.extend(last);
            }
            if let Some(step) = t.steps.get(t.at) {
                if ui.button(format!("Skip {}", step.button)).on_hover_text("The key has no such button, or it is enough").clicked() {
                    self.skips.push(now);
                }
            }
            if primary(ui, p, "Stop and save").clicked() {
                self.finish(radio, into);
            }
        });
        self.about_the_key(ui, p, &t, &heard, now);
        self.so_far(ui, p, &t);
    }

    /// What to press now, and how it went with the last press.
    fn prompt(&self, ui: &mut Ui, p: &Palette, t: &Tally) {
        let step = &t.steps[t.at];
        let color = of_button(p, &step.button, t.at);
        ui.label(RichText::new(format!("Press {}", step.button)).font(bold(24.0)).color(color));
        let left = self.plan.presses - step.taken.len();
        let how = match (step.taken.len(), left) {
            (0, 1) => "Once.".to_string(),
            (0, n) => format!("{n} times, one press at a time."),
            (_, 1) => "Once more.".to_string(),
            (_, n) => format!("{n} more times."),
        };
        ui.label(how);
        dots(ui, p, step.taken.len(), self.plan.presses, color);
        // The last press of this button came in damaged.
        let last_whole = step.taken.last().map(|h| h.start_us);
        if step.damaged.last().is_some_and(|d| last_whole.is_none_or(|w| d.start_us > w)) {
            warning(ui, p, &format!("That one came in damaged: its check fails, or its copies differ. Press {} once more.", step.button));
        }
    }

    /// Which key it is, another remote that was heard, and a while without a sound.
    fn about_the_key(&self, ui: &mut Ui, p: &Palette, t: &Tally, heard: &[Heard], now: u64) {
        match &t.key {
            Some(Some(r)) => {
                let number = r.number.map_or(String::new(), |n| format!(", remote {n:X}"));
                ui.label(RichText::new(format!("The key: {}{number}", r.protocol)).color(p.subtext));
            }
            Some(None) => {
                ui.add(egui::Label::new(RichText::new("No decoder reads this key: every signal heard counts, and none can be told to be damaged.").color(p.subtext)).wrap());
            }
            None => {}
        }
        if t.others > 0 {
            ui.add(egui::Label::new(RichText::new("Another remote was heard too. It does not count.").color(p.subtext)).wrap());
        }
        let last = heard.last().map_or(self.since_us, |h| h.end_us);
        if now > last + QUIET_US {
            warning(ui, p, "Nothing has been heard for a while. Hold the key near the antenna, and check the frequency.");
        }
    }

    /// The buttons that are done.
    fn so_far(&self, ui: &mut Ui, p: &Palette, t: &Tally) {
        for s in &t.steps[..t.at.min(t.steps.len())] {
            let text = match (s.taken.len(), s.damaged.len()) {
                (0, 0) => format!("{}: skipped", s.button),
                (n, 0) => format!("{}: {}", s.button, times(n)),
                (n, d) => format!("{}: {}, and {d} damaged", s.button, times(n)),
            };
            ui.label(RichText::new(text).color(p.subtext));
        }
    }

    /// Stop, and save what was heard.
    fn finish(&mut self, radio: &mut Radio, into: Option<&PathBuf>) {
        if self.samples_asked {
            radio.end_recording();
        }
        self.stage = Stage::Done;
        let (now, rec) = {
            let s = radio.shared();
            (s.air.now_us, s.air.live.until(s.air.now_us))
        };
        let heard = heard(&rec, self.since_us, now + DONE_US);
        let t = tally(&self.plan, &heard, &self.ignored, &self.skips);
        if t.steps.iter().all(|s| s.count() == 0) {
            self.trouble = Some("Nothing of the key was heard, so nothing was saved.".into());
            return;
        }
        let Some(into) = into else {
            self.trouble = Some("There is no folder for recordings.".into());
            return;
        };
        let stem = name(&self.plan, &t);
        let path = kat_core::export::unique_path(&into.join(format!("{stem}.sub")));
        let made = std::fs::create_dir_all(into).map_err(|e| e.to_string()).and_then(|()| write(&cut(&rec, self.since_us, now), &path));
        if let Err(e) = made {
            self.trouble = Some(format!("The recording was not saved. {e}"));
            return;
        }
        self.rename = self.samples.clone().map(|s| (s, stem));
        radio.shared().recorded.push(path.clone());
        let note = note(&self.plan, &t);
        self.saved = Some(Saved { path, from_us: self.since_us, tally: t, heard, ignored: self.ignored.clone(), note, named: false });
    }

    fn done(&mut self, ui: &mut Ui, p: &Palette) -> Option<Go> {
        let mut go = None;
        match (&self.saved, &self.trouble) {
            (Some(saved), _) => {
                let name = saved.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                ui.label(RichText::new("Saved").font(bold(20.0)));
                ui.add(egui::Label::new(RichText::new(&name).font(crate::theme::mono(12.0))).wrap());
            }
            (None, Some(trouble)) => {
                ui.add(egui::Label::new(trouble.as_str()).wrap());
            }
            (None, None) => {}
        }
        // What can be done comes right after what happened: a small window has room for little more.
        ui.horizontal(|ui| {
            if self.saved.is_some() && ui.button("Next key").on_hover_text("Record another key of the same car").clicked() {
                let mut plan = self.plan.clone();
                plan.key += 1;
                go = Some(Go::Again(plan));
            }
            if ui.button("Close").clicked() {
                go = Some(Go::Close);
            }
        });
        if let Some(saved) = &self.saved {
            ui.add(egui::Label::new(saved.note.as_str()).wrap());
            if let Some(samples) = &self.samples_at {
                let name = samples.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                ui.add(egui::Label::new(RichText::new(format!("The raw samples: {name}")).color(p.subtext)).wrap());
            }
            ui.add(egui::Label::new(RichText::new("It is open beside the radio, with each press named.").color(p.subtext)).wrap());
        }
        go
    }
}

/// `of` circles, the first `done` of them filled.
fn dots(ui: &mut Ui, p: &Palette, done: usize, of: usize, color: egui::Color32) {
    let size = egui::vec2((of as f32 * 18.0).min(ui.available_width()), 16.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, format!("{done} of {of}")));
    for k in 0..of {
        let at = rect.left_center() + egui::vec2(8.0 + k as f32 * 18.0, 0.0);
        if k < done {
            ui.painter().circle_filled(at, 6.0, color);
        } else {
            ui.painter().circle_stroke(at, 6.0, Stroke::new(1.5, p.surface2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(start_s: f64, remote: Option<u32>, damaged: bool) -> Heard {
        let start_us = (start_s * 1e6) as u64;
        Heard { start_us, end_us: start_us + 150_000, remote: remote.map(|n| Remote { protocol: "KeeLoq".into(), number: Some(n) }), damaged }
    }

    /// The presses go to the buttons in turn; a damaged one is asked for again, another remote does not count, and what the
    /// user leaves out, or skips, is so.
    #[test]
    fn presses_are_taken_button_by_button() {
        let plan = Plan { presses: 2, ..Plan::new("2016 Subaru BRZ") };
        let heard = [press(1.0, Some(7), false), press(2.0, Some(9), false), press(3.0, Some(7), false), press(4.0, Some(7), true), press(5.0, Some(7), false), press(6.0, Some(7), false), press(7.0, Some(7), false)];
        let t = tally(&plan, &heard[..2], &[], &[]);
        assert_eq!((t.at, t.steps[0].taken.len(), t.others), (0, 1, 1));
        let t = tally(&plan, &heard, &[], &[]);
        assert_eq!(t.key, Some(Some(Remote { protocol: "KeeLoq".into(), number: Some(7) })));
        let counts: Vec<(usize, usize)> = t.steps.iter().map(|s| (s.taken.len(), s.damaged.len())).collect();
        assert_eq!(counts, [(2, 0), (2, 1), (1, 0)]);
        assert_eq!((t.at, t.is_done()), (2, false));
        assert_eq!(name(&plan, &t), "2016_subaru_brz_key1_l2_u3_t1");
        assert_eq!(note(&plan, &t), "2016 Subaru BRZ, key 1, recorded button by button: Lock twice, Unlock 3 times and Trunk once. One press came in damaged and was made again.");
        // The first press was another remote: the key is what comes next.
        let t = tally(&plan, &heard, &[1_000_000], &[]);
        assert_eq!((t.key.clone().flatten().and_then(|r| r.number), t.others), (Some(9), 5));
        // Unlock skipped after the second Lock: the presses after it are Trunk's, the damaged one too.
        let t = tally(&plan, &heard, &[], &[3_500_000]);
        let counts: Vec<usize> = t.steps.iter().map(Step::count).collect();
        assert_eq!((counts, t.is_done()), (vec![2, 0, 3], true));
        assert_eq!(name(&plan, &t), "2016_subaru_brz_key1_l2_t3");
        assert_eq!(name(&Plan::new("  "), &t), "key1_l2_t3");
        // A key nothing reads: every signal counts.
        let unread: Vec<Heard> = (0..3).map(|k| press(k as f64, None, false)).collect();
        let t = tally(&Plan { presses: 1, ..Plan::new("") }, &unread, &[], &[]);
        assert_eq!((t.key.clone(), t.is_done()), (Some(None), true));
    }

    /// What was heard, cut out and saved, opens with its presses where they were heard, and each is named after its button;
    /// one the user left out is not.
    #[test]
    fn a_recording_is_saved_with_each_press_named() {
        let pulses = crate::tests::gate_remote(&[1, 1, 2, 2]).1;
        let rec = Recording::of_pulses("heard", &pulses, 433_920_000, Some(kat_core::capture::RfModulation::AM));
        let plan = Plan { presses: 2, buttons: vec!["Lock".into(), "Unlock".into()], ..Plan::new("") };
        // In the quiet before the first press.
        let from = 200_000;
        let heard = heard(&rec, from, rec.length_us() + DONE_US);
        assert_eq!(heard.len(), 4, "{heard:?}");
        assert!(heard.iter().all(|h| h.remote.is_some() && !h.damaged));
        let t = tally(&plan, &heard, &[], &[]);
        assert!(t.is_done());
        let dir = std::env::temp_dir().join(format!("kat-gui-guide-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{}.sub", name(&plan, &t)));
        assert!(path.ends_with("key1_l2_u2.sub"));
        write(&cut(&rec, from, rec.length_us()), &path).unwrap();
        let saved = kat_core::recording::open(&path).unwrap();
        assert_eq!(saved.presses.len(), 4);
        for (again, first) in saved.presses.iter().zip(&rec.presses) {
            assert!((again.start_us + from).abs_diff(first.start_us) < 2_000, "{} {}", again.start_us + from, first.start_us);
        }
        let parts = kat_core::parts::parts(&saved);
        let by_press = |names: Vec<(usize, String)>| -> Vec<(Option<usize>, String)> { names.into_iter().map(|(i, n)| (parts[i].press, n)).collect() };
        let names_all = by_press(names(&t, &[], &heard, &saved, &parts, from));
        assert_eq!(names_all, [(Some(0), "Lock".into()), (Some(1), "Lock".into()), (Some(2), "Unlock".into()), (Some(3), "Unlock".into())]);
        // The second press does not count: it gets no name, and the third is the second Lock.
        let left_out = [heard[1].start_us];
        let t = tally(&plan, &heard, &left_out, &[]);
        let some = by_press(names(&t, &left_out, &heard, &saved, &parts, from));
        assert_eq!(some, [(Some(0), "Lock".into()), (Some(2), "Lock".into()), (Some(3), "Unlock".into())]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_raw_samples_keep_what_their_name_says() {
        let recorded = Path::new("/tmp/x/kat_433670000Hz_2000000sps_rx433920000Hz_20261224-213000.cs8");
        assert_eq!(samples_name(recorded, "2016_subaru_brz_key1_l3"), Some(PathBuf::from("/tmp/x/2016_subaru_brz_key1_l3_433670000Hz_2000000sps_rx433920000Hz.cs8")));
        let hints = kat_core::radio::iq_file::parse_name_hints("2016_subaru_brz_key1_l3_u3_t3_433670000Hz_2000000sps_rx433920000Hz.cs8");
        assert_eq!((hints.centre, hints.rate, hints.target), (Some(433_670_000), Some(2_000_000), Some(433_920_000)));
        assert_eq!(samples_name(Path::new("/tmp/x/other.cs8"), "a"), None);
        assert_eq!(slug("  Mercedes-Benz  Vito (W639) "), "mercedes-benz_vito_w639");
    }
}
