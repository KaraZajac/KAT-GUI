//! "Recover key": finds the secret a remote's codes rest on, from several presses of it, with the
//! engines kat-core shares with KAT and KAT Mobile — HiTag2 Hell (Fiat V1, Renault V1, Fiat V2),
//! KeeLoq magic serial, Jaguar Land Rover and FAAC SLH — on the graphics card where there is one,
//! else on every core. The key is saved in the user's key folder (`~/.config/KAT`, as KAT keeps it)
//! and added to the keys in use, so the remote's recordings decode and send once they are read
//! again. The key bytes are never shown: a car key is a vehicle secret.
//!
//! One search runs at a time. The glue around the engines — which one fits a remote, how its presses
//! become the engine's input, what to say of the result — follows KAT's `app/*_bf.rs` and KAT
//! Mobile's `native/src/mobile_recover.rs`, field for field, so the three recover the same keys.

use kat_core::keystore;
use kat_core::protocols::keeloq_common::{add_keeloq_key, MfKey};
use kat_core::protocols::{
    self, faac_slh, hitag2_hell as hell, hitag2_keys, jlr, keeloq_bf as klbf, key_search, keys, DecodedSignal,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Which engine finds a remote's key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Hitag2,
    Keeloq,
    Jlr,
    Faac,
}

impl Kind {
    /// What it finds, in a word.
    pub fn what(self) -> &'static str {
        match self {
            Kind::Hitag2 => "HiTag2 key",
            Kind::Keeloq => "KeeLoq key",
            Kind::Jlr => "Jaguar Land Rover key",
            Kind::Faac => "FAAC SLH seed",
        }
    }
}

/// Which engine can recover the key of a remote that sent `signal` as `protocol`, when KAT does not
/// have it yet; None when KAT already has the key, or no search fits this remote.
pub fn engine_for(protocol: &str, signal: &DecodedSignal) -> Option<Kind> {
    let name = protocols::info::strip_variant(protocol);
    // Fiat V1, Renault V1, Fiat V2 whose key is unknown — but not a newer FCA fob (Hitag AES, no RF
    // key) nor Renault V1 (ARF) (replay by nature), which no search opens.
    if protocols::hitag2_replay_only(protocol, signal)
        && !hell::newer_fca_fob(name, signal)
        && !protocol.starts_with("Renault V1 (ARF)")
        && hell::frame_of(protocol, signal).is_ok()
    {
        return Some(Kind::Hitag2);
    }
    // A KeeLoq frame no manufacturer key decrypts: its magic-serial key can be searched.
    if protocol == klbf::UNKNOWN_NAME || protocol.ends_with(&format!("[{}]", klbf::UNKNOWN_NAME)) {
        return Some(Kind::Keeloq);
    }
    // A Jaguar Land Rover fob (Ford V1 layout) whose car key is not known.
    if protocol == protocols::ford_v1_jlr_name() && !signal.encoder_capable {
        return Some(Kind::Jlr);
    }
    // A FAAC SLH gate remote whose seed is not known.
    if protocol == "Faac SLH" && !signal.encoder_capable {
        return Some(Kind::Faac);
    }
    None
}

/// What a search runs on, in words.
fn engine_label(engine: u8) -> &'static str {
    match engine {
        key_search::ENGINE_GPU_STARTING => "graphics card (starting)",
        key_search::ENGINE_GPU => "graphics card",
        key_search::ENGINE_CPU_GPU_STALLED => "processor (the graphics card stalled)",
        key_search::ENGINE_CPU_GPU_FAILED => "processor (the graphics card could not be used)",
        key_search::ENGINE_CPU_TIMED => "processor (timing it, then the graphics card)",
        key_search::ENGINE_CPU_FASTER => "processor (faster here than the graphics card)",
        _ => "processor",
    }
}

