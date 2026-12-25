//! The protocol encoders, the way KAT and KAT Mobile drive them: the next rolling code of a captured
//! remote, a chosen button, or a Replay rebuilt from a key file.
//!
//! kat-core holds the per-protocol encoders and [`protocols::transmission`] /
//! [`protocols::transmission_native`]. The glue around them — which frame the upload carries, whether
//! the code rolled, how it is named — the desktop keeps in its `app/tx.rs` and Mobile in
//! `native/src/mobile_tx.rs`; this is the third copy, so the three send the same codes. The Edit
//! screen's send panel is the one caller ([`crate::edit`]); what a code goes on from is
//! [`crate::codes`]'.

use kat_core::capture::Capture;
use kat_core::protocols::info::Category;
use kat_core::protocols::{
    self, counter_moved, frame_button_name, gate_buttons, is_keeloq_non_car, other_button, protocol_info, DecodedSignal,
    OtherButton, ProtocolRegistry, CAR_COMMANDS,
};
use kat_core::radio::LevelDuration;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// Going on from an old press code by code ([`that_button`]) takes no longer than this: hundreds of them.
const LONGEST: Duration = Duration::from_millis(600);

/// The transmit side's own registry: [`sent_frame`] feeds a decoder, which must stay apart from the
/// one a live radio decodes with, so decoding what was just sent never cuts across a frame coming in.
fn tx_engine() -> MutexGuard<'static, ProtocolRegistry> {
    static TX_ENGINE: OnceLock<Mutex<ProtocolRegistry>> = OnceLock::new();
    TX_ENGINE.get_or_init(|| Mutex::new(ProtocolRegistry::new())).lock().unwrap_or_else(|e| e.into_inner())
}

/// A button the menu offers for a capture: its code and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub code: u8,
    pub label: String,
}

/// What a captured remote can be sent, beside sending the recorded pulses as they were (Replay).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actions {
    /// The protocol's encoder builds this remote's codes: "Send next code" and the buttons below
    /// send fresh frames. False for a decode-only protocol, a remote whose key or seed KAT does not
    /// know, and one KAT can only replay ([`replay_only`]).
    pub encodes: bool,
    /// Its code is another one with every press. A fixed code has no next one: it is sent again.
    pub rolls: bool,
    /// The buttons to show: a gate / garage remote's own, or a car remote with native buttons
    /// (Fiat V1's Close / Trunk / Lock / Unlock); otherwise KAT's generic car commands. Empty when
    /// nothing can be encoded — "Send next code" then sends the captured button's next code alone.
    pub buttons: Vec<Button>,
    /// Why the encoder sends nothing, when it does not ([`encodes`](Self::encodes) is false): shown
    /// quiet in the panel so the Replay path (send the signal as recorded) is the obvious next step.
    pub refusal: Option<String>,
    /// What it lacks is the remote's key, and a search can find that in several presses ([`crate::recover`]).
    pub recoverable: bool,
}

/// Which code to build ([`build`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// "Send next code": the next rolling code of the button of the press on screen.
    Next,
    /// A chosen button: one of the remote's own, or a car command.
    Button(u8),
}

/// What a code is built from.
pub struct Order<'a> {
    /// The protocol as it was decoded (a display name such as "KeeLoq (DoorHan)").
    pub protocol: &'a str,
    /// The remote's newest code, which the next one goes on from ([`crate::codes`]).
    pub from: &'a DecodedSignal,
    /// The press on screen, whose button "Send next code" sends. None: the button of `from`.
    pub like: Option<&'a DecodedSignal>,
    /// One clean frame's own pulses, whose bit clock the upload is timed to; empty when there are none
    /// (a key file), and then it is the encoder's nominal timing.
    pub recorded: &'a [LevelDuration],
    /// How often a key file says its code is sent (its `Repeat` line).
    pub repeat: Option<u32>,
}

