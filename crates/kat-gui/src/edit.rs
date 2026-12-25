//! Edit and send: a recorded signal, its frame to be changed bit by bit or in hex, its checksums put right by themselves, and
//! a radio to send it, or the next code of the remote it is of.

use crate::bench::{often, Bench, Checked};
use crate::capture;
use crate::codes::{is_damaged, newest, Base, Codes, From};
use crate::doc::{Doc, Own, Work};
use crate::frame::{self, hex, number, Draft};
use crate::radio::{Message, Power, Radio, State};
use crate::receiver::{external, which};
use crate::reverse::{colored, kinds};
use crate::story;
use crate::theme::{self, body, bold, card, choice, mono, mono_bold, toggle, transmit, wide, Palette};
use crate::time::{length, View};
use crate::tx;
use crate::wave;
use eframe::egui::{self, Align2, Button, CentralPanel, DragValue, Margin, Panel, Pos2, Rect, RichText, ScrollArea, Sense, Slider, Stroke, TextEdit, Ui};
use kat_core::analysis::check::{Check, Kind as Way};
use kat_core::analysis::reverse::Bit;
use kat_core::capture::Capture;
use kat_core::edit::{self, Change};
use kat_core::parts::Part;
use kat_core::protocols::DecodedSignal;
use kat_core::radio::flipper_console::tx_sub_text;
use kat_core::radio::iq_file::parse_frequency_arg;
use kat_core::radio::preset::TxModulation;
use kat_core::radio::LevelDuration;
use kat_core::recording::{Kind, Recording};

/// The height of the cards under the frame, and of the signal's.
const CARDS: f32 = 236.0;
/// With the form for a checksum in one of them.
const FORM: f32 = 284.0;
const SIGNAL: f32 = 176.0;
/// Below this width the cards stand one under the other.
const NARROW: f32 = 760.0;
/// A press is sent this many times at most, with a pause of at most so long (ms).
const TIMES: u32 = 50;
const PAUSE: u32 = 5_000;

/// What a button of the screen leads to.
#[derive(Debug, Clone, PartialEq)]
pub enum Go {
    Reverse,
    /// Find the key of the remote whose press is on screen.
    Recover,
    /// The signal, as the text of a `.sub` file, and what to call it.
    Save(String, &'static str),
}

/// Pulses and where each of them begins (µs).
#[derive(Default)]
struct Wave {
    pulses: Vec<LevelDuration>,
    starts: Vec<u64>,
}

impl Wave {
    fn new(pulses: Vec<LevelDuration>) -> Self {
        let mut starts = vec![0];
        let mut at = 0;
        for p in &pulses {
            at += u64::from(p.duration_us);
            starts.push(at);
        }
        Self { pulses, starts }
    }

    fn long(&self) -> f64 {
        self.starts.last().copied().unwrap_or(0) as f64
    }
}

/// What KAT's decoders read in what is to be sent.
#[derive(Clone)]
struct Heard {
    words: String,
    good: bool,
}

/// The version of the bits, that of the bench, and whether it is sent as recorded.
type Version = (u64, u64, bool);

/// The pulses for the bits as they are now.
struct Made {
    of: Version,
    now: Wave,
    /// The bits of its first frame, each with where it is (µs), and whether it was changed.
    bits: Vec<(f64, f64, Bit, bool)>,
}

/// What was made, and how it is keyed: that is what the decoders are asked about.
type Question = (Version, u32, bool);

/// A checksum as it is set by hand.
struct Form {
    way: usize,
    bits: usize,
    at: usize,
    from: usize,
    to: usize,
    /// It is not over these.
    gap: Option<(usize, usize)>,
    poly: String,
    init: String,
    xor: String,
    word: usize,
    back: [bool; 2],
}

/// A press that is changed, and how it is to be sent.
pub struct Attempt {
    pub draft: Draft,
    /// It is sent as it was recorded, whatever was changed.
    pub plain: bool,
    recorded: Wave,
    /// What the decoders read in the recording.
    old: Vec<Code>,
    made: Option<Made>,
    /// What the decoders are reading, and what they read last.
    asked: Option<(Question, Work<Heard>)>,
    heard: Option<(Question, Heard)>,
    /// The part of the signal on screen. None: one frame.
    pub view: Option<View>,
    /// The frequency as it is typed (MHz).
    pub frequency: String,
    pub fm: bool,
    pub deviation_khz: f64,
    pub times: u32,
    pub pause_ms: u32,
    /// The checksums the bits have been put right by.
    checked: Vec<Check>,
    /// The value of the picked bits as it is typed, and which bits of which version it is of.
    typed: (String, (usize, usize), u64),
    form: Option<Form>,
    /// The remote it is of, when a protocol read the press: for "Send next code" and its buttons.
    encoder: Option<Enc>,
    /// Which of the bits KAT's decoder reads.
    own: Option<Own>,
    /// KAT reads the press, and its bits could not be laid out: there is nothing to change them in.
    lost: bool,
}

/// The remote that a press is of, as the encoders take it. Which code comes next is the business of [`Codes`]: that is
/// the same whatever press is on screen.
struct Enc {
    /// The protocol as it was decoded (a display name such as "KeeLoq (DoorHan)").
    protocol: String,
    /// The press on screen, by the copy that stands for it.
    shown: DecodedSignal,
    /// It is what the remote sends when a button is let go, or it came in damaged: no code is built on it.
    is_release: bool,
    is_damaged: bool,
    /// That copy's pulses, for the remote's bit clock: the upload is re-timed to it, so KAT-GUI sends at the remote's
    /// own clock, not the preset's. A single frame, not the whole press (its gaps and part-copies would mislead the
    /// measurement).
    clock: Vec<LevelDuration>,
    /// How often a key file says that its code is sent.
    repeat: Option<u32>,
    /// What the remote can be sent, once that has been worked out.
    can: Option<Work<tx::Actions>>,
}

impl Enc {
    /// Press `n` of a recording, if a decoder read it.
    fn new(rec: &Recording, n: usize) -> Option<Self> {
        let f = rec.press_frame(n)?;
        Some(Self {
            protocol: f.protocol.clone(),
            shown: f.signal.clone(),
            is_release: f.is_release(),
            is_damaged: is_damaged(rec, f),
            clock: rec.pulses[f.pulses.clone()].to_vec(),
            repeat: None,
            can: None,
        })
    }
}

/// Where the press on screen is: its recording, what the library calls that, and its place among the presses.
struct Place<'a> {
    rec: &'a Recording,
    id: &'a str,
    press: Option<usize>,
}

impl Attempt {
    /// `own`: which of its bits KAT's decoder reads.
    fn new(rec: &Recording, part: &Part, bench: Option<&Bench>, press: usize, own: Option<Own>) -> Self {
        let row = row_of(bench, press);
        let lost = own.is_some_and(|o| !o.is_whole());
        let bits = row.zip(bench).filter(|_| !lost).map_or(Vec::new(), |(row, b)| b.table.rows[row].known());
        let (hz, modulation) = edit::keying(rec, part);
        let recorded = Wave::new(edit::recorded(rec, part));
        let mut draft = Draft::new(row.unwrap_or(0), bits);
        // Something to type into: the first field that changes.
        if let Some(f) = bench.and_then(|b| b.picked).filter(|f| f.1 < draft.bits.len()) {
            draft.picked = f;
        }
        let old = part.copies.iter().filter_map(|c| c.frame).map(|f| code_of(&rec.frames[f])).collect();
        Self { old, encoder: part.press.and_then(|n| Enc::new(rec, n)), own, lost, ..Self::sent_by(draft, recorded, hz, modulation) }
    }

    /// A key that was saved without its signal. There is nothing to change in it, but its codes can be sent.
    fn of_saved(rec: &Recording, saved: &Capture) -> Self {
        // A few files bring their pulses along, and of a few keys the encoder can make the same frame again.
        let recorded = Wave::new(tx::again(saved).unwrap_or_default());
        let encoder = Enc::new(rec, 0).map(|e| Enc { repeat: saved.key_repeat, ..e });
        Self { encoder, ..Self::sent_by(Draft::default(), recorded, saved.heard_frequency(), saved.tx_modulation()) }
    }