/// What the search has done so far.
pub struct Progress {
    pub what: &'static str,
    pub about: String,
    pub engine: &'static str,
    /// 0 to 100.
    pub percent: u8,
    /// About this long is left; None until there is enough to tell.
    pub left: Option<Duration>,
}

/// What a finished search made of the remote.
pub struct Done {
    pub found: bool,
    pub message: String,
    /// The remote's recordings are to be read again, so they decode with the key.
    pub redecode: bool,
}

/// The control of a running search, by engine, for progress and cancellation.
enum Ctl {
    Hitag2(Arc<hell::BruteForceControl>),
    Keeloq(Arc<klbf::Control>),
    Jlr(Arc<jlr::RecoverControl>),
    Faac(Arc<faac_slh::RecoverControl>),
}

impl Ctl {
    fn cancel(&self) {
        match self {
            Ctl::Hitag2(c) => c.cancel.store(true, Ordering::Relaxed),
            Ctl::Keeloq(c) => c.cancel.store(true, Ordering::Relaxed),
            Ctl::Jlr(c) => c.cancel.store(true, Ordering::Relaxed),
            Ctl::Faac(c) => c.cancel.store(true, Ordering::Relaxed),
        }
    }

    /// (candidates done, candidates in all, what it runs on).
    fn progress(&self) -> (u64, u64, u8) {
        match self {
            Ctl::Hitag2(c) => (u64::from(c.progress.load(Ordering::Relaxed)), u64::from(hell::SEARCH_TOTAL), c.engine.load(Ordering::Relaxed)),
            Ctl::Keeloq(c) => (c.tested.load(Ordering::Relaxed), c.total.load(Ordering::Relaxed).max(1), c.engine.load(Ordering::Relaxed)),
            Ctl::Jlr(c) => (c.tested.load(Ordering::Relaxed), jlr::RECOVER_TOTAL, key_search::ENGINE_CPU),
            Ctl::Faac(c) => (c.tested.load(Ordering::Relaxed), faac_slh::RECOVER_TOTAL, key_search::ENGINE_CPU),
        }
    }
}

/// A search that is running.
pub struct Recovery {
    kind: Kind,
    ctl: Ctl,
    result: Receiver<Done>,
    started: Instant,
    /// What the remote is called, for the progress line.
    about: String,
}

impl Recovery {
    pub fn cancel(&self) {
        self.ctl.cancel();
    }

    pub fn progress(&self) -> Progress {
        let (done, total, engine) = self.ctl.progress();
        let elapsed = self.started.elapsed();
        // The search stops at the key, on average halfway, so this is the most it would take.
        let left = (done > total / 50 && done < total).then(|| elapsed.mul_f64((total - done) as f64 / done as f64));
        Progress {
            what: self.kind.what(),
            about: self.about.clone(),
            engine: engine_label(engine),
            percent: (done.min(total) as f64 / total.max(1) as f64 * 100.0) as u8,
            left,
        }
    }

    /// The result, once the search has finished.
    pub fn done(&mut self) -> Option<Done> {
        match self.result.try_recv() {
            Ok(done) => Some(done),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Done { found: false, message: "The key search stopped before it finished.".into(), redecode: false }),
        }
    }
}

/// Start the search `kind` for the key of the remote that sent `presses` as `protocol` (the press to
/// start from first); `serial` names it in the result (FAAC needs it to save the seed). `config_dir`:
/// where the key is saved (None: it is kept until KAT-GUI is closed). `Err` says why it cannot start.
pub fn start(kind: Kind, protocol: &str, serial: Option<u32>, presses: &[DecodedSignal], about: String, config_dir: Option<PathBuf>) -> Result<Recovery, String> {
    let started = Instant::now();
    let (tx, result) = channel();
    let dir = config_dir.unwrap_or_default();
    let spawn = |ctl: Ctl, worker: Box<dyn FnOnce() -> Done + Send>| -> Result<Recovery, String> {
        std::thread::Builder::new()
            .name("kat-recover".into())
            .spawn(move || {
                // A search that panics ends as a failure, so the progress panel does not hang.
                let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(worker)).unwrap_or_else(|_| Done { found: false, message: "The key search failed.".into(), redecode: false });
                let _ = tx.send(done);
            })
            .map_err(|e| format!("The key search could not start: {e}"))?;
        Ok(Recovery { kind, ctl, result, started, about: about.clone() })
    };
    let (ctl, worker) = match kind {
        Kind::Hitag2 => build_hitag2(protocol, presses, dir, started)?,
        Kind::Keeloq => build_keeloq(serial, presses, dir, started)?,
        Kind::Jlr => build_jlr(presses, dir, started)?,
        Kind::Faac => build_faac(serial, presses, dir, started)?,
    };
    spawn(ctl, worker)
}