/// What [`build`] made: the transmission, the name of the button its frame carries, and that frame as a
/// receiver reads it (None: KAT's decoder does not).
#[derive(Debug)]
pub struct Built {
    pub upload: Vec<LevelDuration>,
    pub label: String,
    pub sent: Option<DecodedSignal>,
    /// The code rolled: the next one goes on from `sent`, so that pressing twice sends two codes.
    pub advanced: bool,
}

/// Whether KAT can only replay the remote that sent `from` (desktop's / Mobile's `hitag2_replay_only`):
/// a HiTag2 remote whose key KAT does not know, whose encoder sends the captured frame unchanged
/// whatever button is asked. Its decode is encoder-capable all the same, so neither the car commands
/// nor "Send next code" are offered for it, and [`build`] refuses them.
fn replay_only(protocol: &str, from: &DecodedSignal) -> bool {
    protocols::hitag2_replay_only(protocol, from)
}

/// A capture's menu: the buttons it can send and whether its codes can be built at all, with the
/// reason when they cannot. `from` is the capture's decode; `supported` and `encoder_capable` come
/// from it as the desktop's `CaptureStatus::EncoderCapable` does. (Slow for some protocols, which try
/// many keys: call it off the interface's thread.)
pub fn actions(protocol: &str, from: &DecodedSignal) -> Actions {
    let supported = tx_engine().get(protocol).is_some_and(|p| p.supports_encoding());
    let replays = replay_only(protocol, from);
    let encodes = from.encoder_capable && supported && !replays;
    if !encodes {
        let recoverable = crate::recover::engine_for(protocol, from).is_some();
        return Actions { encodes, rolls: false, buttons: Vec::new(), refusal: Some(refusal(protocol, from, supported, replays)), recoverable };
    }
    let gate = is_keeloq_non_car(protocol) || protocol_info(protocol).is_some_and(|i| i.category == Category::Gate);
    // A gate / garage / barrier / alarm remote, or a car remote with its own native buttons
    // (Fiat V1, whose 0x1 Close no generic command reaches), lists those; every other car remote
    // gets KAT's generic car commands. Native codes go through `encode_button` ([build]).
    let native = gate_buttons::tx_buttons(protocol, from);
    let buttons = if gate || !native.is_empty() {
        native.into_iter().map(|code| Button { code, label: gate_buttons::button_label(protocol, code).to_string() }).collect()
    } else {
        CAR_COMMANDS.iter().map(|&(code, label)| Button { code, label: label.to_string() }).collect()
    };
    // Whether there is a next code is seen by building it.
    let mut registry = tx_engine();
    let order = Order { protocol, from, like: None, recorded: &[], repeat: None };
    let like = as_kat(protocol, from);
    let next = next_of(&mut registry, &order, &like, &like, None);
    let rolls = next.and_then(|(_, sent)| sent).is_some_and(|sent| advances(&registry, protocol, from, &sent));
    Actions { encodes, rolls, buttons, refusal: None, recoverable: false }
}

/// How far a remote's counter moves with a press: below 0 for one that counts down.
pub fn step(protocol: &str, from: &DecodedSignal) -> i32 {
    tx_engine().get(protocol).map_or(1, |p| p.counter_step(from))
}

/// The decode as KAT's `Capture::decoded_signal` hands it to an encoder: with its display name, which
/// says of a KeeLoq remote whose key it is, and of a Ford V1 one that it is Jaguar Land Rover's.
fn as_kat(protocol: &str, from: &DecodedSignal) -> DecodedSignal {
    DecodedSignal { encoder_capable: true, protocol_display_name: Some(protocol.to_string()), ..from.clone() }
}

