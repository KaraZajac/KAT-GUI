//! The receiver's panel beside the live screens, and how those screens look at what is heard.

use crate::fall::{Fall, Look};
use crate::guide::{self, Guide, Plan};
use crate::library::Library;
use crate::radio::{Air, Choice, Close, Demodulation, Radio, State, Tuning};
use crate::radios::{Radios, Unit, MOST};
use crate::theme::{body, bold, mono, mono_bold, primary, tag, warning, Flavour, Palette};
use crate::time::View;
use eframe::egui::{self, Align2, Button, ComboBox, Margin, Pos2, Rect, RichText, Sense, Slider, Stroke, Ui};
use kat_core::capture::{BurstIq, RfModulation};
use kat_core::radio::dsp::IqFormat;
use kat_core::radio::iq_file::parse_frequency_arg;
use kat_radio::hopper::{fob_not_heard, format_mhz, parse_frequency_list, DEFAULT_HOP_FREQUENCIES};
use kat_radio::rx::heard_range;
use kat_core::recording::Recording;
use kat_core::spectrum::{trace, Trace};
use kat_radio::devices::RadioKind;
use std::path::PathBuf;

/// Where remotes are found most.
const FREQUENCIES: [u32; 6] = [315_000_000, 390_000_000, 433_920_000, 434_420_000, 868_350_000, 915_000_000];
/// The receive presets doctor-firmware's Flipper takes, and what they are for (KAT's list). F3, F2 and Honda1 it knows
/// from its card's `setting_user` only.
const PRESETS: [(&str, &str); 11] = [
    ("AM650", "on-off keyed, wide"),
    ("AM270", "on-off keyed"),
    ("AM101", "on-off keyed, narrow"),
    ("FM238", "2-FSK, 2.4 kHz"),
    ("FM476", "Kia, Hyundai, Suzuki"),
    ("F4", "Ford, Jaguar Land Rover, Honda V2"),
    ("F3", "PSA, Hörmann"),
    ("F2", "Mazda"),
    ("Honda1", "Honda"),
    ("FM12K", "Cardin S508"),
    ("FM20K", "Mercedes"),
];
/// How much of a burst is drawn up close (µs).
pub const CLOSE_US: f64 = 8_000.0;
/// The stretches of time the screens can show, in seconds.
pub const WINDOWS: [f64; 5] = [5.0, 10.0, 20.0, 30.0, 60.0];

/// How the live screens look at what is heard.
pub struct Sight {
    /// The time on screen (s) and its newest end on the time line (µs), which runs along smoothly while the
    /// samples come in lumps.
    pub window: f64,
    head: f64,
    /// The chosen press; None: the latest.
    pub chosen: Option<usize>,
    pub fall: Fall,
    pub brightness: f32,
    pub contrast: f32,
    /// The waterfall: how far into the band it is zoomed, around which frequency, and which lines are
    /// drawn above it (now, the most, the noise).
    pub zoom: f64,
    pub middle: f64,
    pub lines: [bool; 3],
    /// The frequency as it is being typed.
    typed: Option<String>,
    /// The hop list as it is being typed.
    hops: Option<String>,
    /// Bursts followed up close, by their place in the recording.
    close: Vec<(usize, Option<Followed>)>,
}

/// A burst's carrier over time.
pub struct Followed {
    pub trace: Trace,
    /// Where its first value lies on the time line, and where the drawing begins (µs).
    pub start_us: f64,
    pub from: f64,
    pub path: RfModulation,
}

/// The latest press. Many remotes send something by themselves when a button is let go: which button it was is told by
/// the press before that, so it is that one, if it was heard.
fn latest(rec: &Recording) -> Option<usize> {
    let last = rec.presses.len().checked_sub(1)?;
    let of = |i: usize| rec.press_frame(i);
    let Some(release) = of(last).filter(|f| f.is_release()) else { return Some(last) };
    let own = |i: &usize| of(*i).is_some_and(|f| (&f.protocol, f.signal.serial) == (&release.protocol, release.signal.serial));
    let before = (0..last).rev().take(8).find(own).filter(|&i| {
        // Its own press: at most a counter further, and not long ago.
        let near = match (of(i).and_then(|f| f.signal.counter), release.signal.counter) {
            (Some(press), Some(release)) => release.wrapping_sub(press) <= 1,
            _ => true,
        };
        near && !of(i).is_some_and(|f| f.is_release()) && rec.presses[last].start_us.saturating_sub(rec.presses[i].end_us) < 20_000_000
    });
    Some(before.unwrap_or(last))
}