type Built = Result<(Ctl, Box<dyn FnOnce() -> Done + Send>), String>;

/// "saved in <path>", or why not; the key is kept in memory either way.
fn saved(r: std::io::Result<PathBuf>) -> String {
    match r {
        Ok(path) => format!("saved in {}", path.display()),
        Err(e) => format!("not saved ({e}), kept until KAT-GUI is closed"),
    }
}

/// How long the search took, in words.
fn took(started: Instant) -> String {
    let s = started.elapsed().as_secs();
    if s < 90 {
        format!("{} s", s.max(1))
    } else {
        format!("{} min", (s + 30) / 60)
    }
}

// ---- HiTag2 (Fiat V1, Renault V1, Fiat V2) -----------------------------------------------------

/// The byte order the remote's cipher takes the key in (`mobile_recover::hitag2_saved_bytes`).
fn hitag2_saved_bytes(remote: hell::Hitag2Remote, key: u64) -> [u8; 6] {
    match remote {
        hell::Hitag2Remote::RenaultV1 | hell::Hitag2Remote::Hitag2Rke => hell::key_bytes(key),
        _ => hell::fiat_bcm_key(key),
    }
}

fn build_hitag2(protocol: &str, presses: &[DecodedSignal], dir: PathBuf, started: Instant) -> Built {
    let read = |s: &DecodedSignal| hell::frame_of(s.protocol_display_name.as_deref().unwrap_or(protocol), s);
    let f1 = read(presses.first().ok_or("needs a capture")?).map_err(|e| format!("Recover key (HiTag2): {e}"))?;
    let others: Vec<hell::Hitag2Frame> = presses[1..].iter().filter_map(|s| read(s).ok()).collect();
    // A second press of the same remote; a different button first, as KAT does.
    let f2 = others
        .iter()
        .filter(|f| hell::requests_for(&f1, Some(f)).is_ok())
        .max_by_key(|f| f.btn != f1.btn)
        .copied()
        .ok_or_else(|| format!("needs a second press of remote {:08X}: capture it once more (any button) and try again", f1.uid))?;
    let requests = hell::requests_for(&f1, Some(&f2)).map_err(|e| format!("Recover key (HiTag2): {e}"))?;
    let ctl = Arc::new(hell::BruteForceControl::default());
    let worker_ctl = Arc::clone(&ctl);
    let (uid, remote) = (f1.uid, f1.remote);
    let worker = Box::new(move || {
        // KAT's first step for a Fiat V1 remote (`app/hitag2_bf.rs`): a key saved for it may fit at
        // an epoch two or more counter wraps on, which the decoder's one-wrap retry misses. A sweep
        // of the saved key's epochs (about 0.2 s) fits it again, with no search.
        if remote == hell::Hitag2Remote::FiatV1 {
            if let Some((key, epoch)) = protocols::fiat_v1_saved_key_any_epoch(uid, f1.btn, f1.cnt as u16, f1.hop) {
                let saved = saved(hitag2_keys::save_key(&dir, uid, key, epoch));
                return Done {
                    found: true,
                    message: format!("Remote {uid:08X}: its saved HiTag2 key fits at epoch {epoch} after a counter wrap, no search needed ({saved}); its recordings send fresh codes now."),
                    redecode: true,
                };
            }
        }
        hitag2_outcome(hell::recover_key_any(&requests, &worker_ctl), uid, remote, &dir, started)
    });
    Ok((Ctl::Hitag2(ctl), worker))
}

