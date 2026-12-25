//! The radio KAT-GUI listens with, and sends with. It is found, opened, tuned and closed on a thread of its own, so the
//! interface never waits for it; what it hears is put on one time line ([`Air`]).
//!
//! It sends only what the Edit screen hands it when its button is pressed ([`Radio::send_message`]).

use crate::codes::Code;
use crate::last::Last;
use crate::playback::Playback;
use crate::receiver::mhz;
use crate::time::View;
use eframe::egui::Context;
use kat_core::capture::{BurstIq, OnAir, RfModulation};
use kat_core::radio::pipeline::IQ_GUARD_S;
use kat_core::radio::preset::TxModulation;
use kat_core::radio::tx::{TxSettings, TxWatch, MAX_TX_AIR_US, TX_BAND};
use kat_core::radio::LevelDuration;
use kat_core::recording::LiveRecording;
use kat_core::spectrum::{LiveSpectrum, Row};
use kat_radio::devices::{discover, kind_name, Discovery, FoundRadio, RadioKind};
use kat_radio::hopper::{HopPlan, DECODE_PAUSE_DWELLS, DEFAULT_DWELL_MS, DEFAULT_HOP_FREQUENCIES};
use kat_radio::recorder::{recording_file_name, RecordingStatus, RecordingSummary};
use kat_radio::rx::{lo_for, Samples, Tap};
use kat_radio::{RadioChoice, RadioDevice, RadioEvent};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Rows of spectrum kept (a minute of a HackRF), and the most steps of frequency in one.
pub const ROWS: usize = 3_600;
const BINS: usize = 2_048;
/// About this many rows a second.
const ROWS_A_SECOND: f64 = 60.0;
/// Bursts whose raw samples are kept, for a look up close.
const CLOSE: usize = 24;

/// Which path of the receiver is read: 2-FSK remotes come over FM, on-off keyed ones over AM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Demodulation {
    #[default]
    Auto,
    Am,
    Fm,
}

impl Demodulation {
    pub const ALL: [(Demodulation, &'static str); 3] = [(Demodulation::Auto, "Auto"), (Demodulation::Am, "AM"), (Demodulation::Fm, "FM")];

    fn only(self) -> Option<RfModulation> {
        match self {
            Demodulation::Auto => None,
            Demodulation::Am => Some(RfModulation::AM),
            Demodulation::Fm => Some(RfModulation::FM),
        }
    }
}

/// How the radio is set, remembered from one run to the next.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tuning {
    pub frequency: u32,
    /// A HackRF's LNA gain (0 to 40 dB in steps of 8), its amplifier, and its VGA gain (0 to 62 dB), which
    /// is also the one gain of the other radios.
    pub lna: u32,
    pub vga: u32,
    pub amp: bool,
    pub demodulation: Demodulation,
    /// A Flipper's receive preset (doctor-firmware); empty: its firmware's own.
    pub preset: String,
    /// A Flipper is to use the CC1101 module on its header, where it has one.
    pub external: bool,
    /// Hop over several frequencies in turn (SDRs only), and which, and how long on a quiet one (ms).
    pub hop: bool,
    pub hop_frequencies: Vec<u32>,
    pub hop_dwell_ms: u32,
    pub power: Power,
}

impl Tuning {
    fn flipper_radio(&self) -> RadioChoice {
        if self.external { RadioChoice::External } else { RadioChoice::Internal }
    }

    /// The hop plan, when hopping is on and there are at least two frequencies (the same twice is one); else None.
    pub fn hop_plan(&self) -> Option<HopPlan> {
        self.hop.then(|| HopPlan::new(self.hop_frequencies.clone(), self.hop_dwell_ms)).filter(|p| p.frequencies.len() >= 2)
    }
}

/// How strongly a HackRF sends: its VGA gain (0 to 47 dB), and its amplifier. A Flipper has one strength.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Power {
    pub vga: u32,
    pub amp: bool,
}

impl Default for Tuning {
    fn default() -> Self {
        Self { frequency: 433_920_000, lna: 24, vga: 20, amp: false, demodulation: Demodulation::Auto, preset: String::new(), external: false, hop: false, hop_frequencies: DEFAULT_HOP_FREQUENCIES.to_vec(), hop_dwell_ms: DEFAULT_DWELL_MS, power: Power { vga: 30, amp: false } }
    }
}

/// A low this long (µs) switches a 2-FSK carrier off, as remotes do between their bursts. No bit is that long.
pub const REST_US: u32 = 5_000;

/// Something to send.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub pulses: Vec<LevelDuration>,
    pub frequency: u32,
    pub modulation: TxModulation,
    /// What it is, in a few words.
    pub what: String,
    /// The code in it, if it is a remote's next one: the one after it goes on from this once it has gone out.
    pub code: Option<Box<Code>>,
}

impl Message {
    /// How long it is on the air (µs).
    pub fn air_us(&self) -> u64 {
        self.pulses.iter().map(|p| u64::from(p.duration_us)).sum()
    }

    /// Why it cannot be sent by any radio.
    pub fn problem(&self) -> Option<String> {
        if self.air_us() == 0 {
            Some("There is nothing to send.".into())
        } else if !TX_BAND.contains(&self.frequency) {
            Some(format!("KAT-GUI sends between {} and {} MHz.", TX_BAND.start() / 1_000_000, TX_BAND.end() / 1_000_000))
        } else if self.air_us() > MAX_TX_AIR_US {
            Some(format!("It would be on the air for {:.0} s. A minute is the most.", self.air_us() as f64 / 1e6))
        } else {
            None
        }
    }
}

/// Something that was sent.
#[derive(Debug, Clone)]
pub struct Sent {
    pub what: String,
    pub at: chrono::DateTime<chrono::Local>,
    pub frequency: u32,
    /// Where on the time line it was (µs).
    pub start_us: u64,
    pub end_us: u64,
    /// It was stopped before its end.
    pub stopped: bool,
}

/// Something to listen with.
#[derive(Debug, Clone, PartialEq)]
pub enum Choice {
    Radio(FoundRadio),
    /// An IQ recording played as if a radio heard it (`--play`).
    Playback(PathBuf),
}

impl Choice {
    pub fn name(&self) -> String {
        match self {
            Choice::Radio(r) => format!("{} {}", kind_name(r.kind), r.identity()),
            Choice::Playback(p) => p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned()),
        }
    }

    pub fn kind(&self) -> Option<RadioKind> {
        match self {
            Choice::Radio(r) => Some(r.kind),
            Choice::Playback(_) => None,
        }
    }

    /// It can go over several frequencies in turn. (A Flipper would start its receiver anew for each.)
    pub fn can_hop(&self) -> bool {
        matches!(self.kind(), Some(RadioKind::HackRf | RadioKind::RtlSdr | RadioKind::Soapy))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Off,
    Starting,
    On,
    Stopping,
}