impl Sight {
    pub fn new(window: f64, brightness: f32, contrast: f32) -> Self {
        Self {
            window,
            head: 0.0,
            chosen: None,
            fall: Fall::default(),
            brightness,
            contrast,
            zoom: 1.0,
            middle: 0.0,
            lines: [true; 3],
            typed: None,
            hops: None,
            close: Vec::new(),
        }
    }

    /// What was heard has been cleared.
    pub fn forget(&mut self) {
        (self.chosen, self.head) = (None, 0.0);
        self.close.clear();
    }

    /// The time on screen.
    pub fn time(&mut self, air: &Air, on: bool, passed: f64) -> View {
        let newest = air.now_us as f64;
        let behind = newest - self.head;
        if !on || !(0.0..1e6).contains(&behind) {
            self.head = newest;
        } else {
            // A little behind the newest, so that the next lump is there before it is needed.
            self.head += passed * 1e6 * (1.0 + ((behind - 100_000.0) / 400_000.0).clamp(-0.5, 0.5));
        }
        let width = self.window * 1e6;
        View { start: self.head - width, width }
    }

    pub fn look(&self, flavour: Flavour) -> Look {
        Look { flavour, brightness: self.brightness, contrast: self.contrast }
    }

    /// The press to tell about: the chosen one, or the latest.
    pub fn press(&self, rec: &Recording) -> Option<usize> {
        self.chosen.filter(|&i| i < rec.presses.len()).or_else(|| latest(rec))
    }

    /// Burst `i` up close; worked out once, while its raw samples are kept.
    pub fn follow(&mut self, air: &Air, i: usize) -> Option<&Followed> {
        if !self.close.iter().any(|c| c.0 == i) {
            let followed = follow(air, i);
            self.close.push((i, followed));
            if self.close.len() > 32 {
                self.close.remove(0);
            }
        }
        self.close.iter().find(|c| c.0 == i)?.1.as_ref()
    }
}

/// How long the short pulses are between two times (µs): a quarter of all are no longer. 0 with none.
fn short_us(rec: &Recording, start: u64, end: u64) -> f64 {
    let at = |us: u64| rec.pulse_at(us).unwrap_or(rec.pulses.len());
    let mut long: Vec<u32> = rec.pulses[at(start)..at(end).max(at(start))].iter().map(|p| p.duration_us).collect();
    long.sort_unstable();
    long.get(long.len() / 4).map_or(0.0, |us| f64::from((*us).min(1_000)))
}

/// The part of burst `i` that is drawn up close: from the first bit of the frame read in it, or from well
/// inside it.
fn follow(air: &Air, i: usize) -> Option<Followed> {
    let rec = air.live.recording();
    let burst = rec.bursts.get(i)?;
    let Close { iq, start_us: begin, .. } = air.close.iter().find(|c| c.burst == i)?;
    let path = burst.path?;
    let first_bit = burst.frame.and_then(|f| rec.line(f)).and_then(|l| l.frame().first().map(|s| s.start_us as f64));
    let from = first_bit.unwrap_or(burst.start_us as f64 + (burst.end_us - burst.start_us) as f64 * 0.4) - CLOSE_US * 0.04;
    // Of its raw samples no more than are drawn, with room for the filters: a burst can last seconds.
    let size = IqFormat::from_extension(&iq.format)?.bytes_per_sample();
    let at = |us: f64| ((us - begin) / 1e6 * f64::from(iq.sample_rate)).clamp(0.0, (iq.samples.len() / size) as f64) as usize;
    let part = at(from - 1_000.0)..at(from + CLOSE_US + 1_000.0);
    let start_us = begin + part.start as f64 * 1e6 / f64::from(iq.sample_rate);
    let shown = BurstIq { samples: iq.samples[part.start * size..part.end * size].to_vec(), format: iq.format.clone(), ..**iq };
    // Wide enough for both tones, or for an on-off keyed carrier's edges.
    let width = burst.deviation_hz.map_or(60_000.0, |d| (f64::from(d) * 2.0 + 40_000.0).max(60_000.0));
    let trace = trace(&shown, f64::from(burst.carrier_hz?), width, path, short_us(rec, burst.start_us, burst.end_us) * 0.35)?;
    Some(Followed { trace, start_us, from, path })
}

/// Where a live screen leads: what was heard so far, as a recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Go {
    /// This press, in Capture.
    Capture(usize),
    Session,
    /// This press, or the last signal, to be changed and sent.
    Edit(Option<usize>),
    /// Forget what was heard so far.
    Clear,
    /// Find a car, to have the radio set for it.
    Cars,
}

