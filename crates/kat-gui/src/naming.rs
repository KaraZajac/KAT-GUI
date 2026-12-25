//! Which button a press was, where KAT does not read it: one by one, or several in the order they were pressed, as one
//! writes it down ("3 unlocks, 3 trunks, 1 lock").

use crate::theme::{bold, primary, Palette};
use eframe::egui::{self, Button, Context, Id, Key, Label, Margin, Modal, RichText, TextEdit, Ui};

/// The buttons most car keys have.
pub const USUAL: [&str; 5] = ["Lock", "Unlock", "Trunk", "Panic", "Remote start"];

/// Words and letters for them.
const WORDS: [(&str, &str); 24] = [
    ("lock", "Lock"), ("locks", "Lock"), ("l", "Lock"),
    ("unlock", "Unlock"), ("unlocks", "Unlock"), ("u", "Unlock"), ("ul", "Unlock"),
    ("trunk", "Trunk"), ("trunks", "Trunk"), ("t", "Trunk"), ("boot", "Trunk"), ("boots", "Trunk"), ("tailgate", "Trunk"), ("hatch", "Trunk"),
    ("panic", "Panic"), ("panics", "Panic"), ("p", "Panic"), ("alarm", "Panic"),
    ("start", "Remote start"), ("starts", "Remote start"), ("remotestart", "Remote start"), ("rs", "Remote start"),
    ("open", "Open"), ("close", "Close"),
];
const NUMBERS: [&str; 13] = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
/// What stands between them and says nothing.
const FILLERS: [&str; 14] = ["and", "then", "times", "time", "press", "presses", "of", "the", "a", "an", "button", "buttons", "x", "on"];
/// More than this is a mistake in typing.
const MOST: usize = 2_000;

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or(String::new(), |c| c.to_uppercase().chain(letters).collect())
}

/// A word of what was written, or a number in it.
struct Token {
    text: String,
    count: Option<usize>,
    /// It is written together with the one before it: "u3".
    glued: bool,
    /// "x" stands before it: "lock x 3".
    times: bool,
}

fn tokens(part: &str) -> Vec<Token> {
    let count = |w: &str| w.parse::<usize>().ok().or_else(|| NUMBERS.iter().position(|n| *n == w));
    let (mut out, mut times): (Vec<Token>, bool) = (Vec::new(), false);
    for word in part.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        let mut pieces: Vec<String> = Vec::new();
        for c in word.chars() {
            match pieces.last_mut() {
                Some(p) if p.ends_with(|l: char| l.is_ascii_digit() == c.is_ascii_digit()) => p.push(c),
                _ => pieces.push(c.to_string()),
            }
        }
        for (i, text) in pieces.into_iter().enumerate() {
            if FILLERS.contains(&text.as_str()) {
                times = text == "x";
                continue;
            }
            out.push(Token { count: count(&text), text, glued: i > 0 && !times, times });
            times = false;
        }
    }
    out
}

/// The buttons a text names, in the order they were pressed. What is written around them does not count: "This is my key, the
/// sequence was 3 unlocks and 1 lock". The error says what makes no sense.
pub fn parse(text: &str) -> Result<Vec<String>, String> {
    let text = text.to_lowercase().replace("remote start", "remotestart").replace('×', "x");
    let known = |w: &str| WORDS.iter().find(|(from, _)| *from == w).map(|(_, to)| to.to_string());
    // Each button with how often it was pressed, and whether it can be a word around them.
    let mut all: Vec<(String, usize, bool)> = Vec::new();
    for part in text.split([',', ';', ':', '.', '\n', '+', '/', '&']).flat_map(|p| p.split(" and ")).flat_map(|p| p.split(" then ")) {
        let tokens = tokens(part);
        // "3 locks 2 unlocks", or "lock 3 unlock 2": what the last one is tells.
        let before = tokens.last().is_some_and(|t| t.count.is_none());
        let (begin, mut waiting): (usize, Option<usize>) = (all.len(), None);
        for (i, t) in tokens.iter().enumerate() {
            let Some(n) = t.count else {
                let name = known(&t.text);
                let is_loose = name.is_none() && waiting.is_none();
                all.push((name.unwrap_or_else(|| capital(&t.text)), waiting.take().unwrap_or(1), is_loose));
                continue;
            };
            let behind = i > 0 && tokens[i - 1].count.is_none() && (t.glued || t.times || !before && !tokens.get(i + 1).is_some_and(|n| n.glued && n.count.is_none()));
            match (behind, all.last_mut()) {
                (true, Some(last)) => (last.1, last.2) = (n, false),
                _ if before => waiting = Some(n),
                _ => return Err(format!("{n} times which button?")),
            }
        }
        // One word can be the name of a button; several in a row are a sentence.
        if all[begin..].iter().filter(|b| b.2).count() < 2 {
            all[begin..].iter_mut().for_each(|b| b.2 = false);
        }
    }
    if all.iter().any(|b| !b.2) {
        all.retain(|b| !b.2);
    }
    let many: usize = all.iter().map(|b| b.1).sum();
    if many > MOST {
        return Err(format!("More than {MOST} presses"));
    }
    if many == 0 {
        return Err("No button is named".into());
    }
    Ok(all.into_iter().flat_map(|(name, n, _)| std::iter::repeat_n(name, n)).collect())
}

