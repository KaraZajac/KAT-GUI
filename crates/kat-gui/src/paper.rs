//! A report: a page of its own, with pictures, that any browser shows and prints. Of a recording it has the whole of it, and of
//! each remote in it what it is, a press drawn bit by bit, and every press. Of a remote it has what is kept of it.

use crate::analysis::{coding, keying};
use crate::bench::{written, Bench, Field, Is};
use crate::layout::Kind as Laid;
use crate::library::{self, Car, Remote};
use crate::notes::Notes;
use crate::story;
use crate::time::{length, place, seconds, ticks, View};
use crate::wave::trace;
use eframe::egui::{Pos2, Rect};
use kat_core::parts::{self, Part};
use kat_core::protocols::{catalogue::catalogue, protocol_info};
use kat_core::radio::LevelDuration;
use kat_core::recording::{Frame, Kind, Recording};
use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Arc;

/// How wide the pictures are, in units of their own.
const WIDE: f32 = 1_000.0;
/// So many kinds of signal get a section, and so many presses a line in the picture of the bits.
const KINDS: usize = 8;
const ROWS: usize = 80;
/// The names of the lines of that picture.
const NAMES: f32 = 120.0;

/// Catppuccin Latte, on white so that it prints; and Mocha for who has a dark screen.
const STYLE: &str = "
:root{--base:#fff;--card:#f4f5f9;--line:#ccd0da;--text:#40435c;--quiet:#5c5f77;--mauve:#8839ef;--blue:#1e66f5;--green:#40a02b;--peach:#fe640b;--yellow:#df8e1d;--red:#d20f39;--teal:#179299;--grey:#9ca0b0}
@media screen and (prefers-color-scheme:dark){:root{--base:#1e1e2e;--card:#181825;--line:#45475a;--text:#cdd6f4;--quiet:#bac2de;--mauve:#cba6f7;--blue:#89b4fa;--green:#a6e3a1;--peach:#fab387;--yellow:#f9e2af;--red:#f38ba8;--teal:#94e2d5;--grey:#7f849c}}
*{box-sizing:border-box}
body{margin:0;background:var(--base);color:var(--text);font:15px/1.5 Inter,system-ui,-apple-system,'Segoe UI',sans-serif}
main{max-width:1120px;margin:0 auto;padding:32px 24px 48px}
h1{font-size:28px;line-height:1.25;margin:0 0 4px;overflow-wrap:anywhere}
h2{font-size:21px;margin:0 0 8px}
h3{font-size:15px;margin:22px 0 6px}
p{margin:0 0 8px;max-width:78ch}
section{margin-top:28px;padding-top:22px;border-top:1px solid var(--line)}
.quiet{color:var(--quiet)}
code,pre,td.m,text.m{font-family:'JetBrains Mono',ui-monospace,Consolas,monospace}
a{color:var(--blue)}
dl{display:grid;grid-template-columns:repeat(auto-fit,minmax(250px,1fr));gap:6px 28px;margin:14px 0}
dl div{display:grid;grid-template-columns:92px 1fr;gap:12px}
dt{color:var(--quiet)}
dd{margin:0;overflow-wrap:anywhere}
figure{margin:8px 0;background:var(--card);border-radius:10px;padding:12px;overflow-x:auto}
svg{display:block;width:100%;min-width:640px;height:auto}
table{border-collapse:collapse;width:100%;font-size:14px}
th{text-align:left;color:var(--quiet);font-weight:500}
th,td{padding:4px 14px 4px 0;border-bottom:1px solid var(--line);vertical-align:top}
td.m{overflow-wrap:anywhere}
pre{background:var(--card);border-radius:10px;padding:12px;overflow-x:auto;font-size:12.5px;line-height:1.35}
summary{cursor:pointer;margin-top:18px;color:var(--quiet)}
text{fill:var(--text);font:12px Inter,system-ui,sans-serif}
text.q{fill:var(--quiet);font-size:11px}
.wire{fill:none;stroke:var(--mauve);stroke-width:1.4}
.block{fill:var(--mauve)}
.rule{stroke:var(--line);stroke-width:1}
.box{stroke-width:1;fill-opacity:.24}
.on{fill-opacity:.75}
.bit{fill:var(--blue);fill-opacity:.3}
.mauve{fill:var(--mauve);stroke:var(--mauve)}.blue{fill:var(--blue);stroke:var(--blue)}.green{fill:var(--green);stroke:var(--green)}.peach{fill:var(--peach);stroke:var(--peach)}.yellow{fill:var(--yellow);stroke:var(--yellow)}.red{fill:var(--red);stroke:var(--red)}.teal{fill:var(--teal);stroke:var(--teal)}.grey{fill:var(--grey);stroke:var(--grey)}
.on.mauve,.on.blue,.on.green,.on.peach,.on.yellow,.on.red,.on.teal,.on.grey{stroke:none}
footer{margin-top:36px;padding-top:14px;border-top:1px solid var(--line);color:var(--quiet);font-size:13px}
@media print{main{max-width:none;padding:0}figure,tr{break-inside:avoid}h2,h3{break-after:avoid}details{display:none}}
";

/// Text as it can stand in a page.
fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\'' => out += "&#39;",
            c if c.is_control() && c != '\n' => {}
            c => out.push(c),
        }
    }
    out
}

