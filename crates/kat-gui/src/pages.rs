//! KAT's pages on its protocols, to be read in the program: the Markdown its website is made of, from `assets/pages.json.gz`, which
//! `scripts/pages.py` packs.

use crate::theme::{body, bold, mono, Palette};
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::text_selection::LabelSelectionState;
use eframe::egui::{self, Align, Align2, Label, Margin, OpenUrl, RichText, ScrollArea, Sense, Stroke, Ui, WidgetInfo};
use std::collections::HashMap;
use std::io::Read;
use std::sync::OnceLock;

/// The size of the words in a table.
const TABLE: f32 = 13.5;
const SITE: &str = "https://kat.karazajac.io";
const SOURCE: &str = "https://github.com/KaraZajac/KAT/blob/main";

/// Words that are written alike.
#[derive(Debug, Clone, PartialEq, Default)]
struct Span {
    text: String,
    bold: bool,
    italic: bool,
    code: bool,
    link: Option<String>,
}

type Words = Vec<Span>;

#[derive(Debug, Clone, PartialEq)]
enum Block {
    Title(usize, Words),
    Text(Words),
    /// How deep it stands, what stands before it, and its words.
    Item(usize, String, Words),
    Quote(Words),
    Code(String),
    /// Its lines, the first one the names of the columns.
    Table(Vec<Vec<Words>>),
}

/// A page that is being read.
#[derive(Default)]
pub struct Reading {
    /// The file it is of, and what is in it.
    name: String,
    blocks: Vec<Block>,
    /// How high each block came out, at that width.
    high: Vec<f32>,
    wide: f32,
}

fn all() -> &'static HashMap<String, String> {
    static ALL: OnceLock<HashMap<String, String>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut text = String::new();
        let packed = &include_bytes!("../assets/pages.json.gz")[..];
        flate2::read::GzDecoder::new(packed).read_to_string(&mut text).ok().and_then(|_| serde_json::from_str(&text).ok()).unwrap_or_default()
    })
}

/// Whether there is a page of that name.
pub fn has(name: &str) -> bool {
    all().contains_key(name)
}

/// Where a page is on the website.
pub fn url(name: &str) -> String {
    format!("{SITE}/{name}.html")
}

/// Where a link leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum To {
    /// A page that is here.
    Page(String),
    /// The browser.
    Web(String),
    /// Another place on the same page.
    Here,
}

fn leads(link: &str) -> To {
    let link = link.split(" \"").next().unwrap_or(link).trim();
    let (file, place) = link.split_once('#').map_or((link, ""), |(f, p)| (f, p));
    if link.starts_with("http") {
        return To::Web(link.to_string());
    }
    if file.is_empty() {
        return To::Here;
    }
    // Out of the folder of the pages: the source.
    if let Some(up) = file.strip_prefix("../") {
        return To::Web(format!("{SOURCE}/{up}"));
    }
    let stem = file.trim_end_matches(".md").trim_end_matches(".html");
    if has(stem) {
        return To::Page(stem.to_string());
    }
    let file = if file.ends_with(".md") { format!("{stem}.html") } else { file.to_string() };
    To::Web(format!("{SITE}/{file}{}", if place.is_empty() { String::new() } else { format!("#{place}") }))
}

/// Words with their marks.
fn words(text: &str) -> Words {
    let mut out: Words = Vec::new();
    spans(text, &Span::default(), &mut out);
    out.retain(|s| !s.text.is_empty());
    out
}

fn push(out: &mut Words, like: &Span, text: &str) {
    let span = Span { text: text.to_string(), ..like.clone() };
    match out.last_mut() {
        Some(l) if (l.bold, l.italic, l.code, &l.link) == (span.bold, span.italic, span.code, &span.link) => l.text += &span.text,
        _ => out.push(span),
    }
}

