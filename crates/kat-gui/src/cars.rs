//! The Cars screen: what the keys of a car send on, year by year, whether KAT reads them, and a button that sets the radio for
//! them.

use crate::library::Library;
use crate::protocols::{self, frequencies, remote_row, section, weakness, weaknesses};
use crate::theme::{self, body, bold, mono_bold, primary, Palette};
use eframe::egui::{self, Align2, CentralPanel, Label, Margin, Panel, RichText, ScrollArea, Sense, TextEdit, Ui, WidgetInfo};
use kat_core::protocols::catalogue::{catalogue, Entry};
use kat_radio::rx::{heard_range, tuning_offset};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

const ROW: f32 = 34.0;
/// What most keys send on in North America, where nothing is known of a car's.
const MOSTLY: [u32; 2] = [315_000_000, 433_920_000];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Reads {
    Yes,
    Likely,
    No,
}

/// A key, as it was approved in the US.
#[derive(Debug, Deserialize)]
struct Key {
    id: String,
    hz: Vec<u32>,
    keying: String,
    reads: Reads,
    protocols: Vec<String>,
    from: u16,
    to: u16,
    /// The makes it is listed for, and their models.
    cars: BTreeMap<String, Vec<String>>,
}

/// `assets/cars.json`, which `scripts/cars.py` makes.
#[derive(Debug, Default, Deserialize)]
struct Data {
    keys: Vec<Key>,
    /// Every make, and what its keys send on outside North America.
    elsewhere: BTreeMap<String, Vec<u32>>,
    /// Makes that have the same remotes.
    groups: Vec<Vec<String>>,
}

fn data() -> &'static Data {
    static ALL: OnceLock<Data> = OnceLock::new();
    ALL.get_or_init(|| serde_json::from_str(include_str!("../assets/cars.json")).unwrap_or_default())
}

/// A model, or all of a make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Car {
    make: String,
    model: Option<String>,
}

impl Car {
    fn name(&self) -> String {
        match &self.model {
            Some(m) => format!("{} {m}", self.make),
            None => self.make.clone(),
        }
    }

    fn keys(&self) -> Vec<&'static Key> {
        let has = |k: &&Key| k.cars.get(&self.make).is_some_and(|all| self.model.as_ref().is_none_or(|m| all.contains(m)));
        data().keys.iter().filter(has).collect()
    }
}

/// In the order of the alphabet, whatever is written large.
fn sorted<'a>(names: impl Iterator<Item = &'a String>) -> Vec<&'a str> {
    let all: BTreeSet<(String, &str)> = names.map(|n| (n.to_lowercase(), n.as_str())).collect();
    all.into_iter().map(|(_, n)| n).collect()
}

fn models(make: &str) -> Vec<&'static str> {
    sorted(data().keys.iter().filter_map(|k| k.cars.get(make)).flatten())
}

/// KAT's decoders for the remotes of a make and of those it shares them with.
fn decoders<'a>(all: &'a [Entry], make: &str) -> Vec<&'a Entry> {
    let own = [make.to_string()];
    let group = data().groups.iter().find(|g| g.iter().any(|m| m == make)).map_or(&own[..], |g| &g[..]);
    all.iter().filter(|e| e.is_car() && e.info.make.split('/').any(|m| group.iter().any(|g| g == m.trim()))).collect()
}

/// What the screen shows.
#[derive(Default)]
pub struct Garage {
    find: String,
    chosen: Option<Car>,
    /// KAT's decoders, once they were asked for.
    all: Vec<Entry>,
}