fn hitag2_outcome(outcome: hell::BruteForceOutcome, uid: u32, remote: hell::Hitag2Remote, dir: &Path, started: Instant) -> Done {
    match outcome {
        hell::BruteForceOutcome::Found(found) if found.uid == uid => {
            let key = hitag2_saved_bytes(remote, found.key);
            let where_ = saved(hitag2_keys::save_key(dir, uid, key, 0));
            let effect = match remote {
                hell::Hitag2Remote::Hitag2Rke => "carry the recovered key (decode only)",
                hell::Hitag2Remote::FiatV2Hardened => "carry a key for this mask session, until the vehicle re-randomises it",
                _ => "send fresh codes",
            };
            let note = match remote {
                hell::Hitag2Remote::FiatV1 | hell::Hitag2Remote::RenaultV1 => " The key is fixed — only the rolling code changes each press — and it re-fits as the counter's hidden high bits (the epoch) advance.",
                _ => "",
            };
            Done {
                found: true,
                message: format!("HiTag2 key of remote {uid:08X} recovered in {} ({where_}); its recordings {effect} now.{note}", took(started)),
                redecode: true,
            }
        }
        hell::BruteForceOutcome::Found(found) => Done {
            found: false,
            message: format!("The HiTag2 key works only with the complemented UID {:08X}: KAT-GUI cannot send with it.", found.uid),
            redecode: false,
        },
        hell::BruteForceOutcome::Cancelled => Done { found: false, message: "Key recovery stopped.".into(), redecode: false },
        hell::BruteForceOutcome::NotFound => {
            let caveat = match remote {
                hell::Hitag2Remote::FiatV2 => " Fiat V2's counter and button layout is not confirmed against a real key.",
                hell::Hitag2Remote::FiatV2Hardened => " The hardened frame needs two presses of one button from one mask session: capture them in one burst, before using the vehicle.",
                hell::Hitag2Remote::Hitag2Rke => " The Hitag2 RKE counter and button layout is not confirmed against a real remote.",
                _ => "",
            };
            Done {
                found: false,
                message: format!("No HiTag2 key fits these presses of remote {uid:08X} (searched in {}).{caveat}", took(started)),
                redecode: false,
            }
        }
    }
}

// ---- KeeLoq magic serial -----------------------------------------------------------------------

fn build_keeloq(_serial: Option<u32>, presses: &[DecodedSignal], dir: PathBuf, started: Instant) -> Built {
    let frames: Vec<klbf::Frame> = presses.iter().map(|s| klbf::Frame::from_data(s.data)).collect();
    let learnings = klbf::AUTO_TYPES.to_vec();
    klbf::check_input(&frames, &learnings).map_err(|e| format!("Recover key (KeeLoq): {e}"))?;
    let serial = frames[0].serial();
    let ctl = Arc::new(klbf::Control::default());
    let worker_ctl = Arc::clone(&ctl);
    let worker = Box::new(move || match klbf::search(&frames, &learnings, &worker_ctl) {
        // More than one key, or one two presses alone may fit by chance: another press tells which.
        klbf::Outcome::Found(found) if !klbf::confirmed(&found, frames.len()) => Done {
            found: false,
            message: format!(
                "{} these presses of remote {serial:07X}, not yet for certain. Open another press of it and recover again.",
                if found.len() > 1 { format!("{} KeeLoq keys fit", found.len()) } else { "A KeeLoq key fits".to_string() }
            ),
            redecode: false,
        },
        klbf::Outcome::Found(found) => {
            let best = &found[0];
            let name = format!("BF_{serial:07X}");
            // The keys in use, and the file.
            add_keeloq_key(MfKey { name: name.clone(), learning: best.learning, key: best.man_key });
            let where_ = saved(keystore::append_user_key(&dir, &name, best.learning, best.man_key));
            Done {
                found: true,
                message: format!("KeeLoq key of remote {serial:07X} recovered in {} (type {}): {where_}; its recordings decode and send now.", took(started), best.learning),
                redecode: true,
            }
        }
        klbf::Outcome::Cancelled => Done { found: false, message: "Key recovery stopped.".into(), redecode: false },
        klbf::Outcome::NotFound => Done {
            found: false,
            message: format!("No KeeLoq key found for remote {serial:07X}. It may use a learning type the search does not cover."),
            redecode: false,
        },
    });
    Ok((Ctl::Keeloq(ctl), worker))
}