fn spans(text: &str, base: &Span, out: &mut Words) {
    let c: Vec<char> = text.chars().collect();
    let run = |from: usize, of: char| c[from.min(c.len())..].iter().take_while(|x| **x == of).count();
    let part = |a: usize, z: usize| c[a..z].iter().collect::<String>();
    let (mut now, mut plain, mut i) = (base.clone(), String::new(), 0);
    while i < c.len() {
        let before = i.checked_sub(1).map(|k| c[k]);
        match c[i] {
            '\\' if c.get(i + 1).is_some_and(|n| n.is_ascii_punctuation()) => {
                plain.push(c[i + 1]);
                i += 2;
                continue;
            }
            '`' => {
                let n = run(i, '`');
                // Up to as many again.
                let end = (i + n..c.len()).find(|&k| c[k] == '`' && c[k - 1] != '`' && run(k, '`') == n);
                if let Some(end) = end {
                    push(out, &now, &std::mem::take(&mut plain));
                    push(out, &Span { code: true, ..now.clone() }, part(i + n, end).trim());
                    i = end + n;
                    continue;
                }
            }
            '*' | '_' => {
                let n = run(i, c[i]).min(2);
                let after = c.get(i + n).copied();
                let on = if n == 2 { now.bold } else { now.italic };
                let inside = |x: Option<char>| x.is_some_and(char::is_alphanumeric);
                // It begins before a word and ends behind one. (An underscore within a name is neither.)
                let opens = !on && after.is_some_and(|a| !a.is_whitespace()) && (c[i] == '*' || !inside(before));
                let shuts = on && before.is_some_and(|b| !b.is_whitespace()) && (c[i] == '*' || !inside(after));
                let has_end = || (i + n..c.len()).any(|k| c[k] == c[i] && run(k, c[i]) >= n && !c[k - 1].is_whitespace() && k > i + n);
                if shuts || opens && has_end() {
                    push(out, &now, &std::mem::take(&mut plain));
                    if n == 2 { now.bold = !now.bold } else { now.italic = !now.italic }
                    i += n;
                    continue;
                }
            }
            '!' if c.get(i + 1) == Some(&'[') => {
                // A picture is on the website only.
                i += 1;
                continue;
            }
            '[' => {
                let mut depth = 0;
                let shut = (i..c.len()).find(|&k| {
                    depth += i32::from(c[k] == '[') - i32::from(c[k] == ']');
                    depth == 0
                });
                if let Some(shut) = shut.filter(|s| c.get(s + 1) == Some(&'(')) {
                    if let Some(end) = (shut + 2..c.len()).find(|&k| c[k] == ')') {
                        push(out, &now, &std::mem::take(&mut plain));
                        spans(&part(i + 1, shut), &Span { link: Some(part(shut + 2, end)), ..now.clone() }, out);
                        i = end + 1;
                        continue;
                    }
                }
            }
            'h' | '<' if now.link.is_none() && !before.is_some_and(char::is_alphanumeric) => {
                let from = i + usize::from(c[i] == '<');
                if part(from, (from + 8).min(c.len())).starts_with("http") && part(from, (from + 8).min(c.len())).contains("://") {
                    let end = (from..c.len()).find(|&k| c[k].is_whitespace() || "<>()\"".contains(c[k])).unwrap_or(c.len());
                    let end = (from..end).rev().find(|&k| !".,;:".contains(c[k])).map_or(end, |k| k + 1);
                    push(out, &now, &std::mem::take(&mut plain));
                    push(out, &Span { link: Some(part(from, end)), ..now.clone() }, &part(from, end));
                    i = end + usize::from(c[i] == '<' && c.get(end) == Some(&'>'));
                    continue;
                }
            }
            '&' => {
                if let Some((n, to)) = [("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&"), ("&nbsp;", " ")].iter().find(|(n, _)| part(i, (i + n.len()).min(c.len())) == **n) {
                    plain += to;
                    i += n.len();
                    continue;
                }
            }
            _ => {}
        }
        plain.push(c[i]);
        i += 1;
    }
    push(out, &now, &plain);
}

/// The cells of a line of a table. (A bar within code is part of it, though GitHub wants it marked there.)
fn cells(line: &str) -> Vec<Words> {
    let line = line.trim().trim_start_matches('|');
    let line = line.strip_suffix('|').filter(|l| !l.ends_with('\\')).unwrap_or(line);
    let (mut out, mut cell, mut code) = (Vec::new(), String::new(), false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => cell.extend(chars.next()),
            '|' if !code => out.push(std::mem::take(&mut cell)),
            c => {
                code ^= c == '`';
                cell.push(c);
            }
        }
    }
    out.push(cell);
    out.iter().map(|c| words(c.trim())).collect()
}

