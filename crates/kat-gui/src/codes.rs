//! Which code of a remote comes next. A receiver takes a rolling code once, so the next one goes on from the newest there
//! is: the last press that was recorded of the remote, or the last code that was sent from here. The latter is kept in
//! KAT-GUI's data folder, as KAT keeps it in its session: another day the code after it is sent, and not the same again.

use crate::library;
use crate::tx;
use chrono::{DateTime, Local};
use kat_core::protocols::DecodedSignal;
use kat_core::recording::{Frame, Kind, Recording};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

/// What tells a frame from the others of its remote.
type Bits = (u64, Option<u64>);

/// So many presses are remembered as older than a code.
const OLDER: usize = 32;

fn bits(s: &DecodedSignal) -> Bits {
    (s.data, s.extra)
}

/// The code that the next one of a remote goes on from, where that is not the newest press recorded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Code {
    /// The remote, as the library tells them apart ([`library::key`]).
    pub remote: String,
    pub protocol: String,
    serial: Option<u32>,
    button: Option<u8>,
    counter: Option<u16>,
    check: bool,
    data: u64,
    long: usize,
    extra: Option<u64>,
    /// When it was sent, or chosen.
    pub at: DateTime<Local>,
    /// It is a press that was recorded, and the user said to go on from it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub chosen: bool,
    /// The newest presses recorded up to then: only a later one takes its place.
    older: Vec<Bits>,
}

impl Code {
    pub fn signal(&self) -> DecodedSignal {
        DecodedSignal {
            serial: self.serial,
            button: self.button,
            counter: self.counter,
            crc_valid: self.check,
            data: self.data,
            data_count_bit: self.long,
            encoder_capable: true,
            extra: self.extra,
            protocol_display_name: Some(self.protocol.clone()),
        }
    }
}

/// Where a code that others go on from comes from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum From {
    /// This press of the recording, the newest of its remote.
    Press(usize),
    /// It was sent from here.
    Sent(DateTime<Local>),
    /// The user said to go on from this press.
    Chosen(DateTime<Local>),
}

/// What the next code of a remote goes on from.
#[derive(Debug, Clone, PartialEq)]
pub struct Base {
    pub remote: String,
    pub protocol: String,
    pub signal: DecodedSignal,
    pub from: From,
    older: Vec<Bits>,
}

impl Base {
    /// The code after `sent`, which was built on this one, goes on from that.
    pub fn after(&self, sent: &DecodedSignal) -> Code {
        self.code(sent, false)
    }

    fn code(&self, s: &DecodedSignal, chosen: bool) -> Code {
        Code {
            remote: self.remote.clone(),
            protocol: self.protocol.clone(),
            serial: s.serial.or(self.signal.serial),
            button: s.button.or(self.signal.button),
            counter: s.counter,
            check: s.crc_valid,
            data: s.data,
            long: s.data_count_bit,
            extra: s.extra,
            at: Local::now(),
            chosen,
            older: self.older.clone(),
        }
    }
}

/// Whether counter `a` comes after `b` in a remote whose counter moves by `step`. It goes round at its end.
pub fn is_later(a: u16, b: u16, step: i32) -> bool {
    let ahead = i32::from(a.wrapping_sub(b) as i16);
    ahead * step.signum() > 0
}

/// Whether this frame of the recording came in damaged. One in a key file never came in: it is as it was written.
pub fn is_damaged(rec: &Recording, f: &Frame) -> bool {
    f.check == Some(false) && rec.kind != Kind::Key
}

/// Whether a code can be built on it: it came in whole, and is a press.
fn is_good(rec: &Recording, f: &Frame) -> bool {
    f.signal.encoder_capable && !is_damaged(rec, f) && !f.is_release()
}

/// The newest press like press `n`: of the same protocol, and of the same remote if the frame names one.
pub fn newest(rec: &Recording, n: usize) -> Option<usize> {
    let on = rec.press_frame(n)?;
    let own = |i: &usize| rec.press_frame(*i).is_some_and(|f| f.protocol == on.protocol && f.signal.serial == on.signal.serial && is_good(rec, f));
    (0..rec.presses.len()).rev().find(own)
}

/// The codes that were sent, the last one of each remote.
#[derive(Default)]
pub struct Codes {
    /// None keeps them for this run only.
    file: Option<PathBuf>,
    all: Vec<Code>,
}

impl Codes {
    pub fn new(dir: Option<&Path>) -> Self {
        let file = dir.map(|d| d.join("codes.json"));
        let all = file.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { file, all }
    }

    /// The last code of a remote that was sent from here, or the press that was chosen to go on from.
    pub fn last(&self, remote: &str) -> Option<&Code> {
        self.all.iter().find(|c| c.remote == remote)
    }