    fn sent_by(draft: Draft, recorded: Wave, hz: u32, modulation: TxModulation) -> Self {
        Self {
            plain: draft.bits.is_empty(),
            draft,
            recorded,
            old: Vec::new(),
            made: None,
            asked: None,
            heard: None,
            view: None,
            frequency: format!("{:.3}", f64::from(hz) / 1e6),
            fm: modulation.is_fsk(),
            deviation_khz: if let TxModulation::Fsk { deviation_hz } = modulation { (deviation_hz / 100.0).round() / 10.0 } else { 20.0 },
            times: 1,
            pause_ms: 500,
            checked: Vec::new(),
            typed: Default::default(),
            form: None,
            encoder: None,
            own: None,
            lost: false,
        }
    }

    /// There are no pulses to send again: only the frame was saved.
    fn is_silent(&self) -> bool {
        self.recorded.pulses.is_empty()
    }

    /// Whether the bits it was made from are still what the press is read as: the clock can have been changed since, or the
    /// pause.
    fn is_of(&mut self, bench: Option<&Bench>, press: usize) -> bool {
        let Some((b, row)) = bench.zip(row_of(bench, press)) else { return self.draft.was.is_empty() };
        // The rows are others when more presses have come.
        self.draft.row = row;
        self.lost || b.table.rows.get(row).is_some_and(|r| r.known() == self.draft.was)
    }

    pub fn modulation(&self) -> TxModulation {
        if self.fm { TxModulation::Fsk { deviation_hz: self.deviation_khz * 1e3 } } else { TxModulation::Ook }
    }

    /// The pulses for the bits as they are now, and what the decoders make of them.
    fn make(&mut self, ctx: &egui::Context, rec: &Recording, bench: Option<&Bench>) {
        // A checksum that is found, or set, after something was changed.
        let checks: Vec<Check> = bench.map_or(Vec::new(), |b| b.checks.iter().map(|c| c.check).collect());
        if checks != self.checked {
            if self.draft.keep && self.draft.is_changed() {
                self.draft.put_right(&checks);
            }
            self.checked = checks;
        }
        let of = (self.draft.version, bench.map_or(0, |b| b.version), self.plain);
        if self.made.as_ref().is_none_or(|m| m.of != of) {
            let pulses = match bench.filter(|_| !self.plain && !self.draft.bits.is_empty()) {
                Some(b) => {
                    // Every copy gets the checksums it needs.
                    let checks: &[Check] = if self.draft.keep { &self.checked } else { &[] };
                    edit::press(&b.read_as(rec), &Change { row: self.draft.row, bits: &self.draft.bits, checks })
                }
                None => copy(&self.recorded.pulses),
            };
            let now = Wave::new(pulses);
            let shown = if self.plain { &self.draft.was } else { &self.draft.bits };
            let at = bench.map_or(Vec::new(), |b| edit::places(&now.pulses, b.pause_us, &b.rules, shown));
            let bits = at.into_iter().zip(shown).enumerate().map(|(i, ((a, z), bit))| (a, z, *bit, self.draft.was.get(i) != Some(bit))).collect();
            self.made = Some(Made { of, now, bits });
        }
        // One question at a time, however fast the bits change.
        if let Some((question, work)) = &mut self.asked {
            if let Some(h) = work.look(ctx).cloned() {
                self.heard = Some((*question, h));
                self.asked = None;
            }
        }
        let Some(made) = &self.made else { return };
        let (hz, modulation) = (self.hz().unwrap_or(rec.frequency), self.modulation());
        let question = (of, hz, modulation.is_fsk());
        if self.asked.is_none() && !self.is_silent() && self.heard.as_ref().is_none_or(|h| h.0 != question) {
            let (pulses, protocol) = (copy(&made.now.pulses), bench.and_then(|b| b.protocol.clone()));
            let old = if self.plain || !self.draft.is_changed() { Vec::new() } else { self.old.clone() };
            self.asked = Some((question, Work::start(move || hear(&pulses, hz, modulation, protocol, &old))));
        }
    }

    pub fn hz(&self) -> Option<u32> {
        parse_frequency_arg(&self.frequency)
    }

    /// What is to be sent, as often as it is to be.
    pub fn message(&self, what: &str) -> Option<Message> {
        let one = &self.made.as_ref()?.now.pulses;
        let mut pulses: Vec<LevelDuration> = Vec::with_capacity(one.len() * self.times as usize + self.times as usize);
        for i in 0..self.times.max(1) {
            if i > 0 {
                pulses.push(LevelDuration::new(false, self.pause_ms.max(1) * 1_000));
            }
            pulses.extend(copy(one));
        }
        let changes = self.draft.changes();
        let what = match (self.plain || changes == 0, changes) {
            (true, _) => what.to_string(),
            (_, 1) => format!("{what}, 1 bit changed"),
            (_, n) => format!("{what}, {n} bits changed"),
        };
        Some(Message { pulses, frequency: self.hz()?, modulation: self.modulation(), what, code: None })
    }
}

/// The row on the bench that stands for a press.
fn row_of(bench: Option<&Bench>, press: usize) -> Option<usize> {
    bench?.columns.presses.iter().find(|(p, _)| *p == press).map(|(_, row)| *row)
}

fn copy(pulses: &[LevelDuration]) -> Vec<LevelDuration> {
    pulses.iter().map(|p| LevelDuration::new(p.level, p.duration_us)).collect()
}

/// A frame's bits, as the decoders have them.
type Code = (String, u64, Option<u64>);

fn code_of(f: &kat_core::recording::Frame) -> Code {
    (f.protocol.clone(), f.signal.data, f.signal.extra)
}

/// Read what is to be sent with KAT's decoders. `protocol`: what they read in the recording. `old`: the codes that were
/// changed, and should not be in it any more.
fn hear(pulses: &[LevelDuration], hz: u32, modulation: TxModulation, protocol: Option<String>, old: &[Code]) -> Heard {
    use kat_core::capture::RfModulation;
    let rf = if modulation.is_fsk() { RfModulation::FM } else { RfModulation::AM };
    let mut all = vec![LevelDuration::new(false, 900_000)];
    all.extend(copy(pulses));
    all.push(LevelDuration::new(false, 900_000));
    let rec = Recording::of_pulses("Edit", &all, hz, Some(rf));
    // The one the recording is of, if it is among them.
    let own = (0..rec.presses.len()).filter_map(|i| rec.press_frame(i));
    let frame = own.clone().find(|f| protocol.as_ref() == Some(&f.protocol)).or_else(|| own.clone().next());
    let Some(f) = frame else {
        let words = if protocol.is_some() { "KAT's decoder does not read this any more." } else { "None of KAT's decoders reads it." };
        return Heard { words: words.into(), good: protocol.is_none() };
    };
    let mut words = format!("KAT reads {}, {}", f.protocol, f.button_label());
    if let Some(r) = f.remote() {
        words += &format!(", remote {r}");
    }
    if let Some(c) = f.counter() {
        words += &format!(", counter {c}");
    }
    words += match f.check {
        Some(true) => ". Its check holds.",
        Some(false) => ". Its check fails.",
        None => ".",
    };
    // A copy that could not be changed with the others: a receiver may well go by that one.
    let left = rec.frames.iter().filter(|f| old.contains(&code_of(f))).count();
    if left > 0 {
        words = format!("{words} The old code is still in it{}.", if left == 1 { ", in one copy".into() } else { format!(", in {left} copies") });
    }
    Heard { words, good: left == 0 && f.check != Some(false) }
}