/// Rows until the noise has been learnt anew: under a second.
const LEARNING: u32 = 45;

/// Where a row of spectrum lies in time and in the band.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RowAt {
    pub start_us: u64,
    pub end_us: u64,
    pub centre_hz: u32,
    /// The frequency that was asked for: a radio is tuned beside it.
    pub target_hz: u32,
    pub level_db: f32,
    pub clipped: f32,
}

/// The last minute of spectrum, and what stands out of it.
pub struct Rows {
    pub bins: usize,
    pub rate: u32,
    /// The radio hops. The screens then count frequencies from the one it is on, so that the rows of all of them lie
    /// beside each other, and the picture stands still.
    pub hops: bool,
    /// [`ROWS`] rows of `bins` levels ([`Rows::level`]), row `n` in place `n % ROWS`.
    data: Vec<u8>,
    at: Vec<RowAt>,
    /// Rows there have ever been.
    pub count: u64,
    /// So many rows more in which the noise is learnt anew: the gain was changed.
    learning: u32,
    /// By frequency, in dB: just now, the most since [`Rows::forget_peaks`], and with nothing on the air.
    pub now: Vec<f32>,
    pub peak: Vec<f32>,
    pub floor: Vec<f32>,
}

/// A press is reported well within this time of its end (µs).
const LATE_US: u64 = 1_500_000;
/// The levels a byte stands for: 0 is the lowest, and each step this many dB.
const LOWEST_DB: f32 = -140.0;
const STEP_DB: f32 = 0.6;

impl Rows {
    fn new(bins: usize, rate: u32) -> Self {
        let none = || vec![LOWEST_DB; bins];
        Self { bins, rate, hops: false, data: vec![0; ROWS * bins], at: vec![RowAt::default(); ROWS], count: 0, learning: 0, now: none(), peak: none(), floor: none() }
    }

    /// The level a byte of [`Rows::row`] stands for.
    pub fn level(byte: u8) -> f32 {
        LOWEST_DB + f32::from(byte) * STEP_DB
    }

    /// The numbers of the rows still kept.
    pub fn kept(&self) -> std::ops::Range<u64> {
        self.count.saturating_sub(ROWS as u64)..self.count
    }

    pub fn row(&self, n: u64) -> (&RowAt, &[u8]) {
        let i = (n % ROWS as u64) as usize;
        (&self.at[i], &self.data[i * self.bins..(i + 1) * self.bins])
    }

    /// The first of the kept rows that ends after `us` on the time line.
    pub fn first_after(&self, us: f64) -> u64 {
        let std::ops::Range { start: mut a, end: mut b } = self.kept();
        while a < b {
            let mid = (a + b) / 2;
            if (self.row(mid).0.end_us as f64) <= us {
                a = mid + 1;
            } else {
                b = mid;
            }
        }
        a
    }

    fn zero(&self, at: &RowAt) -> f64 {
        if self.hops { f64::from(at.target_hz) } else { 0.0 }
    }

    /// What the screens count frequencies from at `us` on the time line (Hz): 0, or while the radio hops the one it was on.
    pub fn zero_at(&self, us: f64) -> f64 {
        self.zero(self.row(self.first_after(us).min(self.count.saturating_sub(1))).0)
    }

    /// Where a row begins, as the screens count frequencies.
    pub fn lowest(&self, at: &RowAt) -> f64 {
        f64::from(at.centre_hz) - f64::from(self.rate) / 2.0 - self.zero(at)
    }

    /// The band the newest row holds.
    pub fn band(&self) -> View {
        View { start: self.lowest(self.row(self.count.saturating_sub(1)).0), width: f64::from(self.rate) }
    }

    pub fn forget_peaks(&mut self) {
        self.peak.fill(LOWEST_DB);
    }

    /// The gain is another now: the noise and the peaks are as well.
    fn learn_anew(&mut self) {
        self.learning = LEARNING;
        self.forget_peaks();
    }

    /// The noise in the middle of the band, in dB: half the frequencies are below it.
    pub fn quiet_db(&self) -> f32 {
        let mut v = self.floor.clone();
        let k = v.len() / 2;
        *v.select_nth_unstable_by(k, f32::total_cmp).1
    }

    fn push(&mut self, at: RowAt, db: &[f32]) {
        let fresh = self.count == 0 || !self.hops && self.row(self.count - 1).0.centre_hz != at.centre_hz;
        if fresh {
            self.now.copy_from_slice(db);
            self.floor.copy_from_slice(db);
            self.forget_peaks();
        }
        let i = (self.count % ROWS as u64) as usize;
        self.at[i] = at;
        for (k, (&v, cell)) in db.iter().zip(&mut self.data[i * self.bins..(i + 1) * self.bins]).enumerate() {
            *cell = ((v - LOWEST_DB) / STEP_DB).round().clamp(0.0, 255.0) as u8;
            // Up at once, down slowly, so that a short press can be seen.
            self.now[k] = v.max(self.now[k] + (v - self.now[k]) * 0.12);
            self.peak[k] = self.peak[k].max(v);
            // What is there nearly always: it falls soon and rises over many seconds, but at once after another gain.
            let rise = if self.learning > 0 { 0.12 } else { 0.002 };
            self.floor[k] += (v - self.floor[k]) * if v < self.floor[k] { 0.08_f32.max(rise) } else { rise };
        }
        self.learning = self.learning.saturating_sub(1);
        self.count += 1;
    }
}

/// The raw samples of a burst, for a look up close.
#[derive(Clone)]
pub struct Close {
    /// Its place among the bursts of the recording.
    pub burst: usize,
    pub iq: Arc<BurstIq>,
    /// Where they begin on the time line (µs).
    pub start_us: f64,
}

/// Everything heard since the start, or since it was cleared. The time line goes on when the radio is
/// stopped and started again.
pub struct Air {
    pub live: LiveRecording,
    /// What tells this time of listening from others, and when it began.
    pub id: String,
    pub since: chrono::DateTime<chrono::Local>,
    /// How far the time line reaches (µs), and when that was.
    pub now_us: u64,
    pub now_at: Instant,
    /// What time it was at places on the time line (µs): it stands still while the radio is off.
    clock: Vec<(u64, chrono::DateTime<chrono::Local>)>,
    pub rows: Option<Rows>,
    /// The frequency the samples were tuned to.
    pub tuned_hz: Option<u32>,
    /// The radio goes over several in turn.
    hops: bool,
    pub close: VecDeque<Close>,
    /// The receive sessions, and where each starts on the time line.
    sessions: Vec<(u64, u64)>,
}