/// A word that names a button, with how often it was pressed glued to it or not: `lock`, `u3`, `rs2`.
pub fn is_button(word: &str) -> bool {
    let word = word.to_lowercase();
    let word = word.trim_end_matches(|c: char| c.is_ascii_digit());
    WORDS.iter().any(|(w, _)| *w == word)
}

/// What a file's name says was pressed, as the library names its recordings: the words at the end of it, behind the car
/// (`2016_ford_escape_rs2_l2_u2_t2_p2`, `2019_honda_civic_ex_lock_x3_unlock_x2`) and before what says how it was recorded
/// (`…_433920000Hz_2000000sps_rx433920000Hz`). None where the name ends in no button.
pub fn of_file(name: &str) -> Option<String> {
    let stem = std::path::Path::new(name).file_stem()?.to_str()?.to_lowercase();
    let mut tokens: Vec<&str> = stem.split(['_', '-', ' ', '.', ',']).filter(|t| !t.is_empty()).collect();
    let digits = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit());
    // How it was recorded, and when: 433920000Hz, 2000000sps, rx433920000Hz, 20261224, 213000.
    let how = |t: &str| {
        let t = t.strip_prefix("rx").unwrap_or(t);
        ["hz", "sps"].iter().any(|u| t.strip_suffix(u).is_some_and(digits)) || t.len() >= 6 && digits(t)
    };
    while tokens.last().is_some_and(|t| how(t)) {
        tokens.pop();
    }
    let button = |t: &str| {
        let word = t.trim_end_matches(|c: char| c.is_ascii_digit());
        WORDS.iter().any(|(w, _)| *w == word)
    };
    let times = |t: &str| t.strip_prefix('x').is_some_and(digits);
    let begin = tokens.iter().rposition(|t| !button(t) && !times(t)).map_or(0, |i| i + 1);
    // "x5" with no button before it is part of the car's name (a BMW X5).
    let tail: Vec<&str> = tokens[begin..].iter().copied().skip_while(|t| times(t)).collect();
    if !tail.iter().any(|t| button(t)) {
        return None;
    }
    let text = tail.join(" ");
    parse(&text).ok().map(|_| text)
}

/// The names as they were pressed, those that are alike in a row together: "Unlock 3 times, Lock".
pub fn written(names: &[String]) -> String {
    let mut runs: Vec<(&str, usize)> = Vec::new();
    for n in names {
        match runs.last_mut() {
            Some(r) if r.0 == n => r.1 += 1,
            _ => runs.push((n, 1)),
        }
    }
    let one = |(name, n): &(&str, usize)| match n { 1 => name.to_string(), 2 => format!("{name} twice"), n => format!("{name} {n} times") };
    runs.iter().map(one).collect::<Vec<_>>().join(", ")
}

/// The window in which several presses get their names.
pub struct Naming {
    /// The first of them, by its place in the row, and how many there are from it on.
    from: usize,
    left: usize,
    text: String,
}

pub enum Done {
    Closed,
    /// These, from that press on.
    Named(usize, Vec<String>),
}

impl Naming {
    pub fn new(from: usize, all: usize) -> Self {
        Self { from, left: all.saturating_sub(from), text: String::new() }
    }

    /// With this written in it already: what the file's name says.
    pub fn written_in(mut self, text: String) -> Self {
        self.text = text;
        self
    }