/// Why a capture's codes cannot be built, for the panel. A decode-only protocol is receive-only by
/// design; a remote whose key or seed is unknown, or one KAT can only replay, can still be sent as
/// recorded (Replay), which the wording points at.
fn refusal(protocol: &str, from: &DecodedSignal, supported: bool, replays: bool) -> String {
    if !supported {
        return match protocol_info(protocol).map(|i| i.encryption) {
            Some(e) if e.contains("Fixed") => format!("KAT only reads {protocol}. Its code is fixed: the frame below is the same with every press."),
            Some(e) if e.to_lowercase().contains("rolling") => {
                format!("KAT only reads {protocol}: it cannot make a new code for it.")
            }
            _ => format!("KAT only reads {protocol}: its code is encrypted, and KAT cannot make a new one."),
        };
    }
    if replays {
        let name = protocols::info::strip_variant(protocol);
        return if protocols::hitag2_key_known(name, from) || name == "Renault V1 (ARF)" {
            format!("KAT can only replay this {name} remote — send the signal as recorded.")
        } else if protocols::hitag2_hell::newer_fca_fob(name, from) {
            format!(
                "{name} key unknown: KAT can only replay this remote (send the signal as recorded). It is a newer FCA fob (Hitag AES, not HiTag2), whose key cannot be recovered from recordings."
            )
        } else {
            format!("{name} key unknown: KAT can only replay this remote — send the signal as recorded, or recover its key first.")
        };
    }
    // Encoder-capable is false although the protocol has an encoder: KAT has no key or seed for this
    // remote, so it cannot forge its frames.
    format!("KAT cannot build this {protocol} remote's codes: its key or seed is not known. Send the signal as recorded to replay the captured press.")
}

/// How an encoder is asked for a code (KAT's `app/tx.rs` `Encode`): the captured button's next one, a
/// car command, or one of the remote's own buttons by its native code. Only the first two can build a
/// transmission at the remote's own clock (PSA's fast keys, `encode_at_clock`).
#[derive(Clone, Copy)]
enum How {
    Next,
    Command(u8),
    Native(u8),
}

/// An encoder's upload, and the frame in it as a receiver reads it (None: it does not decode).
type Upload = (Vec<LevelDuration>, Option<DecodedSignal>);

/// Build the transmission for `want`. `Err` carries the reason to show, already worded.
pub fn build(o: &Order, want: Want) -> Result<Built, String> {
    let protocol = o.protocol;
    if !o.from.encoder_capable {
        return Err(format!("{protocol}: KAT cannot build this remote's codes (its key or seed is not known)."));
    }
    if replay_only(protocol, o.from) {
        return Err(format!("{protocol}: KAT can only replay this remote — send the signal as recorded."));
    }
    let from = as_kat(protocol, o.from);
    let mut registry = tx_engine();
    if !registry.get(protocol).ok_or_else(|| format!("Protocol {protocol} is not supported for encoding."))?.supports_encoding() {
        return Err(format!("Protocol {protocol} does not support encoding."));
    }
    // The remote's own bit clock, as the protocol reads it from the capture's pulses (PSA's fast
    // remotes build the whole frame at it, the others are re-timed within a few percent); the
    // encoder's nominal timing without pulses.
    let clock = if o.recorded.is_empty() { None } else { registry.get(protocol).and_then(|p| p.tx_clock(&from, o.recorded)) };
    let native = !gate_buttons::tx_buttons(protocol, &from).is_empty();
    // A car command (only when the remote is sent those, not its own native buttons).
    let command = if let Want::Button(b) = want { Some(b).filter(|_| !native) } else { None };
    let nothing = || format!("{protocol}: the encoder made no frame for this capture.");
    let (upload, sent) = match want {
        Want::Button(b) => attempt(&mut registry, o, &from, if native { How::Native(b) } else { How::Command(b) }, clock).ok_or_else(nothing)?,
        Want::Next => {
            let like = as_kat(protocol, o.like.unwrap_or(o.from));
            next_of(&mut registry, o, &from, &like, clock).ok_or_else(|| {
                let name = like.button.map_or_else(|| "this press".to_string(), |b| button_of(protocol, &like, b));
                format!("KAT cannot build the next code of {name} from the remote's newest one. Choose a button of this remote, or go on from this press.")
            })?
        }
    };
    // A command the remote has no button for: its encoder keeps the captured one, so "Panic" on a
    // captured Unlock would send a fresh Unlock. Refuse it, naming what it would send.
    if let Some((b, s)) = command.zip(sent.as_ref()) {
        if let Some(OtherButton::Named(name)) = other_button(protocol, b, &from, s) {
            let asked = CAR_COMMANDS.iter().find(|&&(c, _)| c == b).map_or("such", |&(_, l)| l);
            return Err(format!("KAT knows no {asked} button of {protocol} (it would send {name})."));
        }
    }
    // The button the frame sent carries (a BF2 PSA remote's held capture goes out as a new press),
    // named as the frame numbers it (Honda V2's Lock is 2, which the generic names call Unlock).
    let asked = if let Want::Button(b) = want { Some(b) } else { None };
    let pressed = sent.as_ref().and_then(|s| s.button).or(asked).or(from.button).unwrap_or(0);
    let label = match (&sent, command) {
        (None, Some(b)) => CAR_COMMANDS.iter().find(|&&(c, _)| c == b).map_or_else(|| button_of(protocol, &from, pressed), |&(_, l)| l.to_string()),
        (sent, _) => button_of(protocol, sent.as_ref().unwrap_or(&from), pressed),
    };
    let advanced = sent.as_ref().is_some_and(|s| advances(&registry, protocol, &from, s));
    Ok(Built { upload, label, sent, advanced })
}