/// What a button of the screen leads to.
#[derive(Debug, Clone, PartialEq)]
pub enum Go {
    /// Set the radio to these for the keys of a car, and listen. `of`: the car in words; `car`: its year, make and model.
    Listen { hz: Vec<u32>, of: String, car: String },
    Protocol(String),
    /// This remote, by its key.
    Remote(String),
    /// Read this page of KAT's.
    Read(&'static str),
}

/// Only what is told apart: "CX-5" is found by "cx5".
fn squeezed(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

impl Garage {
    /// What is typed: the words, and a year among them.
    fn typed(&self) -> (Vec<String>, Option<u16>) {
        let (mut words, mut year) = (Vec::new(), None);
        for w in self.find.split_whitespace() {
            match w.parse::<u16>().ok().filter(|y| (1980..2100).contains(y)) {
                Some(y) => year = Some(y),
                None => words.push(squeezed(w)),
            }
        }
        (words.into_iter().filter(|w| !w.is_empty()).collect(), year)
    }

    /// The cars on the list: every make, with the models of the one that is chosen; or those that fit what is typed.
    fn rows(&self) -> Vec<Car> {
        let (words, _) = self.typed();
        let fits = |name: String| words.iter().all(|w| squeezed(&name).contains(w));
        let mut out = Vec::new();
        for make in sorted(data().elsewhere.keys()) {
            let open = words.is_empty() && self.chosen.as_ref().is_some_and(|c| c.make == make);
            if fits(make.to_string()) {
                out.push(Car { make: make.to_string(), model: None });
            }
            if open || !words.is_empty() {
                let all = models(make).into_iter().filter(|m| fits(format!("{make} {m}")));
                out.extend(all.map(|m| Car { make: make.to_string(), model: Some(m.to_string()) }));
            }
        }
        out
    }
}

/// What a radio is tuned to, to hear all of `hz`: once for those that lie within what it hears at the same time. It hears more
/// below its frequency than above it, and nothing where its own oscillator is, a little below it.
pub fn tunings(hz: &[u32]) -> Vec<u32> {
    const RATE: u32 = 2_000_000;
    const EDGE: f64 = 60e3;
    static HEARD: OnceLock<(f64, f64)> = OnceLock::new();
    let (low, high) = *HEARD.get_or_init(|| heard_range(RATE));
    let (low, high) = (low + EDGE, high - EDGE);
    let mut all: Vec<f64> = hz.iter().map(|f| f64::from(*f)).collect();
    all.sort_by(f64::total_cmp);
    all.dedup();
    let mut out = Vec::new();
    while let Some(&first) = all.first() {
        let many = all.iter().take_while(|f| **f - first <= high - low).count();
        let near: Vec<f64> = all.drain(..many).collect();
        let last = near[many - 1];
        if many == 1 {
            out.push(first as u32);
            continue;
        }
        // In steps of 10 kHz: as far from the oscillator as can be, then as near the middle, then the lower one.
        let middle = (first + last) / 2.0;
        let clear = |at: f64| near.iter().map(|f| (f - (at - tuning_offset(RATE))).abs().min(tuning_offset(RATE))).fold(f64::MAX, f64::min);
        let steps = ((last - high) / 1e4).ceil() as i64..=((first - low) / 1e4).floor() as i64;
        let best = steps.map(|n| n as f64 * 1e4).max_by(|a, b| clear(*a).total_cmp(&clear(*b)).then((b - middle).abs().total_cmp(&(a - middle).abs())).then(b.total_cmp(a)));
        out.push(best.unwrap_or(middle) as u32);
    }
    out
}

/// `why_not`: the radio cannot be set now.
pub fn show(ui: &mut Ui, garage: &mut Garage, library: &Library, p: &Palette, why_not: Option<&str>) -> Option<Go> {
    if garage.all.is_empty() {
        garage.all = catalogue();
    }
    Panel::left("cars-list").exact_size(270.0).resizable(false).frame(egui::Frame::new().fill(p.mantle).inner_margin(Margin::symmetric(12, 14))).show(ui, |ui| list(ui, garage, p));
    let mut go = None;
    CentralPanel::default().frame(egui::Frame::new().fill(p.base).inner_margin(Margin { left: 24, right: 8, top: 16, bottom: 8 })).show(ui, |ui| {
        let name = garage.chosen.as_ref().map(Car::name);
        ScrollArea::vertical().id_salt(("car", name)).auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 16.0).min(980.0));
            match &garage.chosen {
                Some(car) => page(ui, car, garage.typed().1, &garage.all, library, p, why_not, &mut go),
                None => welcome(ui, p),
            }
        });
    });
    go
}

fn quiet(ui: &mut Ui, p: &Palette, text: impl Into<String>) {
    ui.add(Label::new(RichText::new(text).color(p.subtext)).wrap());
}