/// A saved key: its frame, and the panel that sends its codes.
fn saved_key(ui: &mut Ui, doc: &mut Doc, radio: &mut Radio, codes: &mut Codes, p: &Palette, may_save: bool) -> Option<Go> {
    let mut go = None;
    let (rec, saved) = (doc.rec.clone(), doc.saved.clone());
    let kept = doc.attempts.remove(&0).or_else(|| Some(Attempt::of_saved(&rec, saved.as_deref()?)));
    let mut attempt = kept;
    Panel::right("edit-side").exact_size(292.0).resizable(false).frame(egui::Frame::new().fill(p.mantle).inner_margin(Margin::same(16))).show(ui, |ui| {
        let Some(a) = &mut attempt else { return };
        a.make(ui.ctx(), &rec, None);
        let what = rec.press_frame(0).map_or_else(|| "A saved key".to_string(), |f| f.button_label());
        let at = Place { rec: &rec, id: doc.id(), press: Some(0) };
        ScrollArea::vertical().id_salt("send").auto_shrink([false, false]).show(ui, |ui| {
            let mut recover = false;
            go = send(ui, a, radio, codes, &at, &what, &mut recover, p, may_save).map(|text| Go::Save(text, "signal.sub"));
            if recover {
                go = Some(Go::Recover);
            }
        });
    });
    CentralPanel::default().frame(egui::Frame::new().fill(p.base)).show(ui, |ui| capture::saved_key(ui, doc, p));
    if let Some(a) = attempt {
        doc.attempts.insert(0, a);
    }
    go
}

pub fn show(ui: &mut Ui, doc: &mut Doc, radio: &mut Radio, codes: &mut Codes, p: &Palette, may_save: bool) -> Option<Go> {
    if doc.rec.kind == Kind::Key {
        return saved_key(ui, doc, radio, codes, p, may_save);
    }
    let mut go = None;
    let topic = doc.topic(ui.ctx());
    let taken = topic.and_then(|t| doc.take_bench(ui.ctx(), t));
    let waits = topic.is_none() || taken.is_none();
    let mut bench = taken.flatten().filter(|b| !b.slices.is_empty());
    if let Some(b) = &mut bench {
        b.look_for_checks(ui.ctx());
    }
    // The press that is on screen, of this remote.
    let press = topic.filter(|_| !waits).and_then(|t| doc.press_of(ui.ctx(), t));
    let mut attempt = press.as_ref().map(|(i, part)| {
        let kept = doc.attempts.remove(&part.start_us).and_then(|mut a| a.is_of(bench.as_deref(), *i).then_some(a));
        kept.unwrap_or_else(|| {
            let own = bench.as_mut().and_then(|b| row_of(Some(b), *i).and_then(|row| doc.read_of(b, row)));
            Attempt::new(&doc.rec, part, bench.as_deref(), *i, own)
        })
    });
    if let Some(a) = &mut attempt {
        a.make(ui.ctx(), &doc.rec, bench.as_deref());
    }
    let mut touched = false;
    let panel = egui::Frame::new().fill(p.mantle).inner_margin(Margin::same(16));
    Panel::right("edit-side").exact_size(292.0).resizable(false).frame(panel).show(ui, |ui| {
        if let (Some(a), Some((i, part))) = (&mut attempt, &press) {
            let what = bench.as_ref().map_or_else(|| "A signal".to_string(), |b| b.name(*i).to_string());
            let at = Place { rec: &doc.rec, id: doc.id(), press: part.press };
            ScrollArea::vertical().id_salt("send").auto_shrink([false, false]).show(ui, |ui| {
                let mut recover = false;
                if let Some(text) = send(ui, a, radio, codes, &at, &what, &mut recover, p, may_save) {
                    go = Some(Go::Save(text, if a.plain || !a.draft.is_changed() { "signal.sub" } else { "changed.sub" }));
                }
                if recover {
                    go = Some(Go::Recover);
                }
            });
        }
    });
    CentralPanel::default().frame(egui::Frame::new().fill(p.base)).show(ui, |ui| {
        egui::Frame::new().inner_margin(Margin { left: 16, right: 16, top: 12, bottom: 16 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(10.0, 12.0);
            kinds(ui, doc, p, topic);
            let (Some(a), Some(_)) = (&mut attempt, &press) else {
                let words = if waits { "Reading the bursts" } else { "There are no pulses in this stretch." };
                ui.painter().text(ui.available_rect_before_wrap().center(), Align2::CENTER_CENTER, words, body(16.0), p.subtext);
                return;
            };
            tools(ui, a, p);
            let checked = checked_by_kat(doc, bench.as_deref());
            ScrollArea::vertical().id_salt("edit").auto_shrink([false, false]).show(ui, |ui| {
                match &mut bench {
                    Some(b) if !a.draft.bits.is_empty() => {
                        the_frame(ui, b, a, p);
                        let half = (ui.available_width() - 14.0) / 2.0;
                        let high = if a.form.is_some() { FORM } else { CARDS };
                        if ui.available_width() >= NARROW {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 14.0;
                                ui.allocate_ui(egui::vec2(half, high), |ui| card(ui, p, high, |ui| fields(ui, b, a, p)));
                                ui.allocate_ui(egui::vec2(half, high), |ui| card(ui, p, high, |ui| touched |= checksums(ui, b, a, checked, p)));
                            });
                        } else {
                            card(ui, p, CARDS, |ui| fields(ui, b, a, p));
                            card(ui, p, high, |ui| touched |= checksums(ui, b, a, checked, p));
                        }
                    }
                    _ => {
                        card(ui, p, 96.0, |ui| {
                            let (title, words) = if a.lost {
                                ("The bits of this press are not laid out well enough to change them.", "KAT reads it all the same, and it can be sent as it was recorded. In Bits the clock and the line code can be set by hand.")
                            } else {
                                ("No bits are read in this signal yet.", "It can be sent as it was recorded. To change its bits, find them first.")
                            };
                            ui.label(RichText::new(title).font(bold(16.0)));
                            ui.horizontal(|ui| {
                                ui.add(egui::Label::new(RichText::new(words).color(p.subtext)).wrap());
                                if ui.button("Go to Bits").clicked() {
                                    go = Some(Go::Reverse);
                                }
                            });
                        });
                    }
                }
                let room = ui.available_height().max(SIGNAL);
                card(ui, p, room, |ui| signal(ui, a, p));
            });
        });
    });
    if let (Some((_, part)), Some(a)) = (&press, attempt) {
        doc.attempts.insert(part.start_us, a);
    }
    if let (Some(t), Some(b)) = (topic, bench) {
        doc.put_back(t, b, touched);
    }
    go
}

/// The way back.
fn tools(ui: &mut Ui, a: &mut Attempt, p: &Palette) {
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        if ui.add_enabled(a.draft.can_undo(), Button::new("Undo")).on_hover_text("Ctrl+Z").clicked() {
            a.draft.undo();
        }
        if ui.add_enabled(a.draft.can_redo(), Button::new("Redo")).on_hover_text("Ctrl+Y").clicked() {
            a.draft.redo();
        }
        if ui.add_enabled(a.draft.is_changed(), Button::new("Start over")).on_hover_text("Take back every change").clicked() {
            a.draft.start_over();
        }
        let (words, color) = match a.draft.changes() {
            0 => ("As it was recorded".to_string(), p.subtext),
            1 => ("1 bit changed".to_string(), p.peach),
            n => (format!("{n} bits changed"), p.peach),
        };
        ui.label(RichText::new(words).color(color));
    });
}

fn the_frame(ui: &mut Ui, b: &Bench, a: &mut Attempt, p: &Palette) {
    let checks: Vec<Check> = b.checks.iter().map(|c| c.check).collect();
    egui::Frame::new().fill(p.mantle).corner_radius(12.0).inner_margin(Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.horizontal(|ui| {
            let n = a.draft.bits.len();
            // (Two lines of words have no room beside each other in a small window.)
            let roomy = ui.available_width() > 820.0;
            ui.label(RichText::new(format!("The frame, {n} bits")).font(bold(16.0)));
            // What the decoder counts as the frame is what the other screens speak of.
            if let Some(o) = a.own.filter(|o| (o.first, o.last + 1) != (0, a.draft.was.len())) {
                ui.label(RichText::new(format!("KAT's decoder reads bits {} to {}", o.first + 1, o.last + 1)).color(p.subtext)).on_hover_text("What stands before them is a mark the frame begins with. What stands behind them is sent with it, and is not among the bits the decoder gives out: often a checksum");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if ui.button("+").on_hover_text("One bit more at the end").clicked() {
                    a.draft.resize(n + 1, &checks);
                }
                if ui.add_enabled(n > 1, Button::new("-")).on_hover_text("One bit less at the end").clicked() {
                    a.draft.resize(n - 1, &checks);
                }
                if roomy {
                    ui.label(RichText::new("Click a bit to turn it over, or a digit and type").color(p.subtext));
                }
            });
        });
        frame::show(ui, &mut a.draft, &colored(b, p), &checks, p);
        picked(ui, b, a, &checks, p);
    });
}

