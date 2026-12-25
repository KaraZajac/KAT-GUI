//! What a recording is, in words: what KAT makes of a press, what the presses of its remote show together, and what can be
//! done with them.

use crate::doc::{Doc, Study};
use crate::theme::{bold, Palette};
use crate::tx::Actions;
use eframe::egui::{Label, RichText, Ui};
use kat_core::protocols::info::Category;
use kat_core::protocols::{gate_buttons, has_checksum, is_keeloq_non_car, protocol_info};
use kat_core::recording::{Frame, Recording};
use std::rc::Rc;

/// A title, and what is said under it.
pub type Part = (&'static str, String);

/// How a remote's code goes on from press to press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    /// Every press sends another one.
    Rolls,
    /// A button always sends the same.
    Fixed,
    Unknown,
}

/// By what KAT knows of the protocol, and by what the presses do.
pub fn code(own: &[&Frame]) -> Code {
    let Some(f) = own.first() else { return Code::Unknown };
    let moves = own.windows(2).any(|w| matches!((w[0].signal.counter, w[1].signal.counter), (Some(a), Some(b)) if a != b));
    let label = protocol_info(&f.protocol).map_or(String::new(), |i| i.encryption.to_lowercase());
    match (label.contains("fixed"), label.contains("roll")) {
        _ if moves => Code::Rolls,
        (true, false) => Code::Fixed,
        (false, true) => Code::Rolls,
        // Ciphers whose block changes with every press.
        _ if ["keeloq", "hitag2", "aes", "tea", "aut64", "encrypted"].iter().any(|c| label.contains(c)) => Code::Rolls,
        _ => Code::Unknown,
    }
}

/// "a", "a and b", "a, b and c".
fn list(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [one] => one.to_string(),
        [front @ .., last] => format!("{} and {last}", front.join(", ")),
    }
}

fn presses(n: usize) -> String {
    if n == 1 { "1 press".into() } else { format!("{n} presses") }
}

/// "both presses", "all 5 presses".
fn in_all(n: usize) -> String {
    if n == 2 { "both presses".into() } else { format!("all {n} presses") }
}

/// The button and the counter are encrypted, and KAT has not the key: what it gives out for them is 0.
fn is_hidden(own: &[&Frame]) -> bool {
    own.iter().all(|f| f.protocol == "Ford V1 (JLR)" && !f.signal.encoder_capable && (f.signal.button, f.signal.counter) == (Some(0), Some(0)))
}

/// The presses of the remote that sent press `press`, each with its place in the recording, without what it sends when a
/// button is let go.
fn own(rec: &Recording, press: usize) -> Vec<(usize, &Frame)> {
    let Some(on) = rec.press_frame(press) else { return Vec::new() };
    let all = (0..rec.presses.len()).filter_map(|i| Some((i, rec.press_frame(i)?)));
    all.filter(|(_, f)| f.protocol == on.protocol && f.signal.serial == on.signal.serial && !f.is_release()).collect()
}

/// Makers of alarms that are built into a car later.
const ALARMS: [&str; 7] = ["Scher-Khan", "Star Line", "Sheriff", "Code Alarm", "Astroflex", "Compustar", "Audiovox"];

/// What the remotes of a protocol are for.
fn kind(protocol: &str) -> &'static str {
    let info = protocol_info(protocol);
    let is_car = info.is_some_and(|i| i.category == Category::Vehicle);
    if gate_buttons::is_gate(protocol) && !protocol.contains("(BF_") || !is_car {
        "A remote for a gate, a garage or something at home."
    } else if is_keeloq_non_car(protocol) && !protocol.contains("(BF_") || info.is_some_and(|i| ALARMS.contains(&i.make)) {
        "The remote of a car alarm."
    } else if info.is_some_and(|i| i.decoder == "KeeLoq") {
        // The chip, and nobody knows whose.
        "A remote with a KeeLoq chip, as many cars, alarms and gates have."
    } else {
        "A car key."
    }
}