/// What an item of a list begins with: how far in, its mark, and where its words begin.
fn item(line: &str) -> Option<(usize, String, &str)> {
    let deep = line.len() - line.trim_start().len();
    let rest = line.trim_start();
    if let Some(words) = rest.strip_prefix("- ").or_else(|| rest.strip_prefix("* ")).or_else(|| rest.strip_prefix("+ ")) {
        return Some((deep, "•".into(), words));
    }
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    let words = rest.get(digits..)?.strip_prefix(". ").filter(|_| (1..=3).contains(&digits))?;
    Some((deep, format!("{}.", &rest[..digits]), words))
}

fn read(text: &str) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    // The lines of a paragraph, an item or a quote that has not ended yet.
    enum Open {
        No,
        Text,
        Item(usize, String),
        Quote,
    }
    let (mut open, mut held) = (Open::No, String::new());
    let shut = |open: &mut Open, held: &mut String, out: &mut Vec<Block>| {
        let w = words(std::mem::take(held).trim());
        match std::mem::replace(open, Open::No) {
            _ if w.is_empty() => {}
            Open::Item(deep, mark) => out.push(Block::Item(deep, mark, w)),
            Open::Quote => out.push(Block::Quote(w)),
            _ => out.push(Block::Text(w)),
        }
    };
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let bare = line.trim();
        if let Some(fence) = bare.strip_prefix("```") {
            let _ = fence;
            shut(&mut open, &mut held, &mut out);
            let code: Vec<&str> = lines.by_ref().take_while(|l| !l.trim().starts_with("```")).collect();
            out.push(Block::Code(code.join("\n")));
            continue;
        }
        let level = bare.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&level) && bare[level..].starts_with(' ') {
            shut(&mut open, &mut held, &mut out);
            out.push(Block::Title(level, words(bare[level..].trim())));
            continue;
        }
        let next_rules = lines.peek().is_some_and(|n| n.trim().starts_with('|') && n.contains("--") && n.chars().all(|c| "|-: ".contains(c)));
        if bare.starts_with('|') && next_rules {
            shut(&mut open, &mut held, &mut out);
            let mut table = vec![cells(bare)];
            lines.next();
            while let Some(row) = lines.next_if(|l| l.trim().starts_with('|')) {
                let mut row = cells(row);
                row.resize(table[0].len(), Vec::new());
                table.push(row);
            }
            out.push(Block::Table(table));
            continue;
        }
        if bare.is_empty() {
            // (An item can go on behind an empty line, further in.)
            if !matches!(open, Open::Item(..)) || !lines.peek().is_some_and(|n| n.starts_with("  ") && item(n).is_none()) {
                shut(&mut open, &mut held, &mut out);
            } else {
                held += "\n";
            }
            continue;
        }
        if bare.len() >= 3 && bare.chars().all(|c| c == '-') {
            shut(&mut open, &mut held, &mut out);
            continue;
        }
        if let Some((deep, mark, rest)) = item(line) {
            shut(&mut open, &mut held, &mut out);
            (open, held) = (Open::Item(deep, mark), rest.to_string());
        } else if let Some(rest) = bare.strip_prefix('>') {
            if !matches!(open, Open::Quote) {
                shut(&mut open, &mut held, &mut out);
                open = Open::Quote;
            }
            held += " ";
            held += rest.trim();
        } else {
            if matches!(open, Open::No) {
                open = Open::Text;
            }
            if !held.is_empty() && !held.ends_with('\n') {
                held.push(' ');
            }
            held += bare;
        }
        // Two spaces at the end: a new line.
        if line.ends_with("  ") {
            held.push('\n');
        }
    }
    shut(&mut open, &mut held, &mut out);
    out
}

/// Words as they are written; `strong`: all of them bold.
fn job(words: &Words, p: &Palette, size: f32, strong: bool) -> LayoutJob {
    let mut out = LayoutJob::default();
    for s in words {
        let font = match (s.code, s.bold || strong) {
            (true, _) => mono(size - 1.0),
            (false, true) => bold(size),
            (false, false) => body(size),
        };
        let mut f = TextFormat { font_id: font, color: p.text, line_height: Some((size * 1.5).round()), italics: s.italic, valign: Align::Center, ..TextFormat::default() };
        if s.code {
            f.background = p.mantle;
        }
        if s.link.as_deref().is_some_and(|l| leads(l) != To::Here) {
            (f.color, f.underline) = (p.blue, Stroke::new(1.0, p.blue));
        }
        out.append(&s.text, 0.0, f);
    }
    out
}