/// The whole page.
fn page(title: &str, about: &str, body: &str) -> String {
    let t = esc(title);
    let now = chrono::Local::now().format("%Y-%m-%d");
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{t}</title>\n<style>{STYLE}</style>\n</head>\n<body>\n<main>\n<h1>{t}</h1>\n<p class=\"quiet\">{}</p>\n{body}\n<footer>Made with KAT-GUI {} on {now}. What it knows of remotes is KAT's: <a href=\"https://kat.karazajac.io\">kat.karazajac.io</a></footer>\n</main>\n</body>\n</html>\n",
        esc(about),
        env!("CARGO_PKG_VERSION"),
    )
}

/// Names and values, those that say something.
fn facts(rows: &[(&str, String)]) -> String {
    let all: String = rows.iter().filter(|r| !r.1.is_empty() && r.1 != "-").map(|(n, v)| format!("<div><dt>{}</dt><dd>{v}</dd></div>", esc(n))).collect();
    format!("<dl>{all}</dl>\n")
}

/// A table; a column that says nothing is left out. Counters and frames are written as code.
fn table(names: &[&str], lines: &[Vec<String>]) -> String {
    let says: Vec<usize> = (0..names.len()).filter(|&c| lines.iter().any(|l| !l[c].is_empty())).collect();
    let mut out = String::from("<table>\n<tr>");
    out.extend(says.iter().map(|&c| format!("<th>{}</th>", names[c])));
    out += "</tr>\n";
    for l in lines {
        out += "<tr>";
        out.extend(says.iter().map(|&c| format!("<td{}>{}</td>", if ["Counter", "Frame"].contains(&names[c]) { " class=\"m\"" } else { "" }, l[c])));
        out += "</tr>\n";
    }
    out + "</table>\n"
}

/// The name of a protocol, which leads to its page.
fn protocol(name: &str) -> String {
    let url = protocol_info(name).and_then(|i| catalogue().iter().find(|e| e.info.name == i.name).map(|e| e.url()));
    url.map_or_else(|| esc(name), |u| format!("<a href=\"{}\">{}</a>", esc(&u), esc(name)))
}

fn picture(high: f32, inside: &str) -> String {
    format!("<figure><svg viewBox=\"0 0 {WIDE} {high}\" role=\"img\">{inside}</svg></figure>\n")
}

/// A carrier that is on or off, from `top` to `bottom`.
fn carrier(pulses: &[LevelDuration], starts: &[u64], view: &View, top: f32, bottom: f32) -> String {
    let rect = Rect::from_min_max(Pos2::new(0.0, top), Pos2::new(WIDE, bottom));
    let t = trace(pulses, starts, view, rect);
    let y = |on: bool| if on { top } else { bottom };
    let mut line = String::new();
    for (i, (x, on)) in t.steps.iter().enumerate() {
        if i == 0 {
            write!(line, "M{x:.1} {:.0}", y(*on)).ok();
        } else {
            write!(line, "H{x:.1}V{:.0}", y(*on)).ok();
        }
    }
    let blocks: String = t.blocks.iter().map(|(a, b)| format!("M{a:.1} {top:.0}H{:.1}V{bottom:.0}H{a:.1}z", b.max(a + 0.5))).collect();
    format!("<path class=\"block\" d=\"{blocks}\"/><path class=\"wire\" d=\"{line}H{WIDE}\"/>")
}

/// The times under a picture.
fn ruler(view: &View, y: f32) -> String {
    let (marks, step) = ticks(view, 9);
    let rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(WIDE, y));
    let mark = |t: &f64| {
        let x = view.x(*t, rect);
        format!("<line class=\"rule\" x1=\"{x:.1}\" x2=\"{x:.1}\" y1=\"0\" y2=\"{:.0}\"/><text class=\"q\" x=\"{:.1}\" y=\"{y:.0}\">{}</text>", y - 11.0, x + 3.0, place(*t, step))
    };
    marks.iter().filter(|t| view.x(**t, rect) < WIDE - 40.0).map(mark).collect()
}

/// Whether words have room in a box. (Letters of this size are about 6.6 wide.)
fn fits(words: &str, wide: f32) -> bool {
    words.chars().count() as f32 * 6.6 + 6.0 <= wide
}