/// The picked bits as a number that can be typed and counted.
fn picked(ui: &mut Ui, b: &Bench, a: &mut Attempt, checks: &[Check], p: &Palette) {
    let (first, last) = a.draft.picked;
    let value = a.draft.value(first, last);
    let of = ((first, last), a.draft.version);
    if (a.typed.1, a.typed.2) != of {
        a.typed = (value.as_ref().map_or(String::new(), |v| hex(v)), of.0, of.1);
    }
    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        let title = if first == last { format!("Bit {}", first + 1) } else { format!("Bits {} to {}", first + 1, last + 1) };
        let label = ui.label(RichText::new(title).font(bold(14.0)));
        let wide = (10.0 * (last - first + 1).div_ceil(4) as f32 + 28.0).clamp(70.0, 300.0);
        let good = number(&a.typed.0, last - first + 1);
        let color = if good.is_some() || value.is_none() { p.text } else { p.red };
        let edit = TextEdit::singleline(&mut a.typed.0).font(mono(14.0)).text_color(color).desired_width(wide).margin(Margin::symmetric(10, 6));
        let response = ui.add_enabled(value.is_some(), edit).labelled_by(label.id).on_hover_text("In hex, or as bits behind 0b");
        if response.changed() {
            if let Some(v) = good {
                let typed = std::mem::take(&mut a.typed.0);
                a.draft.put(first, &v, checks);
                a.typed = (typed, (first, last), a.draft.version);
            }
        }
        for (name, up, hint) in [("-", false, "One less"), ("+", true, "One more")] {
            if ui.add_enabled(value.is_some(), Button::new(name)).on_hover_text(hint).accessible_name(hint).clicked() {
                a.draft.count(first, last, up, checks);
            }
        }
        let was: Option<Vec<bool>> = a.draft.was.get(first..=last).and_then(|w| w.iter().copied().collect());
        if let Some(was) = was.filter(|w| Some(w) != value.as_ref()) {
            ui.label(RichText::new(format!("was {}", hex(&was))).font(mono(13.0)).color(p.peach));
        }
        if let Some(does) = b.does((first, last)) {
            ui.add(egui::Label::new(RichText::new(does).color(p.subtext)).truncate());
        }
    });
}

/// Every field with its value.
fn fields(ui: &mut Ui, b: &Bench, a: &mut Attempt, p: &Palette) {
    ui.label(RichText::new("Fields").font(bold(16.0)));
    let shown: Vec<_> = colored(b, p).into_iter().filter(|(f, _)| f.last < a.draft.bits.len()).collect();
    if shown.is_empty() {
        ui.add(egui::Label::new(RichText::new("With more than one press KAT-GUI can tell which bits count, and which follow the button. In Bits you can give them names.").color(p.subtext)).wrap());
        return;
    }
    let mut pick = None;
    ScrollArea::vertical().id_salt("fields").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (f, color) in &shown {
            let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::click());
            let value = |bits: &[Bit]| bits.get(f.first..=f.last).and_then(|v| v.iter().copied().collect::<Option<Vec<bool>>>()).map_or("?".to_string(), |v| hex(&v));
            let (now, was) = (value(&a.draft.bits), value(&a.draft.was));
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Row, true, a.draft.picked == (f.first, f.last), format!("{}, {now}", f.name)));
            let painter = ui.painter_at(rect);
            if a.draft.picked == (f.first, f.last) || response.hovered() {
                painter.rect_filled(rect, 7.0, if response.hovered() { theme::mix(p.surface0, p.mantle, 0.5) } else { p.surface0 });
            }
            painter.circle_filled(rect.left_center() + egui::vec2(12.0, 0.0), 4.0, color.unwrap_or(p.surface2));
            let middle = rect.center().y;
            let column = |share: f32| Pos2::new(rect.left() + 24.0 + share * (rect.width() - 34.0), middle);
            painter.with_clip_rect(rect.with_max_x(column(0.34).x - 6.0)).text(column(0.0), Align2::LEFT_CENTER, &f.name, body(14.0), p.text);
            painter.text(column(0.34), Align2::LEFT_CENTER, if f.first == f.last { format!("{}", f.first + 1) } else { format!("{} to {}", f.first + 1, f.last + 1) }, body(13.0), p.subtext);
            // Long values end where the row does.
            let short = |v: &str| if v.chars().count() > 20 { v.chars().take(19).chain(['…']).collect() } else { v.to_string() };
            let response = match b.does((f.first, f.last)) {
                Some(does) => response.on_hover_text(does),
                None => response,
            };
            painter.text(column(0.56), Align2::LEFT_CENTER, short(&now), if now == was { mono(13.0) } else { mono_bold(13.0) }, if now == was { p.text } else { p.peach });
            if response.clicked() {
                pick = Some((f.first, f.last));
            }
        }
    });
    if let Some(f) = pick {
        a.draft.picked = f;
        a.draft.in_hex = false;
    }
}

/// In how many of the presses on the bench the check of KAT's own decoder holds, and of how many it knows one.
fn checked_by_kat(doc: &Doc, bench: Option<&Bench>) -> (usize, usize) {
    let checks = bench.into_iter().flat_map(|b| b.columns.presses.iter().filter_map(|(part, _)| doc.rec.press_frame(b.part(*part)?.press?)?.check));
    checks.fold((0, 0), |(holds, of), c| (holds + usize::from(c), of + 1))
}

/// The checksums of the frame; `by_kat`: in how many presses the decoder's own holds, and of how many. Whether they were set
/// by hand.
fn checksums(ui: &mut Ui, b: &mut Bench, a: &mut Attempt, by_kat: (usize, usize), p: &Palette) -> bool {
    let mut touched = false;
    let known: Vec<Check> = b.checks.iter().map(|c| c.check).collect();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Checksum").font(bold(16.0)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if a.form.is_some() {
                if ui.button("Back").clicked() {
                    a.form = None;
                }
                return;
            }
            if ui.button("Set by hand").clicked() {
                a.form = Some(Form::of(b.checks.first().or(b.perhaps.first()).map(|c| c.check), a.draft.bits.len()));
            }
            if b.by_hand && ui.button("Find it").on_hover_text("Forget what was set by hand").clicked() {
                b.found_checks();
                touched = true;
            }
            if !known.is_empty() && toggle(ui, p, "Keep it right", p.green, a.draft.keep) {
                if a.draft.keep { a.draft.keep = false } else { a.draft.put_right(&known) }
            }
        });
    });
    if let Some(form) = &mut a.form {
        if let Some(check) = by_hand(ui, form, b, a.draft.bits.len(), p) {
            b.set_checks(vec![check]);
            a.form = None;
            let checks = [check];
            if a.draft.keep {
                a.draft.put_right(&checks);
            }
            touched = true;
        }
        return touched;
    }
    let mut take = None;
    ScrollArea::vertical().id_salt("checks").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        for c in &b.checks {
            one(ui, c, p);
            let Some(frame) = c.check.readable(&a.draft.bits) else {
                ui.label(RichText::new("Some of the bits it is over are not known.").color(p.subtext));
                continue;
            };
            let (is, should) = (c.check.stands(&frame).unwrap_or(0), c.check.of(&frame).unwrap_or(0));
            let digits = c.check.bits.div_ceil(4);
            ui.horizontal(|ui| {
                if is == should {
                    theme::tag(ui, p, &format!("{is:0digits$X} is right"), p.green);
                } else {
                    theme::tag(ui, p, &format!("{is:0digits$X} should be {should:0digits$X}"), p.red);
                }
            });
        }
        if b.checks.is_empty() {
            let presses = b.frames().len();
            // The decoder knows it, wherever it is: that is the first thing to say.
            if let (holds, of @ 1..) = by_kat {
                ui.add(egui::Label::new(format!("KAT's decoder checks this frame itself. It holds in {}.", often(holds, of))).wrap());
                if let Some(l) = b.laid.iter().find(|l| l.kind == crate::layout::Kind::Check) {
                    ui.label(format!("It is in bits {} to {}.", l.first + 1, l.last + 1));
                }
                let why = if b.is_searching() { "KAT-GUI is looking for its place among the bits." } else { "KAT-GUI has not found how it is worked out from these bits, so it cannot keep it right while you change them. What KAT reads, on the right, says whether it still holds." };
                ui.add(egui::Label::new(RichText::new(why).color(p.subtext)).wrap());
            }
            let words = if b.is_searching() {
                "Looking for one".to_string()
            } else if b.by_hand {
                "None was set.".to_string()
            } else if presses < 4 {
                format!("It takes four different presses or more to find a checksum. {}", match presses { 0 | 1 => "There is only one here.".to_string(), n => format!("There are {n} here.") })
            } else {
                format!("None was found in the {presses} presses. The changing part may be encrypted, or the checksum of a kind KAT-GUI does not know.")
            };
            if by_kat.1 == 0 || b.by_hand {
                ui.add(egui::Label::new(RichText::new(words).color(p.subtext)).wrap());
            }
        }
        for c in &b.perhaps {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Perhaps").color(p.subtext));
                if ui.button("Use it").clicked() {
                    take = Some(c.check);
                }
            });
            one(ui, c, p);
        }
    });
    if let Some(check) = take {
        let mut checks = known;
        checks.push(check);
        b.set_checks(checks);
        touched = true;
    }
    touched
}