/// The radios side by side: the one in front is chosen, and another can be added.
pub fn tabs(ui: &mut Ui, radios: &mut Radios, p: &Palette) {
    if radios.several() {
        let mut show = None;
        for (i, u) in radios.all.iter().enumerate() {
            let (on, state) = (radios.is_front(i), u.state());
            // (A recording that is played has a long name.)
            let name: String = u.name().chars().take(22).collect();
            let place = if u.radio.hops() { "Hopping".to_string() } else { mhz(u.radio.frequency()) };
            let text = format!("     {place}  {name}");
            let fill = if on { p.tint(p.mauve, 0.26) } else { p.base };
            let button = ui.add(Button::new(RichText::new(text).font(bold(14.0))).fill(fill).stroke(Stroke::new(1.0, if on { p.mauve } else { p.surface1 })));
            button.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, format!("Radio {}: {}", i + 1, u.name())));
            light(ui, p, button.rect.left_center() + egui::vec2(17.0, 0.0), state);
            if button.on_hover_text(if state == State::On { "Listening" } else { "Stopped" }).clicked() {
                show = Some(i);
            }
        }
        if let Some(i) = show {
            radios.show(i);
        }
    }
    add(ui, radios);
}

pub fn add(ui: &mut Ui, radios: &mut Radios) {
    let more = ui.add_enabled(radios.all.len() < MOST, Button::new("Add radio"));
    if more.on_hover_text("Listen with another radio at the same time, on a frequency of its own").clicked() {
        radios.add();
    }
}

/// A light: on while a radio listens.
pub fn light(ui: &Ui, p: &Palette, at: Pos2, state: State) {
    match state {
        State::On => ui.painter().circle_filled(at, 4.5, p.green),
        State::Starting | State::Stopping => ui.painter().circle_filled(at, 4.5, p.yellow),
        State::Off => ui.painter().circle_stroke(at, 4.0, Stroke::new(1.5, p.surface2)),
    };
}

/// The panel on the right, about the radio in front. Where a finished recording goes is `into`.
pub fn side(ui: &mut Ui, radios: &mut Radios, p: &Palette, into: Option<&PathBuf>, waterfall: bool) -> Option<Go> {
    let several = radios.several();
    let (mut toggle, mut remove) = (false, false);
    let car = radios.car.clone();
    let Unit { radio, sight, guide, .. } = radios.front_mut();
    let go = about(ui, radio, sight, (guide, &car), p, into, waterfall, several.then_some((&mut toggle, &mut remove)));
    if toggle {
        radios.toggle(false);
    }
    if remove {
        let i = (0..radios.all.len()).find(|&i| radios.is_front(i)).unwrap_or(0);
        radios.remove(i);
    }
    go
}