/// A box with words in it, as far as they fit.
fn boxed(x: f32, y: f32, wide: f32, high: f32, class: &str, words: &[String]) -> String {
    let text = words.iter().find(|w| fits(w, wide)).map_or(String::new(), |w| format!("<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\">{}</text>", x + wide / 2.0, y + high / 2.0 + 4.0, esc(w)));
    format!("<rect class=\"box {class}\" x=\"{x:.1}\" y=\"{y:.1}\" width=\"{:.1}\" height=\"{high:.1}\" rx=\"3\"/>{text}", wide.max(1.0))
}

/// The colour of a field, by what it is.
fn class(b: &Bench, f: &Field) -> &'static str {
    match f.is {
        Is::Named(_) => "mauve",
        Is::Check(_) => "green",
        Is::Number(which) => ["blue", "yellow", "teal"][which],
        Is::Laid(i) => match b.laid[i].kind {
            Laid::Serial => "blue",
            Laid::Button => "yellow",
            Laid::Counter => "teal",
            Laid::Check => "green",
            Laid::Code | Laid::Fixed => "grey",
        },
        Is::Plain(_) => "grey",
    }
}

/// The colour of a button, by its name; the others have one by their place.
fn of_button(name: &str, place: usize) -> &'static str {
    match name {
        "Lock" => "blue",
        "Unlock" => "green",
        "Trunk" => "peach",
        "Panic" => "red",
        "Not read" => "grey",
        _ => ["teal", "mauve", "yellow"][place % 3],
    }
}

/// A burst: its carrier, its bits, and its fields with what they say.
fn burst(rec: &Recording, b: &mut Bench, row: usize) -> String {
    let pulses = b.slices[row].pulses.clone();
    let places = b.places(rec, row);
    let (Some(first), Some(last)) = (places.first().map(|p| p.0), places.last().map(|p| p.1)) else { return String::new() };
    // The pause behind it says nothing, and neither does a long wake-up in front.
    let (mut from, to) = (rec.starts[pulses.start] as f64, last + (last - first) * 0.03);
    if first - from > (last - first) * 0.8 {
        from = first - (last - first) * 0.25;
    }
    let view = View { start: from, width: to - from };
    let rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(WIDE, 1.0));
    let x = |t: f64| view.x(t, rect);
    let mut out = ruler(&view, 196.0) + &carrier(&rec.pulses, &rec.starts, &view, 10.0, 96.0);
    let (r, at) = (&b.table.rows[row], b.table.rows[row].at);
    let wide = x(last) - x(first);
    for (p, bit) in places.iter().zip(r.known()) {
        let (a, z) = (x(p.0), x(p.1));
        if bit == Some(true) {
            write!(out, "<rect class=\"bit\" x=\"{a:.1}\" y=\"110\" width=\"{:.1}\" height=\"20\"/>", (z - a).max(0.5)).ok();
        }
        if wide / places.len() as f32 >= 7.0 {
            write!(out, "<text class=\"m\" x=\"{:.1}\" y=\"124\" text-anchor=\"middle\" style=\"font-size:10px\">{}</text>", (a + z) / 2.0, match bit { Some(true) => '1', Some(false) => '0', None => '?' }).ok();
        }
    }
    for f in b.shown() {
        let of = |c: usize| c.checked_sub(at).and_then(|i| places.get(i));
        let (Some(a), Some(z)) = (of(f.first.max(at)), of(f.last)) else { continue };
        let value = b.value(row, (f.first, f.last));
        out += &boxed(x(a.0), 138.0, x(z.1) - x(a.0) - 1.0, 28.0, class(b, &f), &[format!("{} {value}", f.name), value]);
    }
    picture(200.0, &out)
}