/// A checksum in words.
fn one(ui: &mut Ui, c: &Checked, p: &Palette) {
    let k = &c.check;
    let place = |a: usize, z: usize| if a + 1 == z { format!("bit {z}") } else { format!("bits {} to {z}", a + 1) };
    let over = k.without.map_or_else(|| place(k.from, k.to), |(a, z)| format!("{} without {} to {z}", place(k.from, k.to), a + 1));
    ui.label(RichText::new(k.name()).font(bold(14.0)));
    let mut words = format!("In {}, over {over}. It holds in {}.", place(k.at, k.at + k.bits), c.often());
    let details = k.details();
    if !details.is_empty() {
        words = format!("{}{}. {words}", details[..1].to_uppercase(), &details[1..]);
    }
    ui.add(egui::Label::new(RichText::new(words).color(p.subtext)).wrap());
}

impl Form {
    fn of(check: Option<Check>, bits: usize) -> Self {
        let c = check.unwrap_or(Check { at: bits.saturating_sub(8), bits: bits.clamp(1, 8), from: 0, to: bits.saturating_sub(8).max(1), without: None, kind: Way::Crc { poly: 0x07, init: 0, xor_out: 0 }, reflect_in: false, reflect_out: false });
        let (way, poly, init, xor, word) = match c.kind {
            Way::Crc { poly: 1, init, xor_out } => (1, 1, init, xor_out, 8),
            Way::Crc { poly, init, xor_out } => (0, poly, init, xor_out, 8),
            Way::Sum { word, add, minus } => (if minus { 3 } else { 2 }, 0x07, add, 0, usize::from(word)),
        };
        Self { way, bits: c.bits, at: c.at + 1, from: c.from + 1, to: c.to, gap: c.without.map(|(a, z)| (a + 1, z)), poly: format!("{poly:X}"), init: format!("{init:X}"), xor: format!("{xor:X}"), word, back: [c.reflect_in, c.reflect_out] }
    }

    fn check(&self, long: usize) -> Option<Check> {
        let hex = |t: &str| u32::from_str_radix(t.trim().trim_start_matches("0x"), 16).ok();
        let kind = match self.way {
            0 => Way::Crc { poly: hex(&self.poly)?, init: hex(&self.init)?, xor_out: hex(&self.xor)? },
            1 => Way::Crc { poly: 1, init: hex(&self.init)?, xor_out: 0 },
            way => Way::Sum { word: self.word as u8, add: hex(&self.init)?, minus: way == 3 },
        };
        let without = self.gap.map(|(a, z)| (a.saturating_sub(1), z)).filter(|(a, z)| a < z);
        let c = Check { at: self.at.checked_sub(1)?, bits: self.bits, from: self.from.checked_sub(1)?, to: self.to, without, kind, reflect_in: self.back[0], reflect_out: self.back[1] };
        ((1..=32).contains(&c.bits) && c.at + c.bits <= long && c.from < c.to && c.to <= long).then_some(c)
    }
}

/// Set a checksum by hand, and see at once in how many presses it holds.
fn by_hand(ui: &mut Ui, f: &mut Form, b: &Bench, long: usize, p: &Palette) -> Option<Check> {
    let mut done = None;
    let field = |ui: &mut Ui, name: &str, text: &mut String| {
        let label = ui.label(RichText::new(name).color(p.subtext));
        ui.add(TextEdit::singleline(text).font(mono(13.0)).desired_width(64.0).margin(Margin::symmetric(8, 4)).align(egui::Align2::LEFT_CENTER)).labelled_by(label.id);
    };
    ui.spacing_mut().item_spacing.y = 6.0;
    ui.horizontal(|ui| {
        if let Some(i) = choice(ui, p, &["CRC", "XOR", "Sum", "Minus sum"].map(String::from), f.way) {
            f.way = i;
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("It has").color(p.subtext));
        ui.add(DragValue::new(&mut f.bits).range(1..=32)).on_hover_text("Bits");
        ui.label(RichText::new("bits, from bit").color(p.subtext));
        ui.add(DragValue::new(&mut f.at).range(1..=long));
        ui.label(RichText::new("on").color(p.subtext));
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("It is over bits").color(p.subtext));
        ui.add(DragValue::new(&mut f.from).range(1..=long));
        ui.label(RichText::new("to").color(p.subtext));
        ui.add(DragValue::new(&mut f.to).range(1..=long));
        let mut some = f.gap.is_some();
        ui.checkbox(&mut some, "without");
        if some != f.gap.is_some() {
            f.gap = some.then_some((f.from + 8, f.from + 15));
        }
        if let Some((a, z)) = &mut f.gap {
            ui.add(DragValue::new(a).range(1..=long));
            ui.label(RichText::new("to").color(p.subtext));
            ui.add(DragValue::new(z).range(1..=long));
        }
    });
    ui.horizontal(|ui| match f.way {
        0 => {
            field(ui, "Polynomial", &mut f.poly);
            field(ui, "Init", &mut f.init);
            field(ui, "XOR", &mut f.xor);
        }
        1 => field(ui, "XORed with", &mut f.init),
        _ => {
            field(ui, "Plus", &mut f.init);
            ui.label(RichText::new("in words of").color(p.subtext));
            if let Some(i) = choice(ui, p, &["4".to_string(), "8".to_string()], usize::from(f.word == 8)) {
                f.word = [4, 8][i];
            }
        }
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut f.back[0], "Data bytes last bit first");
        ui.checkbox(&mut f.back[1], "Checksum too");
    });
    let check = f.check(long);
    ui.horizontal(|ui| {
        let counted = check.map(|c| b.count(c));
        let (color, words) = match &counted {
            None => (p.red, "That does not fit the frame.".to_string()),
            Some(c) if c.of > 0 && c.holds == c.of => (p.green, format!("It holds in {}.", c.often())),
            Some(c) => (p.yellow, format!("It holds in {}.", c.often())),
        };
        if ui.add_enabled(check.is_some(), Button::new("Use it")).clicked() {
            done = check;
        }
        ui.painter().circle_filled(ui.cursor().left_center() + egui::vec2(8.0, 0.0), 4.5, color);
        ui.add_space(20.0);
        ui.label(words);
    });
    done
}

