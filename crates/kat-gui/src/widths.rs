//! How many pulses there are of each length.

use kat_core::parts::{Measured, Part};
use kat_core::recording::Recording;

/// Lengths fall into this many groups at most.
const GROUPS: f64 = 56.0;
/// Widths of a group (µs). Receivers measure in steps of 4 µs or less: a group is a whole number of them.
const STEPS: [f64; 12] = [4.0, 8.0, 12.0, 20.0, 40.0, 80.0, 120.0, 200.0, 400.0, 800.0, 2_000.0, 4_000.0];

#[derive(Debug, Clone, PartialEq)]
pub struct Widths {
    /// Where the first group begins, and how wide each is (µs).
    pub from_us: f64,
    pub step_us: f64,
    /// The pulses in each group, on and off.
    pub on: Vec<u32>,
    pub off: Vec<u32>,
    /// Pulses longer or shorter than any group.
    pub beyond: usize,
}

impl Widths {
    pub fn of(rec: &Recording, part: &Part, measured: &Measured) -> Self {
        let pulses = || part.copies.iter().flat_map(|c| &rec.pulses[c.pulses.clone()]);
        let mut all: Vec<f64> = pulses().map(|p| f64::from(p.duration_us)).collect();
        all.sort_by(f64::total_cmp);
        let at = |share: f64| all.get((all.len() as f64 * share) as usize).copied().unwrap_or(100.0);
        // All but the odd ones; a pause inside a frame is not a data pulse.
        let tick = measured.clock.as_ref().map(|c| c.tick_us);
        let high = at(0.97).min(tick.map_or(f64::MAX, |t| 6.4 * t));
        let low = at(0.03).min(high);
        let (from, to) = (low - 0.25 * (high - low).max(low * 0.4), high + 0.2 * (high - low).max(high * 0.3));
        let step_us = STEPS.into_iter().find(|s| (to - from) / s <= GROUPS).unwrap_or(STEPS[STEPS.len() - 1]);
        let from_us = ((from / step_us).floor() * step_us).max(0.0);
        let groups = (((to - from_us) / step_us).ceil() as usize).max(4);
        let mut out = Self { from_us, step_us, on: vec![0; groups], off: vec![0; groups], beyond: 0 };
        for p in pulses() {
            let i = ((f64::from(p.duration_us) - from_us) / step_us).floor();
            match (if p.level { &mut out.on } else { &mut out.off }).get_mut(i as usize).filter(|_| i >= 0.0) {
                Some(n) => *n += 1,
                None => out.beyond += 1,
            }
        }
        out
    }

    pub fn to_us(&self) -> f64 {
        self.from_us + self.step_us * self.on.len() as f64
    }

    /// The most pulses in a group.
    pub fn most(&self) -> u32 {
        self.on.iter().chain(&self.off).copied().max().unwrap_or(0).max(1)
    }
}
