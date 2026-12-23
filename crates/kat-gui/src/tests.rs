//! The interface, run without a window.

use crate::app::{App, Screen, Start};
use crate::radio::{How, State};
use crate::receiver::{Sight, CLOSE_US};
use crate::session::measure;
use eframe::egui;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kat_core::capture::{Capture, OnAir, RfModulation, StoredLevelDuration};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const ESCAPE: &str = "ford/2016_ford_escape_rs2_l2_u2_t2_p2.sub";

/// A recording of KAT's library, where it is linked (docs/development.md).
fn library(file: &str) -> Option<PathBuf> {
    let path = Path::new("../../IMPORTS").join(file);
    if !path.exists() {
        eprintln!("Skip: {} not found", path.display());
    }
    path.exists().then_some(path)
}

/// A recording made here: `presses` CAME-like frames, one a second.
fn made(dir: &Path, presses: u32) -> PathBuf {
    let mut raw: Vec<i64> = Vec::new();
    for n in 0..presses {
        for _ in 0..4 {
            raw.push(320);
            for i in (0..12).rev() {
                let one = ((0x5A0 + n) >> i) & 1 == 1;
                raw.extend(if one { [-640, 320] } else { [-320, 640] });
            }
            raw.push(-11_520);
        }
        raw.push(-900_000);
    }
    let words: Vec<String> = raw.iter().map(i64::to_string).collect();
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("made.sub");
    std::fs::write(&path, format!("Filetype: Flipper SubGhz RAW File\nVersion: 1\nFrequency: 433920000\nPreset: FuriHalSubGhzPresetOok650Async\nProtocol: RAW\nRAW_Data: {}\n", words.join(" "))).unwrap();
    path
}

/// No radio is looked for in a test: one that is plugged in stays untouched.
fn no_radio() -> kat_radio::devices::Discovery {
    kat_radio::devices::Discovery { radios: Vec::new(), problems: vec!["HackRF: not found".into()] }
}

fn start(files: Vec<PathBuf>, dir: Option<PathBuf>) -> Harness<'static, App> {
    start_with(Start { files, recordings: dir.as_ref().map(|d| d.join("recordings")), dir, radio: How { discover: no_radio, ..How::default() } })
}

fn start_with(start: Start) -> Harness<'static, App> {
    let mut h = Harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_eframe(move |cc| App::new(&cc.egui_ctx, start));
    settle(&mut h);
    h
}

/// Run until every file has been read.
fn settle(h: &mut Harness<'static, App>) {
    let since = Instant::now();
    h.step();
    while h.state().loading() {
        assert!(since.elapsed() < Duration::from_secs(60), "still reading");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(4);
}

fn click(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("kat-gui-{name}-{}", std::process::id()))
}

#[test]
fn a_recording_opens_and_the_view_follows_the_buttons() {
    let dir = temp("open");
    let mut h = start(vec![made(&dir, 3)], None);
    std::fs::remove_dir_all(&dir).unwrap();
    let doc = |h: &Harness<'static, App>| (h.state().docs[0].view, h.state().docs[0].press());
    assert_eq!(h.state().docs[0].rec.presses.len(), 3);
    let (burst, press) = doc(&h);
    assert!(press == Some(0) && burst.width < 60_000.0, "it opens on the first burst: {burst:?}");
    click(&mut h, "Zoom in");
    assert!((doc(&h).0.width - burst.width / 2.0).abs() < 1.0);
    click(&mut h, "Everything");
    assert_eq!(doc(&h).0.width, h.state().docs[0].total());
    click(&mut h, "One press");
    assert!(doc(&h).0.width > burst.width && doc(&h).0.width < 200_000.0);
    h.key_press(egui::Key::ArrowRight);
    h.run_steps(3);
    let next = doc(&h).1;
    assert_eq!(next, Some(2), "the view was in the middle press");
    click(&mut h, "Compare with next press");
    assert!(h.state().docs[0].compare);
    click(&mut h, "Bytes");
    assert!(!h.state().docs[0].lanes.bytes);
}

