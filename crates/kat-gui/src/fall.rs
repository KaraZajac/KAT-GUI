//! The moving picture of the spectrum: the last minute of rows as textures that are written round and
//! round, so that a new row costs no more than itself.

use crate::radio::{Rows, ROWS};
use crate::theme::Flavour;
use crate::time::View;
use eframe::egui::epaint::{Mesh, Vertex};
use eframe::egui::{Color32, ColorImage, Context, Painter, Pos2, Rect, Shape, TextureHandle, TextureOptions};

/// How the levels become colours.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub flavour: Flavour,
    /// 1 is as it comes.
    pub brightness: f32,
    pub contrast: f32,
}

/// The rows of one texture. Every graphics card takes one this high; the kept rows are several of them.
const PAGE: usize = 1_200;
const _: () = assert!(ROWS.is_multiple_of(PAGE));

#[derive(Default)]
pub struct Fall {
    pages: Vec<TextureHandle>,
    /// What they show: the width of the rows, how many there had been, and the colours.
    bins: usize,
    count: u64,
    look: Option<Look>,
    /// The level that has the first colour. It follows the noise in steps: each step paints everything anew.
    quiet_db: f32,
    colors: Vec<Color32>,
}

/// From the noise to the brightest colour (dB).
const RANGE_DB: f32 = 62.0;

impl Fall {
    /// Bring the texture up to date.
    pub fn update(&mut self, ctx: &Context, rows: &Rows, look: Look) {
        let quiet = rows.quiet_db();
        let moved = (quiet - self.quiet_db).abs() > 4.0;
        let anew = self.look != Some(look) || moved || self.colors.is_empty();
        if anew {
            self.look = Some(look);
            if moved {
                self.quiet_db = quiet;
            }
            let p = look.flavour.palette();
            self.colors = (0..=255u8)
                .map(|b| {
                    let v = (Rows::level(b) - self.quiet_db - 3.0) / RANGE_DB;
                    // Contrast around the lower middle, where the signals are.
                    p.heat(((v - 0.3) * look.contrast + 0.3) * look.brightness)
                })
                .collect();
        }
        let behind = rows.count.saturating_sub(self.count);
        if anew || self.pages.is_empty() || self.bins != rows.bins || rows.count < self.count || behind > ROWS as u64 / 4 {
            let mut pixels = vec![self.colors[0]; rows.bins * ROWS];
            for n in rows.kept() {
                let i = (n % ROWS as u64) as usize * rows.bins;
                for (pixel, &b) in pixels[i..i + rows.bins].iter_mut().zip(rows.row(n).1) {
                    *pixel = self.colors[b as usize];
                }
            }
            if self.bins != rows.bins {
                self.pages.clear();
            }
            for (i, page) in pixels.chunks_exact(rows.bins * PAGE).enumerate() {
                let image = ColorImage::new([rows.bins, PAGE], page.to_vec());
                match self.pages.get_mut(i) {
                    Some(t) => t.set(image, TextureOptions::LINEAR),
                    None => self.pages.push(ctx.load_texture(format!("fall-{i}"), image, TextureOptions::LINEAR)),
                }
            }
            self.bins = rows.bins;
        } else {
            for n in self.count..rows.count {
                let pixels = rows.row(n).1.iter().map(|&b| self.colors[b as usize]).collect();
                let i = (n % ROWS as u64) as usize;
                self.pages[i / PAGE].set_partial([0, i % PAGE], ColorImage::new([rows.bins, 1], pixels), TextureOptions::LINEAR);
            }
        }
        self.count = rows.count;
    }

    /// Draw the rows of the stretch of time `when` and the band `band` (in Hz) into `rect`: time to the
    /// right and frequency upwards, or, `falling`, frequency to the right and time upwards, the newest on
    /// top.
    pub fn paint(&self, painter: &Painter, rows: &Rows, rect: Rect, when: &View, band: &View, falling: bool) {
        let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
        for run in runs(rows, when) {
            let place = (run.start % ROWS as u64) as usize;
            let Some(page) = self.pages.get(place / PAGE) else { return };
            let mut mesh = Mesh::with_texture(page.id());
            let (first, last) = (rows.row(run.start).0, rows.row(run.end - 1).0);
            let half = f64::from(rows.rate) / 2.0;
            let lowest = f64::from(first.centre_hz) - half;
            let (from, to) = (band.start.max(lowest), band.end().min(lowest + 2.0 * half));
            if to <= from {
                continue;
            }
            let u = |hz: f64| ((hz - lowest) / (2.0 * half)) as f32;
            // Half a row in from both ends, or the rows beside them, a minute older, would shine through.
            let row = (place % PAGE) as f32;
            let v = [(row + 0.5) / PAGE as f32, (row + (run.end - run.start) as f32 - 0.5) / PAGE as f32];
            let share = |view: &View, at: f64| ((at - view.start) / view.width) as f32;
            let t = [share(when, first.start_us as f64), share(when, last.end_us as f64)];
            let f = [share(band, from), share(band, to)];
            for (i, k) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                let pos = if falling {
                    Pos2::new(rect.left() + f[k] * rect.width(), rect.bottom() - t[i] * rect.height())
                } else {
                    Pos2::new(rect.left() + t[i] * rect.width(), rect.bottom() - f[k] * rect.height())
                };
                mesh.vertices.push(Vertex { pos, uv: Pos2::new(u([from, to][k]), v[i]), color: Color32::WHITE });
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3]);
            painter.add(Shape::mesh(mesh));
        }
    }
}

/// The rows of `when` in stretches without a gap, a change of frequency or the end of a page inside.
fn runs(rows: &Rows, when: &View) -> Vec<std::ops::Range<u64>> {
    let kept = rows.kept();
    // The first one that ends after the beginning.
    let (mut a, mut b) = (kept.start, kept.end);
    while a < b {
        let mid = (a + b) / 2;
        if (rows.row(mid).0.end_us as f64) <= when.start {
            a = mid + 1;
        } else {
            b = mid;
        }
    }
    let mut out: Vec<std::ops::Range<u64>> = Vec::new();
    for n in a..kept.end {
        let at = rows.row(n).0;
        if at.start_us as f64 >= when.end() {
            break;
        }
        let goes_on = out.last().is_some_and(|run| {
            let before = rows.row(run.end - 1).0;
            n % PAGE as u64 != 0 && before.centre_hz == at.centre_hz && at.start_us.abs_diff(before.end_us) < 2_000
        });
        match out.last_mut() {
            Some(run) if goes_on => run.end = n + 1,
            _ => out.push(n..n + 1),
        }
    }
    out
}