/// `guided`: a key that is recorded button by button, and the car the radio was last set for. `alone`: with several radios
/// each is started, and taken away, by itself.
#[allow(clippy::too_many_arguments)]
fn about(ui: &mut Ui, radio: &mut Radio, sight: &mut Sight, guided: (&mut Option<Guide>, &str), p: &Palette, into: Option<&PathBuf>, waterfall: bool, alone: Option<(&mut bool, &mut bool)>) -> Option<Go> {
    let (guide, car) = guided;
    let mut go = None;
    let (state, samples, recording, clipped) = {
        let s = radio.shared();
        // The strongest of the last second.
        let clipped = s.air.rows.as_ref().map_or(0.0, |r| {
            let from = s.air.now_us.saturating_sub(1_000_000);
            r.kept().rev().map(|n| r.row(n).0).take_while(|a| a.end_us >= from).map(|a| a.clipped).fold(0.0, f32::max)
        });
        (s.state, s.samples, s.recording.clone(), clipped)
    };
    let before = radio.tuning.clone();
    // While it hops: the frequency the press told about was heard on, to stay on it.
    let stay = radio.hops().then(|| {
        let s = radio.shared();
        let rec = s.air.live.recording();
        let at = sight.press(rec).and_then(|i| rec.presses.get(i)).map(|p| (p.start_us, p.end_us));
        at.and_then(|(from, to)| heard_on(&s.air, from, to))
    }).flatten();
    // The buttons keep their place at the bottom.
    let height = (ui.available_height() - 2.0 * 38.0 - 8.0 - 12.0).max(80.0);
    egui::ScrollArea::vertical().id_salt("receiver").max_height(height).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        which(ui, radio, p, state);
        if let Some((toggle, remove)) = alone {
            ui.horizontal(|ui| {
                let on = state == State::On;
                let ready = matches!(state, State::On | State::Off) && radio.choice().is_some();
                *toggle = ui.add_enabled(ready, Button::new(if on { "Stop this one" } else { "Start this one" })).clicked();
                *remove = ui.button("Remove").on_hover_text("Stop it, and go on without it. What only it has heard is forgotten").clicked();
            });
        }
        if let Some(g) = guide.as_mut() {
            let frame = egui::Frame::new().fill(p.tint(p.mauve, 0.1)).stroke(Stroke::new(1.0, p.tint(p.mauve, 0.5))).corner_radius(10.0).inner_margin(Margin::same(12));
            let go = frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                g.show(ui, radio, p, into)
            });
            match go.inner {
                Some(guide::Go::Close) => *guide = None,
                Some(guide::Go::Again(plan)) => *guide = Some(Guide::new(plan)),
                None => {}
            }
        }
        // While a key is recorded the radio stays where it is: another frequency would end the recording.
        let recording_a_key = guide.as_ref().is_some_and(Guide::is_recording);
        let choice = radio.choice();
        let kind = choice.as_ref().and_then(Choice::kind);
        let (can_hop, hops) = (choice.as_ref().is_some_and(Choice::can_hop), radio.hops());
        if matches!(choice, Some(Choice::Playback(_))) {
            ui.add(egui::Label::new(RichText::new("Played as if a radio heard it.").color(p.subtext)).wrap());
        } else if !recording_a_key {
            frequency(ui, &mut radio.tuning, sight, p, hops);
            if let Some(hz) = stay {
                let button = Button::new(RichText::new(format!("Stay on {} MHz", mhz(hz))).font(bold(14.0))).fill(p.tint(p.mauve, 0.26)).stroke(Stroke::new(1.0, p.mauve));
                let button = ui.add(button).on_hover_text("Stop hopping on the frequency this remote was heard on: to record it, or to hear all of its next presses");
                if button.clicked() {
                    (radio.tuning.frequency, radio.tuning.hop) = (hz, false);
                }
            }
            if ui.button("Set it for a car").on_hover_text("Find the car, see what its keys send on, and have the radio set for them").clicked() {
                go = Some(Go::Cars);
            }
            if guide.is_none() && ui.button("Record a key, button by button").on_hover_text("KAT-GUI asks for one button at a time, names each press after it, and saves one recording of the key").clicked() {
                *guide = Some(Guide::new(Plan::new(car)));
            }
            if can_hop && !hops {
                not_heard(ui, p, &[radio.tuning.frequency]);
            }
        }
        demodulation(ui, &mut radio.tuning, p);
        gains(ui, &mut radio.tuning, p, kind);
        if can_hop && !recording_a_key {
            hopping(ui, &mut radio.tuning, sight, p, recording.is_some());
        }

        if waterfall {
            for (name, value) in [("Brightness", &mut sight.brightness), ("Contrast", &mut sight.contrast)] {
                let mut percent = (*value * 100.0).round() as i32;
                slider(ui, p, name, &mut percent, 50..=200, 5, "%");
                *value = percent as f32 / 100.0;
            }
        }
        if clipped > 0.002 && state == State::On {
            warning(ui, p, "Too strong: the signal is cut off. Lower the gain, or move the key away.");
        }
        let notice = radio.shared().notice.clone();
        if let Some(text) = notice {
            ui.add(egui::Label::new(RichText::new(text).color(p.subtext)).wrap());
        }
        if waterfall {
            go = heard_here(ui, p, &radio.shared().air, sight);
        }
    });
    ui.add_space(6.0);
    let recording_a_key = guide.as_ref().is_some_and(Guide::is_recording);
    let (any, press) = {
        let s = radio.shared();
        let rec = s.air.live.recording();
        (!rec.bursts.is_empty(), sight.press(rec))
    };
    // What was heard, and below it the raw samples.
    let half = egui::vec2((ui.available_width() - 8.0) / 2.0, 38.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let session = ui.add_enabled(any, Button::new("Look at it all").min_size(half)).on_hover_text("Everything heard so far, as a recording: in Overview, and from there on every other screen").on_disabled_hover_text("Nothing heard yet");
        if session.clicked() {
            go = Some(Go::Session);
        }
        let edit = ui.add_enabled(any, Button::new("Edit and send").min_size(half)).on_hover_text("Send this remote's next code, or change the bits of this press").on_disabled_hover_text("Nothing heard yet");
        if edit.clicked() {
            go = Some(Go::Edit(press));
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let why_not = match (state, radio.choice()) {
            (State::On, Some(Choice::Playback(_))) => Some("This is a recording already"),
            (State::On, _) if !samples => Some("This radio gives no raw samples"),
            (State::On, _) if radio.hops() => Some("Stop hopping first. A recording has one frequency"),
            (State::On, _) if recording_a_key => Some("A key is being recorded, button by button"),
            (State::On, _) if into.is_some() => None,
            _ => Some("Start the radio first"),
        };
        record(ui, radio, p, half, recording.map(|r| r.bytes), why_not, into);
        save_last(ui, radio, half, samples, into);
    });
    if radio.tuning != before {
        radio.tuned();
    }
    go
}