/// What the button `code` of the remote that sent `frame` is called.
pub fn button_of(protocol: &str, frame: &DecodedSignal, code: u8) -> String {
    let frame = DecodedSignal { button: Some(code), ..frame.clone() };
    frame_button_name(protocol, &frame).map(str::to_string).unwrap_or_else(|| gate_buttons::button_label(protocol, code).to_string())
}

/// The next code of the button that was pressed in `like`, the press on screen, after the remote's newest
/// code `from`. An encoder's own "next code" is not always that: KAT asks for it with gate remotes only,
/// and many car encoders take the captured button's code for a car command there (a VAG Unlock is 1, which
/// is KAT's Lock). So each way the button can be meant is tried, and what comes out is read again: it is
/// taken only when it is that button's.
fn next_of(registry: &mut ProtocolRegistry, o: &Order, from: &DecodedSignal, like: &DecodedSignal, clock: Option<f32>) -> Option<Upload> {
    let first = attempt(registry, o, from, How::Next, clock)?;
    let Some(button) = like.button else { return Some(first) };
    let next = first.1.clone();
    let rolls = next.as_ref().is_none_or(|n| advances(registry, o.protocol, from, n));
    let right = |registry: &ProtocolRegistry, made: &Upload| {
        let on = |s: &DecodedSignal| match &next {
            Some(n) => s.counter == n.counter,
            None => advances(registry, o.protocol, from, s),
        };
        made.1.as_ref().is_some_and(|s| s.button == Some(button) && on(s))
    };
    if right(registry, &first) {
        return Some(first);
    }
    let native = gate_buttons::tx_buttons(o.protocol, from);
    let ways: Vec<How> = if native.is_empty() { CAR_COMMANDS.iter().map(|&(c, _)| How::Command(c)).collect() } else { native.into_iter().filter(|b| *b == button).map(How::Native).collect() };
    // (A fixed code is what that button sent.)
    let begin = if rolls { from } else { like };
    for how in ways {
        if let Some(made) = attempt(registry, o, begin, how, clock).filter(|made| right(registry, made)) {
            return Some(made);
        }
    }
    if next.is_none() && like.button == from.button && gate_buttons::is_gate(o.protocol) {
        // Nothing reads what these are sent (Revers RB2, Marantec24), and a gate remote's codes are its own.
        return Some(first);
    }
    // A button no command names (Ford's remote start): on from that press, code by code, to where the
    // remote is now. Many encoders read the counter in the frame itself and take no other.
    let (mut at, since) = (like.clone(), Instant::now());
    while rolls && at.counter != from.counter {
        if at.counter.is_none() || since.elapsed() > LONGEST {
            return None;
        }
        at = as_kat(o.protocol, &attempt(registry, o, &at, How::Next, None)?.1?);
    }
    attempt(registry, o, &at, How::Next, clock).filter(|made| right(registry, made))
}