/// The words that letter `n` of all of them is in.
fn letter(words: &Words, mut n: usize) -> Option<&Span> {
    words.iter().find(|s| {
        let long = s.text.chars().count();
        let here = n < long;
        n = n.saturating_sub(long);
        here
    })
}

/// Words in lines as wide as there is room; the link that was clicked.
fn show_words(ui: &mut Ui, p: &Palette, words: &Words, size: f32, strong: bool) -> Option<To> {
    let mut text = job(words, p, size, strong);
    text.wrap.max_width = ui.available_width();
    let (at, galley, response) = Label::new(text).sense(Sense::click()).wrap().layout_in_ui(ui);
    // What the pointer is on. (Behind the end of a line it is on nothing.)
    let on = response.hover_pos().map(|pointer| pointer - at).filter(|place| galley.rows.iter().any(|r| r.rect().contains(place.to_pos2())));
    let to = on.and_then(|place| letter(words, galley.cursor_from_pos(place).index.0)).and_then(|s| s.link.as_deref()).map(leads).filter(|t| *t != To::Here);
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, words.iter().map(|s| s.text.as_str()).collect::<String>()));
    if ui.is_rect_visible(response.rect) {
        LabelSelectionState::label_text_selection(ui, &response, at, galley, p.text, Stroke::NONE);
    }
    if to.is_some() {
        ui.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let clicked = response.clicked();
    if let Some(To::Web(url)) = &to {
        response.on_hover_text(url);
    }
    to.filter(|_| clicked)
}

/// How wide words are in one line.
fn width(ui: &Ui, p: &Palette, words: &Words, strong: bool) -> f32 {
    let mut text = job(words, p, TABLE, strong);
    text.wrap.max_width = f32::INFINITY;
    ui.painter().layout_job(text).size().x
}

/// The widths of the columns of a table: as they need, or a fair share of `room` where that is not enough.
fn columns(need: &[f32], room: f32) -> Vec<f32> {
    let mut out = need.to_vec();
    let (mut left, mut open): (f32, Vec<usize>) = (room, (0..need.len()).collect());
    if need.iter().sum::<f32>() <= room {
        return out;
    }
    // Those that need less than their share have what they need, and the others divide the rest.
    while !open.is_empty() {
        let share = left / open.len() as f32;
        let (small, large): (Vec<usize>, Vec<usize>) = open.iter().partition(|&&c| need[c] <= share);
        if small.is_empty() {
            large.iter().for_each(|&c| out[c] = share);
            break;
        }
        left -= small.iter().map(|&c| need[c]).sum::<f32>();
        open = large;
    }
    out
}

fn table(ui: &mut Ui, p: &Palette, rows: &[Vec<Words>]) -> Option<To> {
    const GAP: f32 = 18.0;
    let mut go = None;
    let many = rows[0].len();
    let need: Vec<f32> = (0..many).map(|c| rows.iter().enumerate().map(|(n, r)| width(ui, p, &r[c], n == 0)).fold(24.0, f32::max).ceil() + 1.0).collect();
    let wide = columns(&need, ui.available_width() - GAP * many as f32);
    ui.spacing_mut().item_spacing.y = 0.0;
    for (n, row) in rows.iter().enumerate() {
        let line = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for (cell, w) in row.iter().zip(&wide) {
                ui.allocate_ui_with_layout(egui::vec2(*w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(*w);
                    ui.add_space(4.0);
                    go = show_words(ui, p, cell, TABLE, n == 0).or(go.take());
                    ui.add_space(4.0);
                });
            }
        });
        let r = line.response.rect;
        ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, if n == 0 { p.surface2 } else { p.surface0 }));
    }
    go
}