/// What is sent: the pulses as they were, as they are now, and the bits in them.
fn signal(ui: &mut Ui, a: &mut Attempt, p: &Palette) {
    let Some(made) = &a.made else { return };
    // A little room behind the end: the last bit is drawn whole.
    let total = made.now.long().max(a.recorded.long()).max(1.0) + made.bits.first().zip(made.bits.last()).map_or(0.0, |(f, l)| (l.1 - f.0) * 0.06);
    let mut view = a.view.unwrap_or_else(|| {
        // One frame with a little around it, where it is known.
        match (made.bits.first(), made.bits.last()) {
            (Some(f), Some(l)) => {
                let mut v = View::all(total);
                v.set(f.0 - (l.1 - f.0) * 0.06, (l.1 - f.0) * 1.12, total);
                v
            }
            _ => View::all(total),
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("The signal").font(bold(16.0)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Everything").clicked() {
                view = View::all(total);
                a.view = Some(view);
            }
            if ui.button("One frame").clicked() {
                a.view = None;
            }
            ui.label(RichText::new(format!("{} shown of {}", length(view.width), length(made.now.long()))).color(p.subtext));
        });
    });
    let (rect, response) = ui.allocate_exact_size(ui.available_size().max(egui::vec2(100.0, 90.0)), Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "The signal"));
    let names = 86.0;
    let area = Rect::from_min_max(Pos2::new(rect.left() + names, rect.top()), rect.max);
    if let Some(at) = response.hover_pos().filter(|at| area.contains(*at)) {
        let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
        let factor = f64::from(1.0 / zoom) * f64::from(-scroll.y * 0.004).exp();
        if (factor - 1.0).abs() > 1e-4 {
            view.zoom(factor, f64::from((at.x - area.left()) / area.width()), total);
            a.view = Some(view);
        }
    }
    if response.dragged() {
        let by = -f64::from(response.drag_delta().x / area.width()) * view.width;
        view.set(view.start + by, view.width, total);
        a.view = Some(view);
    }
    if a.view.is_some() {
        a.view = Some(view);
    }
    let painter = ui.painter_at(rect);
    let third = rect.height() / 3.0;
    let lane = |k: usize| Rect::from_min_size(Pos2::new(rect.left(), rect.top() + k as f32 * third), egui::vec2(rect.width(), third));
    let changed = !a.plain && a.draft.is_changed();
    for (k, name) in ["Recorded", "To send", "Bits"].into_iter().enumerate() {
        painter.text(lane(k).left_center(), Align2::LEFT_CENTER, name, body(13.0), p.subtext);
    }
    let body_of = |k: usize| Rect::from_x_y_ranges(area.x_range(), lane(k).y_range());
    let draw = painter.with_clip_rect(area.intersect(ui.clip_rect()));
    wave::draw_pulses(&draw, &a.recorded.pulses, &a.recorded.starts, &view, body_of(0).shrink2(egui::vec2(0.0, 9.0)), p.surface2, 1.4);
    wave::draw_pulses(&draw, &made.now.pulses, &made.now.starts, &view, body_of(1).shrink2(egui::vec2(0.0, 9.0)), if changed { p.peach } else { p.mauve }, 1.6);
    let lane = body_of(2).shrink2(egui::vec2(0.0, 7.0));
    let wide = |b: &(f64, f64, Bit, bool)| view.x(b.1, area) - view.x(b.0, area);
    for b in &made.bits {
        let r = Rect::from_x_y_ranges(view.x(b.0, area)..=view.x(b.1, area), lane.y_range());
        if r.right() < area.left() || r.left() > area.right() {
            continue;
        }
        let fill = match (b.2, b.3) {
            (_, true) => theme::mix(p.peach, p.mantle, if b.2 == Some(true) { 0.62 } else { 0.3 }),
            (Some(true), _) => theme::mix(p.blue, p.mantle, 0.42),
            _ => p.base,
        };
        draw.rect_filled(r.shrink2(egui::vec2(0.4, 0.0)), 1.0, fill);
        if wide(b) >= 9.0 {
            draw.text(r.center(), Align2::CENTER_CENTER, b.2.map_or("·", |b| if b { "1" } else { "0" }), mono(12.0), p.text);
        }
    }
    painter.vline(area.left(), rect.y_range(), Stroke::new(1.0, p.surface0));
}

/// One of the two things that can be sent, on a ground of its own.
fn choice_of(ui: &mut Ui, p: &Palette, title: &str, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(p.base).corner_radius(12.0).inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(RichText::new(title).font(bold(16.0)));
        add(ui);
    });
}