fn list(ui: &mut Ui, garage: &mut Garage, p: &Palette) {
    ui.spacing_mut().item_spacing.y = 8.0;
    let find = TextEdit::singleline(&mut garage.find).hint_text(RichText::new("2016 Ford Escape").color(p.subtext)).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 6));
    let find = ui.add(find);
    find.widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, "Find a car"));
    let rows = garage.rows();
    if find.changed() && !garage.typed().0.is_empty() {
        garage.chosen = meant(&rows).cloned().or(garage.chosen.take());
    }
    if rows.is_empty() {
        quiet(ui, p, "KAT has no car of that name. Try its make alone.");
    }
    ui.spacing_mut().item_spacing.y = 2.0;
    let makes: BTreeSet<&String> = rows.iter().filter(|c| c.model.is_none()).map(|c| &c.make).collect();
    let mut picked = None;
    ScrollArea::vertical().id_salt("cars").auto_shrink([false, false]).show_rows(ui, ROW, rows.len(), |ui, range| {
        for car in &rows[range] {
            let on = garage.chosen.as_ref() == Some(car);
            let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), Sense::click());
            response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, car.name()));
            let painter = ui.painter_at(rect);
            if on || response.hovered() {
                painter.rect_filled(rect, 9.0, if on { p.surface0 } else { theme::mix(p.surface0, p.mantle, 0.5) });
            }
            let left = rect.left_center() + egui::vec2(10.0, 0.0);
            match &car.model {
                None => painter.text(left, Align2::LEFT_CENTER, &car.make, bold(14.0), p.text),
                // Below its make; or with it, where that is not on the list.
                Some(m) if makes.contains(&car.make) => painter.text(left + egui::vec2(14.0, 0.0), Align2::LEFT_CENTER, m, body(14.0), p.text),
                Some(_) => painter.text(left, Align2::LEFT_CENTER, car.name(), body(14.0), p.text),
            };
            if response.clicked() {
                picked = Some(car.clone());
            }
        }
    });
    if picked.is_some() {
        garage.chosen = picked;
    }
}

/// The one that was meant by what is typed: a make, or the model with the shortest name. ("Highlander" fits the Grand
/// Highlander too.)
fn meant(rows: &[Car]) -> Option<&Car> {
    rows.iter().min_by_key(|c| c.model.as_ref().map_or(0, |m| m.len()))
}

fn welcome(ui: &mut Ui, p: &Palette) {
    ui.label(RichText::new("Which car?").font(bold(28.0)));
    quiet(ui, p, "Choose its make, or type its year and name. You see what its keys send on and whether KAT reads them, and a button sets the radio for them.");
}

/// A line of the page: something that is sent, and the button that listens for it.
fn sent_on(ui: &mut Ui, p: &Palette, title: &str, hz: &[u32], first: bool, why_not: Option<&str>, more: impl FnOnce(&mut Ui)) -> bool {
    let mut listen = false;
    egui::Frame::new().fill(p.mantle).corner_radius(10.0).inner_margin(Margin::symmetric(14, 11)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 5.0;
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = ui.add_enabled_ui(why_not.is_none(), |ui| if first { primary(ui, p, "Listen") } else { ui.button("Listen") }).inner;
                let how = match &tunings(hz)[..] {
                    [one] if hz.len() > 1 => format!("On {}, where the radio hears all of them", frequencies(&[*one])),
                    [one] => format!("On {}", frequencies(&[*one])),
                    more => format!("On {}, in turn", frequencies(more)),
                };
                listen = button.on_hover_text(how).on_disabled_hover_text(why_not.unwrap_or_default()).clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    ui.label(RichText::new(title).font(bold(15.0)));
                    ui.add(Label::new(RichText::new(frequencies(hz)).font(mono_bold(14.0))).truncate());
                });
            });
        });
        more(ui);
    });
    listen
}

/// The names of models, so many that they fill about a line.
fn some(all: &[String]) -> String {
    const MOST: usize = 6;
    if all.len() <= MOST { all.join(", ") } else { format!("{} and {} more", all[..MOST - 1].join(", "), all.len() - MOST + 1) }
}

