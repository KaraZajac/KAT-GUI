//! The protocol encoders, the way KAT and KAT Mobile drive them: the next rolling code of a captured
//! remote, a chosen button, or a Replay rebuilt from a key file.
//!
//! kat-core holds the per-protocol encoders and [`transmission`] / [`transmission_native`]. The glue
//! around them — which frame the upload carries, whether the code rolled, how it is named — the
//! desktop keeps in its `app/tx.rs` and Mobile in `native/src/mobile_tx.rs`; this is the third copy,
//! ported field for field so the three send the same codes. The Edit screen's send panel is the one
//! caller ([`crate::edit`]).

use kat_core::protocols::info::Category;
use kat_core::protocols::{
    self, counter_moved, frame_button_name, gate_buttons, is_keeloq_non_car, other_button, protocol_info, DecodedSignal,
    OtherButton, ProtocolRegistry, CAR_COMMANDS,
};
use kat_core::radio::LevelDuration;
use std::sync::{Mutex, MutexGuard, OnceLock};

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
pub struct Actions {
    /// The protocol's encoder builds this remote's codes: "Send next code" and the buttons below
    /// send fresh frames. False for a decode-only protocol, a remote whose key or seed KAT does not
    /// know, and one KAT can only replay ([`replay_only`]).
    pub encodes: bool,
    /// The buttons to show: a gate / garage remote's own, or a car remote with native buttons
    /// (Fiat V1's Close / Trunk / Lock / Unlock); otherwise KAT's generic car commands. Empty when
    /// nothing can be encoded — "Send next code" then sends the captured button's next code alone.
    pub buttons: Vec<Button>,
    /// Why the encoder sends nothing, when it does not ([`encodes`](Self::encodes) is false): shown
    /// quiet in the panel so the Replay path (send the signal as recorded) is the obvious next step.
    pub refusal: Option<String>,
}

/// Which code to build ([`build`]).
pub enum Want {
    /// "Send next code": the captured button's next rolling code ([`transmission`]).
    Next,
    /// A chosen button — a car command or the remote's own — signed straight through the encoder
    /// ([`transmission_native`]), so a native code no generic command reaches (Fiat V1's Close) goes
    /// out as itself.
    Button(u8),
}