/// The encoder's upload for `how` at the capture's own bit clock, and the frame it carries. If re-timing
/// to it left a frame the decoder no longer reads — an unreliable clock measured off a noisy or part
/// capture — it is built at the protocol's nominal timing instead, which it does read (and which is close
/// to any real remote's). Found over the library on a few captures (Ford V0, Suzuki V0, Doitrand, Roger).
/// KAT's `app/tx.rs` and Mobile's `mobile_tx.rs` fall back the same way, so the three stay in step.
fn attempt(registry: &mut ProtocolRegistry, o: &Order, from: &DecodedSignal, how: How, clock: Option<f32>) -> Option<Upload> {
    let button = match how {
        How::Next => None,
        How::Command(b) | How::Native(b) => Some(b),
    };
    let upload = build_at(registry, o, from, how, clock)?;
    let sent = sent_frame(registry, o.protocol, from, button, &upload);
    if sent.is_none() && clock.is_some() {
        if let Some(nominal) = build_at(registry, o, from, how, None) {
            if let Some(s) = sent_frame(registry, o.protocol, from, button, &nominal) {
                return Some((nominal, Some(s)));
            }
        }
    }
    Some((upload, sent))
}

/// The encoder's upload for `how` at the bit clock `clock` (None: the protocol's nominal timing).
fn build_at(registry: &ProtocolRegistry, o: &Order, from: &DecodedSignal, how: How, clock: Option<f32>) -> Option<Vec<LevelDuration>> {
    let p = registry.get(o.protocol)?;
    match how {
        How::Next => protocols::transmission(p, from, None, o.repeat, clock),
        How::Command(b) => protocols::transmission(p, from, Some(b), o.repeat, clock),
        How::Native(b) => protocols::transmission_native(p, from, b, o.repeat, clock),
    }
}

/// The press a saved file holds, as it was sent: the pulses that came with it, or, where an encoder can
/// make the same frame again, that (KAT's `replay_from_fields`: a HiTag2 remote KAT can only replay, and
/// Nice FloR-S / Nice One). None: only its next code can be sent.
pub fn again(c: &Capture) -> Option<Vec<LevelDuration>> {
    if c.has_raw_data() {
        return Some(c.raw_pairs.iter().map(|p| LevelDuration::new(p.level, p.duration_us)).collect());
    }
    let (protocol, signal) = (c.protocol_name(), as_kat(c.protocol_name(), &c.decoded_signal()));
    let registry = tx_engine();
    let p = registry.get(protocol).filter(|p| p.supports_encoding())?;
    if replay_only(protocol, &signal) {
        return protocols::transmission(p, &signal, None, c.key_repeat, None);
    }
    protocols::repeated(p.name(), p.encode_captured(&signal)?, c.key_repeat)
}

/// `upload` on air, sent twice with a gap as the transmitter repeats it: adjacent pulses of the same
/// level are one pulse to a receiver (`merge`), as the protocol tests decode TX. Desktop's
/// `app/tx.rs` `on_air`.
fn on_air(upload: &[LevelDuration], merge: bool) -> Vec<LevelDuration> {
    let gap = [LevelDuration::new(false, 20_000)];
    let mut stream: Vec<LevelDuration> = Vec::with_capacity(2 * upload.len() + 2);
    for pulse in upload.iter().chain(&gap).chain(upload).chain(&gap) {
        match stream.last_mut() {
            Some(last) if merge && last.level == pulse.level => last.duration_us = last.duration_us.saturating_add(pulse.duration_us),
            _ => stream.push(LevelDuration::new(pulse.level, pulse.duration_us)),
        }
    }
    stream
}