/// The button that records the raw samples; `bytes`: of the recording that is running, `why_not`: there is
/// nothing to record.
fn record(ui: &mut Ui, radio: &Radio, p: &Palette, wide: egui::Vec2, bytes: Option<u64>, why_not: Option<&str>, into: Option<&PathBuf>) {
    match bytes {
        Some(bytes) => {
            let button = Button::new(RichText::new(format!("Stop, {}", size(bytes))).font(bold(14.0)));
            if ui.add(button.min_size(wide).fill(p.tint(p.red, 0.28)).stroke(Stroke::new(1.0, p.red))).on_hover_text("Stop recording").clicked() {
                radio.end_recording();
            }
        }
        None => {
            let button = ui.add_enabled(why_not.is_none(), Button::new("Record IQ").min_size(wide));
            let button = button.on_hover_text("Keep the raw samples in a file").on_disabled_hover_text(why_not.unwrap_or_default());
            if let (true, Some(into)) = (button.clicked(), into) {
                radio.record(into.clone());
            }
        }
    }
}

/// The button that saves the samples that came in last: what was just heard, though nothing was recording.
fn save_last(ui: &mut Ui, radio: &Radio, size: egui::Vec2, samples: bool, into: Option<&PathBuf>) {
    let (seconds, saving) = {
        let s = radio.shared();
        (s.last.seconds(), s.saving)
    };
    let why_not = match into {
        _ if saving => Some("They are being written"),
        _ if !samples => Some("This radio gives no raw samples"),
        _ if radio.hops() => Some("Stop hopping first. A recording has one frequency"),
        Some(_) if seconds > 0 => None,
        _ => Some("Start the radio first"),
    };
    let words = if saving { "Saving".to_string() } else { format!("Save last {} s", if seconds > 0 { seconds } else { 30 }) };
    let button = ui.add_enabled(why_not.is_none(), Button::new(words).min_size(size));
    let button = button.on_hover_text("Write the raw samples of what was just heard into a file, though nothing was recording").on_disabled_hover_text(why_not.unwrap_or_default());
    if let (true, Some(into)) = (button.clicked(), into) {
        radio.save_last(into.clone());
    }
}

/// The frequency the radio was on from `from` to `to` on the time line (µs): where a press was heard while it hopped.
pub fn heard_on(air: &Air, from: u64, to: u64) -> Option<u32> {
    let rows = air.rows.as_ref()?;
    let n = rows.first_after(from as f64);
    let at = rows.kept().contains(&n).then(|| rows.row(n).0)?;
    (at.start_us <= to && at.target_hz > 0).then_some(at.target_hz)
}

/// How long ago something was.
fn ago(us: u64) -> String {
    match us / 1_000_000 {
        s @ 0..60 => format!("{s} s"),
        s => format!("{} min", s / 60),
    }
}

/// The presses, the latest first.
fn heard_here(ui: &mut Ui, p: &Palette, air: &Air, sight: &mut Sight) -> Option<Go> {
    let rec = air.live.recording();
    if rec.presses.is_empty() {
        return None;
    }
    ui.add_space(8.0);
    ui.label(RichText::new("Heard here").font(bold(14.0)));
    ui.spacing_mut().item_spacing.y = 2.0;
    let shown = sight.press(rec);
    let mut go = None;
    for i in (0..rec.presses.len()).rev().take(200) {
        let Some(f) = rec.press_frame(i) else { continue };
        let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), Sense::click());
        let button = f.button_label();
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, shown == Some(i), format!("Press {}, {button}", i + 1)));
        let ground = if shown == Some(i) { p.surface0 } else if response.hovered() { p.tint(p.surface0, 0.5) } else { p.mantle };
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 8.0, ground);
        let y = rect.center().y;
        painter.text(Pos2::new(rect.left() + 10.0, y), Align2::LEFT_CENTER, ago(air.now_us.saturating_sub(rec.presses[i].end_us)), mono(12.0), p.subtext);
        let count = f.counter().unwrap_or_default();
        let end = painter.text(Pos2::new(rect.right() - 10.0, y), Align2::RIGHT_CENTER, count, mono(12.0), p.text).left();
        let name = Rect::from_min_max(Pos2::new(rect.left() + 74.0, rect.top()), Pos2::new(end - 8.0, rect.bottom()));
        painter.with_clip_rect(name).text(name.left_center(), Align2::LEFT_CENTER, button, body(14.0), p.text);
        if response.clicked() {
            sight.chosen = Some(i);
            if response.double_clicked() {
                go = Some(Go::Capture(i));
            }
        }
    }
    go
}