/// What [`build`] made: the transmission, the name of the button its frame carries, and — when the
/// code rolled — the decode to continue the next send from (so pressing twice sends two codes).
pub struct Built {
    pub upload: Vec<LevelDuration>,
    pub label: String,
    pub advanced: Option<DecodedSignal>,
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
/// from it as the desktop's `CaptureStatus::EncoderCapable` does.
pub fn actions(protocol: &str, from: &DecodedSignal) -> Actions {
    let supported = tx_engine().get(protocol).is_some_and(|p| p.supports_encoding());
    let replays = replay_only(protocol, from);
    let encodes = from.encoder_capable && supported && !replays;
    if !encodes {
        return Actions { encodes, buttons: Vec::new(), refusal: Some(refusal(protocol, from, supported, replays)) };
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
    Actions { encodes, buttons, refusal: None }
}

/// Why a capture's codes cannot be built, for the panel. A decode-only protocol is receive-only by
/// design; a remote whose key or seed is unknown, or one KAT can only replay, can still be sent as
/// recorded (Replay), which the wording points at.
fn refusal(protocol: &str, from: &DecodedSignal, supported: bool, replays: bool) -> String {
    if !supported {
        return match protocol_info(protocol).map(|i| i.encryption) {
            Some(e) if e.contains("Fixed") => format!("{protocol} is receive-only in KAT — no transmitter for this protocol."),
            Some(e) if e.to_lowercase().contains("rolling") => {
                format!("{protocol} is receive-only — it is a rolling code, so a captured press cannot be replayed.")
            }
            _ => format!("{protocol} is receive-only — it is an encrypted code, so a captured press cannot be replayed."),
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

/// Build the transmission for `want` from the capture decoded as `from`. `recorded` is the capture's
/// own pulses, whose bit clock the upload is timed to (empty when there are none — an imported key
/// file — and then the encoder's nominal timing). `Err` carries the reason to show, already worded.
pub fn build(protocol: &str, from: &DecodedSignal, want: Want, recorded: &[LevelDuration]) -> Result<Built, String> {
    if !from.encoder_capable {
        return Err(format!("{protocol}: KAT cannot build this remote's codes (its key or seed is not known)."));
    }
    if replay_only(protocol, from) {
        return Err(format!("{protocol}: KAT can only replay this remote — send the signal as recorded."));
    }
    // As the desktop builds it: the decode, encoder-capable, with its display name.
    let from = DecodedSignal { encoder_capable: true, ..from.clone() };
    let button = match want {
        Want::Next => None,
        Want::Button(b) => Some(b),
    };
    let mut registry = tx_engine();
    if !registry.get(protocol).ok_or_else(|| format!("Protocol {protocol} is not supported for encoding."))?.supports_encoding() {
        return Err(format!("Protocol {protocol} does not support encoding."));
    }
    // The remote's own bit clock, as the protocol reads it from the capture's pulses (PSA's fast
    // remotes build the whole frame at it, the others are re-timed within a few percent); the
    // encoder's nominal timing without pulses.
    let clock = if recorded.is_empty() { None } else { registry.get(protocol).and_then(|p| p.tx_clock(&from, recorded)) };
    let mut upload = build_at(&mut registry, protocol, &from, button, clock).ok_or_else(|| format!("{protocol}: the encoder made no frame for this capture."))?;
    let mut sent = sent_frame(&mut registry, protocol, &from, button, &upload);
    // If re-timing to the capture's clock left a frame the decoder no longer reads — an unreliable
    // clock measured off a noisy or part capture — send at the protocol's nominal timing instead,
    // which it does read (and which is close to any real remote's). Found over the library on a few
    // captures (Ford V0, Suzuki V0, Doitrand, Roger). KAT's `app/tx.rs` and Mobile's `mobile_tx.rs`
    // fall back the same way, so the three stay in step.
    if sent.is_none() && clock.is_some() {
        if let Some(nominal) = build_at(&mut registry, protocol, &from, button, None) {
            if let Some(s) = sent_frame(&mut registry, protocol, &from, button, &nominal) {
                upload = nominal;
                sent = Some(s);
            }
        }
    }
    // A car command (only when the remote is sent those, not its own native buttons).
    let command = button.filter(|_| gate_buttons::tx_buttons(protocol, &from).is_empty());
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
    let pressed = sent.as_ref().and_then(|s| s.button).or(button).or(from.button).unwrap_or(0);
    let name = match (&sent, command) {
        (None, Some(b)) => CAR_COMMANDS.iter().find(|&&(c, _)| c == b).map(|&(_, l)| l),
        (sent, _) => {
            let frame = DecodedSignal { button: Some(pressed), ..sent.as_ref().unwrap_or(&from).clone() };
            frame_button_name(protocol, &frame)
        }
    }
    .map(str::to_string)
    .unwrap_or_else(|| gate_buttons::button_label(protocol, pressed).to_string());
    let label = match want {
        Want::Next => format!("Next code, {name}"),
        Want::Button(_) => name,
    };
    // The capture advances to the frame sent when its code rolled, so the next send is the one after.
    let advanced = sent.filter(|s| advances(&registry, protocol, &from, s));
    Ok(Built { upload, label, advanced })
}

/// The encoder's upload for `button` (None: the captured button's next code) at the bit clock `clock`
/// (None: the protocol's nominal timing). The two timings [`build`] tries: the capture's measured
/// clock first, then nominal as a fallback when the first does not read back.
fn build_at(registry: &mut ProtocolRegistry, protocol: &str, from: &DecodedSignal, button: Option<u8>, clock: Option<f32>) -> Option<Vec<LevelDuration>> {
    let p = registry.get(protocol)?;
    match button {
        Some(b) => protocols::transmission_native(p, from, b, None, clock),
        None => protocols::transmission(p, from, None, None, clock),
    }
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

    /// A captured car remote (Ford V0, a rolling code KAT builds) offers its codes, and two "Send
    /// next code" presses send two different frames: the counter rolls, so a car does not take the
    /// second for a stale repeat. The parity property behind "Send next code".
    #[test]
    fn next_code_rolls_on_each_press() {
        let path = std::path::Path::new("../../IMPORTS/ford/2016_ford_escape_rs2_l2_u2_t2_p2.sub");
        if !path.exists() {
            return;
        }
        let rec = kat_core::recording::open(path).unwrap();
        let part = kat_core::parts::parts(&rec).into_iter().find(|p| p.press.is_some()).unwrap();
        let f = part.copies.iter().find_map(|c| c.frame).unwrap();
        let (protocol, from) = (rec.frames[f].protocol.clone(), rec.frames[f].signal.clone());
        // One clean frame's pulses, for the bit clock — as the Edit panel measures it.
        let clock_pulses = rec.pulses[rec.frames[f].pulses.clone()].to_vec();

        let acts = actions(&protocol, &from);
        assert!(acts.encodes, "{protocol} should build its codes");
        assert!(!acts.buttons.is_empty(), "{protocol} should offer buttons");

        let first = build(&protocol, &from, Want::Next, &clock_pulses).expect("the next code");
        assert!(!first.upload.is_empty());
        assert!(from.counter.is_some(), "Ford V0 is a rolling code");
        // The upload decodes back as the same remote on the next counter: the next code it sends is a
        // real one, not a stale repeat.
        let next_from = first.advanced.expect("a rolling code advances");
        assert_eq!(next_from.serial, from.serial, "same remote");
        assert_ne!(from.counter, next_from.counter, "the counter rolled");
        let second = build(&protocol, &next_from, Want::Next, &clock_pulses).expect("the code after");
        assert_ne!(first.upload, second.upload, "two presses must send two codes");
    }

    /// A decode-only remote (Ford V3, whose EU cipher KAT has not solved) builds no codes and says
    /// why; its press can still go out as recorded (Replay), which the panel leaves as the way out.
    #[test]
    fn decode_only_remote_refuses_with_a_reason() {
        let from = DecodedSignal::new(0x1234_5678, 64);
        let acts = actions("Ford V3", &from);
        assert!(!acts.encodes);
        assert!(acts.buttons.is_empty());
        assert!(acts.refusal.is_some_and(|w| w.contains("Ford V3")));
    }

    /// Over the whole library (`../../IMPORTS`): every remote the Edit panel would offer "Send next
    /// code" for builds an upload, and that upload decodes back as the same remote — through KAT-GUI's
    /// own path, with the clock measured from one frame as the panel does. The sweep that caught the
    /// Ford V0 clock bug. Run with:
    /// `cargo test -p kat-gui imports_encode_round_trip -- --ignored --nocapture`.
    #[test]
    #[ignore = "walks the whole IMPORTS library"]
    fn imports_encode_round_trip() {
        let root = std::path::Path::new("../../IMPORTS");
        if !root.exists() {
            eprintln!("Skip: IMPORTS not found (run from the crate root)");
            return;
        }
        let mut subs = Vec::new();
        collect_subs(root, &mut subs);
        subs.sort();

        let mut reg = ProtocolRegistry::new();
        let mut seen: std::collections::HashSet<(String, Option<u32>)> = std::collections::HashSet::new();
        let (mut remotes, mut built) = (0usize, 0usize);
        let mut failures: Vec<String> = Vec::new();

        for path in &subs {
            let Ok(rec) = kat_core::recording::open(path) else { continue };
            for part in kat_core::parts::parts(&rec) {
                let Some(f) = part.copies.iter().find_map(|c| c.frame) else { continue };
                let frame = &rec.frames[f];
                let (protocol, from) = (frame.protocol.clone(), frame.signal.clone());
                // One remote (protocol + serial) is enough; its first press stands for the rest.
                if !seen.insert((protocol.clone(), from.serial)) {
                    continue;
                }
                if !actions(&protocol, &from).encodes {
                    continue;
                }
                remotes += 1;
                let clock_pulses = rec.pulses[frame.pulses.clone()].to_vec();
                let Ok(out) = build(&protocol, &from, Want::Next, &clock_pulses) else {
                    failures.push(format!("{protocol} sn={:X?}: build refused ({})", from.serial, path.display()));
                    continue;
                };
                built += 1;
                if !decodes_back(&mut reg, &protocol, from.serial, &out.upload, rec.frequency) {
                    failures.push(format!("{protocol} sn={:X?} cnt={:?}: the next code does not decode back ({})", from.serial, from.counter, path.display()));
                }
            }
        }
        eprintln!("{} recordings, {remotes} encoder-capable remotes, {built} built, {} round-tripped", subs.len(), built - failures.iter().filter(|f| f.contains("decode back")).count());
        for f in &failures {
            eprintln!("  {f}");
        }
        assert!(failures.is_empty(), "{} encoder-capable remotes did not encode a sendable next code", failures.len());
    }

    /// All `.sub` files under `dir`, recursively.
    fn collect_subs(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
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