/// The frame `upload` carries, the encoder's output for a capture decoded as `from`, sent with
/// `button` (None: the captured button's next code): what the encoder reports building
/// (`sent_signal` / `sent_signal_next`, PSA), else the last frame the protocol's own decoder reads
/// from it (the pulses merged as on air, then as they are), completed with encoder state the air does
/// not carry ([`with_context`]). None when it does not decode. Desktop's `app/tx.rs` `sent_frame`.
fn sent_frame(registry: &mut ProtocolRegistry, protocol: &str, from: &DecodedSignal, button: Option<u8>, upload: &[LevelDuration]) -> Option<DecodedSignal> {
    let reported = registry.get(protocol).and_then(|p| match button {
        Some(b) => p.sent_signal(from, b),
        None => p.sent_signal_next(from),
    });
    if reported.is_some() {
        return reported;
    }
    let sent = [true, false].into_iter().find_map(|merge| {
        registry
            .decode_with(protocol, &on_air(upload, merge))
            .into_iter()
            .rev()
            .find(|d| from.serial.is_none() || d.serial == from.serial)
    })?;
    Some(with_context(registry, protocol, from, sent))
}

/// Encoder state a frame does not carry on air stays the capture's (FAAC SLH's seed, in `extra`);
/// when the frame alone does not give the counter, the protocol reads it again with that state
/// through its key file. Desktop's `app/tx.rs` `with_context`.
fn with_context(registry: &ProtocolRegistry, protocol: &str, from: &DecodedSignal, sent: DecodedSignal) -> DecodedSignal {
    let sent = DecodedSignal { extra: sent.extra.or(from.extra), ..sent };
    if sent.counter.is_some() || from.counter.is_none() {
        return sent;
    }
    registry
        .get(protocol)
        .and_then(|p| p.to_flipper_key(&sent).and_then(|key| p.from_flipper_key(&key)))
        .filter(|d| d.serial == sent.serial)
        .unwrap_or(sent)
}