#[allow(clippy::too_many_arguments)]
fn page(ui: &mut Ui, car: &Car, year: Option<u16>, all: &[Entry], library: &Library, p: &Palette, why_not: Option<&str>, go: &mut Option<Go>) {
    ui.spacing_mut().item_spacing.y = 8.0;
    ui.label(RichText::new(car.name()).font(bold(28.0)));
    let mut keys = car.keys();
    let known = !keys.is_empty();
    if let Some(y) = year {
        keys.retain(|k| (k.from..=k.to).contains(&y));
    }
    let when = year.map_or(String::new(), |y| format!(" of {y}"));
    let plain = year.map_or_else(|| car.name(), |y| format!("{y} {}", car.name()));

    section(ui, "Sold in North America");
    if keys.is_empty() {
        let what = match known {
            true => format!("KAT has no key of a {}{when} on its list. Without the year you see those of other years.", car.name()),
            false => format!("KAT has no key of a {} on its list yet.", car.name()),
        };
        quiet(ui, p, format!("{what} Most keys there send on 315 MHz, others on 433.92."));
        if sent_on(ui, p, "Most keys", &MOSTLY, true, why_not, |_| {}) {
            *go = Some(Go::Listen { hz: MOSTLY.to_vec(), of: format!("a {}{when}", car.name()), car: plain.clone() });
        }
    }
    for (n, k) in keys.iter().enumerate() {
        let years = if k.from == k.to { k.from.to_string() } else { format!("{} to {}", k.from, k.to) };
        let listen = sent_on(ui, p, &years, &k.hz, n == 0, why_not, |ui| {
            ui.horizontal_wrapped(|ui| {
                let (words, color, why) = match k.reads {
                    Reads::Yes => ("KAT reads it", p.green, "Recordings of such keys are read"),
                    Reads::Likely => ("KAT should read it", p.yellow, "What the maker filed fits one of KAT's decoders. No recording of such a key has shown it yet"),
                    Reads::No => ("KAT does not read it yet", p.surface2, "None of KAT's decoders is known to fit it"),
                };
                let mark = egui::Frame::new().fill(p.tint(color, 0.24)).corner_radius(6.0).inner_margin(Margin::symmetric(9, 4)).show(ui, |ui| ui.label(RichText::new(words).font(bold(13.0))));
                mark.response.on_hover_text(why);
                for name in &k.protocols {
                    if protocols::link(ui, p, name) {
                        *go = Some(Go::Protocol(name.clone()));
                    }
                }
            });
            let how = match &k.keying[..] {
                "AM" => "On-off keying (AM). ",
                "FM" => "2-FSK (FM). ",
                _ => "",
            };
            let of = k.cars.get(&car.make).map_or(&[][..], |m| &m[..]);
            let cars = if car.model.is_none() && !of.is_empty() { format!(" {}.", some(of)) } else { String::new() };
            let line = ui.add(Label::new(RichText::new(format!("{how}FCC ID {}.{cars}", k.id)).color(p.subtext)).wrap());
            let every: Vec<String> = k.cars.iter().map(|(make, models)| format!("{make} {}", models.join(", "))).collect();
            line.on_hover_text(format!("The FCC ID is printed on the key.\n{}", every.join("\n")));
        });
        if listen {
            *go = Some(Go::Listen { hz: k.hz.clone(), of: format!("a {} of {years}", car.name()), car: plain.clone() });
        }
    }
    if keys.iter().any(|k| k.reads == Reads::No) {
        ui.horizontal_wrapped(|ui| {
            quiet(ui, p, "Of a key that KAT does not read you still see the waveform and the bits. A good recording of one is what a decoder begins with.");
            if ui.button("How to record it").clicked() {
                *go = Some(Go::Read("recording"));
            }
        });
    }

    section(ui, "Sold elsewhere");
    let there = data().elsewhere.get(&car.make).map_or(&MOSTLY[1..], |f| &f[..]);
    let listen = sent_on(ui, p, "Most countries", there, keys.is_empty() && known, why_not, |ui| {
        let some = if there.len() > 1 { "Most send on 433.92 MHz, some on the others. " } else { "" };
        quiet(ui, p, format!("{some}In Japan it is around 315 MHz."));
    });
    if listen {
        *go = Some(Go::Listen { hz: there.to_vec(), of: format!("a {}{when}", car.name()), car: plain.clone() });
    }

    let own = decoders(all, &car.make);
    if !own.is_empty() {
        section(ui, "What KAT reads of this make");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            for e in own {
                if ui.button(e.info.name).on_hover_text(format!("{}. What KAT knows of this protocol", e.info.make)).clicked() {
                    *go = Some(Go::Protocol(e.info.name.to_string()));
                }
            }
        });
    }

    let mine: Vec<_> = library.remotes.iter().filter(|r| squeezed(&r.car.make) == squeezed(&car.make) && car.model.as_ref().is_none_or(|m| squeezed(&r.car.model) == squeezed(m))).collect();
    if !mine.is_empty() {
        section(ui, "Remotes of it you have");
        for r in mine {
            if remote_row(ui, r, p) {
                *go = Some(Go::Remote(r.key()));
            }
        }
    }

    let mut weak = weaknesses(&car.make);
    if let Some(m) = &car.model {
        weak.retain(|(v, _)| v.models.iter().any(|o| squeezed(o) == squeezed(m)));
    }
    if !weak.is_empty() {
        section(ui, if car.model.is_some() { "Weaknesses published of this car" } else { "Weaknesses published of cars of this make" });
        for (v, cars) in &weak {
            weakness(ui, p, v, cars);
        }
    }
    ui.add_space(10.0);
    quiet(ui, p, "From the approvals of the US FCC and parts catalogues, as KAT's website has them. Years and models can be off by a little: when nothing is heard, try the other frequencies.");
    ui.add_space(16.0);
}