/// What kind of remote it is, and what KAT reads of it. `car`: which one it is of, where that is known.
/// Of a frame without a checksum, what its copies say: how many read alike. (`alike`: so many of so many,
/// [`Recording::copies_alike`].)
pub fn copies(alike: Option<(usize, usize)>) -> Option<String> {
    Some(match alike? {
        (1, 1) => "Read once".into(),
        (same, of) if same == of => format!("{same} copies alike"),
        (same, of) => format!("{same} of {of} copies alike"),
    })
}

/// What says whether the presses of a remote whose frames have no checksum came in whole: copies that read alike.
fn no_checksum(alike: &[Option<(usize, usize)>]) -> String {
    let n = alike.len();
    let twice = alike.iter().filter(|a| a.is_some_and(|(same, _)| same >= 2)).count();
    let start = " It has no checksum that KAT knows";
    match (n, twice) {
        (1, 1) => format!("{start}, but it was read the same in {} copies, so it came in whole.", alike[0].map_or(0, |a| a.0)),
        (1, _) => format!("{start}, and its frame was read once, so nothing says whether it came in whole."),
        (_, t) if t == n => format!("{start}, but every press was read the same in two copies or more, so they came in whole."),
        (_, 0) => format!("{start}, and each press was read once, so nothing says whether they came in whole."),
        (_, t) => {
            let once = n - t;
            format!("{start}. {t} of the {n} presses were read the same in two copies or more, which says they came in whole; {once} {} read only once.", if once == 1 { "was" } else { "were" })
        }
    }
}

/// `alike`: of each of `own`, how many of its copies read alike ([`copies`]).
fn what(f: &Frame, own: &[&Frame], alike: &[Option<(usize, usize)>], car: Option<&str>) -> String {
    let info = protocol_info(&f.protocol);
    let mut words = car.map_or_else(|| kind(&f.protocol).to_string(), |car| format!("The key of a {car}."));
    // Who uses the protocol, where its name does not say so.
    let makes: Vec<&str> = info.map_or(Vec::new(), |i| i.make.split('/').map(str::trim).collect());
    let bare = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let name = bare(&f.protocol);
    let named = makes.iter().any(|m| name.contains(&bare(m)) || bare(m).contains(&name) || m.starts_with("Generic"));
    let by = if makes.is_empty() || named { String::new() } else { format!(", which {} use{}", list(&makes), if makes.len() == 1 { "s" } else { "" }) };
    words += &format!(" Its protocol is {}{by}.", f.protocol);
    let hidden = is_hidden(own);
    let read: Vec<&str> = [(f.signal.serial.is_some(), "the remote's number"), (f.signal.button.is_some() && !hidden, "the button"), (f.signal.counter.is_some() && !hidden, "the counter")].into_iter().filter(|r| r.0).map(|r| r.1).collect();
    words += &if hidden { format!(" KAT reads {}. The button and the counter are encrypted, and take this remote's key.", list(&read)) } else if read.is_empty() { " KAT reads its frame, and does not know which bits are the number or the button.".to_string() } else { format!(" KAT reads {}.", list(&read)) };
    let (good, bad) = (own.iter().filter(|o| o.check == Some(true)).count(), own.iter().filter(|o| o.check == Some(false)).count());
    words += &match (good, bad) {
        (0, 0) if !has_checksum(&f.protocol) => no_checksum(alike),
        (0, 0) => String::new(),
        (1, 0) => " Its checksum is right.".to_string(),
        (n, 0) => format!(" The checksum is right in {}.", in_all(n)),
        (0, 1) => " Its checksum is wrong.".to_string(),
        (0, n) => format!(" The checksum is wrong in {}.", in_all(n)),
        (g, b) => format!(" The checksum is right in {g} of {} presses, the others came in damaged.", g + b),
    };
    words
}