/// Whether `sent`, the frame the encoder made from `from`, is the remote's next press — so the next
/// send continues from it. What the protocol says (for a rolling code, by default, its counter
/// moved). Desktop's `app/tx.rs` `advances`.
fn advances(registry: &ProtocolRegistry, protocol: &str, from: &DecodedSignal, sent: &DecodedSignal) -> bool {
    registry.get(protocol).map_or_else(|| counter_moved(from, sent), |p| p.advances(from, sent))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codes::Codes;
    use kat_core::recording::Recording;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// What the Edit panel builds with press `n` of a recording on screen, as it calls [`build`]: from the
    /// remote's newest code, at the clock of the press's own frame.
    fn next(rec: &Recording, n: usize, codes: &Codes) -> Result<Built, String> {
        let f = rec.press_frame(n).unwrap();
        let base = codes.base(rec, n, "test").ok_or("there is nothing to go on from")?;
        let order = Order { protocol: &f.protocol, from: &base.signal, like: Some(&f.signal), recorded: &rec.pulses[f.pulses.clone()], repeat: None };
        build(&order, Want::Next)
    }

    /// Whichever press of a car key is on screen, the next code is the one after the newest press, and that of the
    /// button on screen; and two of them are two codes: a car takes no code twice.
    #[test]
    fn the_next_code_is_the_one_after_the_newest_press() {
        let path = Path::new("../../IMPORTS/ford/2016_ford_escape_rs2_l2_u2_t2_p2.sub");
        if !path.exists() {
            return;
        }
        let rec = kat_core::recording::open(path).unwrap();
        let signal = |n: usize| &rec.press_frame(n).unwrap().signal;
        let newest = signal(rec.presses.len() - 1).counter.unwrap();
        let acts = actions("Ford V0", signal(0));
        assert!(acts.encodes && acts.rolls && acts.buttons.len() == 4, "{acts:?}");
        for n in 0..rec.presses.len() {
            let built = next(&rec, n, &Codes::default()).unwrap();
            let sent = built.sent.unwrap();
            assert_eq!((sent.serial, sent.button, sent.counter), (signal(n).serial, signal(n).button, Some(newest + 1)), "press {}", n + 1);
            assert!(built.advanced && built.label == rec.press_frame(n).unwrap().button.unwrap(), "{}", built.label);
        }
        let mut codes = Codes::default();
        for k in 1..=3 {
            // Another press is on screen each time.
            let (base, built) = (codes.base(&rec, k, "test").unwrap(), next(&rec, k, &codes).unwrap());
            let sent = built.sent.unwrap();
            assert_eq!(sent.counter, Some(newest + k as u16));
            codes.keep(base.after(&sent)).unwrap();
        }
    }

    /// The next code of a Lock is a Lock, and of an Unlock an Unlock, also where the remote's own numbers for them are
    /// KAT's for others: VAG has 1 for Unlock, Fiat's keys 4 for Lock, Honda V1 8.
    #[test]
    fn the_next_code_is_of_the_same_button() {
        for (file, protocol) in [("vag/2012_audi_a3_key.sub", "VAG"), ("vag/vag_2.sub", "VAG"), ("fiat/more/raw_fiat_open_4taps.sub", "Fiat V1"), ("honda/honda_433am_20ls.sub", "Honda V1"), ("vag/old_vw_remote_hold_5lock_5unlock.sub", "VW-1")] {
            let path = Path::new("../../IMPORTS").join(file);
            if !path.exists() {
                assert!(!Path::new("../../IMPORTS/vag").exists(), "{file} is not in the library");
                continue;
            }
            let rec = kat_core::recording::open(&path).unwrap();
            let presses = (0..rec.presses.len()).filter(|&n| rec.press_frame(n).is_some_and(|f| f.protocol == protocol && !f.is_release()));
            let mut buttons = std::collections::HashSet::new();
            for n in presses {
                let f = rec.press_frame(n).unwrap();
                buttons.insert(f.signal.button);
                let built = next(&rec, n, &Codes::default()).unwrap_or_else(|e| panic!("{file}, press {}: {e}", n + 1));
                assert_eq!((built.sent.as_ref().unwrap().button, Some(built.label.as_str())), (f.signal.button, f.button), "{file}, press {}", n + 1);
            }
            assert!(!buttons.is_empty(), "{file} has no press of {protocol}");
        }
    }

    /// A decode-only remote (Ford V3, whose EU cipher KAT has not solved) builds no codes and says
    /// why; its press can still go out as recorded (Replay), which the panel leaves as the way out.
    #[test]
    fn decode_only_remote_refuses_with_a_reason() {
        let from = DecodedSignal::new(0x1234_5678, 64);
        let acts = actions("Ford V3", &from);
        assert!(!acts.encodes && !acts.rolls);
        assert!(acts.buttons.is_empty());
        assert!(acts.refusal.is_some_and(|w| w.contains("Ford V3")));
    }

    /// Over the whole library (`../../IMPORTS`): with any button of any remote on screen that the Edit panel
    /// offers "Send next code" for, the code that is built decodes back as that button of that remote, one
    /// counter after the newest press in the recording. Prints what was refused. Run with:
    /// `cargo test imports_encode_round_trip -- --ignored --nocapture`.
    #[test]
    #[ignore = "walks the whole IMPORTS library"]
    fn imports_encode_round_trip() {
        let root = Path::new("../../IMPORTS");
        if !root.exists() {
            eprintln!("Skip: IMPORTS not found (run from the crate root)");
            return;
        }
        let mut subs = Vec::new();
        collect_subs(root, &mut subs);
        // The long ones first, so that no thread is left with one at the end.
        subs.sort_by_key(|p| std::cmp::Reverse(p.metadata().map_or(0, |m| m.len())));
        let (at, built, rolling) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
        let (refused, failed) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
        let one = |path: &Path| {
            let Ok(rec) = kat_core::recording::open(path) else { return };
            let mut reg = ProtocolRegistry::new();
            let mut seen = std::collections::HashSet::new();
            for n in 0..rec.presses.len() {
                let f = rec.press_frame(n).unwrap();
                // Each button of each remote once: its first press, which others came after.
                if f.is_release() || f.check == Some(false) || !seen.insert((f.protocol.clone(), f.signal.serial, f.signal.button)) {
                    continue;
                }
                let can = actions(&f.protocol, &f.signal);
                if !can.encodes {
                    continue;
                }
                let codes = Codes::default();
                let base = codes.base(&rec, n, "sweep").unwrap();
                let from = if can.rolls { &base.signal } else { &f.signal };
                let order = Order { protocol: &f.protocol, from, like: Some(&f.signal), recorded: &rec.pulses[f.pulses.clone()], repeat: None };
                let what = format!("{} {:X?} button {:X?} ({})", f.protocol, f.signal.serial, f.signal.button, path.display());
                match build(&order, Want::Next) {
                    Err(e) => refused.lock().unwrap().push(format!("{what}: {e}")),
                    Ok(b) => {
                        built.fetch_add(1, Ordering::Relaxed);
                        if !decodes_back(&mut reg, &f.protocol, f.signal.serial, &b.upload, rec.frequency) {
                            failed.lock().unwrap().push(format!("{what}: it does not decode back"));
                        }
                        let sent = b.sent.as_ref();
                        let same = sent.is_none_or(|s| s.button == f.signal.button);
                        if can.rolls {
                            rolling.fetch_add(1, Ordering::Relaxed);
                        }
                        // On from the newest press (at the end of a short counter it begins again at 0).
                        let step = step(&f.protocol, &base.signal);
                        let ahead = |s: &DecodedSignal| s.counter.zip(base.signal.counter).is_none_or(|(a, b)| crate::codes::is_later(a, b, step) || a < 8);
                        let right = !can.rolls || b.advanced && sent.is_some_and(ahead);
                        if !same || !right {
                            failed.lock().unwrap().push(format!("{what}: button {:X?}, counter {:X?} after {:X?}", sent.map(|s| s.button), sent.map(|s| s.counter), base.signal.counter));
                        }
                    }
                }
            }
        };
        std::thread::scope(|scope| {
            for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 8) {
                scope.spawn(|| while let Some(path) = subs.get(at.fetch_add(1, Ordering::Relaxed)) { one(path) });
            }
        });
        let (refused, failed) = (refused.into_inner().unwrap(), failed.into_inner().unwrap());
        eprintln!("{} recordings: {} codes built, {} of them rolling, {} refused, {} wrong", subs.len(), built.into_inner(), rolling.into_inner(), refused.len(), failed.len());
        refused.iter().for_each(|r| eprintln!("  refused: {r}"));
        failed.iter().for_each(|f| eprintln!("  WRONG: {f}"));
        assert!(failed.is_empty(), "{} codes are not what they should be", failed.len());
    }

    /// All `.sub` files under `dir`, recursively.
    fn collect_subs(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                collect_subs(&p, out);
            } else if p.extension().is_some_and(|x| x == "sub") {
                out.push(p);
            }
        }
    }

    /// Whether `upload` decodes back as `protocol` with `serial`, through the whole registry (both
    /// polarities) and then the protocol's own decoder — as kat-core's `tx_decodes_back` checks it.
    fn decodes_back(reg: &mut ProtocolRegistry, protocol: &str, serial: Option<u32>, upload: &[LevelDuration], freq: u32) -> bool {
        let want = reg.get(protocol).map(|p| p.name().to_string());
        for merge in [true, false] {
            let stream = on_air(upload, merge);
            let hits = reg.process_signal_stream(&stream, freq);
            if hits.iter().any(|(n, d, _)| reg.get(n).map(|p| p.name().to_string()) == want && (serial.is_none() || d.serial == serial)) {
                return true;
            }
            if reg.decode_with(protocol, &stream).iter().any(|d| serial.is_none() || d.serial == serial) {
                return true;
            }
        }
        false
    }
}