    /// What the next code of the remote of press `n` goes on from: the newest there is. `id`: the recording, as the library
    /// has it. None: no code can be built on what was recorded.
    pub fn base(&self, rec: &Recording, n: usize, id: &str) -> Option<Base> {
        let on = rec.press_frame(n)?;
        let (protocol, number) = (&on.protocol, on.remote());
        // Of a frame that names no remote a later one can be another's: only the press itself is sure.
        let recorded = if number.is_some() { newest(rec, n) } else { Some(n).filter(|_| is_good(rec, on)) };
        let recorded = recorded.and_then(|i| Some((i, rec.press_frame(i)?)));
        let remote = library::key(protocol, number.as_deref(), id);
        let kept = self.last(&remote).filter(|c| c.protocol == *protocol).filter(|c| {
            let Some((_, f)) = recorded else { return number.is_some() };
            // It was sent after that press; or else the counter tells.
            let before = || matches!((f.signal.counter, c.counter), (Some(r), Some(s)) if !is_later(r, s, tx::step(protocol, &f.signal)));
            c.older.contains(&bits(&f.signal)) || number.is_some() && before()
        });
        let mut older = kept.map_or(Vec::new(), |c| c.older.clone());
        if let Some(b) = recorded.map(|(_, f)| bits(&f.signal)).filter(|b| !older.contains(b)) {
            older.push(b);
            let more = older.len().saturating_sub(OLDER);
            older.drain(..more);
        }
        let (signal, from) = match (kept, recorded) {
            (Some(c), _) => (c.signal(), if c.chosen { From::Chosen(c.at) } else { From::Sent(c.at) }),
            // As KAT has it: the name says of a KeeLoq remote which maker's key it is.
            (None, Some((i, f))) => (DecodedSignal { protocol_display_name: Some(protocol.clone()), ..f.signal.clone() }, From::Press(i)),
            (None, None) => return None,
        };
        Some(Base { remote, protocol: protocol.clone(), signal, from, older })
    }

    /// From now on go on from this code: it was sent.
    pub fn keep(&mut self, code: Code) -> Result<(), String> {
        self.all.retain(|c| c.remote != code.remote);
        self.all.push(code);
        self.write()
    }

    /// With press `n` on screen, go on from press `from` of the same remote, whatever came after it.
    pub fn choose(&mut self, rec: &Recording, n: usize, from: usize, id: &str) -> Result<(), String> {
        let Some(base) = self.base(rec, n, id) else { return Ok(()) };
        let Some(f) = rec.press_frame(from).filter(|f| is_good(rec, f)) else { return Ok(()) };
        self.keep(base.code(&f.signal, true))
    }

    /// Go on from what is recorded again.
    pub fn forget(&mut self, remote: &str) -> Result<(), String> {
        let before = self.all.len();
        self.all.retain(|c| c.remote != remote);
        if self.all.len() == before { Ok(()) } else { self.write() }
    }