/// The bits of every press, one under the other; those that are on in the colour of their field.
fn grid(b: &Bench) -> String {
    let frames = b.frames();
    let (all, columns) = (&frames[..frames.len().min(ROWS)], b.table.columns);
    if all.is_empty() || columns == 0 {
        return String::new();
    }
    let (cell, high) = ((WIDE - NAMES) / columns as f32, if all.len() > 40 { 11.0 } else { 15.0 });
    let fields = b.shown();
    let mut out = String::new();
    for f in &fields {
        out += &boxed(NAMES + f.first as f32 * cell, 1.0, (f.last + 1 - f.first) as f32 * cell - 1.0, 20.0, class(b, f), std::slice::from_ref(&f.name));
    }
    let mut paths: HashMap<&str, String> = HashMap::new();
    for (n, (part, _, bits)) in all.iter().enumerate() {
        let y = 28.0 + n as f32 * high;
        write!(out, "<text class=\"q\" x=\"0\" y=\"{:.1}\">{}</text>", y + high - 4.0, esc(b.name(*part))).ok();
        for f in &fields {
            let path = paths.entry(class(b, f)).or_default();
            let mut c = f.first;
            while c <= f.last.min(bits.len().saturating_sub(1)) {
                let run = bits[c..=f.last.min(bits.len() - 1)].iter().take_while(|b| **b).count();
                if run > 0 {
                    write!(path, "M{:.1} {y:.1}h{:.1}v{:.1}h-{:.1}z", NAMES + c as f32 * cell, run as f32 * cell, high - 1.0, run as f32 * cell).ok();
                }
                c += run.max(1);
            }
        }
    }
    for (class, path) in paths {
        write!(out, "<path class=\"on {class}\" d=\"{path}\"/>").ok();
    }
    let more = if frames.len() > ROWS { format!("<p class=\"quiet\">The first {ROWS} of {} presses.</p>\n", frames.len()) } else { String::new() };
    picture(30.0 + all.len() as f32 * high, &out) + &more
}

/// The bits a decoder reads in a press, in hex; or as they were sent, where those are others.
fn hex(rec: &Recording, press: usize) -> String {
    let line = rec.press_copy(press).and_then(|i| rec.line(i));
    crate::doc::frame_text(rec, line.as_ref(), press, false)
}

/// The whole recording, and what is in it.
fn whole(rec: &Recording, parts: &[Part], names: &dyn Fn(usize) -> String) -> String {
    let view = View::all(rec.length_us() as f64);
    let rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(WIDE, 1.0));
    let mut out = ruler(&view, 128.0) + &carrier(&rec.pulses, &rec.starts, &view, 8.0, 74.0);
    let mut seen: Vec<String> = Vec::new();
    let across = |p: &Part| view.x(p.end_us as f64, rect) - view.x(p.start_us as f64, rect);
    let all_fit = parts.iter().enumerate().all(|(i, p)| fits(&names(i), across(p)));
    for (i, part) in parts.iter().enumerate() {
        let name = names(i);
        let kind = seen.iter().position(|n| *n == name).unwrap_or_else(|| {
            seen.push(name.clone());
            seen.len() - 1
        });
        let (a, z) = (view.x(part.start_us as f64, rect), view.x(part.end_us as f64, rect));
        out += &boxed(a, 84.0, (z - a).max(2.0), 24.0, of_button(&name, kind), &[if all_fit { name } else { (i + 1).to_string() }]);
    }
    picture(132.0, &out)
}

/// What a report on a recording is made of.
pub struct Order {
    pub rec: Arc<Recording>,
    pub parts: Arc<Vec<Part>>,
    pub notes: Notes,
    /// What the user calls remotes, and the car each is of, by its protocol and its number.
    pub known: Vec<(String, Option<String>, String, Car)>,
}

impl Order {
    /// What the user calls the button of a part.
    fn given(&self, i: usize) -> Option<String> {
        self.notes.buttons.iter().find(|b| b.0 == self.parts[i].start_us).map(|b| b.1.clone())
    }

    fn frame(&self, i: usize) -> Option<&Frame> {
        self.rec.press_frame(self.parts[i].press?)
    }

    fn name(&self, i: usize) -> String {
        self.given(i).unwrap_or_else(|| self.frame(i).map_or_else(|| "Not read".into(), |f| f.button_label()))
    }