impl Air {
    fn new(frequency: u32) -> Self {
        let since = chrono::Local::now();
        let id = format!("live {}", since.format("%Y-%m-%d %H:%M:%S%.6f"));
        Self { live: LiveRecording::new("Live", frequency), id, since, now_us: 0, now_at: Instant::now(), clock: vec![(0, since)], rows: None, tuned_hz: None, hops: false, close: VecDeque::new(), sessions: Vec::new() }
    }

    /// The time line goes on from where it stood.
    fn go_on(&mut self) {
        self.now_at = Instant::now();
        self.clock.push((self.now_us, chrono::Local::now()));
    }

    /// What time it was at `us` on the time line.
    pub fn time_of(&self, us: u64) -> chrono::DateTime<chrono::Local> {
        let (from, at) = self.clock.iter().rev().find(|c| c.0 <= us).copied().unwrap_or((0, self.since));
        at + chrono::Duration::microseconds((us - from) as i64)
    }

    /// Where receive session `id` starts on the time line; a new one starts now.
    fn base(&mut self, id: u64) -> u64 {
        if let Some((_, base)) = self.sessions.iter().rev().find(|s| s.0 == id) {
            return *base;
        }
        self.sessions.push((id, self.now_us));
        self.now_us
    }

    /// The same for a radio that sends no samples. Its clock is what it heard, added up: it falls behind with
    /// every pulse that is lost, and says nothing before the first. But what it reports has just ended.
    fn base_by_ear(&mut self, o: OnAir) -> u64 {
        self.tick();
        let known = self.sessions.iter().rev().find(|s| s.0 == o.session).map(|s| s.1);
        if let Some(base) = known.filter(|base| (base + o.end_us).abs_diff(self.now_us) < LATE_US) {
            return base;
        }
        let base = self.now_us.saturating_sub(o.end_us);
        self.sessions.push((o.session, base));
        base
    }

    fn reach(&mut self, us: u64) {
        if us > self.now_us {
            (self.now_us, self.now_at) = (us, Instant::now());
        }
    }

    /// Time goes on without samples too.
    fn tick(&mut self) {
        self.reach(self.now_us + self.now_at.elapsed().as_micros() as u64);
    }

    fn add_rows(&mut self, s: &Samples, bins: usize, step: usize, rows: Vec<Row>) {
        self.tuned_hz = Some(s.target_hz);
        let base = self.base(s.session);
        let us = |at: u64| base + (at as f64 / f64::from(s.sample_rate) * 1e6) as u64;
        if self.rows.as_ref().is_none_or(|r| (r.bins, r.rate) != (bins, s.sample_rate)) {
            self.rows = Some(Rows::new(bins, s.sample_rate));
        }
        if let Some(kept) = &mut self.rows {
            if std::mem::replace(&mut kept.hops, self.hops) != self.hops {
                kept.learn_anew();
            }
            for r in rows {
                let at = RowAt { start_us: us(r.at), end_us: us(r.at + step as u64), centre_hz: s.centre_hz, target_hz: s.target_hz, level_db: r.level_db, clipped: r.clipped };
                kept.push(at, &r.db);
            }
        }
        self.reach(us(s.at + (s.bytes.len() / s.format.bytes_per_sample()) as u64));
    }
}

/// What the interface sees of the radio.
pub struct Shared {
    pub state: State,
    /// What there is to listen with; None while it is looked for the first time.
    pub found: Option<Vec<Choice>>,
    pub looking: bool,
    /// Why a kind of radio cannot be used.
    pub problems: Vec<String>,
    /// For the user: what went wrong, and what is worth knowing.
    pub trouble: Vec<String>,
    pub notice: Option<String>,
    /// The radio gives raw samples: a spectrum, and a recording.
    pub samples: bool,
    pub recording: Option<RecordingStatus>,
    /// Recordings that are finished, to be opened.
    pub recorded: Vec<PathBuf>,
    /// The samples that came in last, and whether they are being written into a file.
    pub last: Last,
    pub saving: bool,
    pub air: Air,
    /// What is being sent now, how long it takes (µs) and since when; and what was sent.
    pub sending: Option<(Arc<TxWatch>, u64, Instant)>,
    pub sent: Vec<Sent>,
    /// The codes that have gone out, to be remembered.
    pub codes: Vec<Code>,
    demodulation: Demodulation,
    /// A remote has just been read, and may be pressed again: a radio that hops stays where it is for a while.
    stay: bool,
    /// Receiving ended on its own.
    ended: bool,
    /// How often radios have been looked for.
    searches: u32,
}

enum Command {
    Find,
    Start(Choice, Tuning),
    Stop,
    Tune(Tuning),
    Record(PathBuf),
    EndRecording,
    SaveLast(PathBuf),
    Send(Choice, Message, Tuning, Arc<TxWatch>),
}

/// What to listen with besides the radios on USB, and how they are looked for.
#[derive(Clone)]
pub struct How {
    /// IQ recordings to offer beside the radios, one for each radio there is, and how fast they are played (1: as they were
    /// recorded).
    pub play: Vec<PathBuf>,
    pub speed: f64,
    pub discover: fn() -> Discovery,
    /// For the tests: what is sent goes here, and to no radio.
    pub sink: Option<Sender<Message>>,
}

impl Default for How {
    fn default() -> Self {
        Self { play: Vec::new(), speed: 1.0, discover: || discover(&RadioKind::ALL, None), sink: None }
    }
}