    /// In one step, so that a crash leaves the old file or the new; and for the user alone: whoever has it can go on from
    /// these codes.
    fn write(&self) -> Result<(), String> {
        let Some(file) = &self.file else { return Ok(()) };
        let part = file.with_extension("json.part");
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")))?;
            // (Left by a crash, it would keep the rights it has.)
            let _ = std::fs::remove_file(&part);
            let mut to = std::fs::OpenOptions::new();
            to.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut to, 0o600);
            let mut to = to.open(&part)?;
            to.write_all(&serde_json::to_vec_pretty(&self.all)?)?;
            to.sync_all()?;
            std::fs::rename(&part, file)
        };
        write().map_err(|e| format!("The last code that was sent could not be written down: {e}. When KAT-GUI is started again it can send this one once more."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::gate_remote;
    use kat_core::capture::RfModulation;

    /// A recording of the made-up gate remote with these buttons pressed.
    fn heard(buttons: &[u8]) -> Recording {
        let rec = Recording::of_pulses("gate", &gate_remote(buttons).1, 433_920_000, Some(RfModulation::AM));
        assert_eq!(rec.presses.len(), buttons.len());
        rec
    }

    fn counter(rec: &Recording, n: usize) -> u16 {
        rec.press_frame(n).unwrap().signal.counter.unwrap()
    }

    #[test]
    fn counters_go_round_and_some_count_down() {
        assert!(is_later(6, 5, 1) && !is_later(5, 5, 1) && !is_later(4, 5, 1) && is_later(8, 5, 3));
        assert!(is_later(2, 0xFFFE, 1) && !is_later(0xFFFE, 2, 1));
        assert!(is_later(4, 5, -1) && !is_later(6, 5, -1) && is_later(0xFFFF, 0, -1));
    }

    /// The newest press, whichever is on screen; then what was sent, until a later press is recorded.
    #[test]
    fn a_code_goes_on_from_the_newest_there_is() {
        let long = heard(&[1, 2, 1, 2, 1, 2]);
        // The first three of them, as another recording has them.
        let short = heard(&[1, 2, 1]);
        let mut codes = Codes::default();
        for n in 0..3 {
            let base = codes.base(&short, n, "a").unwrap();
            assert_eq!((base.from, base.signal.counter), (From::Press(2), Some(counter(&short, 2))));
        }
        // The code after it is sent, and then the one after that.
        let sent = |k: usize| DecodedSignal { protocol_display_name: None, ..long.press_frame(k).unwrap().signal.clone() };
        let base = codes.base(&short, 0, "a").unwrap();
        codes.keep(base.after(&sent(3))).unwrap();
        let base = codes.base(&short, 1, "a").unwrap();
        assert!(matches!(base.from, From::Sent(_)) && base.signal.counter == Some(counter(&long, 3)));
        codes.keep(base.after(&sent(4))).unwrap();
        assert_eq!(codes.base(&short, 0, "a").unwrap().signal.counter, Some(counter(&long, 4)));
        // Another recording of the remote, older than what was sent, and one that is newer.
        let older = heard(&[1, 2, 1, 2]);
        assert_eq!(codes.base(&older, 0, "b").unwrap().signal.counter, Some(counter(&long, 4)));
        let base = codes.base(&long, 0, "c").unwrap();
        assert_eq!((base.from, base.signal.counter), (From::Press(5), Some(counter(&long, 5))));
        // The user knows better: from the second press on, also after a code was sent from there.
        codes.choose(&long, 1, 1, "c").unwrap();
        let base = codes.base(&long, 4, "c").unwrap();
        assert!(matches!(base.from, From::Chosen(_)) && base.signal.counter == Some(counter(&long, 1)));
        codes.keep(base.after(&sent(2))).unwrap();
        let base = codes.base(&long, 4, "c").unwrap();
        assert!(matches!(base.from, From::Sent(_)) && base.signal.counter == Some(counter(&long, 2)));
        codes.forget(&base.remote).unwrap();
        assert_eq!(codes.base(&long, 1, "c").unwrap().from, From::Press(5));
    }

    /// A frame that names no remote: a later press can be another's, so it takes the user's word that it is not.
    #[test]
    fn presses_without_a_number_are_not_taken_for_one_remote() {
        let mut rec = heard(&[1, 2, 1, 2]);
        rec.frames.iter_mut().for_each(|f| f.signal.serial = None);
        let mut codes = Codes::default();
        let base = codes.base(&rec, 1, "a").unwrap();
        assert_eq!((base.from, newest(&rec, 1)), (From::Press(1), Some(3)));
        // A code after it was sent: with that press on screen it goes on from there, with another it does not.
        codes.keep(base.after(&rec.press_frame(2).unwrap().signal.clone())).unwrap();
        assert!(matches!(codes.base(&rec, 1, "a").unwrap().from, From::Sent(_)));
        assert_eq!(codes.base(&rec, 0, "a").unwrap().from, From::Press(0));
        codes.choose(&rec, 0, 3, "a").unwrap();
        let base = codes.base(&rec, 0, "a").unwrap();
        assert!(matches!(base.from, From::Chosen(_)) && base.signal.counter == Some(counter(&rec, 3)));
        codes.forget(&base.remote).unwrap();
        assert_eq!(codes.base(&rec, 0, "a").unwrap().from, From::Press(0));
    }

    /// They are there again the next time, and nobody else can read them.
    #[test]
    fn codes_are_written_down() {
        let dir = std::env::temp_dir().join(format!("kat-gui-codes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let rec = heard(&[1, 2]);
        let mut codes = Codes::new(Some(&dir));
        let base = codes.base(&rec, 0, "a").unwrap();
        codes.choose(&rec, 0, 0, "a").unwrap();
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.join("codes.json")).unwrap().permissions()) & 0o777, 0o600);
        let mut again = Codes::new(Some(&dir));
        assert_eq!((again.last(&base.remote), again.last("another")), (codes.last(&base.remote), None));
        assert_eq!(again.base(&rec, 1, "a").unwrap().signal, DecodedSignal { protocol_display_name: Some(base.protocol.clone()), ..rec.press_frame(0).unwrap().signal.clone() });
        again.forget(&base.remote).unwrap();
        assert!(Codes::new(Some(&dir)).all.is_empty());
        std::fs::write(dir.join("codes.json"), "{").unwrap();
        assert!(Codes::new(Some(&dir)).all.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