    /// A kind of signal in it: the presses of a remote, or signals nothing reads. `of`: their places among the parts.
    fn section(&self, of: &[usize]) -> Option<String> {
        let rec = &self.rec;
        let given: HashMap<usize, String> = of.iter().filter_map(|&i| Some((i, self.given(i)?))).collect();
        let mut b = Bench::new(rec, self.parts.clone(), of.to_vec(), &self.notes.readings, &given)?;
        b.look_for_checks_now();
        let part = &self.parts[of[0]];
        let m = parts::measure(rec, part);
        let f = self.frame(of[0]);
        let known = f.and_then(|f| self.known.iter().find(|k| k.0 == f.protocol && k.1 == f.remote()));
        let (name, car) = known.map_or((String::new(), Car::default()), |k| (k.2.clone(), k.3.clone()));
        let title = match f {
            Some(f) => {
                let of = [f.protocol.clone(), f.remote().map_or(String::new(), |r| format!("remote {r}"))].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
                if name.is_empty() { of } else { format!("{name}: {of}") }
            }
            None => "A signal that nothing reads".to_string(),
        };
        let mut out = format!("<section>\n<h2>{}</h2>\n", esc(&title));
        let told = match (f, part.press) {
            (Some(_), Some(press)) => {
                let named: HashMap<usize, String> = given.iter().filter_map(|(i, n)| Some((self.parts[*i].press?, n.clone()))).collect();
                let car = Some(car.title()).filter(|c| !c.is_empty());
                story::of_press(rec, press, car.as_deref(), None, &|i| named.get(&i).cloned())
            }
            _ => story::of_unread(None, of.len(), Some(&b.found())),
        };
        // (What can be done with it is for who has the program in front.)
        let said = told.iter().enumerate().filter(|(i, (title, _))| if f.is_some() { *i < 2 } else { ["What it is", "What Bits found"].contains(title) });
        for (_, (_, words)) in said {
            writeln!(out, "<p>{}</p>", esc(words)).ok();
        }
        let us = |v: f64| format!("{v:.1} µs");
        let checks: Vec<String> = b.checks.iter().map(|c| format!("{}, holds in {}", esc(&c.check.name()), c.often())).collect();
        out += &facts(&[
            ("Protocol", f.map_or(String::new(), |f| protocol(&f.protocol))),
            ("Car", esc(&car.title())),
            ("Frequency", format!("{:.3} MHz", f64::from(m.report.source.frequency) / 1e6)),
            ("Signal", esc(&keying(&m.report.keying))),
            ("Line code", esc(coding(&m.coding))),
            ("Clock", m.clock.as_ref().map_or(String::new(), |c| us(c.tick_us))),
            ("Speed", m.speed.map_or(String::new(), |s| format!("{s:.0} bit/s"))),
            ("Frame", if b.frames().is_empty() { m.bits.map_or(String::new(), |b| format!("{b} bits")) } else { format!("{} bits", b.table.columns) }),
            ("Checksum", checks.join("; ")),
        ]);
        let shown = b.frames().first().map_or(0, |f| f.1);
        if !b.slices.is_empty() {
            let part = b.slices[shown].part;
            let of = if f.is_some() { format!("press {}, {}", part + 1, self.name(part)) } else { format!("signal {}", part + 1) };
            write!(out, "<h3>One burst</h3>\n<p class=\"quiet\">Of {}: the carrier, its bits, and what they are.</p>\n", esc(&of)).ok();
            out += &burst(rec, &mut b, shown);
        }
        let fields: String = b.shown().iter().map(|f| {
            let bits = if f.first == f.last { format!("{}", f.first + 1) } else { format!("{} to {}", f.first + 1, f.last + 1) };
            format!("<tr><td>{}</td><td>{bits}</td><td class=\"m\">{}</td><td>{}</td></tr>\n", esc(&f.name), esc(&b.value(shown, (f.first, f.last))), esc(&b.does((f.first, f.last)).unwrap_or_default()))
        }).collect();
        if !fields.is_empty() {
            write!(out, "<h3>Its fields</h3>\n<table>\n<tr><th>Field</th><th>Bits</th><th>Here</th><th>What it does</th></tr>\n{fields}</table>\n").ok();
        }
        if of.len() > 1 {
            out += "<h3>Bit under bit</h3>\n<p class=\"quiet\">A line for each press. What is on is filled, in the colour of its field.</p>\n";
            out += &grid(&b);
        }
        let rows: HashMap<usize, String> = b.frames().into_iter().map(|(part, _, bits)| (part, bits.chunks(8).map(written).collect::<Vec<_>>().join(" "))).collect();
        let mut lines: Vec<Vec<String>> = Vec::new();
        for &i in of {
            let f = self.frame(i);
            // As it is laid out above; one that came in damaged as the decoder has it.
            let frame = rows.get(&i).cloned().or_else(|| self.parts[i].press.map(|p| hex(rec, p))).unwrap_or_default();
            let check = match f.and_then(|f| f.check) {
                Some(true) => "holds".to_string(),
                Some(false) => "fails".to_string(),
                None if f.is_some_and(|f| !kat_core::protocols::has_checksum(&f.protocol)) => {
                    self.parts[i].press.and_then(|p| story::copies(rec.copies_alike(p))).unwrap_or_default().to_lowercase()
                }
                None => String::new(),
            };
            let counter = f.and_then(|f| f.counter()).unwrap_or_default();
            lines.push(vec![(i + 1).to_string(), seconds(self.parts[i].start_us as f64), esc(&self.name(i)), counter, frame, check.to_string()]);
        }
        let what = if f.is_some() { "Press" } else { "Signal" };
        writeln!(out, "<h3>Every {}</h3>", what.to_lowercase()).ok();
        out += &table(&[what, "Time", "Button", "Counter", "Frame", "Check"], &lines);
        out += &weaknesses(&car);
        let text: String = m.report.render(100).iter().map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>().trim_end().to_string() + "\n").collect();
        write!(out, "<details><summary>Everything measured in press {}</summary><pre>{}</pre></details>\n</section>\n", of[0] + 1, esc(&text)).ok();
        Some(out)
    }

    /// The page. It takes a moment: every kind of signal is taken apart for it.
    pub fn make(&self) -> String {
        let rec = &self.rec;
        let mhz = format!("{:.3} MHz", f64::from(rec.frequency) / 1e6);
        if rec.kind == Kind::Key {
            let f = rec.frames.first();
            let body = f.map_or(String::new(), |f| {
                let rows = [("Protocol", protocol(&f.protocol)), ("Remote", f.remote().unwrap_or_default()), ("Button", esc(&f.button_label())), ("Counter", f.counter().unwrap_or_default()), ("Frame", format!("<code>{}</code>", crate::doc::frame_text(rec, None, 0, false)))];
                format!("<section>\n{}</section>\n", facts(&rows))
            });
            return page(&rec.name, &format!("A saved key on {mhz}: a frame without the signal it is sent in."), &(body + &self.notes()));
        }
        let mut body = String::from("<section>\n<h2>The whole recording</h2>\n");
        body += &whole(rec, &self.parts, &|i| self.name(i));
        let marks: String = self.notes.marks.iter().filter(|m| !m.text.trim().is_empty()).map(|m| format!("<div><dt>{}</dt><dd>{}</dd></div>", seconds(m.at_us as f64), esc(m.text.trim()))).collect();
        if !marks.is_empty() {
            writeln!(body, "<dl>{marks}</dl>").ok();
        }
        body += "</section>\n";
        body += &self.notes();
        // What is read comes first, then what was sent more than once. The rest is noise, more often than not.
        let read = |of: &Vec<usize>| self.parts[of[0]].press.is_some();
        let again = |of: &Vec<usize>| of.len() > 1 || self.parts[of[0]].copies.len() > 1;
        let mut kinds: Vec<Vec<usize>> = parts::kinds(rec, &self.parts).into_iter().filter(|of| !of.is_empty()).collect();
        kinds.sort_by_key(|of| (!read(of), !again(of)));
        let many = kinds.iter().take_while(|of| read(of) || again(of)).count().clamp(1, KINDS).min(kinds.len());
        for of in &kinds[..many] {
            body += &self.section(of).unwrap_or_default();
        }
        let rest: usize = kinds[many..].iter().map(Vec::len).sum();
        if rest > 0 {
            writeln!(body, "<section><p class=\"quiet\">{} in it that no decoder reads.</p></section>", if rest == 1 { "There is 1 more signal".to_string() } else { format!("There are {rest} more signals") }).ok();
        }
        page(&rec.name, &format!("A recording on {mhz}, {} long.", length(rec.length_us() as f64)), &body)
    }

    fn notes(&self) -> String {
        notes(&self.notes.text)
    }
}

