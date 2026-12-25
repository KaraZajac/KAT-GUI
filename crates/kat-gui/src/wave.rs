//! Drawing a carrier that is on or off.

use crate::time::View;
use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};
use kat_core::radio::LevelDuration;
use kat_core::recording::Recording;

/// Changes closer together than this (points) are drawn as one block.
const DENSE: f32 = 0.8;

/// The line to draw and the stretches too dense for one, as x positions.
#[derive(Debug, Default, PartialEq)]
pub struct Trace {
    /// (x, on) at every change of level, from the left edge on.
    pub steps: Vec<(f32, bool)>,
    pub blocks: Vec<(f32, f32)>,
}

pub fn trace(pulses: &[LevelDuration], starts: &[u64], view: &View, rect: Rect) -> Trace {
    let mut out = Trace::default();
    // While a radio listens, the time on screen can begin before the recording, and after its last pulse.
    let mut last = view.x(0.0, rect).max(rect.left());
    let from = view.start.max(0.0) as u64;
    if pulses.is_empty() {
        return out;
    }
    let first = starts.partition_point(|&s| s <= from).saturating_sub(1).min(pulses.len() - 1);
    out.steps.push((last, pulses[first].level && starts.get(first + 1).is_none_or(|end| *end > from)));
    for i in first + 1..pulses.len() {
        let x = view.x(starts[i] as f64, rect);
        if x >= rect.right() {
            break;
        }
        if x - last < DENSE {
            match out.blocks.last_mut() {
                Some(b) if last - b.1 < DENSE => b.1 = x,
                _ => out.blocks.push((last, x)),
            }
        }
        match out.steps.last_mut() {
            Some(s) if x - last < DENSE => s.1 = pulses[i].level,
            _ => out.steps.push((x, pulses[i].level)),
        }
        last = x;
    }
    // Behind the last pulse it is off.
    if let Some(x) = starts.get(pulses.len()).map(|end| view.x(*end as f64, rect)).filter(|x| *x > last && *x < rect.right()) {
        if out.steps.last().is_some_and(|s| s.1) {
            out.steps.push((x, false));
        }
    }
    out
}

/// Draw the carrier of the part of `rec` in `view` as a line in `rect`: high is on.
pub fn draw(painter: &Painter, rec: &Recording, view: &View, rect: Rect, color: Color32, width: f32) {
    draw_pulses(painter, &rec.pulses, &rec.starts, view, rect, color, width);
}

/// The same for any pulses; `starts`: where each begins (µs), and where the last ends.
pub fn draw_pulses(painter: &Painter, pulses: &[LevelDuration], starts: &[u64], view: &View, rect: Rect, color: Color32, width: f32) {
    let t = trace(pulses, starts, view, rect);
    let y = |on: bool| if on { rect.top() } else { rect.bottom() };
    let mut points = Vec::with_capacity(t.steps.len() * 2 + 1);
    for (i, &(x, on)) in t.steps.iter().enumerate() {
        if i > 0 {
            points.push(Pos2::new(x, y(t.steps[i - 1].1)));
        }
        points.push(Pos2::new(x, y(on)));
    }
    if let Some(&(_, on)) = t.steps.last() {
        points.push(Pos2::new(rect.right(), y(on)));
    }
    for (a, b) in t.blocks {
        painter.rect_filled(Rect::from_x_y_ranges(a..=b.max(a + 0.5), rect.y_range()), 0.0, color);
    }
    painter.add(Shape::line(points, Stroke::new(width, color)));
}

/// Draw a burst from end to end as a line in `rect`; its pulses (µs) are above 0 when on, below when off.
pub fn outline(painter: &Painter, pulses: &[i32], rect: Rect, color: Color32) {
    let total: f64 = pulses.iter().map(|d| f64::from(d.unsigned_abs())).sum::<f64>().max(1.0);
    let x = |us: f64| rect.left() + (us / total) as f32 * rect.width();
    let mut points = vec![rect.left_bottom()];
    let mut at = 0.0;
    for d in pulses {
        let y = if *d > 0 { rect.top() } else { rect.bottom() };
        points.push(Pos2::new(x(at), y));
        at += f64::from(d.unsigned_abs());
        points.push(Pos2::new(x(at), y));
    }
    points.push(rect.right_bottom());
    painter.add(Shape::line(points, Stroke::new(1.2, color)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_trace_shows_every_change_or_a_block() {
        let dir = std::env::temp_dir().join(format!("kat-gui-wave-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("steps.sub");
        let raw: Vec<String> = (0..200).flat_map(|_| ["100".to_string(), "-100".to_string()]).collect();
        std::fs::write(&path, format!("Filetype: Flipper SubGhz RAW File\nVersion: 1\nFrequency: 433920000\nPreset: FuriHalSubGhzPresetOok650Async\nProtocol: RAW\nRAW_Data: {}\n", raw.join(" "))).unwrap();
        let rec = kat_core::recording::open(Path::new(&path)).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(rec.length_us(), 40_000);
        let rect = Rect::from_min_max([0.0, 0.0].into(), [100.0, 10.0].into());
        // 1 ms on 100 points: ten pulses, each ten points wide
        let t = trace(&rec.pulses, &rec.starts, &View { start: 0.0, width: 1_000.0 }, rect);
        assert_eq!((t.steps.len(), t.blocks.len()), (10, 0));
        assert_eq!(t.steps[1], (10.0, false));
        // the whole recording: four pulses a point, one block
        let t = trace(&rec.pulses, &rec.starts, &View { start: 0.0, width: 40_000.0 }, rect);
        assert_eq!(t.blocks.len(), 1, "{:?}", t.blocks);
        assert!(t.steps.len() < 120 && t.blocks[0].1 - t.blocks[0].0 > 98.0);
        // As a radio's time line runs along: from before the first pulse, and past the last.
        let t = trace(&rec.pulses, &rec.starts, &View { start: -500.0, width: 1_000.0 }, rect);
        assert_eq!((t.steps[0], t.steps.len()), ((50.0, true), 5));
        let t = trace(&rec.pulses, &rec.starts, &View { start: 50_000.0, width: 1_000.0 }, rect);
        assert_eq!((t.steps, t.blocks.len()), (vec![(0.0, false)], 0));
    }
}