/// The interface's side of the radio.
pub struct Radio {
    shared: Arc<Mutex<Shared>>,
    /// The gains as they were last sent to the radio.
    gains: Cell<(u32, u32, bool)>,
    commands: Option<Sender<Command>>,
    control: Option<JoinHandle<()>>,
    pub tuning: Tuning,
    /// Which of the found ones to use, and its name: it is chosen again when it is found again.
    pub chosen: usize,
    pub wanted: String,
    searches: u32,
    /// Radios that are used beside this one: another is taken when none is asked for by name.
    pub avoid: Vec<String>,
    playback: Option<PathBuf>,
    /// The recording is to be played as soon as it is on the list.
    play: bool,
    /// What is sent goes to no radio ([`How::sink`]).
    pretends: bool,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

impl Radio {
    /// `wanted`: the name of the radio used last.
    pub fn new(ctx: &Context, tuning: Tuning, wanted: String, how: How) -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            state: State::Off,
            found: None,
            looking: false,
            problems: Vec::new(),
            trouble: Vec::new(),
            notice: None,
            samples: true,
            recording: None,
            recorded: Vec::new(),
            last: Last::default(),
            saving: false,
            air: Air::new(tuning.frequency),
            sending: None,
            sent: Vec::new(),
            codes: Vec::new(),
            demodulation: tuning.demodulation,
            stay: false,
            ended: false,
            searches: 0,
        }));
        let (commands, inbox) = channel();
        let (theirs, ctx, playback) = (shared.clone(), ctx.clone(), how.play.first().cloned());
        let pretends = how.sink.is_some();
        let control = std::thread::Builder::new().name("radio".into()).spawn(move || control(&inbox, &theirs, &ctx, &how)).ok();
        Self { gains: Cell::new((tuning.lna, tuning.vga, tuning.amp)), shared, commands: Some(commands), control, tuning, chosen: 0, wanted, searches: 0, avoid: Vec::new(), pretends, play: playback.is_some(), playback }
    }

    pub fn shared(&self) -> MutexGuard<'_, Shared> {
        lock(&self.shared)
    }

    fn send(&self, c: Command) {
        if let Some(to) = &self.commands {
            let _ = to.send(c);
        }
    }

    /// Look for the radios that are plugged in.
    pub fn find(&self) {
        let mut s = self.shared();
        if s.looking || s.state != State::Off {
            return;
        }
        s.looking = true;
        if let Some(p) = &self.playback {
            s.found.get_or_insert_with(|| vec![Choice::Playback(p.clone())]);
        }
        drop(s);
        self.send(Command::Find);
    }

    /// Use the radio `i` of the found ones.
    pub fn choose(&mut self, i: usize) {
        self.chosen = i;
        self.remember();
    }

    /// The chosen radio is the one to use next time. A recording that is played is not.
    fn remember(&mut self) {
        if let Some(radio @ Choice::Radio(_)) = self.choice() {
            self.wanted = radio.name();
        }
    }

    /// Once radios have been looked for: the one used last, if it is there.
    pub fn settle(&mut self) {
        let (searches, place) = {
            let mut s = self.shared();
            // While something is sent nothing is heard, and time goes on.
            if s.sending.is_some() {
                s.air.tick();
            }
            (s.searches, s.found.as_ref().and_then(|f| f.iter().position(|c| c.name() == self.wanted)))
        };
        if searches != self.searches {
            self.searches = searches;
            match place {
                Some(i) => self.chosen = i,
                None => self.take_free(),
            }
            if std::mem::take(&mut self.play) {
                let at = self.shared().found.iter().flatten().position(|c| matches!(c, Choice::Playback(_)));
                self.chosen = at.unwrap_or(0);
                self.toggle();
            }
        }
    }

    /// Choose a radio that is not used beside this one; the first if there is none.
    pub fn take_free(&mut self) {
        let free = self.shared().found.as_ref().and_then(|f| f.iter().position(|c| !self.avoid.contains(&c.name())));
        self.chosen = free.unwrap_or(0);
    }

    /// What there is to listen with, as it is chosen.
    pub fn choice(&self) -> Option<Choice> {
        self.shared().found.as_ref().and_then(|f| f.get(self.chosen).cloned())
    }

    /// The frequency that is listened to, or will be.
    pub fn frequency(&self) -> u32 {
        let played = matches!(self.choice(), Some(Choice::Playback(_)));
        let s = self.shared();
        s.air.tuned_hz.filter(|_| played || s.state == State::On).unwrap_or(self.tuning.frequency)
    }

    /// It goes over several frequencies in turn, or will.
    pub fn hops(&self) -> bool {
        self.tuning.hop_plan().is_some() && self.choice().is_some_and(|c| c.can_hop())
    }

    /// Where it listens, in a few words. (While it hops the frequency changes too fast to be read.)
    pub fn place(&self) -> String {
        match self.tuning.hop_plan().filter(|_| self.hops()) {
            Some(plan) => format!("Hopping over {} frequencies", plan.frequencies.len()),
            None => format!("{} MHz", mhz(self.frequency())),
        }
    }

    /// Start receiving, or stop.
    pub fn toggle(&mut self) {
        let state = self.shared().state;
        match state {
            State::On => {
                self.shared().state = State::Stopping;
                self.send(Command::Stop);
            }
            State::Off => {
                if let Some(choice) = self.choice() {
                    self.remember();
                    self.shared().state = State::Starting;
                    self.send(Command::Start(choice, self.tuning.clone()));
                }
            }
            State::Starting | State::Stopping => {}
        }
    }

    /// The tuning was changed: a radio that is on follows.
    pub fn tuned(&self) {
        let mut s = self.shared();
        s.demodulation = self.tuning.demodulation;
        let gains = (self.tuning.lna, self.tuning.vga, self.tuning.amp);
        if self.gains.replace(gains) != gains {
            if let Some(rows) = &mut s.air.rows {
                rows.learn_anew();
            }
        }
        let on = s.state != State::Off;
        drop(s);
        if on {
            self.send(Command::Tune(self.tuning.clone()));
        }
    }

    /// Why nothing can be sent now; None: it can.
    pub fn send_problem(&self) -> Option<String> {
        let s = self.shared();
        // (A code that has gone out is remembered first, or it could go out once more.)
        if s.sending.is_some() || !s.codes.is_empty() {
            return Some("Something is being sent.".into());
        }
        if s.recording.is_some() {
            return Some("The radio is recording. It cannot do both.".into());
        }
        if matches!(s.state, State::Starting | State::Stopping) {
            return Some("The radio is starting or stopping.".into());
        }
        if self.pretends {
            return None;
        }
        match s.found.as_ref().and_then(|f| f.get(self.chosen)) {
            _ if s.looking || s.found.is_none() => Some("Looking for radios.".into()),
            None => Some("No radio is plugged in. A HackRF or a Flipper Zero can send.".into()),
            Some(Choice::Playback(_)) => Some("A played recording cannot send. Choose a radio on Live.".into()),
            Some(c) if c.kind().is_some_and(RadioKind::can_transmit) => None,
            Some(c) => Some(format!("{} only receives. A HackRF or a Flipper Zero can send.", c.name())),
        }
    }

    /// Send it now. While the radio listens it stops for that, and goes on afterwards.
    pub fn send_message(&mut self, m: Message) -> Result<(), String> {
        if let Some(why) = self.send_problem().or_else(|| m.problem()) {
            return Err(why);
        }
        let choice = self.choice().unwrap_or(Choice::Playback(PathBuf::new()));
        let watch = Arc::new(TxWatch::default());
        self.shared().sending = Some((watch.clone(), m.air_us(), Instant::now()));
        self.send(Command::Send(choice, m, self.tuning.clone(), watch));
        Ok(())
    }

    /// End what is being sent.
    pub fn stop_sending(&self) {
        if let Some((watch, ..)) = &self.shared().sending {
            watch.stop();
        }
    }

    pub fn record(&self, path: PathBuf) {
        self.send(Command::Record(path));
    }

    pub fn end_recording(&self) {
        self.send(Command::EndRecording);
    }

    /// Write the samples that came in last into the folder `into`, as a recording.
    pub fn save_last(&self, into: PathBuf) {
        self.shared().saving = true;
        self.send(Command::SaveLast(into));
    }

    /// Forget what was heard.
    pub fn clear(&self) {
        let mut s = self.shared();
        let sessions = std::mem::take(&mut s.air.sessions);
        s.air = Air { hops: s.air.hops, ..Air::new(self.tuning.frequency) };
        s.last.clear();
        // The session that is running goes on from here.
        if let Some((id, _)) = sessions.last().filter(|_| s.state != State::Off) {
            s.air.sessions.push((*id, 0));
        }
    }
}