fn notes(text: &str) -> String {
    let text = text.trim();
    if text.is_empty() { String::new() } else { format!("<section>\n<h2>Notes</h2>\n<p>{}</p>\n</section>\n", esc(text).replace('\n', "<br>")) }
}

/// The weaknesses published of a car.
fn weaknesses(car: &Car) -> String {
    let all: String = car.weaknesses().unwrap_or_default().iter().map(|v| format!("<p><a href=\"{}\">{}</a>. {}</p>\n", esc(v.url), esc(v.cve), esc(v.description))).collect();
    if all.is_empty() { String::new() } else { format!("<h3>Weaknesses published of this car</h3>\n{all}") }
}

/// The bits of a remote's presses, one under the other: those that are the same in all of them quiet, the others orange.
fn rows(presses: &[&library::Press]) -> String {
    let Some(first) = presses.first() else { return String::new() };
    let all: Vec<&library::Press> = presses.iter().filter(|p| p.is_like(first)).take(ROWS).copied().collect();
    let bit = |p: &library::Press, i: usize| p.byte(i / 8).is_some_and(|(v, _)| v >> (7 - i % 8) & 1 == 1);
    if first.bits == 0 || all.len() < 2 {
        return String::new();
    }
    let (cell, high) = ((WIDE - NAMES) / first.bits as f32, if all.len() > 40 { 11.0 } else { 15.0 });
    let same: Vec<bool> = (0..first.bits).map(|i| all.iter().all(|p| bit(p, i) == bit(first, i))).collect();
    let (mut out, mut quiet, mut loud) = (String::new(), String::new(), String::new());
    for (n, p) in all.iter().enumerate() {
        let y = 2.0 + n as f32 * high;
        write!(out, "<text class=\"q\" x=\"0\" y=\"{:.1}\">{}</text>", y + high - 4.0, esc(&p.button)).ok();
        for i in (0..first.bits).filter(|&i| bit(p, i)) {
            write!(if same[i] { &mut quiet } else { &mut loud }, "M{:.1} {y:.1}h{cell:.1}v{:.1}h-{cell:.1}z", NAMES + i as f32 * cell, high - 1.0).ok();
        }
    }
    write!(out, "<path class=\"on grey\" d=\"{quiet}\"/><path class=\"on peach\" d=\"{loud}\"/>").ok();
    format!("<section>\n<h2>Bit under bit</h2>\n<p class=\"quiet\">A line for each press. What is on is filled: grey where it is the same in all of them, orange where it changes.</p>\n{}</section>\n", picture(4.0 + all.len() as f32 * high, &out))
}