/// The radio to use, and what to do when there is none.
pub fn which(ui: &mut Ui, radio: &mut Radio, p: &Palette, state: State) {
    let (found, looking, problems) = {
        let s = radio.shared();
        (s.found.clone(), s.looking, s.problems.clone())
    };
    let found = found.unwrap_or_default();
    if found.is_empty() {
        if looking {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Looking for radios").color(p.subtext));
            });
            return;
        }
        ui.label(RichText::new("No radio found").font(bold(16.0)));
        for why in problems {
            ui.add(egui::Label::new(RichText::new(why).color(p.subtext)).wrap());
        }
        if ui.button("Look again").clicked() {
            radio.find();
        }
        return;
    }
    let now = radio.chosen.min(found.len() - 1);
    let mut chosen = now;
    ui.add_enabled_ui(state == State::Off, |ui| {
        // From the right: the box takes the room the button leaves.
        ui.horizontal(|ui| ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let look = ui.add_enabled(!looking, Button::new("↻"));
            if look.accessible_name("Look for radios again").on_hover_text("Look for radios again").clicked() {
                radio.find();
            }
            let combo = ComboBox::from_id_salt("radio").width(ui.available_width()).truncate();
            let shown = combo.selected_text(found[now].name()).show_ui(ui, |ui| {
                for (i, c) in found.iter().enumerate() {
                    // Another one here has it.
                    let taken = matches!(c, Choice::Radio(_)) && radio.avoid.contains(&c.name());
                    ui.add_enabled_ui(!taken, |ui| ui.selectable_value(&mut chosen, i, if taken { format!("{}, in use", c.name()) } else { c.name() }));
                }
            });
            shown.response.on_hover_text(found[now].name());
        }));
    });
    if chosen != now {
        radio.choose(chosen);
    }
}

pub fn mhz(hz: u32) -> String {
    let text = format!("{:.6}", f64::from(hz) / 1e6);
    // Three places at least.
    let keep = text.trim_end_matches('0').len().max(text.len() - 3);
    text[..keep].to_string()
}

/// The one frequency to listen to. Choosing one ends hopping (`hops`), and until then none is lit.
fn frequency(ui: &mut Ui, t: &mut Tuning, sight: &mut Sight, p: &Palette, hops: bool) {
    let label = ui.label(RichText::new("Frequency, MHz").color(p.subtext));
    let mut text = sight.typed.clone().unwrap_or_else(|| mhz(t.frequency));
    let color = if hops && sight.typed.is_none() { p.subtext } else { p.text };
    let edit = egui::TextEdit::singleline(&mut text).font(mono_bold(24.0)).text_color(color).margin(Margin::symmetric(12, 6)).desired_width(f32::INFINITY);
    let response = ui.add(edit).labelled_by(label.id);
    if response.has_focus() || response.changed() {
        sight.typed = Some(text.clone());
    }
    if response.lost_focus() {
        // (Only looking into the field chooses nothing.)
        let chosen = ui.input(|i| i.key_pressed(egui::Key::Enter)) || text != mhz(t.frequency);
        if let Some(hz) = parse_frequency_arg(&text.replace(',', ".")).filter(|_| chosen) {
            (t.frequency, t.hop) = (hz, false);
        }
        sight.typed = None;
    }
    ui.spacing_mut().item_spacing.x = 6.0;
    let width = (ui.available_width() - 12.0) / 3.0;
    for row in FREQUENCIES.chunks(3) {
        ui.horizontal(|ui| {
            for &hz in row {
                let on = t.frequency == hz && !hops;
                let button = Button::new(RichText::new(mhz(hz)).font(mono(13.0))).min_size(egui::vec2(width, 0.0));
                if ui.add(button.fill(if on { p.tint(p.mauve, 0.26) } else { p.base }).stroke(Stroke::new(1.0, if on { p.mauve } else { p.surface1 }))).clicked() {
                    (t.frequency, t.hop, sight.typed) = (hz, false, None);
                }
            }
        });
    }
}