/// What the presses of the remote show when they are looked at together. `given`: what the user calls the button of each.
fn together(own: &[&Frame], given: &[Option<String>], code: Code) -> String {
    let mut buttons: Vec<String> = Vec::new();
    let hidden = is_hidden(own);
    for (f, given) in own.iter().zip(given) {
        let read = || f.signal.button.filter(|_| !hidden).map(|_| f.button_label());
        if let Some(name) = given.clone().or_else(read).filter(|n| !buttons.contains(n)) {
            buttons.push(name);
        }
    }
    let mut words = match &buttons[..] {
        [] => format!("{}.", presses(own.len())),
        [one] => format!("{} of {one}.", presses(own.len())),
        more => format!("{}, with {} different buttons.", presses(own.len()), more.len()),
    };
    // (A press that came in damaged can say anything.)
    let counters: Vec<u16> = own.iter().filter(|f| f.check != Some(false) && !hidden).filter_map(|f| f.signal.counter).collect();
    if let [first, .., last] = counters[..] {
        let steps: Vec<i16> = counters.windows(2).map(|w| w[1].wrapping_sub(w[0]) as i16).collect();
        let (most, least) = (steps.iter().max().copied().unwrap_or(0), steps.iter().min().copied().unwrap_or(0));
        words += &match (least, most) {
            (0, 0) if code == Code::Fixed => String::new(),
            (0, 0) => format!(" The counter is {first:04X} in {}.", if counters.len() == 2 { "both of them" } else { "all of them" }),
            (1, 1) => format!(" The counter goes up by one with each, from {first:04X} to {last:04X}."),
            (-1, -1) => format!(" The counter goes down by one with each, from {first:04X} to {last:04X}."),
            (0..=64, 1..=64) => format!(" The counter goes up from {first:04X} to {last:04X}."),
            (-64..=-1, -64..=0) => format!(" The counter goes down from {first:04X} to {last:04X}."),
            _ => " What KAT reads as the counter does not run on from press to press.".to_string(),
        };
    }
    words += match code {
        Code::Rolls => " The code rolls: each press sends another one, and a receiver takes each of them once.",
        Code::Fixed => " The code is fixed: a button sends the same every time.",
        Code::Unknown => "",
    };
    words
}

/// What can be done with it.
fn use_of(can: &Actions, code: Code) -> String {
    let again = match code {
        Code::Rolls => "A press can be sent again as it was recorded, but a receiver that heard it does not take it twice.",
        _ => "A press can be sent again as it was recorded.",
    };
    if can.encodes {
        return if can.rolls { "KAT can make its next code, for each of its buttons.".into() } else { "KAT can send its code again, and that of its other buttons.".into() };
    }
    if can.recoverable {
        return format!("KAT does not have this remote's key, and cannot make its next code without it. It can look for the key in several presses: Recover key, on Edit and send. {again}");
    }
    format!("KAT cannot make a new code for it. {again}")
}

/// Everything there is to say of press `press`. `can`: what its remote can be sent, once that is known. `given`: what the user
/// calls the button of a press.
pub fn of_press(rec: &Recording, press: usize, car: Option<&str>, can: Option<&Actions>, given: &dyn Fn(usize) -> Option<String>) -> Vec<Part> {
    let Some(f) = rec.press_frame(press) else { return Vec::new() };
    let own = own(rec, press);
    // One that was only heard being let go tells for itself.
    let own = if own.is_empty() { vec![(press, f)] } else { own };
    let given: Vec<Option<String>> = own.iter().map(|(i, _)| given(*i)).collect();
    let alike: Vec<Option<(usize, usize)>> = own.iter().map(|(i, _)| rec.copies_alike(*i)).collect();
    let own: Vec<&Frame> = own.into_iter().map(|(_, f)| f).collect();
    let code = code(&own);
    let mut out = vec![("What it is", what(f, &own, &alike, car))];
    if f.is_release() {
        out.push(("This one", "Many remotes send something by themselves when a button is let go. This is it, and not a press of its own.".into()));
    }
    out.push(("What the presses show", together(&own, &given, code)));
    out.extend(can.map(|can| ("What you can do with it", use_of(can, code))));
    out
}

