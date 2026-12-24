//! The stretch of time on screen, and how times are written.

use eframe::egui::Rect;

/// The shortest stretch shown (µs).
pub const SHORTEST: f64 = 400.0;

/// What part of a recording is on screen, in µs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub start: f64,
    pub width: f64,
}

impl View {
    pub fn all(total: f64) -> Self {
        Self { start: 0.0, width: total.max(SHORTEST) }
    }

    pub fn end(&self) -> f64 {
        self.start + self.width
    }

    pub fn middle(&self) -> f64 {
        self.start + self.width / 2.0
    }

    /// Where time `t` is drawn in `rect`.
    pub fn x(&self, t: f64, rect: Rect) -> f32 {
        rect.left() + ((t - self.start) / self.width) as f32 * rect.width()
    }

    /// The time drawn at `x` in `rect`.
    pub fn time(&self, x: f32, rect: Rect) -> f64 {
        self.start + f64::from((x - rect.left()) / rect.width().max(1.0)) * self.width
    }

    /// Show `width` µs from `start`, kept inside a recording of `total` µs.
    pub fn set(&mut self, start: f64, width: f64, total: f64) {
        let total = total.max(SHORTEST);
        self.width = width.clamp(SHORTEST.min(total), total);
        self.start = start.clamp(0.0, total - self.width);
    }

    /// Zoom by `factor` (below 1 is closer), the time at `keep` (0 left, 1 right) staying put.
    pub fn zoom(&mut self, factor: f64, keep: f64, total: f64) {
        let total = total.max(SHORTEST);
        let width = (self.width * factor).clamp(SHORTEST.min(total), total);
        self.set(self.start + (self.width - width) * keep, width, total);
    }
}

/// Places to mark on a ruler, at most `most` of them, and the step between them (µs, or Hz).
pub fn ticks(view: &View, most: usize) -> (Vec<f64>, f64) {
    let mut step = 10.0;
    'found: loop {
        for k in [1.0, 2.0, 5.0] {
            if view.width / (step * k) <= most.max(1) as f64 {
                step *= k;
                break 'found;
            }
        }
        step *= 10.0;
    }
    let first = (view.start / step).ceil() as i64;
    let marks = (first..).map(|i| i as f64 * step).take_while(|t| *t <= view.end()).collect();
    (marks, step)
}

/// A place in the recording, as exact as a ruler with this step needs.
pub fn place(us: f64, step: f64) -> String {
    if step >= 1e6 {
        format!("{:.0} s", us / 1e6)
    } else if step >= 1e5 {
        format!("{:.1} s", us / 1e6)
    } else if step >= 1e3 {
        format!("{:.0} ms", us / 1e3)
    } else {
        format!("{:.2} ms", us / 1e3)
    }
}

/// A length of time.
pub fn length(us: f64) -> String {
    if us >= 1e6 {
        format!("{:.2} s", us / 1e6)
    } else if us >= 1e4 {
        format!("{:.1} ms", us / 1e3)
    } else {
        format!("{us:.0} µs")
    }
}

/// A place in the recording in seconds.
pub fn seconds(us: f64) -> String {
    format!("{:.2} s", us / 1e6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_stays_inside_the_recording() {
        let total = 1e6;
        let mut v = View::all(total);
        v.zoom(0.5, 0.25, total);
        assert_eq!((v.start, v.width), (125_000.0, 500_000.0));
        v.zoom(1e-9, 0.5, total);
        assert_eq!(v.width, SHORTEST);
        v.zoom(1e9, 0.5, total);
        assert_eq!(v, View::all(total));
        v.set(2e6, 1_000.0, total);
        assert_eq!(v.end(), total);
        // a recording shorter than the shortest view
        v.set(5.0, 10.0, 100.0);
        assert_eq!((v.start, v.width), (0.0, SHORTEST));
        let rect = Rect::from_min_max([100.0, 0.0].into(), [300.0, 10.0].into());
        let v = View { start: 1_000.0, width: 2_000.0 };
        assert_eq!((v.x(2_000.0, rect), v.time(200.0, rect)), (200.0, 2_000.0));
    }

    #[test]
    fn rulers_and_words() {
        let (t, step) = ticks(&View { start: 2_217_500.0, width: 17_000.0 }, 9);
        assert_eq!((step, t[0], t.len()), (2_000.0, 2_218_000.0, 9));
        assert_eq!(place(t[0], step), "2218 ms");
        assert_eq!(place(1_500_000.0, 5e5), "1.5 s");
        assert_eq!(place(250.0, 50.0), "0.25 ms");
        assert_eq!((length(259.0), length(17_000.0), length(1.5e6)), ("259 µs".into(), "17.0 ms".into(), "1.50 s".into()));
        // The band around the frequency of a radio that hops.
        assert_eq!(ticks(&View { start: -1_250_000.0, width: 2_000_000.0 }, 4), (vec![-1e6, -5e5, 0.0, 5e5], 5e5));
        for width in [400.0, 3e3, 7e4, 1e6, 3e7, 6e8] {
            let (t, _) = ticks(&View { start: 0.0, width }, 8);
            assert!((3..=9).contains(&t.len()), "{width}: {}", t.len());
        }
    }
}