// ---- Jaguar Land Rover -------------------------------------------------------------------------

fn build_jlr(presses: &[DecodedSignal], dir: PathBuf, started: Instant) -> Built {
    let mut by_press: Vec<(u16, [u8; 8])> = Vec::new();
    for s in presses {
        let extra = s.extra.ok_or("a Jaguar Land Rover capture carries no enciphered payload")?;
        let p = (s.data as u16, extra.to_be_bytes());
        if !by_press.contains(&p) {
            by_press.push(p);
        }
    }
    if by_press.len() < 2 {
        return Err("needs two presses of the same fob (different presses)".into());
    }
    let folded = by_press[0].0;
    let ctl = Arc::new(jlr::RecoverControl::default());
    let worker_ctl = Arc::clone(&ctl);
    let worker = Box::new(move || {
        let found = jlr::recover_with(&by_press, &worker_ctl);
        if worker_ctl.cancel.load(Ordering::Relaxed) && found.is_empty() {
            return Done { found: false, message: "Key recovery stopped.".into(), redecode: false };
        }
        match found.as_slice() {
            [key] => {
                let name = format!("fob {folded:04X}");
                keys::get_keystore_mut().add_jlr_key(name.clone(), *key);
                let where_ = saved(keystore::append_jlr_key(&dir, &name, key));
                // Remember the fob by its highest-counter press, so "Send next code" is ahead of
                // every captured press.
                let mut latest: Option<jlr::Press> = None;
                for (f, payload) in &by_press {
                    if let Some(p) = jlr::try_decipher(payload, *f, key) {
                        if latest.is_none_or(|b| p.counter > b.counter) {
                            latest = Some(p);
                        }
                    }
                }
                let id_txt = latest.map_or_else(|| format!("{folded:04X}"), |p| format!("{:08X}", p.id));
                if let Some(p) = latest {
                    keys::get_keystore_mut().remember_jlr_fob(p.id, *key, p.counter, p.button);
                }
                Done {
                    found: true,
                    message: format!("Jaguar Land Rover car key of fob {id_txt} recovered in {} ({where_}); its recordings decode and send now (the key is not shown — it is a vehicle secret).", took(started)),
                    redecode: true,
                }
            }
            [] => Done {
                found: false,
                message: format!("No key fits fob {folded:04X}. A 2016-or-newer car (Hitag-Pro) uses a full-entropy key that is only in the car's module, not in the signal; more presses will not help."),
                redecode: false,
            },
            many => Done {
                found: false,
                message: format!("{} keys fit fob {folded:04X}; open another press of it and recover again.", many.len()),
                redecode: false,
            },
        }
    });
    Ok((Ctl::Jlr(ctl), worker))
}

// ---- FAAC SLH ----------------------------------------------------------------------------------