/// What there is to say of a signal that no decoder reads; `alike`: how many there are of its kind; `found`: what Bits found in
/// them, once it has looked, and what says that it is a remote.
pub fn of_unread(study: Option<&Study>, alike: usize, found: Option<&(Vec<String>, Option<&str>)>) -> Vec<Part> {
    let what = match found.and_then(|f| f.1) {
        Some(why) => format!("None of KAT's decoders reads this signal, but {why}: it is a remote KAT does not know yet."),
        None => "None of KAT's decoders reads this signal. It can be a remote KAT does not know yet, one that came in too weak, or noise.".to_string(),
    };
    let mut out = vec![("What it is", what)];
    if let Some(s) = study {
        let m = &s.measured;
        let mut words = vec![crate::analysis::keying(&m.report.keying)];
        words.push(crate::analysis::coding(&m.coding).to_string());
        words.extend(m.bits.map(|b| format!("{b} bits")));
        words.extend(m.speed.map(|s| format!("{s:.0} bit/s")));
        words.retain(|w| w != "-" && w != "Not clear");
        let copies = s.part.copies.len();
        let mut told = if words.is_empty() { "Its pulses follow no pattern KAT-GUI finds.".to_string() } else { format!("{}.", words.join(", ")) };
        if copies > 1 {
            told += &format!(" It was sent {copies} times over.");
        }
        if let [first, ..] = &m.similar[..] {
            let names: Vec<&str> = std::iter::once(first).chain(&m.similar[1..]).take(3).map(|k| k.name).collect();
            told += &format!(" {} send{} pulses like these.", list(&names), if names.len() == 1 { "s" } else { "" });
        }
        out.push(("What it looks like", told));
    }
    let more = if alike > 1 { format!("There are {alike} of its kind here. ") } else { String::new() };
    match found.filter(|f| !f.0.is_empty()) {
        Some((found, why)) => {
            let mut said = list(&found.iter().map(String::as_str).collect::<Vec<_>>());
            if let Some(first) = said.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            out.push(("What Bits found", format!("{said}.")));
            let check = if *why == Some("a checksum holds in every press of it") { " Edit and send changes its fields, and keeps the checksum right." } else { " Edit and send changes its bits." };
            out.push(("What you can do with it", format!("{more}Bits shows each field from press to press, and gives it a name.{check} It can also be sent again as it was recorded.")));
        }
        None => out.push(("What you can do with it", format!("{more}Bits takes it apart: which bits stay, which count, and which belong to the button. Several presses of different buttons help it most. It can also be sent again as it was recorded."))),
    }
    out
}

pub fn show(ui: &mut Ui, p: &Palette, parts: &[Part]) {
    for (title, words) in parts {
        ui.add_space(6.0);
        ui.label(RichText::new(*title).font(bold(14.0)));
        ui.add(Label::new(RichText::new(words).color(p.text)).wrap());
    }
}

/// What a story depends on: the part it is of, by when that begins (µs), the car, whether what takes a while is known, how many
/// there are of its kind, and what Bits found.
pub type About = (u64, Option<String>, bool, usize, usize);