fn block(ui: &mut Ui, p: &Palette, b: &Block) -> Option<To> {
    const SIZE: f32 = 14.0;
    match b {
        Block::Title(level, w) => {
            ui.add_space(match level { 1 => 0.0, 2 => 14.0, _ => 8.0 });
            show_words(ui, p, w, match level { 1 => 24.0, 2 => 18.0, _ => 15.0 }, true)
        }
        Block::Text(w) => show_words(ui, p, w, SIZE, false),
        Block::Item(deep, mark, w) => {
            let mut go = None;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let (rect, _) = ui.allocate_exact_size(egui::vec2(26.0 + 9.0 * *deep as f32, SIZE * 1.5), Sense::hover());
                ui.painter().text(rect.right_center() - egui::vec2(7.0, 0.0), Align2::RIGHT_CENTER, mark, body(SIZE), p.subtext);
                ui.vertical(|ui| go = show_words(ui, p, w, SIZE, false));
            });
            go
        }
        Block::Quote(w) => {
            let quote = egui::Frame::new().fill(p.mantle).corner_radius(8.0).inner_margin(Margin::symmetric(14, 10));
            quote.show(ui, |ui| {
                ui.set_width(ui.available_width());
                show_words(ui, p, w, SIZE, false)
            }).inner
        }
        Block::Code(text) => {
            egui::Frame::new().fill(p.mantle).corner_radius(8.0).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ScrollArea::horizontal().id_salt(ui.next_auto_id()).show(ui, |ui| ui.add(Label::new(RichText::new(text).font(mono(12.5)).color(p.text)).extend()));
            });
            None
        }
        Block::Table(rows) => ui.scope(|ui| table(ui, p, rows)).inner,
    }
}

impl Reading {
    /// The page `name`, in the room there is; the link that was clicked. Only what is in sight is drawn.
    pub fn show(&mut self, ui: &mut Ui, p: &Palette, name: &str) -> Option<To> {
        if self.name != name {
            let blocks = all().get(name).map_or_else(Vec::new, |t| read(t));
            *self = Self { name: name.to_string(), high: vec![f32::NAN; blocks.len()], blocks, wide: 0.0 };
        }
        if (self.wide - ui.available_width()).abs() > 0.5 {
            self.wide = ui.available_width();
            self.high.fill(f32::NAN);
        }
        let mut go = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        let seen = ui.clip_rect().y_range().expand(200.0);
        for (n, (b, high)) in self.blocks.iter().zip(&mut self.high).enumerate() {
            // The items of a list stand closer together.
            let list = |b: Option<&Block>| matches!(b, Some(Block::Item(..)));
            if n > 0 {
                ui.add_space(if list(Some(b)) && list(self.blocks.get(n - 1)) { 3.0 } else { 9.0 });
            }
            let top = ui.cursor().top();
            if high.is_finite() && (top + *high < seen.min || top > seen.max) {
                ui.allocate_space(egui::vec2(1.0, *high));
                continue;
            }
            let r = ui.scope(|ui| {
                ui.set_max_width(self.wide);
                go = block(ui, p, b).or(go.take());
            });
            *high = r.response.rect.height();
        }
        go
    }
}