    /// Show it. None: it stays open.
    pub fn show(&mut self, ctx: &Context, p: &Palette) -> Option<Done> {
        let mut out = None;
        let frame = egui::Frame::new().fill(p.mantle).corner_radius(14.0).inner_margin(Margin::same(22)).stroke(egui::Stroke::new(1.0, p.surface1));
        let window = Modal::new(Id::unique("name-the-presses")).frame(frame).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.label(RichText::new("Which buttons were pressed?").font(bold(22.0)));
            let quiet = |ui: &mut Ui, text: String| ui.add(Label::new(RichText::new(text).color(p.subtext)).wrap());
            quiet(ui, format!("In the order they were pressed, from press {} on. For example: 3 unlocks, 3 trunks, 1 lock. Or short: u3 t3 l1.", self.from + 1));
            let edit = TextEdit::singleline(&mut self.text).id(Id::unique("names")).desired_width(f32::INFINITY).margin(Margin::symmetric(12, 8));
            let edit = ui.add(edit);
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Which buttons were pressed"));
            if ui.memory(|m| m.focused().is_none()) {
                edit.request_focus();
            }
            let parsed = parse(&self.text);
            let mut ready = false;
            match &parsed {
                _ if self.text.trim().is_empty() => {
                    quiet(ui, format!("There {} from there on.", if self.left == 1 { "is 1 press".to_string() } else { format!("are {} presses", self.left) }));
                }
                Err(why) => {
                    ui.label(RichText::new(format!("{why}.")).color(p.red));
                }
                Ok(names) if names.len() > self.left => {
                    ui.label(RichText::new(format!("Those are {} presses, and there are only {}.", names.len(), self.left)).color(p.red));
                }
                Ok(names) => {
                    ready = true;
                    ui.add(Label::new(written(names)).wrap());
                    let rest = self.left - names.len();
                    if rest > 0 {
                        quiet(ui, format!("{} behind them {} no name.", if rest == 1 { "1 press".to_string() } else { format!("{rest} presses") }, if rest == 1 { "gets" } else { "get" }));
                    }
                }
            }
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let go = ui.add_enabled_ui(ready, |ui| primary(ui, p, "Name them")).inner.clicked() || ready && ui.input(|i| i.key_pressed(Key::Enter));
                    if let (true, Ok(names)) = (go, &parsed) {
                        out = Some(Done::Named(self.from, names.clone()));
                    }
                    if ui.add(Button::new("Cancel")).clicked() {
                        out = Some(Done::Closed);
                    }
                });
            });
        });
        if window.should_close() && out.is_none() {
            out = Some(Done::Closed);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> String {
        parse(text).map_or_else(|e| format!("!{e}"), |n| written(&n))
    }

    #[test]
    fn buttons_as_people_write_them() {
        for (text, says) in [
            ("3 unlocks, 3 trunks, and 1 lock", "Unlock 3 times, Trunk 3 times, Lock"),
            ("This is my key, the sequence was 3 unlocks, 3 trunks, and 1 lock.", "Unlock 3 times, Trunk 3 times, Lock"),
            ("three locks then two unlocks", "Lock 3 times, Unlock twice"),
            ("3 locks 2 unlocks", "Lock 3 times, Unlock twice"),
            ("lock 3 unlock 2", "Lock 3 times, Unlock twice"),
            ("lock x3 panic", "Lock 3 times, Panic"),
            ("3u 2l", "Unlock 3 times, Lock twice"),
            ("lock, sliding, unlock", "Lock, Sliding, Unlock"),
            ("U3 L3 T3 L1", "Unlock 3 times, Lock 3 times, Trunk 3 times, Lock"),
            ("ul2_l2_t2_rs2", "Unlock twice, Lock twice, Trunk twice, Remote start twice"),
            ("lock unlock lock", "Lock, Unlock, Lock"),
            ("lock x3, panic", "Lock 3 times, Panic"),
            ("3x boot; remote start", "Trunk 3 times, Remote start"),
            ("2 left, 1 right", "Left twice, Right"),
            ("", "!No button is named"),
            ("lock 2 3", "!3 times which button?"),
            ("3 unlocks, 2", "!2 times which button?"),
            ("9999999 locks", "!More than 2000 presses"),
        ] {
            assert_eq!(read(text), says, "{text}");
        }
        // Letters of any language stay whole.
        assert_eq!(read("öffnen 2"), "Öffnen twice");
    }

    /// The buttons at the end of a recording's name, as the library and a key recorded button by button name them.
    #[test]
    fn buttons_in_a_files_name() {
        let says = |name: &str| of_file(name).map(|t| read(&t));
        for (name, buttons) in [
            ("2016_ford_escape_rs2_l2_u2_t2_p2.sub", Some("Remote start twice, Lock twice, Unlock twice, Trunk twice, Panic twice")),
            ("2019_honda_civic_ex_lock_x3_unlock_x2.sub", Some("Lock 3 times, Unlock twice")),
            ("2017_ford_c_max_l10_u4.sub", Some("Lock 10 times, Unlock 4 times")),
            ("2024_honda_crv_l2_u2_rs_t_p.sub", Some("Lock twice, Unlock twice, Remote start, Trunk, Panic")),
            ("2016_subaru_brz_key1_l3_u3_t3_433670000Hz_2000000sps_rx433920000Hz.cs8", Some("Lock 3 times, Unlock 3 times, Trunk 3 times")),
            ("2008_vauxhall_zafira_sri_unlock.sub", Some("Unlock")),
            ("2008_bmw_x5_lock.sub", Some("Lock")),
            ("honda_313_lock_long_20.sub", None),
            ("kat_433670000Hz_2000000sps_rx433920000Hz_20261224-213000.cs8", None),
            ("came_raw.sub", None),
            ("live_20261224-193602-1.sub", None),
        ] {
            assert_eq!(says(name).as_deref(), buttons, "{name}");
        }
    }
}