#[cfg(test)]
impl Radio {
    /// It hears samples as if a radio sent them, hopping or not, while it is said to be on.
    pub fn pretend_to_hear(&self, ctx: &Context, hops: bool) -> Tap {
        let mut s = self.shared();
        (s.state, s.samples, s.air.hops) = (State::On, true, hops);
        drop(s);
        tap(self.shared.clone(), ctx.clone())
    }
}

impl Drop for Radio {
    /// The radio is stopped and closed before the program ends.
    fn drop(&mut self) {
        self.stop_sending();
        self.commands = None;
        if let Some(c) = self.control.take() {
            let _ = c.join();
        }
    }
}

/// What is receiving.
enum Source {
    Radio(RadioDevice),
    Playback(Playback),
}

struct Run {
    source: Source,
    worker: Option<JoinHandle<()>>,
}

fn control(inbox: &Receiver<Command>, shared: &Arc<Mutex<Shared>>, ctx: &Context, how: &How) {
    let speed = how.speed;
    let mut run: Option<Run> = None;
    let mut writer: Option<JoinHandle<()>> = None;
    loop {
        // While a radio is on, the size of its recording and the time go on.
        let command = if run.is_some() { inbox.recv_timeout(Duration::from_millis(100)) } else { inbox.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match command {
            Ok(Command::Find) => find(shared, how.discover),
            Ok(Command::Start(choice, tuning)) => {
                end(run.take(), shared);
                match begin(&choice, &tuning, shared, ctx, speed) {
                    Ok(r) => {
                        run = Some(r);
                        lock(shared).state = State::On;
                    }
                    Err(e) => {
                        let mut s = lock(shared);
                        s.trouble.push(format!("{} did not start. {e:#}", choice.name()));
                        s.state = State::Off;
                    }
                }
            }
            Ok(Command::Stop) => {
                end(run.take(), shared);
                lock(shared).state = State::Off;
            }
            Ok(Command::Tune(t)) => {
                if let Some(Run { source: Source::Radio(r), .. }) = &mut run {
                    let hops = r.supports_hopping() && t.hop_plan().is_some();
                    // A recording has one frequency: it ends when the radio goes to another.
                    if hops || r.rx_frequency() != t.frequency {
                        recorded(r.stop_recording(), shared);
                    }
                    lock(shared).air.hops = hops;
                }
                match run.as_mut().map(|r| r.source.tune(&t, false)) {
                    Some(Ok(Some(notice))) => lock(shared).notice = Some(notice),
                    Some(Err(e)) => lock(shared).trouble.push(format!("The radio could not be set. {e:#}")),
                    Some(Ok(None)) | None => {}
                }
            }
            Ok(Command::Record(path)) => {
                if let Some(Run { source: Source::Radio(r), .. }) = &mut run {
                    if let Err(e) = start_recording(r, path) {
                        lock(shared).trouble.push(format!("The recording did not start. {e:#}"));
                    }
                }
            }
            Ok(Command::EndRecording) => {
                if let Some(Run { source: Source::Radio(r), .. }) = &mut run {
                    let done = r.stop_recording();
                    recorded(done, shared);
                }
            }
            Ok(Command::SaveLast(into)) => writer = save_last(into, shared, ctx),
            Ok(Command::Send(choice, m, tuning, watch)) => transmit(&choice, &m, &tuning, &watch, run.as_mut(), shared, how),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                end(run.take(), shared);
                if let Some(w) = writer {
                    let _ = w.join();
                }
                return;
            }
        }
        let over = match &mut run {
            None => false,
            Some(Run { source: Source::Playback(p), .. }) => p.is_over(),
            Some(Run { source: Source::Radio(r), .. }) => {
                let done = r.take_ended_recording();
                recorded(done, shared);
                let status = r.recording_status();
                let mut s = lock(shared);
                if std::mem::take(&mut s.stay) {
                    r.hop_pause(DECODE_PAUSE_DWELLS as u32);
                }
                s.recording = status;
                if !s.samples {
                    s.air.tick();
                }
                std::mem::take(&mut s.ended)
            }
        };
        if over {
            end(run.take(), shared);
            lock(shared).state = State::Off;
        }
        ctx.request_repaint();
    }
}

