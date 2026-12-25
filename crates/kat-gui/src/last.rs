//! The last half minute of raw samples, held in memory while a radio listens: a press that was just heard can be kept as an IQ
//! recording, though nobody had started one.

use kat_core::radio::dsp::IqFormat;
use kat_radio::recorder::recording_file_name;
use kat_radio::rx::Samples;
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// So much is held: half a minute of a HackRF or an RTL-SDR, and less of a radio whose samples are larger.
const SECONDS: u64 = 30;
const MOST_BYTES: usize = 128 << 20;

/// How samples were taken. A recording has one frequency and no gap, so those taken in another way begin it anew.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Taken {
    format: IqFormat,
    rate: u32,
    centre_hz: u32,
    target_hz: u32,
    session: u64,
}

impl Taken {
    fn bytes_a_second(&self) -> usize {
        self.rate as usize * self.format.bytes_per_sample()
    }
}

#[derive(Default, Clone)]
pub struct Last {
    taken: Option<Taken>,
    blocks: VecDeque<Arc<Vec<u8>>>,
    bytes: usize,
}

impl Last {
    /// These came in; `block` holds a copy of them. What is given back is no longer needed and can be filled again.
    pub fn push(&mut self, s: &Samples, block: Vec<u8>) -> Option<Vec<u8>> {
        let taken = Taken { format: s.format, rate: s.sample_rate, centre_hz: s.centre_hz, target_hz: s.target_hz, session: s.session };
        if self.taken != Some(taken) {
            *self = Self { taken: Some(taken), ..Self::default() };
        }
        self.bytes += block.len();
        self.blocks.push_back(Arc::new(block));
        let most = (taken.bytes_a_second() * SECONDS as usize).min(MOST_BYTES);
        let mut spare = None;
        // The oldest go as soon as there is enough without them.
        while self.blocks.front().is_some_and(|b| self.bytes - b.len() >= most) {
            let old = self.blocks.pop_front()?;
            self.bytes -= old.len();
            spare = Arc::try_unwrap(old).ok();
        }
        spare
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// How much there is, in whole seconds.
    pub fn seconds(&self) -> u64 {
        self.taken.map_or(0, |t| (self.bytes / t.bytes_a_second().max(1)) as u64)
    }

    /// Write them into the folder `into`, under a name that says how they were taken. Nothing is left of a file that could not
    /// be finished.
    pub fn write(&self, into: &Path) -> std::io::Result<PathBuf> {
        let t = self.taken.ok_or_else(|| std::io::Error::other("Nothing was heard yet"))?;
        std::fs::create_dir_all(into)?;
        let path = kat_core::export::unique_path(&into.join(recording_file_name(t.centre_hz, t.rate, t.target_hz, t.format)));
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
        let written = self.blocks.iter().try_for_each(|b| file.write_all(b)).and_then(|()| file.flush());
        drop(file);
        match written {
            Ok(()) => Ok(path),
            Err(e) => {
                let _ = std::fs::remove_file(&path);
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(bytes: &[u8], format: IqFormat, target_hz: u32, session: u64) -> Samples<'_> {
        Samples { bytes, format, sample_rate: 100, centre_hz: target_hz - 25, target_hz, session, at: 0 }
    }

    /// Half a minute stays, the newest, in order; a block that is no longer needed comes back to be filled again. Another
    /// frequency, or the radio started again, begins it anew: a recording has neither two frequencies nor a gap.
    #[test]
    fn the_last_half_minute_stays() {
        let dir = std::env::temp_dir().join(format!("kat-gui-last-{}", std::process::id()));
        let mut last = Last::default();
        assert!(last.seconds() == 0 && last.write(&dir).is_err() && !dir.exists());
        // Half a second at a time.
        let mut spares = 0;
        for n in 0..100u8 {
            let block = vec![n; 100];
            spares += usize::from(last.push(&samples(&block, IqFormat::Cs8, 433_920_000, 1), block.clone()).is_some());
            assert_eq!(last.seconds(), (u64::from(n) + 1).min(60) / 2);
        }
        assert_eq!(spares, 40);
        let path = last.write(&dir).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("kat_433919975Hz_100sps_rx433920000Hz_") && name.ends_with(".cs8"), "{name}");
        let kept = std::fs::read(&path).unwrap();
        assert!(kept.len() == 6_000 && kept.chunks(100).zip(40..).all(|(b, n)| b.iter().all(|v| *v == n)));
        assert_ne!(last.write(&dir).unwrap(), path, "the first one stays as it is");
        // One that is being written is not taken away from under it.
        let copy = last.clone();
        assert!(last.push(&samples(&[7; 100], IqFormat::Cs8, 433_920_000, 1), vec![7; 100]).is_none() && copy.seconds() == 30);
        for (target, session) in [(315_000_000, 1), (315_000_000, 2)] {
            last.push(&samples(&[1; 400], IqFormat::Cs8, target, session), vec![1; 400]);
            assert_eq!(last.seconds(), 2, "{target} {session}");
        }
        last.clear();
        assert_eq!(last.seconds(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