/// The report on a remote.
pub fn remote(r: &Remote) -> String {
    let h = &r.how;
    let car = [r.car.title(), r.car.region.trim().to_string()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
    let mut body = String::from("<section>\n");
    body += &facts(&[
        ("Protocol", protocol(&r.protocol)),
        ("Remote", esc(r.number.as_deref().unwrap_or_default())),
        ("Car", esc(&car)),
        ("Frequency", format!("{:.3} MHz", f64::from(h.frequency_hz) / 1e6)),
        ("Signal", esc(&h.signal)),
        ("Line code", esc(&h.coding)),
        ("Pulses", library::pulses(h)),
        ("Frame", library::frame(h)),
    ]);
    if !h.burst.is_empty() {
        let pulses: Vec<LevelDuration> = h.burst.iter().map(|d| LevelDuration::new(*d > 0, d.unsigned_abs())).collect();
        let mut starts = vec![0u64];
        starts.extend(pulses.iter().scan(0u64, |t, p| { *t += u64::from(p.duration_us); Some(*t) }));
        let view = View::all(starts.last().copied().unwrap_or(1) as f64);
        body += "<h3>One burst</h3>\n";
        body += &picture(110.0, &(ruler(&view, 106.0) + &carrier(&pulses, &starts, &view, 8.0, 84.0)));
    }
    body += "</section>\n";
    let order = r.order();
    let pressed: Vec<&library::Press> = order.iter().filter_map(|at| r.get(*at)).collect();
    body += &rows(&pressed);
    let mut lines: Vec<Vec<String>> = Vec::new();
    for (i, (at, p)) in order.iter().zip(&pressed).enumerate() {
        let check = p.checked();
        let frame = (0..p.bits.div_ceil(8)).filter_map(|i| p.byte(i)).map(|(v, n)| library::byte(v, n, false)).collect::<Vec<_>>().join(" ");
        let counter = p.counter.map_or(String::new(), |c| format!("{c:04X}"));
        lines.push(vec![(i + 1).to_string(), esc(&p.button), counter, frame, check.to_string(), format!("{}, {}", esc(&r.sources[at.source].name), seconds(p.at_us as f64))]);
    }
    body += "<section>\n<h2>Every press</h2>\n";
    body += &table(&["Press", "Button", "Counter", "Frame", "Check", "Recording, time"], &lines);
    if pressed.iter().any(|p| p.as_sent) {
        body += "<p class=\"quiet\">The bits are written as they were sent: this protocol's decoder turns them into others.</p>\n";
    }
    body += "</section>\n";
    let weak = weaknesses(&r.car);
    if !weak.is_empty() {
        write!(body, "<section>\n{weak}</section>\n").ok();
    }
    body += &notes(&r.note);
    let many = |n: usize, what: &str| if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") };
    let presses = if pressed.len() == 1 { "1 press".to_string() } else { format!("{} presses", pressed.len()) };
    page(r.title(), &format!("A remote, {presses} of it in {}.", many(r.sources.iter().filter(|s| !s.presses.is_empty()).count(), "recording")), &body)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Every tag is closed in its turn, and nothing but the page's own tags is in it.
    pub fn whole_page(html: &str) {
        let known = ["html", "head", "title", "style", "body", "main", "h1", "h2", "h3", "p", "section", "footer", "a", "dl", "div", "dt", "dd", "figure", "svg", "text", "table", "tr", "th", "td", "details", "summary", "pre", "code"];
        let alone = ["meta", "br", "path", "rect", "line"];
        let mut open: Vec<&str> = Vec::new();
        let mut rest = html.strip_prefix("<!DOCTYPE html>").expect("it says what it is");
        while let Some(at) = rest.find('<') {
            let end = rest[at..].find('>').expect("a tag that ends") + at;
            let tag = &rest[at + 1..end];
            let name = tag.trim_start_matches('/').split([' ', '/']).next().unwrap();
            if let Some(shut) = tag.strip_prefix('/') {
                assert_eq!(open.pop(), Some(shut), "in {:?}", &rest[at.saturating_sub(80)..end]);
            } else if known.contains(&name) {
                open.push(name);
            } else {
                assert!(alone.contains(&name), "<{tag}>");
            }
            rest = &rest[end + 1..];
        }
        assert!(open.is_empty(), "{open:?} stay open");
        assert!(!html.contains("NaN") && !html.contains("inf"), "a place that is none");
    }

    fn order(buttons: &[u8], notes: Notes) -> Order {
        let dir = std::env::temp_dir().join(format!("kat-gui-paper-{}-{}", std::process::id(), buttons.iter().map(|b| b.to_string()).collect::<String>()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("key.sub");
        std::fs::write(&path, crate::start::presses_of(buttons).unwrap()).unwrap();
        let rec = kat_core::recording::open(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let parts = Arc::new(parts::parts(&rec));
        Order { rec: Arc::new(rec), parts, notes, known: Vec::new() }
    }

    /// A page of a recording: its remote, a burst with its fields, every press; what the user wrote stands in it as text, and
    /// where the file is does not.
    #[test]
    fn a_page_of_a_recording() {
        let notes = Notes { text: "<script>alert(1)</script> & \"mine\"\nSecond line".into(), ..Notes::default() };
        let mut o = order(&[1, 2, 2, 4], notes);
        let car = Car { year: "2018".into(), make: "Honda".into(), model: "Civic".into(), region: "NA".into() };
        o.known.push(("Kia V0".into(), Some("123456".into()), "Mum's <spare>".into(), car));
        o.notes.buttons.push((o.parts[3].start_us, "Boot".into()));
        let html = o.make();
        whole_page(&html);
        for part in [
            "<title>key.sub</title>", "A recording on 433.920 MHz", "<h2>Mum&#39;s &lt;spare&gt;: Kia V0, remote 123456</h2>", "The key of a 2018 Honda Civic.", "href=\"https://kat.karazajac.io/kia_v0.html\"",
            "4 presses, with 3 different buttons.", "Counter 01A4", ">Remote 0123456<", "The checksum is right in all 4 presses.", "<td class=\"m\">01A7</td>", "F0 1A 40 12 34 56 1C", "<td>Boot</td>",
            "&lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;mine&quot;<br>Second line", "CVE-2022-27254", "PULSE WIDTHS",
        ] {
            assert!(html.contains(part), "{part:?} is missing in\n{}", &html[html.find("<h1>").unwrap()..].chars().take(6_000).collect::<String>());
        }
        assert!(!html.contains(&*std::env::temp_dir().to_string_lossy()) && !html.contains("What you can do"));
        assert!(html.len() < 200_000, "{} bytes", html.len());
    }

    /// Of a remote that is kept: what is known of it, its burst, its presses with what changes, and no file is needed for it.
    #[test]
    fn a_page_of_a_remote() {
        let press = |n: usize, button: &str, counter: u16, frame: &str| library::Press { n, at_us: n as u64 * 1_000_000, button: button.into(), counter: Some(counter), check: Some(true), frame: frame.into(), bits: 16, as_sent: true, alike: None };
        let mut r = Remote { protocol: "Ford V0".into(), number: Some("1A2B".into()), name: "2016 Ford Escape".into(), note: "The <spare> key".into(), ..Remote::default() };
        r.sources.push(library::Source { id: "a".into(), name: "a.sub".into(), path: "/somewhere/a.sub".into(), presses: vec![press(0, "Lock", 1, "01AB"), press(1, "Remote start", 2, "02AB")] });
        r.how = library::How { frequency_hz: 314_980_000, signal: "On-off keying".into(), coding: "Manchester".into(), short_us: 250, long_us: 500, bits: 80, times: 4, burst: vec![250, -250, 500, -500, 250, -9_000] };
        r.car = Car { year: "2018".into(), make: "honda".into(), model: "Civic".into(), region: "NA".into() };
        let html = remote(&r);
        whole_page(&html);
        for part in ["<h1>2016 Ford Escape</h1>", "2 presses of it in 1 recording", "2018 honda Civic, NA", "314.980 MHz", "250 / 500 µs", "80 bits, 4 times a press", "<td>Remote start</td><td class=\"m\">0002</td><td class=\"m\">02 AB</td><td>holds</td><td>a.sub, 1.00 s</td>", "The &lt;spare&gt; key", "https://nvd.nist.gov/vuln/detail/CVE-2022-27254", "on peach"] {
            assert!(html.contains(part), "{part:?} is missing in\n{}", &html[html.find("<h1>").unwrap()..]);
        }
        assert!(!html.contains("/somewhere"));
        // One press alone has nothing to be laid under.
        r.sources[0].presses.truncate(1);
        whole_page(&remote(&r));
        assert!(!remote(&r).contains("Bit under bit"));
    }
}