/// Send `m` with the radio that listens, or open the chosen one for it.
fn transmit(choice: &Choice, m: &Message, tuning: &Tuning, watch: &Arc<TxWatch>, run: Option<&mut Run>, shared: &Mutex<Shared>, how: &How) {
    let start_us = {
        let mut s = lock(shared);
        // The time line stands still while no radio is on.
        if run.is_none() {
            s.air.go_on();
        }
        s.air.tick();
        s.air.now_us
    };
    let settings = TxSettings { modulation: m.modulation, vga_gain: tuning.power.vga.min(47), amp: tuning.power.amp };
    let listening = run.and_then(|r| if let Source::Radio(r) = &mut r.source { Some(r) } else { None });
    let result = match (&how.sink, listening, choice) {
        (Some(sink), ..) => {
            pretend(m, watch, how.speed);
            sink.send(m.clone()).map_err(|e| anyhow::anyhow!("{e}"))
        }
        (None, Some(r), _) => r.transmit_watched(&m.pulses, m.frequency, &settings, Some(REST_US), watch),
        (None, None, Choice::Radio(found)) => {
            let (events, said) = channel();
            let sent = match open(found, events, tuning, None) {
                Some(mut r) => r.transmit_watched(&m.pulses, m.frequency, &settings, Some(REST_US), watch),
                None => Err(anyhow::anyhow!("This KAT-GUI was built without HackRF support.")),
            };
            // Such as that a Flipper has no external radio, and used its own.
            for event in said.try_iter() {
                if let RadioEvent::Notice(text) = event {
                    lock(shared).notice = Some(text);
                }
            }
            sent
        }
        (None, None, Choice::Playback(_)) => Err(anyhow::anyhow!("There is no radio.")),
    };
    let mut s = lock(shared);
    s.air.tick();
    s.sending = None;
    match result {
        Ok(()) => {
            let long = if watch.is_stopped() { (m.air_us() as f32 * watch.share()) as u64 } else { m.air_us() };
            // It began once the radio had been set up: it has just ended.
            let end_us = s.air.now_us;
            // One that was stopped may have been heard: it is not sent again.
            s.codes.extend(m.code.as_deref().filter(|_| !watch.is_stopped() || watch.share() > 0.0).cloned());
            s.sent.push(Sent { what: m.what.clone(), at: chrono::Local::now(), frequency: m.frequency, start_us: end_us.saturating_sub(long).max(start_us), end_us, stopped: watch.is_stopped() });
        }
        Err(e) => s.trouble.push(format!("It was not sent. {e:#}")),
    }
}

/// A radio that was found, set as far as it has to be before it is used. None: this program has no driver for it.
fn open(found: &FoundRadio, events: Sender<RadioEvent>, tuning: &Tuning, preset: Option<&str>) -> Option<RadioDevice> {
    Some(match RadioDevice::new(found, events, preset, false)? {
        RadioDevice::Flipper(f) => RadioDevice::Flipper(f.with_radio(tuning.flipper_radio())),
        r => r,
    })
}

/// As long as sending `m` would take, at `speed`.
fn pretend(m: &Message, watch: &TxWatch, speed: f64) {
    let long = m.air_us() as f64 / speed;
    let began = Instant::now();
    while !watch.is_stopped() && (began.elapsed().as_micros() as f64) < long {
        watch.tell(began.elapsed().as_micros() as usize, long as usize);
        std::thread::sleep(Duration::from_millis(2));
    }
    if !watch.is_stopped() {
        watch.tell(1, 1);
    }
}

fn find(shared: &Mutex<Shared>, discover: fn() -> Discovery) {
    let found = discover();
    let mut s = lock(shared);
    let mut all: Vec<Choice> = found.radios.into_iter().map(Choice::Radio).collect();
    all.extend(s.found.take().into_iter().flatten().filter(|c| matches!(c, Choice::Playback(_))));
    s.found = Some(all);
    s.problems = found.problems;
    s.looking = false;
    s.searches += 1;
}

fn begin(choice: &Choice, tuning: &Tuning, shared: &Arc<Mutex<Shared>>, ctx: &Context, speed: f64) -> anyhow::Result<Run> {
    let (events, inbox) = channel();
    let mut source = match choice {
        Choice::Radio(found) => {
            let preset = Some(tuning.preset.trim()).filter(|p| !p.is_empty());
            let device = open(found, events, tuning, preset);
            Source::Radio(device.ok_or_else(|| anyhow::anyhow!("This KAT-GUI was built without HackRF support."))?)
        }
        Choice::Playback(path) => Source::Playback(Playback::new(path, events, speed)?),
    };
    {
        let mut s = lock(shared);
        (s.samples, s.air.hops) = match &source {
            Source::Radio(r) => (r.supports_recording(), r.supports_hopping() && tuning.hop_plan().is_some()),
            Source::Playback(_) => (true, false),
        };
        (s.ended, s.notice) = (false, None);
    }
    let (theirs, their_ctx) = (shared.clone(), ctx.clone());
    let worker = std::thread::Builder::new().name("decoders".into()).spawn(move || hear(&inbox, &theirs, &their_ctx))?;
    let tap = tap(shared.clone(), ctx.clone());
    source.tune(tuning, true)?;
    match &mut source {
        Source::Radio(r) => {
            r.set_tap(Some(tap));
            r.start_receiving(tuning.frequency)?;
            if r.supports_hopping() {
                r.set_hopping(tuning.hop_plan());
            }
        }
        Source::Playback(p) => p.start(tap)?,
    }
    // However long the radio was off.
    lock(shared).air.go_on();
    Ok(Run { source, worker: Some(worker) })
}

/// Stop and close what is receiving, and wait until everything it heard is on the time line.
fn end(run: Option<Run>, shared: &Mutex<Shared>) {
    let Some(mut run) = run else { return };
    if let Source::Radio(r) = &mut run.source {
        if let Err(e) = r.stop_receiving() {
            lock(shared).trouble.push(format!("The radio did not stop cleanly. {e:#}"));
        }
        recorded(r.take_ended_recording(), shared);
    }
    drop(run.source);
    if let Some(w) = run.worker.take() {
        let _ = w.join();
    }
    lock(shared).recording = None;
}

fn recorded(done: Option<RecordingSummary>, shared: &Mutex<Shared>) {
    let Some(done) = done else { return };
    let mut s = lock(shared);
    s.recording = None;
    if let Some(e) = done.error {
        s.trouble.push(format!("The recording {} is not complete: {e}", done.path.display()));
    } else if done.dropped_buffers > 0 {
        s.trouble.push(format!("The disk was too slow: the recording {} has {} gaps", done.path.display(), done.dropped_buffers));
    }
    if done.bytes > 0 {
        s.recorded.push(done.path);
    }
}

/// Write the samples that came in last, on a thread of its own: there can be 128 MB of them.
fn save_last(into: PathBuf, shared: &Arc<Mutex<Shared>>, ctx: &Context) -> Option<JoinHandle<()>> {
    let last = lock(shared).last.clone();
    let (theirs, their_ctx) = (shared.clone(), ctx.clone());
    let writer = std::thread::Builder::new().name("last samples".into()).spawn(move || {
        let done = last.write(&into);
        let mut s = lock(&theirs);
        s.saving = false;
        match done {
            Ok(path) => s.recorded.push(path),
            Err(e) => s.trouble.push(format!("The last seconds were not saved. {e}")),
        }
        drop(s);
        their_ctx.request_repaint();
    });
    if writer.is_err() {
        lock(shared).saving = false;
    }
    writer.ok()
}