/// Go where a link leads in the browser.
pub fn open(ui: &Ui, url: &str) {
    ui.ctx().open_url(OpenUrl::new_tab(url));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(w: &Words) -> String {
        w.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn marks_are_read() {
        let w = words("**Rust module:** `a_b.rs`, *not* snake_case_name, 2 * 3 * 4, [the `C` one](x.md#y) and https://a.b/c.");
        let of = |f: &dyn Fn(&Span) -> bool| w.iter().filter(|s| f(s)).map(|s| s.text.as_str()).collect::<Vec<_>>();
        assert_eq!(plain(&w), "Rust module: a_b.rs, not snake_case_name, 2 * 3 * 4, the C one and https://a.b/c.");
        assert_eq!((of(&|s| s.bold), of(&|s| s.italic), of(&|s| s.code)), (vec!["Rust module:"], vec!["not"], vec!["a_b.rs", "C"]));
        assert_eq!(of(&|s| s.link.as_deref() == Some("x.md#y")), ["the ", "C", " one"]);
        assert_eq!(of(&|s| s.link.as_deref() == Some("https://a.b/c")), ["https://a.b/c"]);
        assert_eq!(plain(&words(r"\*not bold\* &lt;x&gt; ``a`b``")), "*not bold* <x> a`b");
    }

    #[test]
    fn a_letter_is_in_its_words() {
        let w = words("Ab **cd** [ef](x.md)");
        let at = |n: usize| letter(&w, n).map(|s| (s.text.as_str(), s.bold, s.link.is_some()));
        assert_eq!((at(0), at(3), at(5), at(6), at(7), at(8)), (Some(("Ab ", false, false)), Some(("cd", true, false)), Some((" ", false, false)), Some(("ef", false, true)), Some(("ef", false, true)), None));
    }

    #[test]
    fn blocks_are_read() {
        let text = "# Title\n\nOne\ntwo  \nthree\n\n- a\n  more\n  - b\n1. c\n\n| A | B |\n|---|:-:|\n| `x \\| y` | z |\n| short |\n| `a | b` | c |\n\n```\ncode  *x*\n```\n> said\n> so\n---\nEnd";
        let shown: Vec<String> = read(text)
            .iter()
            .map(|b| match b {
                Block::Title(n, w) => format!("T{n} {}", plain(w)),
                Block::Text(w) => format!("P {}", plain(w)),
                Block::Item(d, m, w) => format!("I{d}{m} {}", plain(w)),
                Block::Quote(w) => format!("Q {}", plain(w)),
                Block::Code(c) => format!("C {c}"),
                Block::Table(r) => format!("G {}", r.iter().map(|r| r.iter().map(plain).collect::<Vec<_>>().join("/")).collect::<Vec<_>>().join(";")),
            })
            .collect();
        assert_eq!(shown, ["T1 Title", "P One two\nthree", "I0• a more", "I2• b", "I01. c", "G A/B;x | y/z;short/;a | b/c", "C code  *x*", "Q said so", "P End"]);
    }

    /// Every page can be read: its marks are all understood, its tables are whole, and its links lead somewhere.
    #[test]
    fn every_page_is_read() {
        assert!(all().len() > 180, "{}", all().len());
        for (name, text) in all() {
            let blocks = read(text);
            assert!(matches!(&blocks[0], Block::Title(1, _)), "{name}");
            let mut every: Vec<&Words> = Vec::new();
            for b in &blocks {
                match b {
                    Block::Title(_, w) | Block::Text(w) | Block::Item(_, _, w) | Block::Quote(w) => every.push(w),
                    Block::Table(rows) => {
                        assert!(rows.len() > 1 && rows.iter().all(|r| r.len() == rows[0].len()), "{name}: {:?}", rows[0]);
                        every.extend(rows.iter().flatten());
                    }
                    Block::Code(_) => {}
                }
            }
            for w in every {
                for s in w.iter().filter(|s| !s.code) {
                    assert!(!s.text.contains("**") && !s.text.contains("](") && !s.text.contains('`'), "{name}: {:?}", s.text);
                    match s.link.as_deref().map(leads) {
                        Some(To::Page(p)) => assert!(has(&p)),
                        Some(To::Web(u)) => assert!(u.starts_with("http") && !u.contains(' ') && !u.contains(".md"), "{name}: {u}"),
                        _ => {}
                    }
                }
            }
        }
    }

    #[test]
    fn links_lead_where_they_should() {
        assert_eq!(leads("ford_v0.md#timing"), To::Page("ford_v0".into()));
        assert_eq!(leads("ford_v0.html"), To::Page("ford_v0".into()));
        assert_eq!(leads("radio.md#hop"), To::Web("https://kat.karazajac.io/radio.html#hop".into()));
        assert_eq!(leads("reports/jlr.pdf"), To::Web("https://kat.karazajac.io/reports/jlr.pdf".into()));
        assert_eq!(leads("../CHANGELOG.md"), To::Web("https://github.com/KaraZajac/KAT/blob/main/CHANGELOG.md".into()));
        assert_eq!((leads("#timing"), leads("https://x.y/z")), (To::Here, To::Web("https://x.y/z".into())));
    }

    #[test]
    fn columns_share_the_room() {
        assert_eq!(columns(&[50.0, 60.0], 200.0), [50.0, 60.0]);
        assert_eq!(columns(&[50.0, 900.0, 300.0], 450.0), [50.0, 200.0, 200.0]);
        assert_eq!(columns(&[50.0, 900.0, 100.0], 450.0), [50.0, 300.0, 100.0]);
    }
}