/// The story of what the screens are about now. It is written once, and not with every drawing: a remote can have thousands
/// of presses.
pub fn now(ui: &Ui, doc: &mut Doc, car: Option<&str>) -> Rc<Vec<Part>> {
    let ctx = ui.ctx();
    let Some(part) = doc.part(ctx) else { return Rc::default() };
    let kept = |doc: &Doc, about: &About| doc.told.as_ref().filter(|t| t.0 == *about).map(|t| t.1.clone());
    let (about, told) = match part.press {
        Some(press) => {
            let can = doc.can(ctx, press);
            let about = (part.start_us, car.map(str::to_string), can.is_some(), 0, 0);
            if let Some(told) = kept(doc, &about) {
                return told;
            }
            let given: std::collections::HashMap<usize, String> = match doc.parts(ctx).filter(|_| !doc.notes.buttons.is_empty()) {
                Some(parts) => parts.iter().filter_map(|p| Some((p.press?, doc.given(p)?.to_string()))).collect(),
                None => Default::default(),
            };
            (about, of_press(&doc.rec, press, car, can.as_ref(), &|i| given.get(&i).cloned()))
        }
        None => {
            let study = doc.subject(ctx).and_then(|s| doc.study(ctx, s)).flatten();
            let kind = doc.kinds(ctx).and_then(|k| k.iter().position(|of| doc.parts(ctx).is_some_and(|all| of.iter().any(|&i| all[i] == part))).map(|n| (n, k[n].len())));
            let alike = kind.map_or(1, |k| k.1);
            // What Bits found in its kind, once it has looked.
            let found = kind.and_then(|(n, _)| doc.bench_of(crate::bench::Topic::Kind(n))).map(crate::bench::Bench::found);
            let found_now = found.as_ref().map_or(0, |f| {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                f.hash(&mut h);
                h.finish() as usize | 1
            });
            let about = (part.start_us, None, study.is_some(), alike, found_now);
            if let Some(told) = kept(doc, &about) {
                return told;
            }
            (about, of_unread(study.as_deref(), alike, found.as_ref()))
        }
    };
    let told = Rc::new(told);
    doc.told = Some((about, told.clone()));
    told
}

#[cfg(test)]
mod tests {
    use super::*;
    use kat_core::capture::RfModulation;

    fn heard(buttons: &[u8]) -> Recording {
        Recording::of_pulses("gate", &crate::tests::gate_remote(buttons).1, 433_920_000, Some(RfModulation::AM))
    }

    fn told(rec: &Recording, press: usize) -> Vec<Part> {
        let f = rec.press_frame(press).unwrap();
        of_press(rec, press, None, Some(&crate::tx::actions(&f.protocol, &f.signal)), &|_| None)
    }

    #[test]
    fn words_in_a_row() {
        assert_eq!([list(&[]), list(&["a"]), list(&["a", "b"]), list(&["a", "b", "c"])], ["", "a", "a and b", "a, b and c"]);
    }

    /// A made-up gate remote: what it is, how its counter runs, and that its next code can be made.
    #[test]
    fn a_rolling_remote_in_words() {
        let rec = heard(&[1, 2, 1]);
        let (first, last) = (rec.press_frame(0).unwrap().signal.counter.unwrap(), rec.press_frame(2).unwrap().signal.counter.unwrap());
        let all = told(&rec, 1);
        assert_eq!(all.iter().map(|p| p.0).collect::<Vec<_>>(), ["What it is", "What the presses show", "What you can do with it"]);
        assert_eq!(all[0].1, "A remote for a gate, a garage or something at home. Its protocol is KeeLoq (DoorHan). KAT reads the remote's number, the button and the counter. The checksum is right in all 3 presses.");
        assert_eq!(all[1].1, format!("3 presses, with 2 different buttons. The counter goes up by one with each, from {first:04X} to {last:04X}. The code rolls: each press sends another one, and a receiver takes each of them once."));
        assert_eq!(all[2].1, "KAT can make its next code, for each of its buttons.");
    }

    /// What the user calls the buttons is what is told.
    #[test]
    fn buttons_by_the_names_they_were_given() {
        let rec = heard(&[1, 2, 1]);
        let names = |i: usize| (i != 1).then(|| "The left one".to_string());
        let words = |i: usize| of_press(&rec, i, None, None, &names)[1].1.clone();
        assert!(words(0).starts_with("3 presses, with 2 different buttons."), "{}", words(0));
        let all = of_press(&rec, 0, None, None, &|_| Some("The left one".into()));
        assert!(all[1].1.starts_with("3 presses of The left one."), "{}", all[1].1);
    }