/// Record into the folder `into`, under a name that says how the samples were taken.
fn start_recording(r: &mut RadioDevice, into: PathBuf) -> anyhow::Result<()> {
    anyhow::ensure!(r.hop_state().is_none(), "The radio is hopping, and a recording has one frequency.");
    let (rate, target) = (r.sample_rate(), r.rx_frequency());
    let name = recording_file_name(lo_for(target, rate), rate, target, r.iq_format());
    r.start_recording(kat_core::export::unique_path(&into.join(name)))
}

impl Source {
    /// Set the radio as `t` says; `first`: it is not receiving yet. What the user should know of it.
    fn tune(&mut self, t: &Tuning, first: bool) -> anyhow::Result<Option<String>> {
        let Source::Radio(r) = self else { return Ok(None) };
        r.set_lna_gain(t.lna)?;
        r.set_vga_gain(t.vga)?;
        r.set_amp_enable(t.amp)?;
        if first {
            return Ok(None);
        }
        let mut notice = None;
        if let RadioDevice::Flipper(f) = r {
            if f.radio() != t.flipper_radio() {
                notice = Some(format!("Flipper: {}", f.set_radio(t.flipper_radio())?));
            }
            let preset = Some(t.preset.trim().to_string()).filter(|p| !p.is_empty());
            if f.preset() != preset.as_deref() {
                f.set_preset(preset)?;
            }
        }
        // Hopping is set before the frequency: a plan the user just switched off leaves the radio on the frequency shown.
        if r.supports_hopping() {
            r.set_hopping(t.hop_plan());
        }
        if t.hop_plan().is_none() && r.rx_frequency() != t.frequency {
            r.set_frequency(t.frequency)?;
        }
        Ok(notice)
    }
}

/// Turns the samples on their way in into rows of spectrum, and holds on to the last of them.
fn tap(shared: Arc<Mutex<Shared>>, ctx: Context) -> Tap {
    let mut spectrum: Option<(u32, usize, LiveSpectrum)> = None;
    let mut spare: Option<Vec<u8>> = None;
    Box::new(move |s: &Samples| {
        if spectrum.as_ref().is_none_or(|x| x.0 != s.sample_rate) {
            // As fine as the time for a row allows: eight transforms fill one.
            let fits = f64::from(s.sample_rate) / ROWS_A_SECOND / 8.0;
            let bins = BINS.min(1 << (fits.log2().floor() as u32).clamp(6, 16));
            spectrum = Some((s.sample_rate, bins, LiveSpectrum::new(s.sample_rate, bins, ROWS_A_SECOND, s.centre_hz != s.target_hz)));
        }
        let Some((_, bins, live)) = &mut spectrum else { return };
        let rows = live.push(s.bytes, s.format, s.at);
        let mut block = spare.take().unwrap_or_default();
        block.clear();
        block.extend_from_slice(s.bytes);
        let mut to = lock(&shared);
        to.air.add_rows(s, *bins, live.step(), rows);
        spare = to.last.push(s, block);
        drop(to);
        ctx.request_repaint();
    })
}