/// The car a recording's name says it is of, as the library names its files: year, make and model first
/// (`2016_ford_escape_rs2_l2_u2_t2_p2.sub`, `2016_subaru_brz_key1_l3.sub`). The make is one KAT knows of; the model one of its
/// models, where the name has one. None where the name names no make after its year.
pub fn of_file(name: &str) -> Option<(Option<u16>, String, String)> {
    let stem = std::path::Path::new(name).file_stem()?.to_str()?;
    let words: Vec<&str> = stem.split(['_', ' ', '-']).filter(|w| !w.is_empty()).collect();
    let year = |w: &&str| w.parse::<u16>().ok().filter(|y| (1980..2100).contains(y));
    // A year first, and a second one where it is a span of years (2016_2025).
    let first = words.first().and_then(year);
    let rest = &words[usize::from(first.is_some())..];
    let rest = &rest[usize::from(first.is_some() && rest.first().and_then(year).is_some())..];
    // What the library writes otherwise.
    const ALSO: [(&str, &str); 5] = [("vw", "Volkswagen"), ("mercedes", "Mercedes-Benz"), ("benz", "Mercedes-Benz"), ("chevy", "Chevrolet"), ("alfa", "Alfa Romeo")];
    let make_of = |n: usize| {
        let joined = squeezed(&rest[..n].join(""));
        let own = data().elsewhere.keys().find(|m| squeezed(m) == joined).cloned();
        own.or_else(|| ALSO.iter().find(|(word, _)| n == 1 && *word == joined).map(|(_, m)| m.to_string()).filter(|m| data().elsewhere.contains_key(m)))
    };
    let (make, used) = (1..=rest.len().min(3)).rev().find_map(|n| make_of(n).map(|m| (m, n)))?;
    let rest = &rest[used..];
    let models = models(&make);
    let model = (1..=rest.len().min(3)).rev().find_map(|n| {
        let joined = squeezed(&rest[..n].join(""));
        models.iter().find(|m| squeezed(m) == joined).map(|m| m.to_string())
    });
    // A model of which KAT knows no key: in a name that begins with the year, the word behind the make, as it is written. (Not
    // what says what was pressed, or which key it is.)
    let written = || {
        let w = rest.first().filter(|w| first.is_some() && w.len() > 1 && !crate::naming::is_button(w))?;
        let key = w.strip_prefix("key").is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()));
        (!key && w.chars().all(char::is_alphanumeric) && !w.chars().all(|c| c.is_ascii_digit())).then(|| {
            let mut c = w.chars();
            c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
        })
    };
    Some((first, make, model.or_else(written).unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The year, make and model at the start of a recording's name.
    #[test]
    fn the_car_in_a_files_name() {
        let car = |name: &str| of_file(name).map(|(y, make, model)| format!("{} {make} {model}", y.map_or(String::new(), |y| y.to_string())).trim().to_string());
        for (name, says) in [
            ("2016_ford_escape_rs2_l2_u2_t2_p2.sub", Some("2016 Ford Escape")),
            ("2016_subaru_brz_key1_l3_u3_t3.sub", Some("2016 Subaru BRZ")),
            ("2017_ford_c_max_l10_u4.sub", Some("2017 Ford C-Max")),
            ("2019_honda_civic_ex_lock_x3_unlock_x2.sub", Some("2019 Honda Civic")),
            ("2017_jaguar_xj_key1_lock.sub", Some("2017 Jaguar XJ")),
            ("2008_vauxhall_zafira_sri_unlock.sub", Some("2008 Vauxhall Zafira")),
            ("2026_vw_amarok_lock.sub", Some("2026 Volkswagen Amarok")),
            ("2013_mercedes_vito_unlock_01.sub", Some("2013 Mercedes-Benz Vito")),
            ("2015_fiat_lock.sub", Some("2015 Fiat")),
            ("2015_fiat_key2_lock.sub", Some("2015 Fiat")),
            ("2016_2025_land_rover_defender_lock.sub", Some("2016 Land Rover Defender")),
            ("fiat_type_0_n2.sub", Some("Fiat")),
            ("came_raw.sub", None),
            ("kat_433670000Hz_2000000sps_rx433920000Hz_20261224-213000.cs8", None),
        ] {
            assert_eq!(car(name).as_deref(), says, "{name}");
        }
    }
    use kat_core::protocols::protocol_info;

    fn car(make: &str, model: &str) -> Car {
        Car { make: make.into(), model: (!model.is_empty()).then(|| model.into()) }
    }

    /// The data is there and whole: keys have frequencies and years, every make is on the list, and every protocol is one of KAT's.
    #[test]
    fn the_data_is_whole() {
        let d = data();
        assert!(d.keys.len() > 90 && d.elsewhere.len() > 50 && d.groups.len() > 15);
        for k in &d.keys {
            assert!(!k.hz.is_empty() && k.from <= k.to && k.from > 1990 && !k.cars.is_empty(), "{k:?}");
            assert!(k.hz.iter().all(|hz| (300_000_000..930_000_000).contains(hz)), "{k:?}");
            assert!(k.cars.keys().all(|m| d.elsewhere.contains_key(m)), "{k:?}");
            assert!(k.protocols.iter().all(|n| protocol_info(n).is_some()), "{k:?}");
            assert_eq!(k.reads == Reads::No, k.protocols.is_empty(), "{k:?}");
        }
        let all = catalogue();
        for make in ["Ford", "Lincoln", "Volkswagen", "Seat", "Vauxhall", "Citroen", "Mercedes-Benz", "Lexus", "Ram"] {
            assert!(!decoders(&all, make).is_empty(), "{make}");
        }
        assert!(crate::pages::has("recording"));
        assert!(decoders(&all, "Hummer").iter().all(|e| !e.info.make.contains("Ford")));
    }

    #[test]
    fn cars_are_found_as_they_are_typed() {
        let mut g = Garage::default();
        let every = g.rows();
        assert!(every.len() > 50 && every.iter().all(|c| c.model.is_none()));
        g.chosen = Some(car("Mazda", ""));
        assert!(g.rows().contains(&car("Mazda", "CX-5")) && !g.rows().contains(&car("Ford", "Escape")));
        for (typed, finds, year) in [("2016 ford escape", car("Ford", "Escape"), Some(2016)), ("cx5", car("Mazda", "CX-5"), None), ("f150", car("Ford", "F-150"), None), ("Civic 2019", car("Honda", "Civic"), Some(2019)), ("toyota highlander", car("Toyota", "Highlander"), None), ("volkswagen", car("Volkswagen", ""), None)] {
            g.find = typed.into();
            assert_eq!((meant(&g.rows()), g.typed().1), (Some(&finds), year), "{typed}");
        }
        g.find = "flying carpet".into();
        assert!(g.rows().is_empty());
    }

    /// One frequency for those that are heard together, and none where the radio's own oscillator is.
    #[test]
    fn a_radio_is_tuned_to_hear_all_of_them() {
        let mhz = |all: &[f64]| tunings(&all.iter().map(|f| (f * 1e6).round() as u32).collect::<Vec<_>>());
        assert_eq!(mhz(&[315.0]), [315_000_000]);
        assert_eq!(mhz(&[433.92, 315.0]), [315_000_000, 433_920_000]);
        assert_eq!(mhz(&[312.10, 314.35]), [312_100_000, 314_350_000], "too far apart");
        assert_eq!(mhz(&[433.92, 434.42, 868.35]), [433_920_000, 868_350_000]);
        let (low, high) = heard_range(2_000_000);
        for all in [&[433.66, 434.18][..], &[313.55, 314.15], &[314.682, 315.0, 315.318], &[433.59, 433.92, 434.25], &[902.16, 903.575], &[313.8, 314.0]] {
            let to = mhz(all);
            assert_eq!(to.len(), 1, "{all:?} {to:?}");
            for f in all {
                let from = f * 1e6 - f64::from(to[0]);
                assert!(from > low + 5e4 && from < high - 5e4 && (from + 250e3).abs() > 140e3, "{f} on {to:?}");
            }
        }
        // Every key on the list can be listened for.
        assert!(data().keys.iter().all(|k| (1..=2).contains(&tunings(&k.hz).len())));
    }
}
