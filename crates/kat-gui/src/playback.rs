//! An IQ recording played as if a radio heard it, through the same receive path: to try the program
//! without a radio, and to test it.

use kat_radio::iq_file::IqFileSpec;
use kat_radio::rx::{LiveRx, LiveShared, Tap};
use kat_radio::RadioEvent;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Blocks a second, about as many as a HackRF sends.
const BLOCKS: u32 = 30;

pub struct Playback {
    spec: IqFileSpec,
    events: Option<Sender<RadioEvent>>,
    speed: f64,
    on: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Playback {
    pub fn new(path: &Path, events: Sender<RadioEvent>, speed: f64) -> anyhow::Result<Self> {
        let spec = IqFileSpec::resolve(path.to_path_buf(), None, None, 433_920_000).map_err(anyhow::Error::msg)?;
        Ok(Self { spec, events: Some(events), speed, on: Arc::new(AtomicBool::new(true)), thread: None })
    }

    pub fn start(&mut self, tap: Tap) -> anyhow::Result<()> {
        let Some(events) = self.events.take() else { return Ok(()) };
        let mut file = std::fs::File::open(&self.spec.path)?;
        let (rate, format, speed, on) = (self.spec.sample_rate, self.spec.format, self.speed, self.on.clone());
        // Read as the opened file is: with what it was recorded for where the file says, or in the middle.
        let target = self.spec.target_hz;
        let offset = f64::from(target) - f64::from(self.spec.centre_hz);
        let shared = LiveShared::new(self.on.clone(), Arc::new(AtomicU32::new(0)), target);
        shared.set_tap(Some(tap));
        self.thread = Some(std::thread::Builder::new().name("playback".into()).spawn(move || {
            let mut rx = LiveRx::at_offset(rate, offset, format, target, events);
            let mut block = vec![0u8; (rate / BLOCKS) as usize * format.bytes_per_sample()];
            let (started, mut played) = (Instant::now(), 0f64);
            while on.load(Ordering::SeqCst) {
                let mut n = 0;
                while n < block.len() {
                    match file.read(&mut block[n..]) {
                        Ok(0) | Err(_) => break,
                        Ok(k) => n += k,
                    }
                }
                if n == 0 {
                    break;
                }
                rx.process(&block[..n], &shared);
                played += 1.0 / f64::from(BLOCKS) / speed;
                let due = Duration::from_secs_f64(played);
                if let Some(wait) = due.checked_sub(started.elapsed()) {
                    std::thread::sleep(wait);
                }
            }
            rx.finish();
            on.store(false, Ordering::SeqCst);
        })?);
        Ok(())
    }

    /// The recording has been played to its end.
    pub fn is_over(&self) -> bool {
        self.thread.is_some() && !self.on.load(Ordering::SeqCst)
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.on.store(false, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