/// Reads what the radio hears, until it is closed.
fn hear(inbox: &Receiver<RadioEvent>, shared: &Mutex<Shared>, ctx: &Context) {
    for event in inbox {
        let mut s = lock(shared);
        match event {
            RadioEvent::SignalCaptured(c) => {
                let s = &mut *s;
                let iq = c.iq.clone();
                let base = match c.on_air {
                    None => s.air.now_us,
                    Some(o) if s.samples => s.air.base(o.session),
                    Some(o) => s.air.base_by_ear(o),
                };
                let read = s.air.live.recording().frames.len();
                // The pipeline keeps a little of what was before the burst, and after it.
                let start_us = c.on_air.map_or(0.0, |o| (o.start_us as f64 - IQ_GUARD_S * 1e6).max(0.0)) + base as f64;
                if let Some(burst) = s.air.live.hear(c, base, s.demodulation.only()) {
                    if let Some(iq) = iq {
                        s.air.close.push_back(Close { burst, iq, start_us });
                        if s.air.close.len() > CLOSE {
                            s.air.close.pop_front();
                        }
                    }
                }
                s.stay |= s.air.live.recording().frames.len() > read;
            }
            RadioEvent::Error(e) => {
                s.trouble.push(format!("Receiving stopped. {e}"));
                s.ended = true;
            }
            RadioEvent::Notice(text) => s.notice = Some(text),
        }
        drop(s);
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kat_core::capture::{Capture, StoredLevelDuration};

    /// The noise is what is there nearly always: a press does not raise it, another gain does at once.
    #[test]
    fn the_noise_follows_the_gain_and_not_a_press() {
        let mut rows = Rows::new(64, 2_000_000);
        let push = |rows: &mut Rows, db: f32, n: usize| (0..n).for_each(|_| rows.push(RowAt { centre_hz: 433_920_000, ..RowAt::default() }, &[db; 64]));
        push(&mut rows, -90.0, 100);
        assert_eq!(rows.quiet_db(), -90.0);
        push(&mut rows, -50.0, 30);
        assert!(rows.quiet_db() < -87.0, "{}", rows.quiet_db());
        push(&mut rows, -90.0, 60);
        rows.learn_anew();
        push(&mut rows, -70.0, LEARNING as usize);
        assert!((rows.quiet_db() + 70.0).abs() < 1.0 && rows.peak[0] == -70.0, "{}", rows.quiet_db());
        rows.learn_anew();
        push(&mut rows, -95.0, LEARNING as usize);
        assert!((rows.quiet_db() + 95.0).abs() < 1.0, "{}", rows.quiet_db());
    }

    /// While the radio hops the screens count from the frequency it is on: the band stays the same, the peaks and the noise
    /// are those of all of them together, and a place in the picture is still a frequency.
    #[test]
    fn the_rows_of_a_hopping_radio_lie_beside_each_other() {
        let mut rows = Rows::new(64, 2_000_000);
        rows.hops = true;
        let on = [315_000_000u32, 433_920_000, 868_350_000];
        let mut bands = Vec::new();
        for n in 0..30u64 {
            let target = on[(n / 3 % 3) as usize];
            let mut db = [-90.0; 64];
            if n == 4 {
                db[40] = -30.0;
            }
            rows.push(RowAt { start_us: n * 1_000, end_us: (n + 1) * 1_000, centre_hz: target - 250_000, target_hz: target, ..RowAt::default() }, &db);
            bands.push(rows.band());
        }
        assert!(bands.iter().all(|b| *b == View { start: -1_250_000.0, width: 2_000_000.0 }), "{bands:?}");
        assert_eq!((rows.peak[40], rows.peak[39]), (-30.0, -90.0), "a hop does not forget the peaks");
        assert_eq!([500.0, 4_500.0, 7_500.0, 29_900.0, 90_000.0].map(|us| rows.zero_at(us)), [on[0], on[1], on[2], on[0], on[0]].map(f64::from));
        // On one frequency again: that one, and what was heard on it.
        rows.hops = false;
        rows.push(RowAt { start_us: 30_000, end_us: 31_000, centre_hz: 314_750_000, target_hz: 315_000_000, ..RowAt::default() }, &[-90.0; 64]);
        assert_eq!((rows.band().start, rows.zero_at(4_500.0)), (313_750_000.0, 0.0));
        rows.push(RowAt { start_us: 31_000, end_us: 32_000, centre_hz: 433_670_000, target_hz: 433_920_000, ..RowAt::default() }, &[-90.0; 64]);
        assert_eq!(rows.peak[40], -90.0, "another frequency has peaks of its own");
    }

    /// The radio was off for an hour between two presses.
    #[test]
    fn the_time_of_a_press() {
        let mut air = Air::new(433_920_000);
        let ago = |minutes: i64| chrono::Local::now() - chrono::Duration::minutes(minutes);
        air.clock = vec![(0, ago(90)), (0, ago(80)), (5_000_000, ago(20))];
        assert_eq!(air.time_of(2_000_000), air.clock[1].1 + chrono::Duration::seconds(2));
        assert_eq!(air.time_of(7_500_000), air.clock[2].1 + chrono::Duration::milliseconds(2_500));
        air.now_us = 9_000_000;
        air.go_on();
        assert!(air.clock.last().unwrap().0 == 9_000_000 && (chrono::Local::now() - air.time_of(9_000_000)).num_milliseconds() < 1_000);
    }

    /// The external radio of a Flipper is asked for from its first use on, for receiving and for sending. (None is opened.)
    #[test]
    fn a_flipper_uses_the_radio_that_was_chosen() {
        let found = FoundRadio::flipper("/dev/there-is-none".into(), None);
        for external in [false, true] {
            let (events, _) = channel();
            let t = Tuning { external, ..Tuning::default() };
            let Some(RadioDevice::Flipper(f)) = open(&found, events, &t, Some("F4")) else { panic!("no Flipper") };
            assert_eq!((f.radio() == RadioChoice::External, f.preset(), f.is_connected()), (external, Some("F4"), false));
        }
        // Settings of an earlier version do not say.
        assert!(!serde_json::from_str::<Tuning>(r#"{"frequency": 315000000}"#).unwrap().external);
    }

    /// A hop plan is made only when hopping is on and there are at least two frequencies.
    #[test]
    fn a_hop_plan_needs_two_frequencies() {
        let mut t = Tuning::default();
        assert!(!t.hop && t.hop_plan().is_none() && t.hop_frequencies.len() >= 2);
        t.hop = true;
        let plan = t.hop_plan().expect("the default list hops");
        assert!(plan.frequencies.len() >= 2 && plan.dwell_ms == DEFAULT_DWELL_MS);
        for one in [vec![433_920_000], vec![433_920_000; 2], vec![]] {
            t.hop_frequencies = one;
            assert!(t.hop_plan().is_none(), "one frequency is no hop");
        }
        // The settings carry it from one run to the next.
        let back: Tuning = serde_json::from_str(&serde_json::to_string(&Tuning { hop: true, hop_dwell_ms: 250, hop_frequencies: vec![315_000_000, 433_920_000], ..Tuning::default() }).unwrap()).unwrap();
        assert_eq!((back.hop, back.hop_dwell_ms, back.hop_frequencies.len()), (true, 250, 2));
    }

    /// A Flipper reports pulses on a clock of its own, and sends no samples to set it by.
    #[test]
    fn presses_of_a_radio_without_samples_are_where_they_were_heard() {
        let none = || Discovery { radios: Vec::new(), problems: Vec::new() };
        let ctx = Context::default();
        let mut radio = Radio::new(&ctx, Tuning::default(), String::new(), How { discover: none, ..How::default() });
        assert!(radio.send_problem().is_some(), "without a radio nothing is sent");
        let m = Message { pulses: vec![LevelDuration::new(true, 500)], frequency: 433_920_000, modulation: TxModulation::Ook, what: "Test".into(), code: None };
        assert!(radio.send_message(m.clone()).is_err() && m.problem().is_none());
        assert!(Message { frequency: 43_392_000, ..m.clone() }.problem().is_some() && Message { pulses: Vec::new(), ..m.clone() }.problem().is_some());
        assert!(Message { pulses: vec![LevelDuration::new(true, 61_000_000)], ..m }.problem().is_some());
        let heard = |now_us: u64, session: u64, end_us: u64| {
            {
                let mut s = radio.shared();
                s.samples = false;
                (s.air.now_us, s.air.now_at) = (now_us, Instant::now());
            }
            // 40 ms of pulses, then the pause that ended them.
            let mut pairs = [StoredLevelDuration { level: true, duration_us: 500 }, StoredLevelDuration { level: false, duration_us: 500 }].repeat(40);
            pairs.push(StoredLevelDuration { level: false, duration_us: 100_000 });
            let mut c = Capture::from_pairs_with_rf(0, 433_920_000, pairs, Some(RfModulation::AM));
            let start_us = end_us - 140_000;
            c.on_air = Some(OnAir { session, start_us, end_us, signal_us: start_us });
            let (to, inbox) = channel();
            to.send(RadioEvent::SignalCaptured(c)).unwrap();
            drop(to);
            hear(&inbox, &radio.shared, &ctx);
            let s = radio.shared();
            let b = s.air.live.recording().bursts.last().unwrap().clone();
            assert!(s.air.now_us < now_us + 100_000, "time goes on by itself");
            (b.start_us, b.end_us)
        };
        let near = |(start, end): (u64, u64), at: u64| start.abs_diff(at) < 60_000 && (39_000..=40_000).contains(&(end - start));
        // The first press, 6.4 s after the start by the Flipper's clock and 7 s by ours.
        assert!(near(heard(7_000_000, 1, 6_400_000), 6_860_000));
        // On the same clock from there on, though this one is reported 0.3 s late.
        assert!(near(heard(10_300_000, 1, 9_400_000), 9_860_000));
        // Pulses were lost: its clock has fallen 5 s behind.
        assert!(near(heard(20_000_000, 1, 14_100_000), 19_860_000));
        // Stopped and started again.
        assert!(near(heard(30_000_000, 2, 1_000_000), 29_860_000));
    }
}