fn build_faac(serial: Option<u32>, presses: &[DecodedSignal], dir: PathBuf, started: Instant) -> Built {
    let frames: Vec<u64> = presses.iter().map(|s| s.data).collect();
    if frames.len() < 3 {
        return Err("needs three or more presses of the same remote".into());
    }
    let total = frames.len();
    let min_match = (total * 80).div_ceil(100).max(2);
    let serial = serial.or(presses.first().and_then(|s| s.serial));
    let ctl = Arc::new(faac_slh::RecoverControl::default());
    let worker_ctl = Arc::clone(&ctl);
    let worker = Box::new(move || match faac_slh::recover_seed_with(&frames, min_match, &worker_ctl) {
        Some((seed, matched)) => {
            let where_ = match serial {
                Some(serial) => {
                    keys::get_keystore_mut().remember_faac_slh_seed(serial, seed);
                    saved(keystore::append_faac_slh_seed(&dir, serial, seed, ""))
                }
                None => "not saved (the remote's serial is not known)".to_string(),
            };
            let serial_txt = serial.map_or_else(|| "FAAC SLH".to_string(), |s| format!("{s:07X}"));
            let confirm = if total < 4 { " With three presses a wrong seed can fit by chance: open another press to be sure." } else { "" };
            Done {
                found: true,
                message: format!("FAAC SLH seed of remote {serial_txt} recovered in {} ({matched} of {total} frames match; {where_}); its recordings decode and send now.{confirm}", took(started)),
                redecode: serial.is_some(),
            }
        }
        None => Done {
            found: false,
            message: if worker_ctl.cancel.load(Ordering::Relaxed) { "Seed recovery stopped.".into() } else { "No FAAC SLH seed found. Open more presses of the remote and try again.".into() },
            redecode: false,
        },
    });
    Ok((Ctl::Faac(ctl), worker))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sig(name: &str, encoder_capable: bool) -> DecodedSignal {
        DecodedSignal { encoder_capable, protocol_display_name: Some(name.to_string()), ..DecodedSignal::new(0x1234_5678, 64) }
    }

    /// Which search fits a remote whose key is unknown, and which protocols get none.
    #[test]
    fn the_engine_matches_the_protocol() {
        // A KeeLoq frame no key decrypts.
        assert_eq!(engine_for(klbf::UNKNOWN_NAME, &sig(klbf::UNKNOWN_NAME, false)), Some(Kind::Keeloq));
        assert_eq!(engine_for(&format!("KeeLoq (DoorHan) [{}]", klbf::UNKNOWN_NAME), &sig("x", false)), Some(Kind::Keeloq));
        // Jaguar Land Rover, key unknown (encoder-incapable); with the key it is not offered.
        let jlr = protocols::ford_v1_jlr_name();
        assert_eq!(engine_for(jlr, &sig(jlr, false)), Some(Kind::Jlr));
        assert_eq!(engine_for(jlr, &sig(jlr, true)), None);
        // FAAC SLH without its seed.
        assert_eq!(engine_for("Faac SLH", &sig("Faac SLH", false)), Some(Kind::Faac));
        assert_eq!(engine_for("Faac SLH", &sig("Faac SLH", true)), None);
        // A car remote KAT encodes, and a KeeLoq with its key, get none.
        assert_eq!(engine_for("Ford V0", &sig("Ford V0", true)), None);
        assert_eq!(engine_for("KeeLoq (DoorHan)", &sig("KeeLoq (DoorHan)", true)), None);
    }

    /// A search says what it still needs when there are too few presses (no thread is started).
    #[test]
    fn too_few_presses_is_told() {
        let one = vec![sig("Ford V1 (JLR)", false)];
        assert!(start(Kind::Jlr, "Ford V1 (JLR)", Some(1), &one, "x".into(), None).is_err_and(|e| e.contains("a Jaguar Land Rover capture carries no enciphered payload")));
        let two_faac = vec![sig("Faac SLH", false); 2];
        assert!(start(Kind::Faac, "Faac SLH", Some(1), &two_faac, "x".into(), None).is_err_and(|e| e.contains("three or more presses")));
        assert!(start(Kind::Hitag2, "Fiat V1", Some(1), &[], "x".into(), None).is_err_and(|e| e.contains("needs a capture")));
    }
}