/// What can be sent, and how. The text of a `.sub` file, when that was asked for.
#[allow(clippy::too_many_arguments)]
fn send(ui: &mut Ui, a: &mut Attempt, radio: &mut Radio, codes: &mut Codes, at: &Place, what: &str, recover: &mut bool, p: &Palette, may_save: bool) -> Option<String> {
    let mut save = None;
    ui.label(RichText::new("Send").font(bold(28.0)));
    ui.spacing_mut().item_spacing.y = 9.0;
    let quiet = |text: &str| RichText::new(text).color(p.subtext);
    let (sending, state) = {
        let s = radio.shared();
        (s.sending.clone(), s.state)
    };
    if radio.shared().found.is_none() {
        radio.find();
    }
    which(ui, radio, p, state);
    let label = |ui: &mut Ui, text: &str| {
        let from = ui.cursor().left();
        let l = ui.label(quiet(text));
        ui.add_space((78.0 - (l.rect.right() - from)).max(0.0));
        l
    };
    ui.horizontal(|ui| {
        let l = label(ui, "Frequency");
        let color = if a.hz().is_some() { p.text } else { p.red };
        ui.add(TextEdit::singleline(&mut a.frequency).font(mono(14.0)).text_color(color).desired_width(84.0).margin(Margin::symmetric(10, 6))).labelled_by(l.id);
        ui.label(quiet("MHz"));
    });
    let message = a.message(what).filter(|_| !a.is_silent());
    // What is wrong with the frame itself, or else with the radio.
    let wrong = message.as_ref().map_or(Some("This is no frequency.".to_string()), Message::problem);
    let why = wrong.clone().or_else(|| radio.send_problem());
    if let Some((watch, air_us, since)) = &sending {
        ui.ctx().request_repaint();
        let share = if watch.share() > 0.0 { watch.share() } else { (since.elapsed().as_micros() as f32 / (*air_us).max(1) as f32).min(0.99) };
        ui.add(egui::ProgressBar::new(share).fill(p.peach).desired_height(8.0));
        let stop = Button::new(RichText::new("Stop sending").font(bold(15.0)).color(p.on_accent)).fill(p.red).stroke(Stroke::NONE);
        if wide(ui, true, stop, 42.0).clicked() {
            radio.stop_sending();
        }
    } else if let Some(why) = radio.send_problem().filter(|_| radio.shared().found.as_ref().is_some_and(|f| !f.is_empty())) {
        ui.add(egui::Label::new(quiet(&why)).wrap());
    }
    // Two things: a new code of the remote, as if one of its buttons was pressed, or the very frame on the left.
    let new = a.encoder.is_some() && at.press.is_some();
    let mut makes = false;
    if new {
        choice_of(ui, p, "A new code", |ui| makes = encoder(ui, a, radio, codes, at, sending.is_none(), recover, p));
    }
    choice_of(ui, p, if a.is_silent() { "This press" } else { "This frame" }, |ui| {
        if a.is_silent() {
            // Only the encoder can send it, and that has its own buttons above.
            ui.add(egui::Label::new(quiet("The signal itself was not saved, so there is nothing to send as it was recorded.")).wrap());
            return;
        }
        if a.draft.is_changed() {
            if let Some(i) = ui.horizontal(|ui| choice(ui, p, &["As changed".to_string(), "As recorded".to_string()], usize::from(a.plain))).inner {
                a.plain = i == 1;
            }
        }
        if let Some((_, h)) = &a.heard {
            egui::Frame::new().fill(p.tint(if h.good { p.green } else { p.yellow }, 0.2)).corner_radius(8.0).inner_margin(9.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(&h.words).wrap());
            });
        }
        if let Some(words) = used_up(a, codes, at) {
            ui.add(egui::Label::new(quiet(&words)).wrap());
        }
        // One at a time: while something is on the air there is nothing else to send.
        if sending.is_none() {
            let mut response = transmit(ui, p, "Send this frame", !makes, why.is_none(), true);
            if let Some(why) = &why {
                response = response.on_disabled_hover_text(why);
            } else if state == State::On {
                response = response.on_hover_text("The radio stops listening while it sends.");
            }
            if response.clicked() {
                if let Some(m) = message.clone() {
                    if let Err(e) = radio.send_message(m) {
                        radio.shared().trouble.push(e);
                    }
                }
            }
            if let Some(wrong) = &wrong {
                ui.add(egui::Label::new(quiet(wrong)).wrap());
            }
        }
        if may_save && wide(ui, message.is_some(), Button::new("Save this signal"), 32.0).on_hover_text("As a .sub file, for a Flipper Zero or to open it here").clicked() {
            save = message.as_ref().map(|m| tx_sub_text(&m.pulses, m.frequency, m.modulation));
        }
    });
    if radio.shared().found.as_ref().is_some_and(Vec::is_empty) {
        ui.add(egui::Label::new(quiet("No radio is plugged in. A HackRF or a Flipper Zero can send.")).wrap());
    }
    ui.add(egui::Label::new(RichText::new("Send only to what is yours, or what you may test.").font(body(12.0)).color(p.subtext)).wrap());
    ui.add_space(2.0);
    ui.label(RichText::new("How it is sent").font(bold(14.0)));
    ui.horizontal(|ui| {
        label(ui, "Signal").on_hover_text("OOK: the carrier is switched on and off. 2-FSK: it stays on and moves between two tones");
        if let Some(i) = choice(ui, p, &["OOK".to_string(), "2-FSK".to_string()], usize::from(a.fm)) {
            a.fm = i == 1;
        }
    });
    if a.fm {
        ui.horizontal(|ui| {
            label(ui, "Deviation").on_hover_text("How far each tone is from the middle");
            ui.add(DragValue::new(&mut a.deviation_khz).range(0.5..=100.0).speed(0.1).fixed_decimals(1).prefix("±").suffix(" kHz"));
        });
    }
    if !a.is_silent() {
        ui.horizontal(|ui| {
            label(ui, "Times").on_hover_text("How often this frame is sent");
            ui.add(DragValue::new(&mut a.times).range(1..=TIMES));
            if a.times > 1 {
                ui.label(quiet("with"));
                ui.add(DragValue::new(&mut a.pause_ms).range(1..=PAUSE).suffix(" ms")).on_hover_text("The pause between them");
                ui.label(quiet("between"));
            } else if let Some(m) = &message {
                ui.add(egui::Label::new(quiet(&format!("lasts {}", length(m.air_us() as f64)))).truncate());
            }
        });
    }
    let kind = radio.choice().and_then(|c| c.kind());
    if kind == Some(kat_radio::devices::RadioKind::Flipper) {
        let before = radio.tuning.external;
        external(ui, &mut radio.tuning);
        if radio.tuning.external != before {
            radio.tuned();
        }
    } else {
        let Power { vga, amp } = &mut radio.tuning.power;
        ui.horizontal(|ui| {
            label(ui, "Strength");
            ui.spacing_mut().slider_width = ui.available_width() - 66.0;
            ui.add(Slider::new(vga, 0..=47).show_value(false)).accessible_name("Strength");
            ui.label(RichText::new(format!("{vga} dB")).font(mono(13.0)));
        });
        ui.horizontal(|ui| {
            label(ui, "");
            ui.checkbox(amp, "Amplifier").on_hover_text("About 11 dB more");
        });
    }
    // What was sent, the latest first.
    let sent: Vec<(String, String)> = {
        let s = radio.shared();
        s.sent.iter().rev().take(12).map(|x| (format!("{}{}", x.what, if x.stopped { ", stopped" } else { "" }), format!("{} at {:.3} MHz, {}", x.at.format("%H:%M:%S"), f64::from(x.frequency) / 1e6, length((x.end_us - x.start_us) as f64)))).collect()
    };
    if !sent.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new("Sent").font(bold(14.0)));
        ui.spacing_mut().item_spacing.y = 2.0;
        for (what, when) in sent {
            ui.add(egui::Label::new(what).truncate());
            ui.label(RichText::new(when).font(mono(12.0)).color(p.subtext));
            ui.add_space(4.0);
        }
    }
    save
}

/// Of a rolling code: that a receiver may have had this one already.
fn used_up(a: &Attempt, codes: &Codes, at: &Place) -> Option<String> {
    let press = at.press.filter(|_| a.plain || !a.draft.is_changed())?;
    let f = at.rec.press_frame(press)?;
    if story::code(&[f]) != story::Code::Rolls {
        return None;
    }
    let newer = codes.base(at.rec, press, at.id).filter(|b| b.from != From::Press(press)).and_then(|b| b.signal.counter).filter(|c| Some(*c) != f.signal.counter);
    Some(match newer {
        Some(c) => format!("It is not the newest code: {c:04X} came after it. A receiver that had that one does not take this one any more."),
        None => "A rolling code: a receiver that heard this press when it was recorded does not take it again.".to_string(),
    })
}