    /// The counter of one press that came in twice, one that runs with gaps, and one that does not run on.
    #[test]
    fn a_counter_that_does_not_go_up_by_one() {
        let of = |counters: &[u16]| {
            let mut rec = heard(&vec![1; counters.len()]);
            for (i, c) in counters.iter().enumerate() {
                let n = rec.press_copy(i).unwrap();
                rec.frames[n].signal.counter = Some(*c);
            }
            told(&rec, 0)[1].1.clone()
        };
        assert!(of(&[5, 5]).contains("The counter is 0005 in both of them."), "{}", of(&[5, 5]));
        assert!(of(&[5, 6, 9]).contains("The counter goes up from 0005 to 0009."));
        assert!(of(&[9, 8, 7]).contains("goes down by one with each, from 0009 to 0007."));
        assert!(of(&[0xFFFF, 0]).contains("goes up by one with each, from FFFF to 0000."));
        assert!(of(&[5, 900, 6]).contains("does not run on from press to press"));
    }

    /// Whose checksum is wrong; and a Jaguar's, whose button and counter KAT cannot read without its key.
    #[test]
    fn what_is_not_read_is_not_told() {
        let mut rec = heard(&[1, 2]);
        rec.frames.iter_mut().for_each(|f| f.check = Some(false));
        assert!(told(&rec, 0)[0].1.ends_with("The checksum is wrong in both presses."), "{}", told(&rec, 0)[0].1);
        for f in &mut rec.frames {
            (f.protocol, f.check) = ("Ford V1 (JLR)".into(), Some(true));
            (f.signal.serial, f.signal.button, f.signal.counter, f.signal.encoder_capable) = (Some(0x1234), Some(0), Some(0), false);
        }
        let all = told(&rec, 0);
        assert_eq!(all[0].1, "A car key. Its protocol is Ford V1 (JLR). KAT reads the remote's number. The button and the counter are encrypted, and take this remote's key. The checksum is right in both presses.");
        assert!(all[1].1.starts_with("2 presses. The code rolls") && all[2].1.contains("Recover key, on Edit and send"), "{all:?}");
    }

    /// Over the whole library: every press gets words, and none that say nothing. Prints each sentence once with where it was
    /// found first, to be read: `cargo test the_library_in_words -- --ignored --nocapture`.
    #[test]
    #[ignore = "walks the whole IMPORTS library"]
    fn the_library_in_words() {
        let mut files = Vec::new();
        let mut dirs = vec![std::path::PathBuf::from("../../IMPORTS")];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let path = e.path();
                if path.is_dir() { dirs.push(path) } else if path.extension().is_some_and(|x| x == "sub") { files.push(path) }
            }
        }
        files.sort_by_key(|f| std::cmp::Reverse(f.metadata().map_or(0, |m| m.len())));
        let (next, all) = (std::sync::atomic::AtomicUsize::new(0), std::sync::Mutex::new(std::collections::BTreeMap::new()));
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| while let Some(path) = files.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let Ok(rec) = kat_core::recording::open(path) else { continue };
                    let mut seen = std::collections::HashSet::new();
                    for i in 0..rec.presses.len() {
                        let f = rec.press_frame(i).unwrap();
                        if !seen.insert((f.protocol.clone(), f.signal.serial, f.is_release())) {
                            continue;
                        }
                        for (title, words) in told(&rec, i) {
                            assert!(words.len() > 10 && !words.contains("  ") && words.ends_with('.'), "{}: {words:?}", path.display());
                            all.lock().unwrap().entry(format!("{title}: {words}")).or_insert_with(|| path.file_name().unwrap().to_string_lossy().into_owned());
                        }
                    }
                });
            }
        });
        for (words, file) in all.into_inner().unwrap() {
            println!("{words}  [{file}]");
        }
    }
}