fn demodulation(ui: &mut Ui, t: &mut Tuning, p: &Palette) {
    egui::Frame::new().fill(p.crust).corner_radius(10.0).inner_margin(3.0).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let width = (ui.available_width() - 4.0) / 3.0;
            for (which, name) in Demodulation::ALL {
                let on = t.demodulation == which;
                let button = Button::new(RichText::new(name).font(bold(14.0))).min_size(egui::vec2(width, 0.0)).stroke(Stroke::NONE).fill(if on { p.surface0 } else { p.crust });
                if ui.add(button).on_hover_text("Which signals are read: on-off keyed (AM), 2-FSK (FM), or both").clicked() {
                    t.demodulation = which;
                }
            }
        });
    });
}

/// Say so when a frequency that remotes use lies near the ones listened to, and none of them hears it: 433 is 433.000 MHz,
/// and a remote on 433.92 is out of its reach.
fn not_heard(ui: &mut Ui, p: &Palette, targets: &[u32]) {
    static HEARD: std::sync::OnceLock<(f64, f64)> = std::sync::OnceLock::new();
    // Of a HackRF, which hears the least of the band.
    let heard = *HEARD.get_or_init(|| heard_range(2_000_000));
    if let Some((fob, target)) = fob_not_heard(targets, heard) {
        warning(ui, p, &format!("A remote on {} MHz is not heard on {} MHz. Use {} instead.", format_mhz(fob), mhz(target), format_mhz(fob)));
    }
}

/// The hop controls: a switch, and when it is on the list of frequencies and how long to wait on a quiet one.
fn hopping(ui: &mut Ui, t: &mut Tuning, sight: &mut Sight, p: &Palette, recording: bool) {
    let was = t.hop;
    let switch = ui.add_enabled(!recording, egui::Checkbox::new(&mut t.hop, "Hop over frequencies"));
    switch.on_hover_text("Listen on several frequencies in turn. It stays on one while a signal is on the air, and a while after a remote was read").on_disabled_hover_text("Stop recording first. A recording has one frequency");
    if !t.hop {
        return;
    }
    // Switched on with too short a list: the usual one.
    if !was && t.hop_frequencies.len() < 2 {
        t.hop_frequencies = DEFAULT_HOP_FREQUENCIES.to_vec();
    }
    let label = ui.label(RichText::new("Over, MHz").color(p.subtext));
    let mut text = sight.hops.clone().unwrap_or_else(|| t.hop_frequencies.iter().map(|&f| format_mhz(f)).collect::<Vec<_>>().join(", "));
    let edit = egui::TextEdit::singleline(&mut text).font(mono(13.0)).margin(Margin::symmetric(10, 6)).desired_width(f32::INFINITY);
    let response = ui.add(edit).labelled_by(label.id);
    if response.has_focus() || response.changed() {
        sight.hops = Some(text.clone());
    }
    if response.lost_focus() {
        if let Ok(list) = parse_frequency_list(&text.replace(',', " ")) {
            if list.len() >= 2 {
                t.hop_frequencies = list;
            }
        }
        sight.hops = None;
    }
    not_heard(ui, p, &t.hop_frequencies);
    ui.horizontal(|ui| {
        let label = ui.label(RichText::new("On a quiet one").color(p.subtext));
        let mut ms = t.hop_dwell_ms as i32;
        if ui.add(egui::DragValue::new(&mut ms).range(20..=10_000).suffix(" ms")).labelled_by(label.id).changed() {
            t.hop_dwell_ms = ms as u32;
        }
    });
}

fn gains(ui: &mut Ui, t: &mut Tuning, p: &Palette, kind: Option<RadioKind>) {
    match kind {
        Some(RadioKind::HackRf) => {
            slider(ui, p, "LNA gain", &mut t.lna, 0..=40, 8, " dB");
            slider(ui, p, "VGA gain", &mut t.vga, 0..=62, 2, " dB");
            ui.checkbox(&mut t.amp, "Amplifier, for weak signals");
        }
        Some(RadioKind::RtlSdr | RadioKind::Soapy) => slider(ui, p, "Gain", &mut t.vga, 0..=50, 1, " dB"),
        Some(RadioKind::Flipper) => {
            let label = ui.label(RichText::new("Receive preset (doctor-firmware)").color(p.subtext));
            let own = "The firmware's own AM";
            let shown = if t.preset.is_empty() { own.to_string() } else { t.preset.clone() };
            ComboBox::from_id_salt("preset").width(ui.available_width()).selected_text(shown).show_ui(ui, |ui| {
                ui.selectable_value(&mut t.preset, String::new(), own);
                for (name, what) in PRESETS {
                    ui.selectable_value(&mut t.preset, name.to_string(), format!("{name}: {what}"));
                }
            }).response.labelled_by(label.id);
            external(ui, t);
        }
        None => {}
    }
}