#[test]
fn the_session_measures_a_range_and_keeps_notes() {
    let dir = temp("session");
    let file = made(&dir, 5);
    let data = dir.join("data");
    let mut h = start(vec![file.clone()], Some(data.clone()));
    click(&mut h, "Session");
    assert_eq!(h.state().screen, Screen::Session);
    let rec = h.state().docs[0].rec.clone();
    let all = measure(&rec, 0.0, rec.length_us() as f64);
    assert_eq!((all.presses, all.read, all.missed), (5, 20, 0));
    let some = measure(&rec, rec.presses[1].start_us as f64, rec.presses[3].end_us as f64);
    assert_eq!((some.presses, some.read), (3, 12));
    let step = (rec.presses[2].start_us - rec.presses[1].start_us) as f64;
    assert!((some.every.unwrap() - step).abs() < 1.0);
    assert_eq!(measure(&rec, 0.0, 10.0), Default::default());

    click(&mut h, "Add note here");
    h.get_by_label("Note").focus();
    h.run_steps(2);
    h.get_by_label("Note").type_text("Second try");
    h.run_steps(3);
    assert_eq!(h.state().docs[0].notes.marks[0].text, "Second try");
    // Closing the recording writes the notes; opening it again under another name finds them.
    click(&mut h, "Close made.sub");
    assert!(h.state().docs.is_empty());
    let moved = dir.join("renamed.sub");
    std::fs::rename(&file, &moved).unwrap();
    h.state_mut().open(&[moved]);
    settle(&mut h);
    assert_eq!(h.state().docs[0].notes.marks[0].text, "Second try");
    // The colours are remembered too.
    click(&mut h, "Latte");
    drop(h);
    let mut h = start(vec![], Some(data));
    assert!(h.query_by_label("Mocha").is_some());
    click(&mut h, "Capture");
    assert!(h.query_by_label("Choose a file").is_some());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// An IQ file that does not say its rate: a warning, and the user's settings put it right for good.
#[test]
fn an_iq_file_takes_the_rate_the_user_gives() {
    let dir = temp("rate");
    std::fs::create_dir_all(&dir).unwrap();
    let (file, data) = (dir.join("plain.cs8"), dir.join("data"));
    std::fs::write(&file, vec![1u8; 2_000_000]).unwrap();
    let mut h = start(vec![file.clone()], Some(data.clone()));
    assert!(h.query_by_label_contains("The file does not say its frequency or sample rate").is_some());
    click(&mut h, "Session");
    let doc = &mut h.state_mut().docs[0];
    assert_eq!(doc.total(), 500_000.0);
    doc.notes.marks.push(crate::notes::Mark { at_us: 100_000, text: "here".into() });
    click(&mut h, "Change frequency or rate");
    for (label, value) in [("Centre, MHz", "315"), ("Rate, kS/s", "250")] {
        let field = h.get_by_label(label);
        field.focus();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(2);
        h.get_by_label(label).type_text(value);
        h.run_steps(2);
    }
    click(&mut h, "Read again");
    settle(&mut h);
    let doc = &h.state().docs[0];
    assert_eq!((doc.rec.frequency, doc.total(), doc.notes.marks[0].at_us), (315_000_000, 4_000_000.0, 800_000));
    assert!(h.query_by_label_contains("The file does not say").is_none());
    click(&mut h, "Close plain.cs8");
    h.state_mut().open(&[file]);
    settle(&mut h);
    assert_eq!(h.state().docs[0].total(), 4_000_000.0, "the rate is remembered");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_file_that_does_not_open_says_why() {
    let dir = temp("broken");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("broken.sub");
    std::fs::write(&path, "not a recording").unwrap();
    let mut h = start(vec![path, dir.join("picture.png")], None);
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(h.state().docs.is_empty());
    assert!(h.query_by_label_contains("broken.sub did not open.").is_some());
    assert!(h.query_by_label_contains("picture.png did not open. Only Flipper .sub files and IQ recordings").is_some());
    h.get_all_by_label("Dismiss").next().unwrap().click();
    h.run_steps(3);
    assert_eq!(h.get_all_by_label("Dismiss").count(), 1);
}

#[test]
fn a_real_recording_on_both_screens() {
    let Some(file) = library(ESCAPE) else { return };
    let mut h = start(vec![file], None);
    click(&mut h, "Press 3: Lock");
    assert_eq!(h.state().docs[0].press(), Some(2));
    click(&mut h, "Compare with next press");
    click(&mut h, "Session");
    click(&mut h, "Press 5: Unlock");
    let doc = &h.state().docs[0];
    assert_eq!(doc.head, doc.rec.presses[4].start_us as f64);
}

/// The lanes of a 1440-point window: from the names to the side panel.
const LANES: egui::Rect = egui::Rect { min: egui::pos2(132.0, 105.0), max: egui::pos2(1148.0, 600.0) };

fn double_click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    // Half a second, or the click before counts as the first of three.
    h.run_steps(30);
    for pressed in [true, false, true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.run_steps(2);
}

fn drag(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for i in 1..=4 {
        h.hover_at(from + (to - from) * (i as f32 / 4.0));
        h.step();
    }
    h.drop_at(to);
    h.run_steps(2);
}

#[test]
fn the_mouse_zooms_and_moves_the_carrier() {
    let dir = temp("mouse");
    let mut h = start(vec![made(&dir, 3)], None);
    std::fs::remove_dir_all(&dir).unwrap();
    click(&mut h, "Everything");
    let view = |h: &Harness<'static, App>| h.state().docs[0].view;
    let (all, at) = (view(&h), egui::pos2(600.0, 250.0));
    h.hover_at(at);
    h.run_steps(2);
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 480.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(wheel);
    h.run_steps(40);
    let close = view(&h);
    assert!(close.width < all.width * 0.3, "{close:?} of {all:?}");
    let (before, after) = (all.time(at.x, LANES), close.time(at.x, LANES));
    assert!((before - after).abs() < close.width * 0.01, "the time under the pointer stays: {before} {after}");
    drag(&mut h, at, at - egui::vec2(100.0, 0.0));
    let moved = view(&h);
    assert!((moved.start - close.start - 100.0 / 1016.0 * close.width).abs() < close.width * 0.02, "{moved:?} from {close:?}");
    assert_eq!(moved.width, close.width);
    // A double click on a burst fills the view with it.
    click(&mut h, "One press");
    let frame = h.state().docs[0].rec.frames.iter().find(|f| f.start_us as f64 > view(&h).start).unwrap().clone();
    let middle = view(&h).x((frame.start_us + frame.end_us) as f64 / 2.0, LANES);
    double_click(&mut h, egui::pos2(middle, 250.0));
    let shown = view(&h);
    assert!(shown.start < frame.start_us as f64 && shown.end() > frame.end_us as f64 && shown.width < 20_000.0, "{shown:?} for {frame:?}");
}

#[test]
fn the_mouse_selects_a_range_and_goes_to_a_press() {
    let dir = temp("range");
    let mut h = start(vec![made(&dir, 4)], None);
    std::fs::remove_dir_all(&dir).unwrap();
    click(&mut h, "Session");
    drag(&mut h, egui::pos2(386.0, 200.0), egui::pos2(894.0, 200.0));
    let doc = &h.state().docs[0];
    let (total, (from, to)) = (doc.total(), doc.range);
    assert!((from / total - 0.25).abs() < 0.01 && (to / total - 0.75).abs() < 0.01, "{from} to {to} of {total}");
    // The wheel does nothing here, a click moves the play position and keeps the range.
    h.drag_at(egui::pos2(640.0, 200.0));
    h.step();
    h.drop_at(egui::pos2(640.0, 200.0));
    h.run_steps(2);
    let doc = &h.state().docs[0];
    assert!((doc.head / total - 0.5).abs() < 0.01 && doc.range == (from, to), "{}", doc.head);
    let chip = h.get_by_label_contains("Go to press 3").rect().center();
    double_click(&mut h, chip);
    assert_eq!((h.state().screen, h.state().docs[0].press()), (Screen::Capture, Some(2)));
    let icon = crate::app::icon();
    assert_eq!(icon.rgba.len() as u32, icon.width * icon.height * 4);
}

/// How long a frame of each screen takes to work out, for the recording in KAT_OPEN.
#[test]
#[ignore = "prints times for KAT_OPEN"]
fn frame_times() {
    let Some(file) = std::env::var_os("KAT_OPEN").map(PathBuf::from) else { return };
    let since = Instant::now();
    let mut h = start(vec![file], None);
    let rec = h.state().docs[0].rec.clone();
    println!("opened in {:.2} s: {} pulses, {} frames, {} presses", since.elapsed().as_secs_f64(), rec.pulses.len(), rec.frames.len(), rec.presses.len());
    for (screen, button) in [("Capture", "One burst"), ("Capture", "One press"), ("Capture", "Everything"), ("Session", "Select all")] {
        click(&mut h, screen);
        click(&mut h, button);
        let since = Instant::now();
        h.run_steps(20);
        println!("{screen}, {button}: {:.1} ms a frame", since.elapsed().as_secs_f64() * 50.0);
    }
}

/// `presses` presses of a CAME-like remote, one a second, as an IQ recording: on-off keyed, 40 kHz above
/// 433.92 MHz, 250 kS/s.
fn played(dir: &Path, presses: u32) -> PathBuf {
    let sub = kat_core::recording::open(&made(dir, presses)).unwrap();
    let mut seed = 3u32;
    let mut noise = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 30) as f32 - 1.5
    };
    let mut bytes = Vec::new();
    // A quarter of a second of quiet first.
    for i in 0..(sub.length_us() + 250_000) / 4 {
        let on = i >= 62_500 && sub.pulse_at((i - 62_500) * 4).is_some_and(|n| sub.pulses[n].level);
        // 40 kHz: 4 turns in 25 samples.
        let turn = (i % 25) as f32 * 4.0 / 25.0 * std::f32::consts::TAU;
        for v in [turn.cos(), turn.sin()] {
            bytes.push((if on { v * 50.0 } else { 0.0 } + noise()).round() as i8 as u8);
        }
    }
    let path = dir.join("fob_433920000Hz_250000sps.cs8");
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Go on until `done`, for a minute at most.
fn until(h: &mut Harness<'static, App>, what: &str, done: &dyn Fn(&App) -> bool) {
    let since = Instant::now();
    while !done(h.state()) {
        assert!(since.elapsed() < Duration::from_secs(60), "{what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(3);
}

/// Listen to a played recording, which starts by itself, to its end.
fn listen(h: &mut Harness<'static, App>) {
    until(h, "still playing", &|a| a.radio.shared().state == State::Off && a.radio.shared().air.now_us > 0);
}

/// Save a picture of the window into `KAT_GUI_SHOTS`.
fn shot(h: &mut Harness<'static, App>, name: &str) {
    let Some(dir) = std::env::var_os("KAT_GUI_SHOTS").map(PathBuf::from) else { return };
    if name != "session-notes" {
        h.remove_cursor();
    }
    h.run_steps(3);
    h.render().unwrap().save(dir.join(format!("{name}.png"))).unwrap();
}

/// With a HackRF or an RTL-SDR plugged in: `cargo test real_radio -- --ignored --nocapture`. It listens on
/// two frequencies, records, and stops. There is nothing in this program that could transmit.
#[test]
#[ignore]
fn a_real_radio() {
    let dir = temp("radio");
    let mut h = start_with(Start { recordings: Some(dir.clone()), ..Start::default() });
    until(&mut h, "no radio found", &|a| a.radio.shared().found.is_some() && !a.radio.shared().looking);
    println!("found {:?}", h.state().radio.choice().map(|c| c.name()));
    click(&mut h, "Start");
    until(&mut h, "it did not start", &|a| a.radio.shared().state == State::On && a.radio.shared().air.now_us > 0);
    let listen = |h: &mut Harness<'static, App>, seconds: u64| {
        let (from, since, mut slowest) = (h.state().radio.shared().air.now_us, Instant::now(), Duration::ZERO);
        while since.elapsed() < Duration::from_secs(seconds) {
            let began = Instant::now();
            h.step();
            slowest = slowest.max(began.elapsed());
            std::thread::sleep(Duration::from_millis(15));
        }
        let s = h.state().radio.shared();
        let rows = s.air.rows.as_ref().unwrap();
        let heard = (s.air.now_us - from) as f64 / since.elapsed().as_micros() as f64;
        let cut = rows.row(rows.count - 1).0.clipped;
        println!("{} Hz: {heard:.3} s heard in a second, noise {:.0} dB, cut off {cut:.4}, slowest step {slowest:?}, {:?}", s.air.tuned_hz.unwrap(), rows.quiet_db(), s.trouble);
        assert!((0.93..1.07).contains(&heard), "samples were lost");
        let at: Vec<_> = rows.kept().map(|n| *rows.row(n).0).filter(|r| r.start_us >= from).collect();
        assert!(at.windows(2).all(|w| w[0].end_us.abs_diff(w[1].start_us) < 3), "a gap");
    };
    listen(&mut h, 4);
    shot(&mut h, "radio-live");
    click(&mut h, "868.350");
    until(&mut h, "it did not retune", &|a| a.radio.shared().air.tuned_hz == Some(868_350_000));
    listen(&mut h, 2);
    click(&mut h, "Waterfall");
    click(&mut h, "433.920");
    until(&mut h, "it did not retune", &|a| a.radio.shared().air.tuned_hz == Some(433_920_000));
    click(&mut h, "Record IQ");
    until(&mut h, "it did not record", &|a| a.radio.shared().recording.as_ref().is_some_and(|r| r.bytes > 0));
    listen(&mut h, 3);
    shot(&mut h, "radio-waterfall");
    h.query_by_label_contains("Stop, ").unwrap().click();
    until(&mut h, "the recording did not open", &|a| a.docs.len() == 1);
    let doc = &h.state().docs[0];
    println!("recorded {} s, {} bursts, {}", doc.rec.length_us() as f64 / 1e6, doc.rec.bursts.len(), doc.rec.name);
    assert!(doc.rec.length_us() > 2_500_000);
    click(&mut h, "Session");
    settle(&mut h);
    shot(&mut h, "radio-session");
    click(&mut h, "Stop");
    until(&mut h, "it did not stop", &|a| a.radio.shared().state == State::Off);
    {
        let s = h.state().radio.shared();
        println!("{} bursts, {} presses, trouble {:?}", s.air.live.recording().bursts.len(), s.air.live.recording().presses.len(), s.trouble);
    }
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn what_a_radio_hears_is_shown_and_can_be_looked_at() {
    let dir = temp("live");
    let play = played(&dir, 3);
    let radio = How { play: Some(play), speed: f64::INFINITY, discover: no_radio };
    let mut h = start_with(Start { dir: Some(dir.join("data")), recordings: Some(dir.join("recordings")), radio, ..Start::default() });
    assert_eq!(h.state().screen, Screen::Live, "without a file it starts with the radio");
    listen(&mut h);
    assert_eq!(h.state().radio.wanted, "", "the radio to use next time is still the last real one");
    {
        let s = h.state().radio.shared();
        let rec = s.air.live.recording();
        assert!(s.trouble.is_empty() && rec.presses.len() == 3, "{} presses", rec.presses.len());
        assert!(rec.bursts.iter().filter(|b| b.frame.is_some()).all(|b| b.carrier_hz.unwrap().abs_diff(433_960_000) < 2_000));
        // The spectrum: rows without a gap, from the start to now, the carrier where it was sent.
        let rows = s.air.rows.as_ref().unwrap();
        let at: Vec<_> = rows.kept().map(|n| *rows.row(n).0).collect();
        assert!(at[0].start_us == 0 && at.windows(2).all(|w| w[0].end_us.abs_diff(w[1].start_us) < 2));
        let behind = s.air.now_us - at.last().unwrap().end_us;
        assert!(behind < 20_000, "{behind} of {}", s.air.now_us);
        let top = (0..rows.bins).max_by(|&a, &b| rows.peak[a].total_cmp(&rows.peak[b])).unwrap();
        let hz = 433_920_000.0 + (top as f64 / rows.bins as f64 - 0.5) * 250_000.0;
        assert!((hz - 433_960_000.0).abs() < 1_500.0, "{hz}");
        assert!(rows.peak[top] - rows.floor[top] > 30.0);
        // A burst up close: what is drawn from its raw samples changes where the pulses that were read do.
        let read = rec.bursts.iter().position(|b| b.frame.is_some()).unwrap();
        let mut sight = Sight::new(10.0, 1.0, 1.0);
        let f = sight.follow(&s.air, read).unwrap();
        let (mut same, mut all) = (0, 0);
        for (i, v) in f.trace.values.iter().enumerate() {
            let us = f.start_us + i as f64 * f.trace.step_us;
            let level = |beside: f64| rec.pulses[rec.pulse_at((us + beside) as u64).unwrap()].level;
            if (f.from..f.from + CLOSE_US).contains(&us) && level(-70.0) == level(0.0) && level(0.0) == level(70.0) {
                all += 1;
                same += usize::from((*v > 0.5) == level(0.0));
            }
        }
        assert!(all > 500 && same == all, "{same} of {all}");
    }
    // A press in its remote's lane, then from close up in Capture.
    click(&mut h, "Go to press 2: CAME");
    assert_eq!(h.state().sight.chosen, Some(1));
    let chip = h.get_by_label("Go to press 3: CAME").rect();
    double_click(&mut h, chip.left_center() + egui::vec2(8.0, 0.0));
    assert_eq!(h.state().screen, Screen::Capture);
    let doc = &h.state().docs[0];
    assert!(doc.is_live() && doc.press() == Some(2) && doc.rec.presses.len() == 3, "{:?}", doc.press());
    // Kept as a file, it is an ordinary recording, with the notes and the view it had.
    h.state_mut().docs[0].notes.text = "On the desk".into();
    let view = h.state().docs[0].view;
    click(&mut h, "Save as .sub");
    settle(&mut h);
    let doc = &h.state().docs[0];
    assert!(!doc.is_live() && doc.rec.presses.len() == 3 && doc.rec.path.starts_with(dir.canonicalize().unwrap()));
    assert!(doc.notes.text == "On the desk" && doc.unsaved() && doc.view == view);
    assert!(h.query_by_label_contains("Saved to ").is_some());
    // The same presses in the waterfall, and in the list beside it.
    click(&mut h, "Waterfall");
    click(&mut h, "Go to press 1: CAME");
    assert_eq!(h.state().sight.chosen, Some(0));
    click(&mut h, "Press 2, CAME");
    assert_eq!(h.state().sight.chosen, Some(1));
    let docs = h.state().docs.len();
    click(&mut h, "Open in Session");
    assert!(h.state().screen == Screen::Session && h.state().docs.len() == docs + 1 && h.state().docs[docs].is_live());
    click(&mut h, "Waterfall");
    let row = h.get_by_label("Press 1, CAME").rect().center();
    double_click(&mut h, row);
    assert!(h.state().screen == Screen::Capture && h.state().docs.len() == docs + 1, "the same tab again");
    assert_eq!(h.state().docs[docs].press(), Some(0));
    click(&mut h, "Waterfall");
    click(&mut h, "125 kHz");
    assert_eq!(h.state().sight.zoom, 2.0);
    // With no tab open, the other screens show what was heard.
    while !h.state().docs.is_empty() {
        let name = h.state().docs[0].rec.name.clone();
        click(&mut h, &format!("Close {name}"));
    }
    click(&mut h, "Waterfall");
    click(&mut h, "Session");
    assert!(h.state().docs.len() == 1 && h.state().docs[0].is_live());
    click(&mut h, "Live");
    click(&mut h, "Clear");
    assert!(h.state().radio.shared().air.live.recording().presses.is_empty() && h.query_by_label("Nothing heard yet").is_some());
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A Flipper gives pulses only.
#[test]
fn a_radio_without_samples_shows_its_presses() {
    let dir = temp("pulses");
    let made = kat_core::recording::open(&made(&dir, 2)).unwrap();
    let mut h = start(vec![], None);
    {
        let mut s = h.state().radio.shared();
        s.samples = false;
        let pairs = made.pulses.iter().map(|p| StoredLevelDuration { level: p.level, duration_us: p.duration_us }).collect();
        let mut c = Capture::from_pairs_with_rf(0, 433_920_000, pairs, Some(RfModulation::AM));
        c.on_air = Some(OnAir { session: 1, start_us: 0, end_us: made.length_us(), signal_us: 0 });
        s.air.live.hear(c, 0, None);
        s.air.now_us = made.length_us();
    }
    h.run_steps(3);
    click(&mut h, "Go to press 1: CAME");
    assert_eq!(h.state().sight.chosen, Some(0));
    shot(&mut h, "flipper-live");
    click(&mut h, "Waterfall");
    click(&mut h, "Press 2, CAME");
    assert_eq!(h.state().sight.chosen, Some(1));
    shot(&mut h, "flipper-waterfall");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What no decoder reads can be looked at too.
#[test]
fn an_unread_signal_is_on_the_other_screens() {
    for name in ["Capture", "Session"] {
        let mut h = start(vec![], None);
        {
            let mut s = h.state().radio.shared();
            let pairs = [(true, 700), (false, 700), (true, 200), (false, 1_300)].repeat(12).into_iter().map(|(level, duration_us)| StoredLevelDuration { level, duration_us }).collect();
            s.air.live.hear(Capture::from_pairs_with_rf(0, 433_920_000, pairs, Some(RfModulation::AM)), 0, None);
            assert_eq!((s.air.live.recording().bursts.len(), s.air.live.recording().presses.len()), (1, 0));
            s.air.now_us = 2_000_000;
        }
        click(&mut h, name);
        assert!(h.state().docs.len() == 1 && h.state().docs[0].is_live() && h.state().docs[0].rec.bursts.len() == 1);
        let screen = if name == "Capture" { Screen::Capture } else { Screen::Session };
        assert_eq!(h.state().screen, screen);
        h.run_steps(3);
    }
}

#[test]
fn the_receivers_settings_are_kept() {
    let dir = temp("tuning");
    let mut h = start(vec![], Some(dir.clone()));
    let since = Instant::now();
    while h.query_by_label("No radio found").is_none() {
        assert!(since.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    assert!(h.query_by_label("HackRF: not found").is_some());
    click(&mut h, "868.350");
    assert_eq!(h.state().radio.tuning.frequency, 868_350_000);
    h.get_by_label("Frequency, MHz").focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_label("Frequency, MHz").type_text("434,42");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().radio.tuning.frequency, 434_420_000);
    click(&mut h, "FM");
    click(&mut h, "Zoom out");
    drop(h);
    let h = start(vec![], Some(dir.clone()));
    let app = h.state();
    assert_eq!((app.radio.tuning.frequency, app.radio.tuning.demodulation, app.sight.window), (434_420_000, crate::radio::Demodulation::Fm, 20.0));
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_saved_key_says_what_it_holds() {
    let Some(file) = library("kia-hyundai/hyu_v0_n1.sub") else { return };
    let mut h = start(vec![file], None);
    for screen in ["Session", "Capture"] {
        click(&mut h, screen);
        assert!(h.query_by_label("A saved key").is_some(), "{screen}");
    }
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err("the path is enough".into())
    }
}

#[test]
fn many_recordings_leave_the_buttons_in_reach() {
    let dir = temp("many");
    let file = made(&dir, 1);
    let files: Vec<PathBuf> = (0..9).map(|i| dir.join(format!("recording_number_{i}_of_nine.sub"))).collect();
    for f in &files {
        std::fs::copy(&file, f).unwrap();
    }
    let mut h = start(files.clone(), None);
    // In the order they were given, the first one shown; opening one again only goes to it.
    let names = |h: &Harness<'static, App>| h.state().docs.iter().map(|d| d.rec.name.clone()).collect::<Vec<_>>();
    let given: Vec<String> = files.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!((names(&h), h.state().active), (given.clone(), 0));
    // From a live screen too, it is shown.
    h.state_mut().screen = Screen::Live;
    h.input_mut().dropped_files.push(std::sync::Arc::new(Dropped(dir.join(".").join(&given[4]))));
    settle(&mut h);
    assert_eq!((names(&h), h.state().active, h.state().screen), (given, 4, Screen::Capture));
    std::fs::remove_dir_all(&dir).unwrap();
    let bar = h.get_by_label("Open").rect();
    assert!(bar.right() <= 1440.0 && bar.left() > 1300.0, "{bar:?}");
    click(&mut h, "Latte");
    assert!(h.query_by_label("Mocha").is_some(), "the button still works beside the tabs");
}

/// Pictures of the screens, for the README and for looking at: `KAT_GUI_SHOTS=<folder> cargo test
/// shots -- --ignored`.
#[test]
#[ignore = "draws pictures into KAT_GUI_SHOTS"]
fn shots() {
    let Some(dir) = std::env::var_os("KAT_GUI_SHOTS").map(PathBuf::from) else { return };
    let mut files: Vec<PathBuf> = library(ESCAPE).into_iter().collect();
    files.extend(std::env::var_os("KAT_GUI_IQ").map(PathBuf::from));
    let iq = files.len() > 1;
    let mut h = start(files, None);
    for flavour in ["mocha", "latte"] {
        h.state_mut().active = 0;
        h.state_mut().screen = Screen::Capture;
        h.run_steps(2);
        click(&mut h, "Press 3: Lock");
        h.state_mut().docs[0].compare = true;
        let doc = &mut h.state_mut().docs[0];
        doc.view.width = 17_000.0;
        doc.go_to(2);
        shot(&mut h, &format!("capture-{flavour}"));
        h.state_mut().docs[0].show_burst(2);
        shot(&mut h, &format!("capture-burst-{flavour}"));
        h.state_mut().screen = Screen::Session;
        shot(&mut h, &format!("session-pulses-{flavour}"));
        if iq {
            h.state_mut().active = 1;
            h.run_steps(2);
            let since = Instant::now();
            while matches!(h.state().docs[1].spectrum, crate::doc::Spectrum::Working(_)) && since.elapsed() < Duration::from_secs(60) {
                std::thread::sleep(Duration::from_millis(30));
                h.step();
            }
            let doc = &mut h.state_mut().docs[1];
            doc.range = (4.9e6, 13.6e6);
            doc.head = 6.7e6;
            shot(&mut h, &format!("session-{flavour}"));
            h.state_mut().screen = Screen::Capture;
            shot(&mut h, &format!("capture-iq-{flavour}"));
        }
        if flavour == "mocha" {
            click(&mut h, "Latte");
        }
    }
    if let Some(play) = std::env::var_os("KAT_GUI_IQ").map(PathBuf::from) {
        let mut h = start(vec![], None);
        h.run_steps(20);
        shot(&mut h, "live-off");
        let radio = How { play: Some(play), speed: f64::INFINITY, discover: no_radio };
        let mut h = start_with(Start { recordings: Some(dir.clone()), radio, ..Start::default() });
        listen(&mut h);
        for flavour in ["mocha", "latte"] {
            h.state_mut().screen = Screen::Live;
            shot(&mut h, &format!("live-{flavour}"));
            h.state_mut().screen = Screen::Waterfall;
            shot(&mut h, &format!("waterfall-{flavour}"));
            if flavour == "mocha" {
                click(&mut h, "Latte");
            }
        }
        h.set_size(egui::vec2(960.0, 620.0));
        shot(&mut h, "small-waterfall");
        h.state_mut().screen = Screen::Live;
        shot(&mut h, "small-live");
    }
    let icon = crate::app::icon();
    image::RgbaImage::from_raw(icon.width, icon.height, icon.rgba).unwrap().save(dir.join("icon.png")).unwrap();
    // The smallest window, a saved key, and nothing open.
    h.set_size(egui::vec2(960.0, 620.0));
    for (screen, name) in [(Screen::Capture, "small-capture"), (Screen::Session, "small-session")] {
        h.state_mut().screen = screen;
        shot(&mut h, name);
    }
    h.set_size(egui::vec2(1440.0, 900.0));
    let doc = &mut h.state_mut().docs[usize::from(iq)];
    doc.range = (0.0, doc.total());
    for (at, text) in [(0.75, "At the door"), (3.7, "Ten steps away"), (5.2, "Behind the car")] {
        doc.notes.marks.push(crate::notes::Mark { at_us: (at * 1e6) as u64, text: text.into() });
    }
    h.hover_at(egui::pos2(700.0, 250.0));
    shot(&mut h, "session-notes");
    let plain = dir.join("plain.cs8");
    std::fs::write(&plain, vec![1u8; 2_000_000]).unwrap();
    let mut other = start(vec![plain.clone()], None);
    std::fs::remove_file(&plain).unwrap();
    shot(&mut other, "plain-capture");
    click(&mut other, "Session");
    click(&mut other, "Change frequency or rate");
    shot(&mut other, "plain-session");
    if let Some(key) = library("kia-hyundai/hyu_v0_n1.sub") {
        let mut h = start(vec![key, dir.join("missing.sub")], None);
        shot(&mut h, "key");
        click(&mut h, "Close hyu_v0_n1.sub");
        shot(&mut h, "welcome");
    }
}