/// The protocol encoders on the send panel: the captured remote's next rolling code and its buttons (a car remote's Lock /
/// Unlock / Trunk / Panic, or a gate or Fiat-style remote's own), sent at the panel's frequency, keying and strength. A remote
/// whose codes KAT cannot build says why. `idle`: nothing is on the air just now. Whether there is something to send.
#[allow(clippy::too_many_arguments)]
fn encoder(ui: &mut Ui, a: &mut Attempt, radio: &mut Radio, codes: &mut Codes, at: &Place, idle: bool, recover: &mut bool, p: &Palette) -> bool {
    let no_frequency = a.hz().is_none();
    let (Some(enc), Some(press)) = (&mut a.encoder, at.press) else { return false };
    let quiet = |ui: &mut Ui, text: &str| ui.add(egui::Label::new(RichText::new(text).color(p.subtext)).wrap());
    let base = codes.base(at.rec, press, at.id);
    let (protocol, shown) = (&enc.protocol, &enc.shown);
    let can = enc.can.get_or_insert_with(|| {
        // Of a press that no code is built on another one tells.
        let from = base.as_ref().filter(|_| enc.is_damaged || enc.is_release).map_or(shown, |b| &b.signal).clone();
        let protocol = protocol.clone();
        Work::start(move || tx::actions(&protocol, &from))
    });
    let Some(can) = can.get(ui.ctx()).cloned() else {
        ui.add(egui::Spinner::new().size(16.0));
        return true;
    };
    let base = match (base, can.refusal) {
        (Some(base), None) => base,
        // KAT cannot build this remote's codes (decode-only, key/seed unknown, or replay-only): say why, and leave the
        // frame below, sent as recorded, as the way out.
        (_, Some(why)) => {
            quiet(ui, &why);
            // A remote whose key a search can find: offer it (the search gathers its presses).
            if can.recoverable
                && ui.button("Recover key").on_hover_text("Find this remote's key from several presses of it, as KAT does; then it decodes and sends").clicked()
            {
                *recover = true;
            }
            return false;
        }
        (None, None) if enc.is_release => {
            quiet(ui, "This is what the remote sends when a button is let go. A press of it is needed to go on from.");
            return false;
        }
        (None, None) => {
            quiet(ui, "This press came in damaged, its check fails: no code is built on it.");
            return false;
        }
    };
    if can.rolls {
        goes_on_from(ui, codes, at, press, &base, enc.is_damaged || enc.is_release, radio, p);
    }
    // Why it cannot go out just now (something on the air; a frequency; a radio that transmits).
    let why = if !idle {
        Some("Something is on the air. Wait until it has gone out.".to_string())
    } else if no_frequency {
        Some("This is no frequency.".to_string())
    } else {
        radio.send_problem()
    };
    let free = why.is_none();
    let mut want: Option<tx::Want> = None;
    let next = transmit(ui, p, if can.rolls { "Send next code" } else { "Send its code" }, true, free, true);
    let of = enc.shown.button.filter(|_| !enc.is_release).map(|b| tx::button_of(&enc.protocol, &enc.shown, b));
    let next = match (&why, &of) {
        (Some(why), _) => next.on_disabled_hover_text(why),
        (None, Some(of)) if can.rolls => next.on_hover_text(format!("Sends {of}, the button of the press on screen, with the code that comes next")),
        (None, _) if can.rolls => next.on_hover_text("Sends the code that comes next"),
        (None, _) => next.on_hover_text("A fixed code: the remote sends the same with every press"),
    };
    if next.clicked() {
        want = Some(tx::Want::Next);
    }
    if !can.buttons.is_empty() {
        // The ones with a name first, by that; what the encoder could send besides is out of the way.
        let (mut named, others): (Vec<&tx::Button>, Vec<&tx::Button>) = can.buttons.iter().partition(|b| !b.label.starts_with("Btn 0x"));
        if crate::remotes::is_numbered(&named) {
            named.sort_by(|a, b| a.label.cmp(&b.label));
        }
        let (first, more) = if named.is_empty() { others.split_at(others.len().min(4)) } else { (&named[..], &others[..]) };
        ui.label(RichText::new("Or one of its buttons").color(p.subtext));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for b in first {
                let button = transmit(ui, p, &b.label, false, free, false);
                let button = match &why {
                    Some(why) => button.on_disabled_hover_text(why),
                    None => button.on_hover_text(format!("Sends {}{}, at once", b.label, if can.rolls { " with the next code" } else { "" })),
                };
                if button.clicked() {
                    want = Some(tx::Want::Button(b.code));
                }
            }
            if !more.is_empty() {
                ui.menu_button("More", |ui| {
                    ui.label(RichText::new("Codes its buttons could have.").color(p.subtext));
                    ui.horizontal_wrapped(|ui| {
                        ui.set_max_width(250.0);
                        for b in more {
                            if transmit(ui, p, &b.label, false, free, false).clicked() {
                                want = Some(tx::Want::Button(b.code));
                                ui.close();
                            }
                        }
                    });
                });
            }
        });
    }
    if let Some(want) = want {
        if let Err(e) = send_code(a, radio, &base, can.rolls, want) {
            radio.shared().trouble.push(e);
        }
    }
    true
}

/// Which code of the remote was the last, and another choice: a receiver takes each of them once, and only one after the
/// last it heard. `unfit`: no code is built on the press on screen.
#[allow(clippy::too_many_arguments)]
fn goes_on_from(ui: &mut Ui, codes: &mut Codes, at: &Place, press: usize, base: &Base, unfit: bool, radio: &mut Radio, p: &Palette) {
    let saved = at.rec.kind == Kind::Key;
    let code = {
        let button = base.signal.button.map(|b| tx::button_of(&base.protocol, &base.signal, b));
        let counter = base.signal.counter.map(|c| format!("counter {c:04X}"));
        [button, counter].into_iter().flatten().collect::<Vec<_>>().join(", ")
    };
    let when = |t: chrono::DateTime<chrono::Local>| if t.date_naive() == chrono::Local::now().date_naive() { t.format("at %H:%M").to_string() } else { t.format("on %-d %b %Y").to_string() };
    let words = match base.from {
        From::Press(_) if saved => format!("After the code in the file: {code}"),
        From::Press(i) if i == press => format!("After this press: {code}"),
        From::Press(i) => format!("After press {}, the newest here: {code}", i + 1),
        From::Sent(t) => format!("After the code sent {}: {code}", when(t)),
        From::Chosen(_) => format!("After the one you chose: {code}"),
    };
    ui.add(egui::Label::new(RichText::new(words).color(p.subtext)).wrap());
    // A frame that names no remote: whose the later presses are only the user can tell.
    let nameless = at.rec.press_frame(press).is_some_and(|f| f.signal.serial.is_none());
    let later = newest(at.rec, press).filter(|i| nameless && *i > press);
    let done = match base.from {
        From::Press(i) if i == press => match later {
            None => Ok(()),
            Some(later) => {
                ui.add(egui::Label::new(RichText::new("These frames do not say which remote they are of. If the later presses here are this one's, go on from the last of them.").color(p.subtext)).wrap());
                let last = ui.button("Go on from the newest").on_hover_text(format!("Press {}", later + 1));
                if last.clicked() { codes.choose(at.rec, press, later, at.id) } else { Ok(()) }
            }
        },
        From::Chosen(_) => {
            let back = if nameless { "Go on from this press" } else { "Go on from the newest" };
            if ui.button(back).clicked() { codes.forget(&base.remote) } else { Ok(()) }
        }
        From::Press(_) | From::Sent(_) if unfit => Ok(()),
        From::Press(_) | From::Sent(_) => {
            let this = ui.button(if saved { "Go on from the file" } else { "Go on from this press" });
            let this = this.on_hover_text("The codes after it may have been used already: a receiver does not take them again");
            if this.clicked() { codes.choose(at.rec, press, press, at.id) } else { Ok(()) }
        }
    };
    if let Err(e) = done {
        radio.shared().trouble.push(e);
    }
}

/// Build and send the code `want` of the remote of the press on screen. When it has gone out, and its code rolls, the
/// one after it goes on from there ([`crate::radio::Shared::codes`]).
fn send_code(a: &Attempt, radio: &mut Radio, base: &Base, rolls: bool, want: tx::Want) -> Result<(), String> {
    let (Some(enc), Some(frequency)) = (&a.encoder, a.hz()) else { return Ok(()) };
    let order = tx::Order {
        protocol: &enc.protocol,
        // Two remotes with a fixed code each can look like one here: it is the press on screen that is sent.
        from: if rolls { &base.signal } else { &enc.shown },
        like: Some(&enc.shown).filter(|_| !enc.is_release),
        recorded: &enc.clock,
        repeat: enc.repeat,
    };
    let built = tx::build(&order, want)?;
    let what = match built.sent.as_ref().and_then(|s| s.counter).filter(|_| rolls) {
        Some(c) => format!("{}, next code {c:04X}", built.label),
        None => built.label,
    };
    let code = built.sent.filter(|_| built.advanced).map(|sent| Box::new(base.after(&sent)));
    radio.send_message(Message { pulses: built.upload, frequency, modulation: a.modulation(), what, code })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is to be sent is read before, and an old code that is still in it is told: a receiver can go by that one.
    #[test]
    fn an_old_code_in_the_signal_is_told() {
        let path = std::path::Path::new("../../IMPORTS/ford/2016_ford_escape_rs2_l2_u2_t2_p2.sub");
        if !path.exists() {
            return;
        }
        let rec = kat_core::recording::open(path).unwrap();
        let part = kat_core::parts::parts(&rec).into_iter().find(|p| p.press.is_some()).unwrap();
        let old: Vec<Code> = part.copies.iter().filter_map(|c| c.frame).map(|f| code_of(&rec.frames[f])).collect();
        let (hz, modulation) = edit::keying(&rec, &part);
        let read = |old: &[Code]| hear(&edit::recorded(&rec, &part), hz, modulation, Some(old.first().map_or("Ford V0".into(), |o| o.0.clone())), old);
        let as_it_was = read(&[]);
        assert!(as_it_was.good && as_it_was.words.starts_with("KAT reads Ford V0") && !as_it_was.words.contains("old code"), "{}", as_it_was.words);
        let warned = read(&old);
        assert!(!warned.good && warned.words.contains("The old code is still in it, in "), "{}", warned.words);
        // Another code is none of its business.
        let other: Vec<Code> = old.iter().map(|o| (o.0.clone(), o.1 ^ 1, o.2)).collect();
        assert!(read(&other).good);
    }
}