/// Whether a Flipper uses the radio module on its header.
pub fn external(ui: &mut Ui, t: &mut Tuning) {
    ui.checkbox(&mut t.external, "External CC1101").on_hover_text("Use the radio module on the Flipper's header. Every firmware can send with it; receiving needs doctor-firmware. Without a module the Flipper's own radio is used");
}

/// A named slider with its value beside the name.
fn slider<N: egui::emath::Numeric>(ui: &mut Ui, p: &Palette, name: &str, value: &mut N, range: std::ops::RangeInclusive<N>, step: u32, unit: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let label = ui.horizontal(|ui| {
            let label = ui.label(RichText::new(name).color(p.subtext));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(format!("{}{unit}", value.to_f64())).font(mono(13.0))));
            label
        });
        ui.spacing_mut().slider_width = ui.available_width();
        ui.add(Slider::new(value, range).step_by(f64::from(step)).show_value(false)).labelled_by(label.inner.id);
    });
}

fn size(bytes: u64) -> String {
    if bytes >= 1 << 30 { format!("{:.2} GB", bytes as f64 / (1u64 << 30) as f64) } else { format!("{:.0} MB", bytes as f64 / (1u64 << 20) as f64) }
}

/// The press the screen tells about, in large. `radio`: there is one. `library`: what the user calls its remote.
pub fn heard(ui: &mut Ui, p: &Palette, air: &Air, press: Option<usize>, state: State, radio: bool, library: &Library) {
    let rec = air.live.recording();
    let Some(f) = press.and_then(|i| rec.press_frame(i)) else {
        ui.label(RichText::new(if state == State::On { "Listening" } else { "Nothing heard yet" }).font(bold(22.0)));
        let what = match (state, radio) {
            (State::On, _) => "Press a button on a remote.",
            (_, true) => "Start the radio, then press a button on a remote.",
            (_, false) => "Plug in a radio, start it, and press a button on a remote.",
        };
        ui.add(egui::Label::new(RichText::new(what).color(p.subtext)).wrap());
        return;
    };
    ui.label(RichText::new(f.button_label()).font(bold(28.0)));
    if let Some(name) = library.name_of(&f.protocol, f.remote().as_deref(), &air.id) {
        ui.add(egui::Label::new(RichText::new(name).font(bold(16.0))).truncate());
    }
    egui::Grid::new("heard").num_columns(2).spacing([14.0, 9.0]).min_row_height(22.0).show(ui, |ui| {
        let label = |ui: &mut Ui, text: &str| ui.label(RichText::new(text).color(p.subtext));
        if let Some(remote) = f.remote() {
            label(ui, "Remote");
            tag(ui, p, &remote, p.blue);
            ui.end_row();
        }
        if let Some(counter) = f.counter() {
            label(ui, "Counter");
            tag(ui, p, &counter, p.green);
            ui.end_row();
        }
        label(ui, "Protocol");
        ui.label(&f.protocol);
        ui.end_row();
        let burst = press.and_then(|i| rec.press_copy(i)).and_then(|n| rec.bursts.iter().find(|b| b.frame == Some(n)));
        if let Some(b) = burst {
            if let Some(hz) = b.carrier_hz {
                label(ui, "Carrier");
                ui.label(RichText::new(format!("{:.3} MHz", f64::from(hz) / 1e6)).font(mono(13.0)));
                ui.end_row();
            }
            if let Some(snr) = b.snr_db {
                label(ui, "Strength");
                ui.label(RichText::new(format!("{snr:.0} dB over the noise")).font(mono(13.0)));
                ui.end_row();
            }
        }
    });
}

/// The large button that starts and stops the radio, or all of them.
pub fn start_stop(ui: &mut Ui, radios: &mut Radios, p: &Palette) {
    let several = radios.several();
    let any = radios.all.iter().any(|u| u.radio.shared().found.as_ref().is_some_and(|f| !f.is_empty()));
    let state = if !several {
        radios.front().state()
    } else if radios.is_listening() {
        State::On
    } else {
        radios.all.iter().map(Unit::state).find(|s| *s != State::Off).unwrap_or_default()
    };
    let text = match (state, several) {
        (State::Off, false) => "Start",
        (State::Off, true) => "Start all",
        (State::Starting, _) => "Starting",
        (State::On, false) => "Stop",
        (State::On, true) => "Stop all",
        (State::Stopping, _) => "Stopping",
    };
    let clicked = ui.add_enabled_ui(any && matches!(state, State::Off | State::On), |ui| primary(ui, p, text)).inner.clicked();
    if clicked {
        radios.toggle(several);
    }
}
