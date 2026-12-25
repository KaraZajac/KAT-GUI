//! The interface, run without a window.

use crate::app::{App, Screen, Start};
use crate::versus::With;
use crate::radio::{How, State};
use crate::receiver::{Sight, CLOSE_US};
use crate::session::measure;
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use kat_core::capture::{Capture, OnAir, RfModulation, StoredLevelDuration};
use kat_core::radio::preset::TxModulation;
use kat_core::radio::LevelDuration;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const ESCAPE: &str = "ford/2016_ford_escape_rs2_l2_u2_t2_p2.sub";

/// A recording of KAT's library, where it is linked (docs/development.md).
fn library(file: &str) -> Option<PathBuf> {
    let path = Path::new("../../IMPORTS").join(file);
    if !path.exists() {
        // Without the library there is nothing to test; with it, the name is wrong.
        assert!(!Path::new("../../IMPORTS/vag").exists(), "{file} is not in the library");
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

/// A gate remote that was never sold (a DoorHan's code with a number made up here): its key file, and what it sends when
/// these buttons are pressed one after the other.
pub fn gate_remote(buttons: &[u8]) -> (String, Vec<LevelDuration>) {
    use crate::tx::{build, Order, Want};
    use kat_core::protocols::add_manually::{fill, generate, Rng, TYPES};
    kat_core::protocols::keys::load_keystore_from_embedded();
    let ty = TYPES.iter().find(|t| t.id == "DoorHan_433_92").unwrap();
    let mut rng = Rng::seeded(7);
    let key = generate(&fill(ty, &mut rng), &mut rng).unwrap();
    let capture = kat_core::export::flipper::capture_from_key(&key, &kat_core::protocols::ProtocolRegistry::new(), 0).unwrap();
    let (protocol, mut from) = (capture.protocol_name().to_string(), capture.decoded_signal());
    let mut pulses = vec![LevelDuration::new(false, 300_000)];
    for &b in buttons {
        let built = build(&Order { protocol: &protocol, from: &from, like: None, recorded: &[], repeat: None }, Want::Button(b)).unwrap();
        assert!(built.advanced);
        from = built.sent.unwrap();
        pulses.extend(built.upload);
        pulses.push(LevelDuration::new(false, 1_300_000));
    }
    (key.to_text(), pulses)
}

/// A recording of that remote.
fn gate_recording(dir: &Path, buttons: &[u8]) -> PathBuf {
    let path = dir.join("gate.sub");
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(&path, kat_core::radio::flipper_console::tx_sub_text(&gate_remote(buttons).1, 433_920_000, TxModulation::Ook)).unwrap();
    path
}

/// The press in what was sent, as KAT reads it.
fn read_back(m: &crate::radio::Message) -> kat_core::recording::Frame {
    let quiet = LevelDuration::new(false, 400_000);
    let pulses: Vec<LevelDuration> = std::iter::once(quiet).chain(m.pulses.iter().copied()).chain([quiet]).collect();
    let rec = kat_core::recording::Recording::of_pulses("sent", &pulses, m.frequency, None);
    assert_eq!(rec.presses.len(), 1, "{} is read as {:?}", m.what, rec.presses);
    rec.press_frame(0).unwrap().clone()
}

/// No radio is looked for in a test: one that is plugged in stays untouched.
fn no_radio() -> kat_radio::devices::Discovery {
    // (What kat-radio says when there is none.)
    let why = ["HackRF: not found (if one is plugged in: check its USB permissions / udev rules)", "RTL-SDR: not found", "Flipper Zero: not found", "SoapySDR: not installed (KAT uses it when it is)"];
    kat_radio::devices::Discovery { radios: Vec::new(), problems: why.map(String::from).to_vec() }
}

/// A HackRF that is not there: nothing opens it, and what it is to send goes to [`How::sink`].
fn pretended() -> kat_radio::devices::Discovery {
    kat_radio::devices::Discovery { radios: vec![kat_radio::devices::FoundRadio::hackrf(Some("0000000000000000deadbeefdeadbeef".into()))], problems: Vec::new() }
}

/// A recording, and a radio that only pretends to send: what it was given to send.
fn start_sending(file: PathBuf, dir: Option<PathBuf>, speed: f64) -> (Harness<'static, App>, std::sync::mpsc::Receiver<crate::radio::Message>) {
    let (sink, sent) = std::sync::mpsc::channel();
    let radio = How { discover: pretended, sink: Some(sink), speed, ..How::default() };
    (start_with(Start { files: vec![file], recordings: dir.as_ref().map(|d| d.join("recordings")), dir, radio, keys: None, updates: None }), sent)
}

fn start(files: Vec<PathBuf>, dir: Option<PathBuf>) -> Harness<'static, App> {
    start_with(Start { files, recordings: dir.as_ref().map(|d| d.join("recordings")), dir, keys: None, radio: How { discover: no_radio, ..How::default() }, updates: None })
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
    assert_eq!(doc(&h).1, Some(1), "the first press was still the one looked at");
    // The row over the screens is what chooses a press, also with the whole recording in view.
    click(&mut h, "Everything");
    click(&mut h, "Press 3: CAME");
    assert_eq!(doc(&h), (h.state().docs[0].view, Some(2)));
    assert_eq!(doc(&h).0.width, h.state().docs[0].total());
    click(&mut h, "Press before");
    click(&mut h, "One burst");
    assert!(doc(&h).1 == Some(1) && doc(&h).0.width < 60_000.0);
    click(&mut h, "Compare");
    assert!(matches!(h.state().docs[0].with, With::Next) && says(&h, "Compared with press 3").is_some());
    click(&mut h, "Bytes lane");
    assert!(!h.state().docs[0].lanes.bytes);
}

#[test]
fn the_session_measures_a_range_and_keeps_notes() {
    let dir = temp("session");
    let file = made(&dir, 5);
    let data = dir.join("data");
    let mut h = start(vec![file.clone()], Some(data.clone()));
    click(&mut h, "Overview");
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
    let h = start(vec![], Some(data));
    assert!(h.query_by_label("Mocha").is_some());
    assert!(h.state().screen == Screen::Start && h.query_by_label("Choose a file").is_some());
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
    click(&mut h, "Overview");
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
    assert!(h.query_by_label_contains("picture.png did not open. Only Flipper .sub files, KAT's .fob files and IQ recordings").is_some());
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
    click(&mut h, "Compare");
    assert!(says(&h, "Compared with press 4").is_some());
    click(&mut h, "Overview");
    click(&mut h, "Press 5: Unlock");
    let doc = &h.state().docs[0];
    assert_eq!(doc.head, doc.rec.presses[4].start_us as f64);
}

/// Copies of a BMW/Mini V3 frame (`CC`, 64 bits and a check byte) as its remote sends them; for each: its check byte
/// and how many bits of that came.
fn copies(dir: &Path, name: &str, copies: &[(u8, u32)]) -> PathBuf {
    let mut raw: Vec<i64> = Vec::new();
    let mut put = |level: bool, us: i64| match raw.last_mut() {
        Some(last) if (*last > 0) == level => *last += if level { us } else { -us },
        _ => raw.push(if level { us } else { -us }),
    };
    for &(check, came) in copies {
        put(false, 500);
        put(true, 95);
        let (mut half, mut level) = (true, false);
        let bits = |v: u64, n: u32| (0..n).rev().map(move |i| v >> i & 1 == 1);
        for bit in bits(0xCC, 8).chain(bits(0x080B_FBB3_760E_BAC0, 64)).chain(bits(u64::from(check) >> (8 - came), came)) {
            if half || level != bit {
                put(level, if half { 95 } else { 190 });
                (half, level) = (false, !level);
            } else {
                put(level, 95);
                put(!level, 95);
            }
        }
        if level {
            put(true, 400);
        }
        put(false, 16_500);
    }
    let words: Vec<String> = raw.iter().map(i64::to_string).collect();
    let path = dir.join(format!("{name}.sub"));
    std::fs::write(&path, format!("Filetype: Flipper SubGhz RAW File\nVersion: 1\nFrequency: 433920000\nPreset: FuriHalSubGhzPreset2FSKDev476Async\nProtocol: RAW\nRAW_Data: {}\n", words.join(" "))).unwrap();
    path
}

/// A press is shown by the copy of its frame that came in whole, and one that ended before its check is not said to have
/// failed, nor its protocol to have no check.
#[test]
fn a_press_is_shown_by_its_whole_copy() {
    let dir = temp("copies");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, sent, says) in [
        ("whole", &[(0x49, 8), (0x49, 8)][..], "Holds"),
        ("damaged-first", &[(0x41, 8), (0x49, 3), (0x49, 8)], "Holds"),
        ("damaged", &[(0x41, 8), (0x41, 8)], "Fails"),
        ("cut-short", &[(0x49, 3), (0x49, 2)], "Not in this frame"),
    ] {
        let mut h = start(vec![copies(&dir, name, sent)], None);
        settle(&mut h);
        click(&mut h, "Press 1: Lock");
        let doc = &h.state().docs[0];
        assert_eq!((doc.rec.presses.len(), doc.rec.frames.len()), (1, sent.len()), "{name}");
        assert!(h.query_by_label(says).is_some(), "{name}: {says}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The latest press is told about, and not what its remote sends behind it when the button is let go; that only when the
/// press itself was not heard, or is another one.
#[test]
fn a_release_is_told_about_only_without_its_press() {
    use kat_core::radio::demodulator::LevelDuration;
    // BMW FZV: 64 bits of two halves that differ, 0 is high first; the release is the code with its last byte turned over.
    let (first, second) = (0x30B3_0FF9_44B0_250Au64, 0x300D_CF83_E020_25BAu64);
    let heard = |codes: &[(u64, u32)]| {
        let mut raw: Vec<LevelDuration> = vec![LevelDuration::new(false, 50_000)];
        for &(code, pause_us) in codes {
            for (level, us) in (0..64).rev().flat_map(|i| [(code >> i & 1 == 0, 500), (code >> i & 1 == 1, 500)]).chain([(false, 1_950 + pause_us)]) {
                match raw.last_mut() {
                    Some(last) if last.level == level => last.duration_us += us,
                    _ => raw.push(LevelDuration::new(level, us)),
                }
            }
        }
        let rec = kat_core::recording::Recording::of_pulses("Live", &raw, 433_920_000, Some(RfModulation::AM));
        let told = Sight::new(10.0, 1.0, 1.0).press(&rec).map(|i| rec.press_frame(i).unwrap().signal.data);
        (rec.presses.len(), told)
    };
    let release = |code: u64| code ^ 0xFF;
    assert_eq!(heard(&[(first, 0), (first, 300_000), (release(first), 900_000)]), (2, Some(first)));
    assert_eq!(heard(&[(first, 300_000), (release(first), 900_000), (second, 0), (second, 0)]), (3, Some(second)));
    assert_eq!(heard(&[(release(first), 900_000)]), (1, Some(release(first))));
    assert_eq!(heard(&[]), (0, None));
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
    click(&mut h, "Overview");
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
    for (screen, button) in [("Waveform", "One burst"), ("Waveform", "One press"), ("Waveform", "Everything"), ("Overview", "Select all")] {
        click(&mut h, screen);
        click(&mut h, button);
        let since = Instant::now();
        h.run_steps(20);
        println!("{screen}, {button}: {:.1} ms a frame", since.elapsed().as_secs_f64() * 50.0);
    }
    for (screen, there) in [(Screen::Analysis, "Pulse widths"), (Screen::Reverse, "Bits that make no sense")] {
        let since = Instant::now();
        h.state_mut().screen = screen;
        h.step();
        while h.query_by_label(there).is_none() && since.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(5));
            h.step();
        }
        println!("{screen:?}: there after {:.0} ms", since.elapsed().as_secs_f64() * 1e3);
        let since = Instant::now();
        h.run_steps(20);
        println!("{screen:?}: {:.1} ms a frame", since.elapsed().as_secs_f64() * 50.0);
    }
    let time = |h: &mut Harness<'static, App>, what: &str| {
        h.run_steps(10);
        let since = Instant::now();
        h.run_steps(20);
        println!("{what}: {:.1} ms a frame", since.elapsed().as_secs_f64() * 50.0);
    };
    click(&mut h, "Edit and send");
    time(&mut h, "Edit");
    if rec.presses.len() > 1 {
        click(&mut h, "Waveform");
        click(&mut h, "One burst");
        click(&mut h, "Compare");
        time(&mut h, "Waveform, compared");
        click(&mut h, "Compare");
    }
    // The longest page there is.
    h.state_mut().screen = Screen::Protocols;
    h.state_mut().shelf.choose("VAG");
    h.run_steps(3);
    click(&mut h, "In full");
    time(&mut h, "Protocols, in full");
    h.state_mut().screen = Screen::Cars;
    time(&mut h, "Cars");
    h.state_mut().screen = Screen::Remotes;
    time(&mut h, "Remotes");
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

/// The lines of the frames on Remotes.
fn rows(h: &Harness<'static, App>) -> Vec<String> {
    h.query_all_by_role(egui::Role::Row).filter_map(|r| r.accesskit_node().label()).collect()
}

/// What is told to the user at the top.
fn told(h: &Harness<'static, App>, with: &str) -> String {
    h.query_by_label_contains(with).and_then(|n| n.accesskit_node().label().or(n.value())).unwrap_or_else(|| panic!("{with:?} is not told"))
}

#[test]
fn remotes_are_named_kept_and_found_again() {
    let dir = temp("remotes");
    let _ = std::fs::remove_dir_all(&dir);
    let (file, data) = (made(&dir, 3), dir.join("data"));
    let mut h = start(vec![file], Some(data.clone()));
    click(&mut h, "Remotes");
    assert_eq!(rows(&h), ["1, Press, -, 5A 0000", "2, Press, -, 5A 0001", "3, Press, -, 5A 0010"]);
    assert!(h.query_by_label("CAME, CAME").is_some() && h.query_by_label("in made.sub").is_some() && h.query_by_label("12 bits, 4 times a press").is_some());
    // From press to press, and to the pulses of one.
    click(&mut h, "2, Press, -, 5A 0001");
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!((h.state().screen, h.state().docs[0].press()), (Screen::Capture, Some(2)));
    h.state_mut().docs[0].go_to(1);
    h.run_steps(2);
    click(&mut h, "Remotes");
    let chosen = |h: &Harness<'static, App>| h.query_all_by_role(egui::Role::Row).position(|r| r.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True) || r.accesskit_node().is_selected() == Some(true));
    assert_eq!(chosen(&h), Some(1), "the press that was on screen in Capture");
    assert!(!h.state().library.is_kept(&h.state().library.remotes[0].key()) && !data.join("data/remotes").exists());
    // A name keeps it. Enter ends the typing, and does not lead to Capture.
    h.get_by_label("Name this remote").focus();
    h.run_steps(2);
    h.get_by_label("Name this remote").type_text("Garage door");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert!(h.state().screen == Screen::Remotes && h.query_by_label("Garage door, CAME").is_some() && h.query_by_label("Keep").is_none());
    h.get_by_label("Notes").focus();
    h.run_steps(2);
    h.get_by_label("Notes").type_text("The left one");
    h.run_steps(2);
    click(&mut h, "Create report");
    let text = std::fs::read_to_string(told(&h, "Report saved to ").strip_prefix("Report saved to ").unwrap()).unwrap();
    assert!(text.contains("<h1>Garage door</h1>") && text.contains("12 bits, 4 times a press") && text.contains("<td class=\"m\">5A 0001</td>") && text.contains("made.sub, 0.99 s") && text.contains("The left one"), "{text}");
    // It stays when its recording is closed, and opens it again.
    click(&mut h, "Close made.sub");
    assert!(h.state().docs.is_empty() && rows(&h).len() == 3);
    click(&mut h, "3, Press, -, 5A 0010");
    click(&mut h, "Waveform");
    settle(&mut h);
    assert_eq!((h.state().screen, h.state().docs.len(), h.state().docs[0].press()), (Screen::Capture, 1, Some(2)));
    assert!(h.query_by_label("Garage door").is_some(), "Capture tells whose press it is");
    until(&mut h, "the remote was not written", &|a| !a.library.has_unsaved());
    drop(h);
    // The next time, without a recording, and with the file gone.
    std::fs::remove_file(dir.join("made.sub")).unwrap();
    let mut h = start(vec![], Some(data.clone()));
    until(&mut h, "the kept remotes were not read", &|a| !a.is_busy());
    click(&mut h, "Remotes");
    assert!(h.query_by_label("Garage door, CAME").is_some() && rows(&h).len() == 3);
    click(&mut h, "Waveform");
    assert!(told(&h, "made.sub is not there any more").len() > 30 && h.state().screen == Screen::Remotes);
    click(&mut h, "Forget");
    click(&mut h, "Forget it");
    assert!(h.query_by_label("No remote was heard yet").is_some() && std::fs::read_dir(data.join("remotes")).unwrap().count() == 0);
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_folder_of_recordings_is_imported() {
    let dir = temp("import");
    let _ = std::fs::remove_dir_all(&dir);
    let folder = dir.join("folder");
    made(&folder, 2);
    rolling(&folder.join("more"));
    std::fs::write(folder.join("broken.sub"), "Filetype: nothing").unwrap();
    std::fs::write(folder.join("readme.txt"), "No recording").unwrap();
    let mut h = start(vec![], Some(dir.join("data")));
    click(&mut h, "Remotes");
    h.state_mut().library.import(vec![folder.clone()]);
    until(&mut h, "still importing", &|a| !a.is_busy());
    let words = told(&h, "Read 3 recordings");
    assert!(words.starts_with("Read 3 recordings: 1 remote, 1 new. One did not open: broken.sub. "), "{words}");
    assert!(h.query_by_label("CAME, CAME").is_some() && rows(&h).len() == 2 && h.state().docs.is_empty());
    // Once more: nothing new, and nothing twice.
    h.state_mut().library.import(vec![folder.join("made.sub")]);
    until(&mut h, "still importing", &|a| !a.is_busy());
    assert!(told(&h, "Read 1 recording:").ends_with("1 remote, 0 new.") && rows(&h).len() == 2);
    until(&mut h, "the remote was not written", &|a| !a.library.has_unsaved());
    drop(h);
    assert_eq!(std::fs::read_dir(dir.join("data/remotes")).unwrap().count(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_remote_the_radio_hears_gets_a_name() {
    let dir = temp("heard");
    let _ = std::fs::remove_dir_all(&dir);
    let radio = How { play: vec![played(&dir, 3)], speed: f64::INFINITY, discover: no_radio, ..How::default() };
    let mut h = start_with(Start { dir: Some(dir.join("data")), recordings: Some(dir.join("recordings")), radio, ..Start::default() });
    listen(&mut h);
    click(&mut h, "Remotes");
    until(&mut h, "the remote is not listed", &|a| !a.library.remotes.is_empty());
    assert_eq!(rows(&h).len(), 3);
    assert!(h.query_by_label_contains("in Heard live on ").is_some());
    click(&mut h, "Waveform");
    assert!(h.state().screen == Screen::Capture && h.state().docs.len() == 1);
    click(&mut h, "Remotes");
    assert_eq!((h.state().library.remotes.len(), rows(&h).len()), (1, 3), "the look at it is no second recording");
    click(&mut h, "Keep");
    assert!(h.query_by_label("Keep").is_none() && h.query_by_label("Forget").is_some());
    h.get_by_label("Name this remote").focus();
    h.run_steps(2);
    h.get_by_label("Name this remote").type_text("Front gate");
    h.run_steps(2);
    click(&mut h, "Live");
    assert!(h.query_by_label("Front gate").is_some(), "Live tells whose press it is");
    until(&mut h, "the remote was not written", &|a| !a.library.has_unsaved());
    drop(h);
    let mut h = start(vec![], Some(dir.join("data")));
    until(&mut h, "the kept remotes were not read", &|a| !a.is_busy());
    click(&mut h, "Remotes");
    assert!(rows(&h).len() == 3 && h.query_by_label("Front gate, CAME").is_some());
    click(&mut h, "Waveform");
    assert!(told(&h, "no recording of it was saved").starts_with("The radio heard"));
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Nothing was recording when the remote was pressed: its samples are saved all the same, and opened. Once that was cleared
/// there is nothing to save.
#[test]
fn what_was_just_heard_is_saved_as_samples() {
    let dir = temp("last");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let play = played(&dir, 3);
    let (whole, into) = (std::fs::read(&play).unwrap(), dir.join("recordings"));
    let radio = How { play: vec![play], speed: f64::INFINITY, discover: no_radio, ..How::default() };
    let mut h = start_with(Start { recordings: Some(into.clone()), radio, ..Start::default() });
    listen(&mut h);
    until(&mut h, "it did not end", &|a| a.radio().shared().state == State::Off);
    let seconds = h.state().radio().shared().last.seconds();
    assert_eq!(seconds as usize, whole.len() / 500_000, "all of it is there");
    click(&mut h, &format!("Save last {seconds} s"));
    until(&mut h, "it was not saved", &|a| !a.docs.is_empty() && !a.is_busy());
    let saved = h.state().docs[0].rec.path.clone();
    assert!(saved.starts_with(into.canonicalize().unwrap()) && saved.to_string_lossy().contains("_250000sps_"), "{}", saved.display());
    assert!(std::fs::read(&saved).unwrap() == whole, "the very same samples");
    assert_eq!(h.state().docs[0].rec.presses.len(), 3);
    assert_eq!(h.state().screen, Screen::Live, "the radio stays in front");
    click(&mut h, "Clear");
    h.run_steps(3);
    assert!(h.get_by_label("Save last 30 s").accesskit_node().is_disabled());
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `KAT_OPEN=<file or folder> KAT_GUI_SHOTS=<folder>`: write the reports on those recordings, and say how long each took.
#[test]
#[ignore = "writes reports on what KAT_OPEN holds"]
fn reports_of() {
    let (Some(from), Some(into)) = (std::env::var_os("KAT_OPEN").map(PathBuf::from), std::env::var_os("KAT_GUI_SHOTS").map(PathBuf::from)) else { return };
    let (mut files, mut left) = (Vec::new(), vec![from]);
    while let Some(path) = left.pop() {
        match std::fs::read_dir(&path) {
            Ok(dir) => left.extend(dir.flatten().map(|f| f.path())),
            Err(_) => files.push(path),
        }
    }
    files.sort();
    for file in files {
        let Ok(rec) = kat_core::recording::open(&file) else { continue };
        let parts = std::sync::Arc::new(kat_core::parts::parts(&rec));
        let began = Instant::now();
        let html = crate::paper::Order { rec: rec.into(), parts, notes: Default::default(), known: Vec::new() }.make();
        let took = began.elapsed();
        crate::paper::tests::whole_page(&html);
        let name = file.file_stem().unwrap().to_string_lossy().into_owned();
        println!("{name}: {} KB in {took:.0?}", html.len() / 1024);
        std::fs::write(into.join(format!("{name}.html")), html).unwrap();
    }
}

/// `KAT_OPEN=<file> KAT_GUI_SHOTS=<folder>`: draw every screen with that recording.
#[test]
#[ignore = "draws what KAT_OPEN holds"]
fn screens_of() {
    let Some(file) = std::env::var_os("KAT_OPEN").map(PathBuf::from) else { return };
    let stem = file.file_stem().unwrap().to_string_lossy().into_owned();
    let (mut h, _sent) = start_sending(file, Some(temp("screens")), 1.0);
    if std::env::var_os("KAT_LATTE").is_some() {
        click(&mut h, "Latte");
    }
    if std::env::var_os("KAT_SMALL").is_some() {
        h.set_size(egui::vec2(960.0, 620.0));
    }
    for screen in [Screen::Capture, Screen::Session, Screen::Analysis, Screen::Reverse, Screen::Edit, Screen::Remotes] {
        h.state_mut().screen = screen;
        h.run_steps(20);
        std::thread::sleep(Duration::from_millis(400));
        h.run_steps(10);
        shot(&mut h, &format!("{stem}-{}", format!("{screen:?}").to_lowercase()));
    }
}

/// The example, which is there without the library: what the screens say of a press is the same on each, the arrow keys go
/// from press to press, and everything that sends is in reach.
#[test]
fn the_screens_speak_of_the_same_press() {
    let dir = temp("same-press");
    std::fs::create_dir_all(&dir).unwrap();
    let path = crate::start::write_example(&dir).unwrap();
    let (mut h, _sent) = start_sending(path, Some(dir.clone()), f64::INFINITY);
    let on = |h: &mut Harness<'static, App>, n: usize| {
        for view in ["Overview", "Waveform", "Timing", "Bits", "Edit and send"] {
            click(h, view);
            h.run_steps(3);
            let all: Vec<String> = h.query_all_by_label_contains("Press ").filter(|p| p.accesskit_node().is_selected() == Some(true) || p.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)).filter_map(|p| p.accesskit_node().label()).collect();
            let name = h.state().docs[0].rec.press_frame(n).unwrap().button_label();
            assert_eq!(all, [format!("Press {}: {name}", n + 1)], "{view}");
        }
    };
    on(&mut h, 0);
    for (key, n) in [(egui::Key::ArrowRight, 1), (egui::Key::ArrowRight, 2), (egui::Key::ArrowLeft, 1)] {
        h.key_press(key);
        h.run_steps(3);
        assert_eq!(h.state().docs[0].press(), Some(n));
    }
    on(&mut h, 1);
    // Edit has the frame Waveform draws, and says which of its bits the decoder reads.
    let line = h.state_mut().docs[0].line(0).unwrap().frame().len();
    let (all, read) = (says(&h, "The frame, ").unwrap(), says(&h, "KAT's decoder reads bits "));
    let number = |words: &str| words.split(|c: char| !c.is_ascii_digit()).filter_map(|w| w.parse::<usize>().ok()).collect::<Vec<_>>();
    match read.as_deref().map(number).as_deref() {
        Some([first, last]) => assert_eq!(last + 1 - first, line, "{all} {read:?}"),
        _ => assert_eq!(number(&all), [line]),
    }
    until_says(&mut h, "After press 8, the newest here: Unlock");
    until(&mut h, "it cannot be sent", &|a| a.radio().send_problem().is_none());
    h.run_steps(5);
    for button in ["Send next code", "Lock", "Unlock", "Trunk", "Panic", "Send this frame", "Save this signal"] {
        let r = h.get_by_label(button).rect();
        assert!(r.left() >= 1148.0 && r.right() <= 1440.0 && r.bottom() <= 900.0, "{button}: {r:?}");
    }
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A remote no decoder reads: the user says which buttons were pressed, as one writes it down, and that finds the bits of
/// the button. The names are kept with the recording, and are on every screen.
#[test]
fn presses_are_named_and_the_button_is_found() {
    let dir = temp("naming");
    let _ = std::fs::remove_dir_all(&dir);
    let file = checked(&dir);
    let mut h = start(vec![file.clone()], Some(dir.join("data")));
    click(&mut h, "Bits");
    h.run_steps(5);
    assert!(h.query_by_label("Field Button").is_none(), "nobody has said which button is which");
    click(&mut h, "Waveform");
    assert!(h.query_by_label("Which button was it?").is_some());
    // One at a time, and taken back.
    click(&mut h, "It was Panic");
    assert!(h.query_by_label("Signal 1: Panic").is_some());
    click(&mut h, "It was Panic");
    assert!(h.query_by_label("Signal 1: Not read").is_some());
    // All of them at once. A word that makes no sense is told, and more than there are.
    click(&mut h, "Several, or another");
    let field = |h: &mut Harness<'static, App>, text: &str| {
        h.get_by_label("Which buttons were pressed").focus();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(2);
        h.get_by_label("Which buttons were pressed").type_text(text);
        h.run_steps(3);
    };
    field(&mut h, "20 locks");
    assert!(says(&h, "Those are 20 presses, and there are only 12.").is_some() && h.get_by_label("Name them").accesskit_node().is_disabled());
    field(&mut h, &["lock, unlock, trunk"; 4].join(", "));
    click(&mut h, "Name them");
    assert!(h.state().naming.is_none() && h.query_by_label("Signal 1: Lock").is_some() && h.query_by_label("Signal 12: Trunk").is_some());
    click(&mut h, "Bits");
    h.run_steps(8);
    assert!(h.query_by_label("Field Button").is_some(), "{:?}", h.query_all_by_label_contains("Field ").filter_map(|n| n.accesskit_node().label()).collect::<Vec<_>>());
    click(&mut h, "Field Button");
    assert!(says(&h, "the button that is pressed").is_some() && h.query_by_label("Bursts of 3: Trunk").is_some());
    until(&mut h, "the notes were not written", &|a| !a.docs[0].unsaved());
    drop(h);
    let mut h = start(vec![file], Some(dir.join("data")));
    click(&mut h, "Timing");
    assert!(h.query_by_label("Signal 2: Unlock").is_some());
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The press on screen is compared with the next one, with any other, and with one of another recording; what is different is
/// told, and what is not. It is not compared with itself.
#[test]
fn any_two_presses_are_compared() {
    let dir = temp("versus");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = start(vec![crate::start::write_example(&dir).unwrap(), made(&dir, 2)], None);
    until(&mut h, "they are not open", &|a| a.docs.len() == 2 && !a.is_busy());
    click(&mut h, "Press 1: Lock");
    assert!(says(&h, "Compared with").is_none());
    click(&mut h, "Compare");
    // The same button: only the counter and the checksum went on.
    assert!(says(&h, "Compared with press 2, Lock").is_some() && says(&h, "01A4 → 01A5").is_some() && h.query_by_label("Counter, 1 later").is_some());
    assert!(says(&h, "The same in both: protocol, remote, button").is_some() && says(&h, "bits are different").is_some());
    // It goes along to the next press.
    click(&mut h, "Press 2: Lock");
    assert!(says(&h, "Compared with press 3, Unlock").is_some() && says(&h, "Lock → Unlock").is_some());
    // Any other, which stays the same wherever one goes; but not itself.
    click(&mut h, "with press 3, Unlock");
    click(&mut h, "Another press here");
    h.get_by_label_contains("6. Trunk").click();
    h.run_steps(4);
    click(&mut h, "Press 1: Lock");
    assert!(says(&h, "Compared with press 6, Trunk").is_some() && says(&h, "Lock → Trunk").is_some());
    click(&mut h, "Press 6: Trunk");
    assert!(says(&h, "Compared with").is_none());
    // One of the other recording. That one can be closed.
    click(&mut h, "with ...");
    // (Its tab is called so too.)
    h.query_all_by_label("made.sub").last().unwrap().click();
    h.run_steps(4);
    h.get_by_label_contains("1. ").click();
    h.run_steps(4);
    assert!(says(&h, "Of made.sub").is_some() && says(&h, "Kia V0 → CAME").is_some(), "{:?}", h.query_all_by_label_contains("→").filter_map(|n| n.accesskit_node().value()).collect::<Vec<_>>());
    click(&mut h, "Close made.sub");
    assert!(says(&h, "Of made.sub").is_some());
    click(&mut h, "Compare");
    assert!(says(&h, "Compared with").is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// KAT's page on a protocol is read in the program: in full, on to another protocol by a link, to a page that explains, and back.
#[test]
fn a_protocol_is_read_about_in_full() {
    let mut h = start(vec![], None);
    click(&mut h, "Protocols");
    h.state_mut().shelf.choose("Ford V0");
    h.run_steps(3);
    assert!(h.query_by_label("How it sends").is_some());
    click(&mut h, "In full");
    assert!(h.query_by_label("How it sends").is_none() && h.query_by_label("Ford V0 Protocol").is_some() && says(&h, "80 bits total").is_some());
    // It stays in full from protocol to protocol, and what is typed is found.
    h.get_by_label_contains("Ford V1, ").click();
    h.run_steps(4);
    assert!(h.query_by_label_contains("Ford V1 Protocol").is_some());
    click(&mut h, "In short");
    assert!(h.query_by_label("How it sends").is_some() && h.query_by_label("In the browser").is_some());
    // A link in the middle of a sentence leads to another protocol. The words beside it lead nowhere.
    h.state_mut().shelf.choose("PSA");
    h.run_steps(3);
    click(&mut h, "In full");
    let line = h.get_by_label_contains("is another protocol: PSA 2-Button").rect();
    let press = |h: &mut Harness<'static, App>, x: f32| {
        let pos = egui::pos2(x, line.center().y);
        for event in [egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE }, egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE }] {
            h.event(event);
            h.step();
        }
        h.run_steps(3);
        h.query_by_label_contains("is another protocol: PSA 2-Button").is_none()
    };
    assert!(!press(&mut h, line.left() + 40.0));
    let mut x = line.left() + 40.0;
    while !press(&mut h, x) {
        x += 20.0;
        assert!(x < line.right(), "no link was found");
    }
    assert!(h.query_all_by_label_contains("PSA 2-Button").count() > 1 && h.query_by_label("In full").is_some() && h.query_by_label("How it sends").is_none(), "that one is read in full too");
}

/// A car is found as one types it. Its page says what its keys send on and whether KAT reads them, and sets the radio: to one
/// frequency, or over two in turn where the keys use both and they lie too far apart.
#[test]
fn the_radio_is_set_for_a_car() {
    let dir = temp("cars");
    let mut h = start(vec![], Some(dir.clone()));
    click(&mut h, "Cars");
    assert_eq!(h.state().screen, Screen::Cars);
    let find = |h: &mut Harness<'static, App>, car: &str| {
        h.get_by_label("Find a car").focus();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(2);
        h.get_by_label("Find a car").type_text(car);
        h.run_steps(4);
    };
    let first = |h: &mut Harness<'static, App>| {
        h.query_all_by_label("Listen").next().expect("nothing to listen for").click();
        h.run_steps(4);
    };
    find(&mut h, "2010 ford escape");
    assert!(h.query_all_by_label("Ford Escape").count() >= 2 && h.query_by_label("1998 to 2017").is_some() && says(&h, "FCC ID CWTWB1U345").is_some());
    assert!(says(&h, "KAT should read it").is_some());
    first(&mut h);
    let set = |h: &Harness<'static, App>| {
        let t = &h.state().radio().tuning;
        (t.frequency, t.hop, h.state().screen)
    };
    assert_eq!(set(&h), (315_000_000, false, Screen::Live));
    assert!(told(&h, "Set for a Ford Escape").ends_with("of 1998 to 2017: on 315 MHz."));
    click(&mut h, "Set it for a car");
    find(&mut h, "2022 toyota highlander");
    first(&mut h);
    assert_eq!(set(&h), (312_100_000, true, Screen::Live));
    assert_eq!(h.state().radio().tuning.hop_frequencies, [312_100_000, 314_350_000]);
    assert!(told(&h, "Set for a Toyota Highlander").ends_with("on 312.1, 314.35 MHz in turn."));
    // KAT does not read those keys: how one is recorded is read here, and the way back leads to the car.
    click(&mut h, "Set it for a car");
    click(&mut h, "How to record it");
    assert!(h.state().screen == Screen::Protocols && h.query_by_label("Recording a remote").is_some());
    click(&mut h, "Back to Cars");
    assert!(h.state().screen == Screen::Cars && h.query_all_by_label("Toyota Highlander").count() > 0);
    // A year without a key, a make without one, and a car nobody makes.
    find(&mut h, "1985 ford escape");
    assert!(says(&h, "KAT has no key of a Ford Escape of 1985 on its list.").is_some());
    find(&mut h, "peugeot");
    assert!(says(&h, "KAT has no key of a Peugeot on its list yet.").is_some());
    click(&mut h, "PSA");
    assert_eq!(h.state().screen, Screen::Protocols);
    // (Protocols can be shown for cars alone too.)
    h.state_mut().screen = Screen::Cars;
    h.run_steps(3);
    find(&mut h, "flying carpet");
    assert!(says(&h, "KAT has no car of that name.").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The keys: from screen to screen, from recording to recording, and the list of them; none of them while something is typed
/// into a window. A frame is copied as it is shown.
#[test]
fn keys_lead_everywhere() {
    let dir = temp("shortcuts");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = start(vec![crate::start::write_example(&dir).unwrap(), made(&dir, 2)], None);
    let press = |h: &mut Harness<'static, App>, key: egui::Key| {
        h.key_press_modifiers(egui::Modifiers::COMMAND, key);
        h.run_steps(3);
    };
    for (key, screen) in [(egui::Key::Num1, Screen::Session), (egui::Key::Num3, Screen::Analysis), (egui::Key::Num5, Screen::Edit), (egui::Key::Num4, Screen::Reverse), (egui::Key::L, Screen::Live), (egui::Key::Num2, Screen::Waterfall)] {
        press(&mut h, key);
        assert_eq!(h.state().screen, screen, "{key:?}");
    }
    let tab = |h: &mut Harness<'static, App>, shift: bool| {
        h.key_press_modifiers(egui::Modifiers { shift, ..egui::Modifiers::CTRL | egui::Modifiers::COMMAND }, egui::Key::Tab);
        h.run_steps(3);
    };
    tab(&mut h, false);
    assert_eq!((h.state().screen, h.state().active), (Screen::Reverse, 0), "back to the recording, as it was looked at");
    tab(&mut h, false);
    assert_eq!(h.state().active, 1);
    tab(&mut h, true);
    assert_eq!(h.state().active, 0);
    tab(&mut h, true);
    // While one types a note it takes back a word, and closes nothing.
    h.state_mut().screen = Screen::Capture;
    h.run_steps(3);
    h.get_by_label("Notes").focus();
    h.run_steps(2);
    h.get_by_label("Notes").type_text("two words");
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::CTRL | egui::Modifiers::COMMAND, egui::Key::W);
    h.run_steps(3);
    assert_eq!((h.state().docs.len(), h.state().docs[1].notes.text.trim()), (2, "two"));
    h.state_mut().screen = Screen::Session;
    h.run_steps(3);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    press(&mut h, egui::Key::W);
    assert_eq!(h.state().docs.len(), 1);
    h.key_press(egui::Key::F1);
    h.run_steps(3);
    let list = h.get_by_label("This list").rect();
    assert!(list.top() > 60.0 && h.get_by_label("Close").rect().bottom() < 860.0, "it fits the window: {list:?}");
    press(&mut h, egui::Key::W);
    assert_eq!(h.state().docs.len(), 1, "the window has the keyboard");
    click(&mut h, "Close");
    assert!(h.query_by_label("This list").is_none());
    // (Its frames came in whole: what is red is the pulse that ends them.)
    h.state_mut().screen = Screen::Reverse;
    h.run_steps(8);
    assert!(says(&h, "The last pulse of a burst is its end, and no bit.").is_some());
    // F0, the counter, the number, the button and the CRC of the first press.
    let (hex, bits) = (h.state_mut().docs[0].frame_text(0, false), h.state_mut().docs[0].frame_text(0, true));
    assert!(hex.starts_with("F0 1A 40 12 34 56 1C ") && bits.starts_with("1111000000011010"), "{hex} {bits}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Where KAT knows a protocol's frame, its fields have their names, also when nothing in the recording tells them: here only
/// one button was ever pressed. The same frame is drawn on Protocols.
#[test]
fn fields_have_the_names_kat_knows() {
    let dir = temp("named-fields");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("locks.sub");
    std::fs::write(&path, crate::start::presses_of(&[1, 1, 1, 1, 1]).unwrap()).unwrap();
    let mut h = start(vec![path], None);
    click(&mut h, "Bits");
    h.run_steps(5);
    for name in ["Field Remote", "Field Button", "Field Counter"] {
        assert!(h.query_by_label(name).is_some(), "{name} is not among {:?}", h.query_all_by_label_contains("Field ").filter_map(|n| n.accesskit_node().label()).collect::<Vec<_>>());
    }
    click(&mut h, "Field Button");
    assert!(says(&h, "What KAT reads as the button").is_some());
    click(&mut h, "Protocols");
    h.state_mut().shelf.choose("BMW FZV");
    h.run_steps(3);
    assert!(h.query_by_label("Its frame").is_some() && h.query_by_label("The 64 bits KAT's decoder reads.").is_some() && h.query_by_label("Rolling code").is_some());
    h.state_mut().shelf.choose("Honda V6");
    h.run_steps(3);
    assert!(h.query_by_label("Its frame").is_none(), "nothing is made up");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// However many presses a remote has, what is said of it is written once, and not with every drawing.
#[test]
fn a_long_recording_is_told_about_once() {
    let dir = temp("told-once");
    let mut h = start(vec![made(&dir, 400)], None);
    h.run_steps(10);
    let told = |h: &Harness<'static, App>| h.state().docs[0].told.as_ref().map(|t| std::rc::Rc::as_ptr(&t.1)).unwrap();
    let first = told(&h);
    h.run_steps(5);
    click(&mut h, "Overview");
    assert_eq!(told(&h), first);
    click(&mut h, "Next press");
    h.run_steps(5);
    assert_ne!(told(&h), first);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Over the whole library: Waveform and Edit speak of the same bits. What Edit says the decoder reads of a frame is as long
/// as the frame in Waveform's lanes, or it says that it lost its way. Prints the exceptions and what the rest comes to. Run
/// with: `cargo test the_screens_agree -- --ignored --nocapture`.
#[test]
#[ignore = "walks the whole IMPORTS library"]
fn the_screens_agree() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    // (All of it takes minutes: KAT_OPEN is a folder of it.)
    let (mut files, mut dirs) = (Vec::new(), vec![std::env::var_os("KAT_OPEN").map_or_else(|| PathBuf::from("../../IMPORTS"), PathBuf::from)]);
    while let Some(d) = dirs.pop() {
        for path in std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()) {
            if path.is_dir() { dirs.push(path) } else if path.extension().is_some_and(|x| x == "sub") { files.push(path) }
        }
    }
    // The long ones first, so that no thread is left with one at the end.
    files.sort_by_key(|f| std::cmp::Reverse(f.metadata().map_or(0, |m| m.len())));
    let next = AtomicUsize::new(0);
    let [frames, same, near, lost, unplaced, checked, silent] = [const { AtomicUsize::new(0) }; 7];
    // Of the number, the button and the counter: how many the decoder reads, and of how many Waveform says where they are.
    let (read, placed) = ([const { AtomicUsize::new(0) }; 3], [const { AtomicUsize::new(0) }; 3]);
    let add = |n: &AtomicUsize| {
        n.fetch_add(1, Ordering::Relaxed);
    };
    std::thread::scope(|s| {
        for _ in 0..12 {
            s.spawn(|| while let Some(path) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                let Ok(loaded) = crate::doc::load(path, None, None) else { continue };
                let (mut doc, ctx) = (crate::doc::Doc::new(loaded, 0), egui::Context::default());
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                let Some(kinds) = (0..500).find_map(|_| doc.kinds(&ctx)) else { continue };
                let parts = doc.parts(&ctx).unwrap();
                for (k, of) in kinds.iter().enumerate() {
                    let Some(press) = parts[of[0]].press else { continue };
                    let f = doc.rec.press_frame(press).unwrap().clone();
                    let topic = crate::bench::Topic::Kind(k);
                    let Some(Some(mut b)) = (0..2_000).find_map(|_| doc.take_bench(&ctx, topic)) else { continue };
                    let Some(row) = b.columns.presses.iter().find(|(p, _)| *p == of[0]).map(|(_, row)| *row) else { continue };
                    add(&frames);
                    match doc.read_of(&mut b, row) {
                        Some(o) if o.last + 1 - o.first == o.of => add(&same),
                        Some(o) if o.is_whole() => {
                            add(&near);
                            println!("NEAR {} {name}: {} of {}", f.protocol, o.last + 1 - o.first, o.of);
                        }
                        Some(o) => {
                            add(&lost);
                            println!("LOST {} {name}: {} of {}", f.protocol, o.last + 1 - o.first, o.of);
                        }
                        None => {
                            add(&unplaced);
                            let lane = doc.rec.press_copy(press).and_then(|n| doc.line(n)).map(|l| l.frame().len());
                            println!("NONE {} {name}: Waveform has {lane:?}", f.protocol);
                        }
                    }
                    let shown = b.shown();
                    for (n, reads) in [f.signal.serial.is_some(), f.signal.button.is_some(), f.signal.counter.is_some()].into_iter().enumerate() {
                        let kind = [crate::layout::Kind::Serial, crate::layout::Kind::Button, crate::layout::Kind::Counter][n];
                        if reads {
                            add(&read[n]);
                            if shown.iter().any(|x| match x.is { crate::bench::Is::Number(w) => w == n, crate::bench::Is::Laid(i) => b.laid[i].kind == kind, _ => false }) {
                                add(&placed[n]);
                            } else if crate::layout::of(&f.protocol).is_some_and(|w| w.fields.iter().any(|x| x.kind == kind)) {
                                println!("UNNAMED {kind:?} {} {name}: {} of {} presses are whole", f.protocol, b.frames().len(), of.len());
                            }
                        }
                    }
                    if f.check == Some(true) {
                        add(&checked);
                        // Whether Edit has a word on the check: its own, or the decoder's.
                        let by_kat = b.columns.presses.iter().any(|(part, _)| parts[*part].press.and_then(|i| doc.rec.press_frame(i)).is_some_and(|f| f.check.is_some()));
                        if b.checks.is_empty() && !by_kat {
                            add(&silent);
                        }
                    }
                }
            });
        }
    });
    let of = |n: &AtomicUsize| n.load(Ordering::Relaxed);
    println!("{} remotes in recordings: the same bits in {}, a few damaged in {}, lost and said so in {}, no bits lane in {}. A check holds in {}, and Edit is silent about it in {}.", of(&frames), of(&same), of(&near), of(&lost), of(&unplaced), of(&checked), of(&silent));
    println!("The number is named in {} of {}, the button in {} of {}, the counter in {} of {}.", of(&placed[0]), of(&read[0]), of(&placed[1]), of(&read[1]), of(&placed[2]), of(&read[2]));
    assert_eq!(of(&silent), 0);
    // (In a folder of a few it can be less.)
    assert!(of(&frames) < 200 || of(&same) * 10 > (of(&frames) - of(&unplaced)) * 9);
}

/// Pictures of the start page: without a radio, with one and recordings that were open before, and in a small window; and of
/// what is said when nothing was sent, or what was heard was cleared.
#[test]
#[ignore = "draws pictures into KAT_GUI_SHOTS"]
fn shots_of_the_start() {
    let dir = temp("shots-start");
    let _ = std::fs::remove_dir_all(&dir);
    let begin = |discover: fn() -> kat_radio::devices::Discovery, files: Vec<PathBuf>| start_with(Start { files, dir: Some(dir.join("data")), recordings: Some(dir.join("recordings")), radio: How { discover, ..How::default() }, ..Start::default() });
    let mut h = begin(no_radio, Vec::new());
    until_says(&mut h, "No radio is plugged in");
    shot(&mut h, "start-none-mocha");
    click(&mut h, "Live");
    shot(&mut h, "live-none-mocha");
    drop(h);
    drop(begin(no_radio, ["suzuki/suzuki_v0_kd.sub", "honda/2019_honda_civic_ex_lock_x3_unlock_x2.sub", ESCAPE].into_iter().filter_map(library).collect()));
    for flavour in ["mocha", "latte"] {
        let mut h = begin(pretended, Vec::new());
        until_says(&mut h, "deadbeef");
        if flavour == "latte" {
            click(&mut h, "Latte");
        }
        shot(&mut h, &format!("start-{flavour}"));
        h.set_size(egui::vec2(960.0, 620.0));
        shot(&mut h, &format!("small-start-{flavour}"));
        h.set_size(egui::vec2(1440.0, 900.0));
        h.run_steps(5);
        click(&mut h, "Open the example");
        settle(&mut h);
        for (screen, name) in [(Screen::Session, "overview"), (Screen::Capture, "waveform"), (Screen::Analysis, "timing"), (Screen::Reverse, "bits"), (Screen::Edit, "edit")] {
            h.state_mut().screen = screen;
            h.run_steps(20);
            std::thread::sleep(Duration::from_millis(200));
            h.run_steps(5);
            shot(&mut h, &format!("example-{name}-{flavour}"));
        }
        h.state_mut().screen = Screen::Capture;
        click(&mut h, "Press 1: Lock");
        click(&mut h, "Compare");
        click(&mut h, "One burst");
        shot(&mut h, &format!("compare-{flavour}"));
        click(&mut h, "with press 2, Lock");
        click(&mut h, "Another press here");
        shot(&mut h, &format!("compare-menu-{flavour}"));
        h.get_by_label_contains("6. Trunk").click();
        h.run_steps(4);
        h.set_size(egui::vec2(960.0, 620.0));
        shot(&mut h, &format!("small-compare-{flavour}"));
        h.state_mut().screen = Screen::Cars;
        h.run_steps(3);
        h.get_by_label("Find a car").focus();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(2);
        h.get_by_label("Find a car").type_text("toyota rav4");
        shot(&mut h, &format!("small-cars-{flavour}"));
        h.state_mut().screen = Screen::Protocols;
        h.state_mut().shelf.choose("Kia V3");
        h.run_steps(3);
        click(&mut h, "In full");
        shot(&mut h, &format!("small-protocol-{flavour}"));
        h.state_mut().screen = Screen::Capture;
        h.run_steps(3);
        h.set_size(egui::vec2(1440.0, 900.0));
        click(&mut h, "Compare");
        h.key_press(egui::Key::F1);
        shot(&mut h, &format!("keys-{flavour}"));
        click(&mut h, "Close");
        h.state_mut().screen = Screen::Capture;
        h.state_mut().open(&[checked(&dir)]);
        settle(&mut h);
        click(&mut h, "Several, or another");
        h.get_by_label("Which buttons were pressed").type_text("This is my key, the sequence was 3 unlocks, 3 trunks, and 1 lock.");
        shot(&mut h, &format!("naming-{flavour}"));
        click(&mut h, "Name them");
        click(&mut h, "Bits");
        h.run_steps(10);
        shot(&mut h, &format!("named-bits-{flavour}"));
        click(&mut h, "Close checked.sub");
        click(&mut h, "Close example_car_key.sub");
    }
    let radio = How { play: vec![played(&dir, 6)], speed: f64::INFINITY, discover: no_radio, ..How::default() };
    let mut h = start_with(Start { dir: Some(dir.join("other")), recordings: Some(dir.join("recordings")), radio, ..Start::default() });
    listen(&mut h);
    shot(&mut h, "live-mocha");
    click(&mut h, "Clear");
    shot(&mut h, "live-cleared-mocha");
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Pictures of a frame that was changed, and of what leads there, into `KAT_GUI_SHOTS`.
#[test]
#[ignore = "draws pictures into KAT_GUI_SHOTS"]
fn shots_of_a_change() {
    let Some(file) = library("suzuki/suzuki_v0_kd.sub") else { return };
    let (mut h, _sent) = start_sending(file, Some(temp("change")), f64::INFINITY);
    click(&mut h, "Edit and send");
    until(&mut h, "no checksum", &|_| true);
    let since = Instant::now();
    while says(&h, "It holds in").is_none() && since.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    let digit = says(&h, "Digit 4: ").unwrap();
    click(&mut h, &digit);
    h.event(egui::Event::Text("A".into()));
    h.run_steps(30);
    std::thread::sleep(Duration::from_millis(300));
    h.run_steps(5);
    shot(&mut h, "edit-mocha");
    send_now(&mut h);
    until(&mut h, "still sending", &|a| a.radio().shared().sending.is_none());
    click(&mut h, "Latte");
    shot(&mut h, "edit-latte");
    click(&mut h, "Set by hand");
    shot(&mut h, "edit-by-hand");
    click(&mut h, "Back");
    h.set_size(egui::vec2(960.0, 620.0));
    shot(&mut h, "small-edit");
    h.set_size(egui::vec2(1440.0, 900.0));
    click(&mut h, "Mocha");
    for (screen, name) in [(Screen::Capture, "fields-capture"), (Screen::Reverse, "fields-reverse"), (Screen::Remotes, "fields-remotes")] {
        h.state_mut().screen = screen;
        h.run_steps(10);
        shot(&mut h, name);
    }
}

/// A press is saved to a file of its own with the car it is of, opened again, and the car is known on Remotes, with the
/// weaknesses that were published of it.
#[test]
fn a_press_is_saved_as_a_file_of_its_own() {
    let dir = temp("keep");
    let mut h = start(vec![made(&dir, 3)], Some(dir.join("data")));
    click(&mut h, "Save press");
    assert!(h.query_by_label_contains("Save this press of").is_some());
    for (field, text) in [("Year", "2018"), ("Make", "Honda"), ("Model", "Civic")] {
        h.get_by_label(field).focus();
        h.run_steps(2);
        h.get_by_label(field).type_text(text);
        h.run_steps(2);
    }
    click(&mut h, "Save");
    assert!(h.state().keeping.is_none());
    let files = || std::fs::read_dir(dir.join("data/recordings")).map(|d| d.flatten().map(|f| f.path()).collect::<Vec<_>>()).unwrap_or_default();
    let fob = files().pop().expect("no file");
    assert_eq!(fob.file_name().unwrap(), "2018_Honda_Civic_CAME.fob");
    assert!(told(&h, "Saved to").contains("2018_Honda_Civic_CAME.fob"));
    // The remote was not kept, and is not now: nothing is kept unasked.
    assert!(!h.state().library.is_kept(&h.state().library.remotes[0].key()));

    h.state_mut().open(std::slice::from_ref(&fob));
    settle(&mut h);
    let doc = &h.state().docs[1];
    assert_eq!((doc.rec.presses.len(), doc.rec.about.as_ref().and_then(|a| a.year)), (1, Some(2018)));
    assert_eq!(doc.rec.press_frame(0).unwrap().signal, h.state().docs[0].rec.press_frame(0).unwrap().signal);
    assert!(h.query_by_label("2018 Honda Civic").is_some(), "Capture says of which car it is");
    click(&mut h, "Remotes");
    let of_fob = h.state().library.remotes.iter().find(|r| !r.car.is_empty()).unwrap().key();
    h.state_mut().desk.choose(of_fob, None);
    h.run_steps(3);
    assert!(h.query_by_label("CVE-2022-27254").is_some() && h.query_by_label("CVE-2019-20626").is_some());

    // For a Flipper: the pulses, or the frame alone. The name can be typed, and no file is written over.
    h.state_mut().screen = Screen::Capture;
    h.state_mut().active = 0;
    h.run_steps(2);
    for (format, name) in [("Flipper RAW", "mine"), ("Flipper key", "mine")] {
        click(&mut h, "Save press");
        click(&mut h, format);
        assert!(h.query_by_label("Year").is_none(), "a .sub says nothing of the car");
        h.get_by_label("File name").focus();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.get_by_label("File name").type_text(name);
        h.run_steps(2);
        click(&mut h, "Save");
    }
    let mut names: Vec<String> = files().iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(&names[1..], ["mine.sub", "mine_2.sub"]);
    let kinds: Vec<bool> = ["mine.sub", "mine_2.sub"].iter().map(|n| kat_core::recording::open(&dir.join("data/recordings").join(n)).unwrap().kind == kat_core::recording::Kind::Key).collect();
    assert_eq!(kinds, [false, true]);
    // Escape closes it.
    click(&mut h, "Save press");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().keeping.is_none() && files().len() == 3);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A press that was just heard is saved with its raw samples and the time it was heard at.
#[test]
fn a_press_that_was_just_heard_is_saved_whole() {
    let dir = temp("whole");
    let radio = How { play: vec![played(&dir, 3)], speed: f64::INFINITY, discover: no_radio, ..How::default() };
    let mut h = start_with(Start { dir: Some(dir.join("data")), recordings: Some(dir.join("recordings")), radio, ..Start::default() });
    listen(&mut h);
    click(&mut h, "Look at it all");
    click(&mut h, "Waveform");
    assert_eq!(h.state().docs[0].press(), Some(2), "the press Live tells about");
    click(&mut h, "Save press");
    click(&mut h, "Save");
    let file = std::fs::read_dir(dir.join("recordings")).unwrap().flatten().next().expect("no file").path();
    let c = kat_core::export::fob::import_fob(&file, 0).unwrap();
    let at = h.state().docs[0].rec.presses[h.state().docs[0].press().unwrap()].start_us;
    assert_eq!(c.timestamp, h.state().radio().shared().air.time_of(at).to_utc());
    let iq = c.iq.expect("its raw samples are missing");
    assert!(iq.format == "cs8" && iq.sample_rate == 250_000 && iq.samples.len() > 20_000, "{} bytes", iq.samples.len());
    // From an IQ file as well.
    h.state_mut().open(&[dir.join("fob_433920000Hz_250000sps.cs8")]);
    settle(&mut h);
    click(&mut h, "Save press");
    click(&mut h, "Save");
    let saved: Vec<PathBuf> = std::fs::read_dir(dir.join("recordings")).unwrap().flatten().map(|f| f.path()).filter(|p| *p != file).collect();
    assert!(kat_core::export::fob::import_fob(&saved[0], 0).unwrap().iq.is_some_and(|iq| iq.samples.len() > 20_000));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// From a frame to what KAT knows of its protocol, to another protocol, and to the remotes that use it.
#[test]
fn protocols_are_looked_up() {
    let dir = temp("protocols");
    let mut h = start(vec![made(&dir, 2)], None);
    std::fs::remove_dir_all(&dir).unwrap();
    let name = h.state().docs[0].rec.press_frame(0).unwrap().protocol.clone();
    click(&mut h, &format!("About the protocol {name}"));
    assert_eq!(h.state().screen, Screen::Protocols);
    assert!(h.query_by_label("None that KAT knows").is_some(), "CAME has no checksum");
    let remote = h.state().library.remotes[0].title().to_string();
    click(&mut h, &format!("Show the remote {remote}"));
    assert_eq!(h.state().screen, Screen::Remotes);
    click(&mut h, "Protocols");
    h.get_by_label("Find a protocol").focus();
    h.run_steps(2);
    h.get_by_label("Find a protocol").type_text("mazda v2");
    h.run_steps(3);
    click(&mut h, "Mazda V2, Mazda");
    assert!(h.query_by_label("KAT checks it").is_some() && h.query_by_label("315, 433.92 MHz").is_some());
    assert!(h.query_by_label("CVE-2022-36945").is_some());
    click(&mut h, "Others");
    assert!(h.query_by_label("No protocol is called so").is_some());
}

/// The key files, in a folder made here: the program itself is not given any in the tests, which share one set of keys.
#[test]
fn key_files_are_listed_and_a_key_is_added() {
    let dir = temp("keys");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("jlr_keys"), "00112233445566778899AABBCCDDEEFF:The Jaguar\nnonsense\n").unwrap();
    let mut h = start(vec![], None);
    click(&mut h, "Settings");
    assert!(h.query_by_label("KAT-GUI was started without a folder for keys.").is_some());
    h.state_mut().keys = crate::settings::Desk::new(Some(dir.clone()));
    h.run_steps(3);
    assert!(h.query_by_label_contains("The files have changed").is_none());
    h.get_by_label("Jaguar and Land Rover car keys, jlr_keys, 1 key, 1 line is wrong").click();
    h.run_steps(3);
    assert!(h.query_by_label("The Jaguar").is_some() && h.query_by_label("Line 2 cannot be read.").is_some());
    // Nothing on the screen shows a key.
    assert!(h.query_by_label_contains("00112233").is_none());
    for (line, told) in [("12", "This is not a line for jlr_keys"), ("FFEEDDCCBBAA99887766554433221100:Another", "It is in jlr_keys now.")] {
        h.get_by_label("Add a line").focus();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.get_by_label("Add a line").type_text(line);
        h.run_steps(3);
        h.get_by_label("Add it").click();
        h.run_steps(3);
        assert!(h.query_by_label_contains(told).is_some(), "{told}");
    }
    assert!(h.query_by_label("Another").is_some() && h.query_by_label_contains("The files have changed").is_some());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Pictures of the screens these tests are about, into `KAT_GUI_SHOTS`.
/// The panel that sends a remote's codes, a key that was saved, and the window that makes a remote.
#[test]
#[ignore = "draws pictures into KAT_GUI_SHOTS"]
fn shots_of_codes() {
    let dir = temp("shots-codes");
    let Some(file) = library(ESCAPE) else { return };
    for (flavour, colours) in [("mocha", None), ("latte", Some("Latte"))] {
        let (mut h, sent) = start_sending(file.clone(), Some(dir.join(flavour)), f64::INFINITY);
        if let Some(c) = colours {
            click(&mut h, c);
        }
        click(&mut h, "Edit and send");
        h.state_mut().docs[0].go_to(4);
        h.run_steps(4);
        until_says(&mut h, "After press 10");
        h.run_steps(20);
        shot(&mut h, &format!("codes-newest-{flavour}"));
        send_code(&mut h, &sent, "Send next code");
        until_says(&mut h, "After the code sent");
        h.run_steps(20);
        shot(&mut h, &format!("codes-sent-{flavour}"));
        click(&mut h, "Remotes");
        h.run_steps(10);
        shot(&mut h, &format!("remotes-{flavour}"));
        h.query_all_by_label("New remote").next().unwrap().click();
        h.run_steps(10);
        shot(&mut h, &format!("make-{flavour}"));
        h.get_by_label("Find a type").focus();
        h.run_steps(2);
        h.get_by_label("Find a type").type_text("o-code");
        h.run_steps(10);
        shot(&mut h, &format!("make-not-{flavour}"));
        click(&mut h, "Cancel");
        let key = dir.join(format!("Garage-{flavour}.sub"));
        std::fs::write(&key, gate_remote(&[]).0).unwrap();
        h.state_mut().open(&[key]);
        settle(&mut h);
        h.state_mut().screen = Screen::Edit;
        until_says(&mut h, "After the code in the file");
        h.run_steps(20);
        shot(&mut h, &format!("saved-key-{flavour}"));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "draws pictures into KAT_GUI_SHOTS"]
fn shots_of_what_kat_knows() {
    let Some(file) = library("honda/2019_honda_civic_ex_lock_x3_unlock_x2.sub") else { return };
    let mut h = start(vec![file], Some(temp("knows")));
    for flavour in ["mocha", "latte"] {
        h.state_mut().screen = Screen::Capture;
        h.run_steps(5);
        click(&mut h, "Save press");
        shot(&mut h, &format!("keep-{flavour}"));
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
        let library = &mut h.state_mut().library;
        library.edit(0, |r| {
            r.name = "2019 Honda Civic EX".into();
            r.car = crate::library::Car { year: "2019".into(), make: "Honda".into(), model: "Civic".into(), region: "NA".into() };
        });
        click(&mut h, "Remotes");
        shot(&mut h, &format!("car-{flavour}"));
        click(&mut h, "Protocols");
        for (car, stem) in [("2010 ford escape", "cars-ford"), ("honda civic", "cars-civic"), ("volkswagen", "cars-vw"), ("", "cars")] {
            h.state_mut().screen = Screen::Cars;
            h.run_steps(3);
            h.get_by_label("Find a car").focus();
            h.run_steps(2);
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
            h.key_press(egui::Key::Backspace);
            h.run_steps(2);
            h.get_by_label("Find a car").type_text(car);
            h.run_steps(4);
            shot(&mut h, &format!("{stem}-{flavour}"));
        }
        h.state_mut().shelf.choose("Ford V0");
        h.state_mut().screen = Screen::Protocols;
        h.run_steps(3);
        click(&mut h, "In full");
        shot(&mut h, &format!("protocol-full-{flavour}"));
        h.state_mut().shelf.choose("PSA");
        h.run_steps(3);
        click(&mut h, "In full");
        shot(&mut h, &format!("protocol-full-psa-{flavour}"));
        for (name, stem) in [("Honda V5", "protocol"), ("Security+ 2.0", "protocol-gate"), ("BMW FZV", "protocol-frame")] {
            h.state_mut().shelf.choose(name);
            shot(&mut h, &format!("{stem}-{flavour}"));
        }
        click(&mut h, "Settings");
        shot(&mut h, &format!("settings-none-{flavour}"));
        if flavour == "mocha" {
            let ctx = h.ctx.clone();
            h.state_mut().set_flavour(&ctx, crate::theme::Flavour::Latte);
        }
    }
    h.set_size(egui::vec2(960.0, 620.0));
    for (screen, name) in [(Screen::Protocols, "small-protocols"), (Screen::Settings, "small-settings"), (Screen::Remotes, "small-car")] {
        h.state_mut().screen = screen;
        shot(&mut h, name);
    }
    h.state_mut().screen = Screen::Capture;
    h.run_steps(2);
    click(&mut h, "Save press");
    shot(&mut h, "small-keep");
    // The key files with something in them, made up.
    let dir = temp("knows-keys");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("keeloq_mfcodes_user"), "0011223344556677:1:Somebody\n8899AABBCCDDEEFF:6:BF_1234567\n").unwrap();
    std::fs::write(dir.join("jlr_keys"), "00112233445566778899AABBCCDDEEFF:The Jaguar\nnonsense\n").unwrap();
    std::fs::write(dir.join("hitag2_keys.txt"), "12345678 001122334455 3 -\n").unwrap();
    let mut h = start(vec![], None);
    click(&mut h, "Settings");
    h.state_mut().keys = crate::settings::Desk::new(Some(dir.clone()));
    h.run_steps(3);
    h.get_by_label("KeeLoq keys of manufacturers, keeloq_mfcodes_user, 2 keys").click();
    shot(&mut h, "settings-mocha");
    click(&mut h, "Latte");
    h.get_by_label("Jaguar and Land Rover car keys, jlr_keys, 1 key, 1 line is wrong").click();
    shot(&mut h, "settings-latte");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `KAT_GUI_SHOTS=<folder> KAT_GUI_IQ=<recording>:<recording>`: Live and Waterfall with as many radios.
#[test]
#[ignore = "draws pictures into KAT_GUI_SHOTS"]
fn shots_of_several_radios() {
    let Some(all) = std::env::var_os("KAT_GUI_IQ") else { return };
    let play: Vec<PathBuf> = std::env::split_paths(&all).collect();
    let many = play.len();
    let radio = How { play, speed: f64::INFINITY, discover: no_radio, ..How::default() };
    let mut h = start_with(Start { radio, ..Start::default() });
    until(&mut h, "they are still playing", &|a| a.radios.all.iter().all(|u| u.state() == State::Off && u.radio.shared().air.now_us > 0));
    for flavour in ["mocha", "latte"] {
        shot(&mut h, &format!("radios-{many}-{flavour}"));
        h.state_mut().screen = Screen::Waterfall;
        shot(&mut h, &format!("radios-{many}-waterfall-{flavour}"));
        h.state_mut().screen = Screen::Live;
        h.run_steps(2);
        if flavour == "mocha" {
            click(&mut h, "Latte");
        }
    }
    h.set_size(egui::vec2(960.0, 620.0));
    shot(&mut h, &format!("small-radios-{many}"));
}

/// `KAT_OPEN=<folder>`: import every recording in it, and time the Remotes screen with all of them.
#[test]
#[ignore = "reads what KAT_OPEN holds"]
fn a_whole_library() {
    let Some(folder) = std::env::var_os("KAT_OPEN").map(PathBuf::from) else { return };
    let dir = temp("library");
    let _ = std::fs::remove_dir_all(&dir);
    let mut h = start(vec![], Some(dir.clone()));
    h.state_mut().screen = Screen::Remotes;
    let since = Instant::now();
    h.state_mut().library.import(vec![folder]);
    while h.state().library.importing().is_some() {
        std::thread::sleep(Duration::from_millis(30));
        h.step();
    }
    println!("{} ({:.1} s)", told(&h, "Read "), since.elapsed().as_secs_f64());
    let time = |h: &mut Harness<'static, App>, what: &str| {
        let since = Instant::now();
        h.run_steps(20);
        println!("{what}: {:.1} ms a frame", since.elapsed().as_secs_f64() * 50.0);
    };
    time(&mut h, "all of them");
    let remotes = &h.state().library.remotes;
    let many = (0..remotes.len()).max_by_key(|&i| remotes[i].order().len()).unwrap();
    println!("the most presses: {} {}", remotes[many].order().len(), remotes[many].protocol);
    for r in remotes {
        let (all, listed) = (r.sources.iter().map(|s| s.presses.len()).sum::<usize>(), r.order().len());
        let as_sent = r.sources.iter().flat_map(|s| &s.presses).filter(|p| p.as_sent).count();
        // Bits that stay the same while the counter moves are not the frame's.
        let presses: Vec<_> = r.order().into_iter().filter_map(|at| r.get(at)).collect();
        let still = presses.windows(2).filter(|w| w[0].is_like(w[1]) && w[0].counter != w[1].counter && w[0].frame == w[1].frame).count();
        if still > 0 {
            println!("STILL {}|{still} of {}|{:?}", r.protocol, presses.len(), presses.iter().take(4).collect::<Vec<_>>());
        }
        println!("REMOTE {}|{} recordings|{all} presses|{listed} listed|{as_sent} as sent|{}|{}|{} pulses|{}", r.protocol, r.sources.len(), r.how.signal, r.how.coding, r.how.burst.len(), crate::library::frame(&r.how));
    }
    let key = remotes[many].key();
    h.state_mut().desk.choose(key, None);
    time(&mut h, "the one with the most presses");
    let since = Instant::now();
    h.state_mut().library.save(true).unwrap();
    println!("written in {:.0} ms", since.elapsed().as_secs_f64() * 1e3);
    let sizes: Vec<u64> = std::fs::read_dir(dir.join("remotes")).unwrap().flatten().map(|f| f.metadata().unwrap().len()).collect();
    println!("{} files, {} KB, the largest {} KB", sizes.len(), sizes.iter().sum::<u64>() / 1024, sizes.iter().max().unwrap() / 1024);
    let since = Instant::now();
    let mut h = start(vec![], Some(dir.clone()));
    while h.state().is_busy() {
        std::thread::sleep(Duration::from_millis(2));
        h.step();
    }
    println!("read again in {:.0} ms", since.elapsed().as_secs_f64() * 1e3);
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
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
    until(h, "still playing", &|a| a.radio().shared().state == State::Off && a.radio().shared().air.now_us > 0);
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

/// With a HackRF plugged in: a frame made up here goes out on 915 MHz, at the lowest strength and for less than a second in
/// all: while the radio listens, which goes on afterwards, stopped before its end, and with the radio off.
#[test]
#[ignore = "transmits"]
fn a_real_radio_sends() {
    let dir = temp("sends");
    let mut h = start_with(Start { files: vec![checked(&dir)], ..Start::default() });
    h.state_mut().radio_mut().find();
    until(&mut h, "no radio found", &|a| a.radio().shared().found.is_some() && !a.radio().shared().looking);
    let radio = h.state().radio().choice();
    println!("found {:?}", radio.as_ref().map(|c| c.name()));
    assert!(radio.is_some_and(|c| c.kind() == Some(kat_radio::devices::RadioKind::HackRf)));
    h.state_mut().radio_mut().tuning.power = crate::radio::Power { vga: 0, amp: false };
    click(&mut h, "Edit and send");
    h.run_steps(3);
    let set = |h: &mut Harness<'static, App>, times: u32| {
        let a = h.state_mut().docs[0].attempts.values_mut().next().unwrap();
        (a.frequency, a.times, a.pause_ms) = ("915".into(), times, 100);
        h.run_steps(3);
    };
    let rows = |h: &Harness<'static, App>| h.state().radio().shared().air.rows.as_ref().map_or(0, |r| r.count);
    let send = |h: &mut Harness<'static, App>, stop_after: Option<f32>| {
        let began = Instant::now();
        click(h, "Send this frame");
        if let Some(share) = stop_after {
            until(h, "it is not on the air", &|a| a.radio().shared().sending.as_ref().is_none_or(|s| s.0.share() > share));
            click(h, "Stop sending");
        }
        until(h, "it is still being sent", &|a| a.radio().shared().sending.is_none());
        let s = h.state().radio().shared();
        println!("{:?} in all; {:?}; trouble {:?}", began.elapsed(), s.sent.last().map(|s| (s.end_us - s.start_us, s.stopped, s.frequency)), s.trouble);
        assert!(s.trouble.is_empty());
        drop(s);
        assert!(h.state().told().is_empty(), "{:?}", h.state().told());
    };
    // The radio is off: it is opened for this, and closed.
    set(&mut h, 1);
    send(&mut h, None);
    assert_eq!(h.state().radio().shared().state, State::Off);
    // It listens, sends, and listens again.
    h.state_mut().radio_mut().toggle();
    until(&mut h, "it did not start", &|a| a.radio().shared().state == State::On && a.radio().shared().air.rows.as_ref().is_some_and(|r| r.count > 60));
    send(&mut h, None);
    let (before, since) = (rows(&h), Instant::now());
    until(&mut h, "it does not listen any more", &|a| a.radio().shared().air.rows.as_ref().is_some_and(|r| r.count > before + 60));
    println!("60 rows of spectrum {:?} after that", since.elapsed());
    set(&mut h, 20);
    send(&mut h, Some(0.005));
    assert!(h.state().radio().shared().sent.last().unwrap().stopped);
    let before = rows(&h);
    until(&mut h, "it does not listen any more", &|a| a.radio().shared().air.rows.as_ref().is_some_and(|r| r.count > before + 60));
    {
        let s = h.state().radio().shared();
        let heard: Vec<_> = s.air.rows.as_ref().unwrap().kept().map(|n| *s.air.rows.as_ref().unwrap().row(n).0).collect();
        assert!(heard.windows(2).all(|w| w[0].end_us <= w[1].start_us + 3), "time went back");
        assert!(s.sent[1..].iter().all(|x| heard.iter().all(|r| r.end_us <= x.start_us + 20_000 || r.start_us + 20_000 >= x.end_us)), "it heard while it sent");
    }
    h.state_mut().radio_mut().toggle();
    until(&mut h, "it did not stop", &|a| a.radio().shared().state == State::Off);
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// With a HackRF or an RTL-SDR plugged in: `cargo test real_radio -- --ignored --nocapture`. It listens on
/// two frequencies, records, and stops.
#[test]
#[ignore]
fn a_real_radio() {
    let dir = temp("radio");
    let mut h = start_with(Start { recordings: Some(dir.clone()), ..Start::default() });
    until(&mut h, "no radio found", &|a| a.radio().shared().found.is_some() && !a.radio().shared().looking);
    println!("found {:?}", h.state().radio().choice().map(|c| c.name()));
    click(&mut h, "Live");
    click(&mut h, "Start");
    until(&mut h, "it did not start", &|a| a.radio().shared().state == State::On && a.radio().shared().air.now_us > 0);
    let listen = |h: &mut Harness<'static, App>, seconds: u64| {
        let (from, since, mut slowest) = (h.state().radio().shared().air.now_us, Instant::now(), Duration::ZERO);
        while since.elapsed() < Duration::from_secs(seconds) {
            let began = Instant::now();
            h.step();
            slowest = slowest.max(began.elapsed());
            std::thread::sleep(Duration::from_millis(15));
        }
        let s = h.state().radio().shared();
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
    until(&mut h, "it did not retune", &|a| a.radio().shared().air.tuned_hz == Some(868_350_000));
    listen(&mut h, 2);
    click(&mut h, "Waterfall");
    click(&mut h, "433.920");
    until(&mut h, "it did not retune", &|a| a.radio().shared().air.tuned_hz == Some(433_920_000));
    click(&mut h, "Record IQ");
    until(&mut h, "it did not record", &|a| a.radio().shared().recording.as_ref().is_some_and(|r| r.bytes > 0));
    listen(&mut h, 3);
    shot(&mut h, "radio-waterfall");
    h.query_by_label_contains("Stop, ").unwrap().click();
    until(&mut h, "the recording did not open", &|a| a.docs.len() == 1);
    let doc = &h.state().docs[0];
    println!("recorded {} s, {} bursts, {}", doc.rec.length_us() as f64 / 1e6, doc.rec.bursts.len(), doc.rec.name);
    assert!(doc.rec.length_us() > 2_500_000);
    // And what came in since it is on this frequency, though nothing was recording: that takes no sample from the radio.
    let seconds = h.state().radio().shared().last.seconds();
    let began = Instant::now();
    click(&mut h, &format!("Save last {seconds} s"));
    listen(&mut h, 2);
    until(&mut h, "the last seconds did not open", &|a| a.docs.len() == 2);
    let doc = &h.state().docs[1];
    println!("saved the last {seconds} s: {} s, {}, open after {:?}", doc.rec.length_us() as f64 / 1e6, doc.rec.name, began.elapsed());
    assert!(doc.rec.length_us() / 1_000_000 >= seconds && doc.rec.name.contains("rx433920000Hz"));
    click(&mut h, "Show it");
    click(&mut h, "Overview");
    settle(&mut h);
    shot(&mut h, "radio-session");
    click(&mut h, "Stop");
    until(&mut h, "it did not stop", &|a| a.radio().shared().state == State::Off);
    {
        let s = h.state().radio().shared();
        println!("{} bursts, {} presses, trouble {:?}", s.air.live.recording().bursts.len(), s.air.live.recording().presses.len(), s.trouble);
    }
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// With a HackRF plugged in: *Listen*, on Cars, starts it on the two frequencies of a key in turn, and for the next car it goes to
/// the one frequency of that. It only listens.
#[test]
#[ignore = "listens with the HackRF that is plugged in"]
fn a_real_radio_for_a_car() {
    let mut h = start_with(Start::default());
    until(&mut h, "no radio found", &|a| a.radio().shared().found.is_some() && !a.radio().shared().looking);
    println!("found {:?}", h.state().radio().choice().map(|c| c.name()));
    let find = |h: &mut Harness<'static, App>, car: &str| {
        h.state_mut().screen = Screen::Cars;
        h.run_steps(3);
        h.get_by_label("Find a car").focus();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(2);
        h.get_by_label("Find a car").type_text(car);
        h.run_steps(4);
        h.query_all_by_label("Listen").next().expect("nothing to listen for").click();
        h.run_steps(4);
    };
    find(&mut h, "2022 toyota highlander");
    for hz in [312_100_000, 314_350_000, 312_100_000] {
        until(&mut h, "it does not go there", &|a| a.radio().shared().state == State::On && a.radio().shared().air.tuned_hz == Some(hz));
        println!("on {hz}");
    }
    find(&mut h, "2010 ford escape");
    until(&mut h, "it did not stay on one", &|a| a.radio().shared().air.tuned_hz == Some(315_000_000));
    let from = Instant::now();
    while from.elapsed() < Duration::from_secs(2) {
        h.step();
        std::thread::sleep(Duration::from_millis(15));
        assert_eq!(h.state().radio().shared().air.tuned_hz, Some(315_000_000));
    }
    println!("{:?}; {} s of samples kept", h.state().told(), h.state().radio().shared().last.seconds());
    assert!(h.state().radio().shared().trouble.is_empty() && h.state().radio().shared().last.seconds() >= 1);
    h.state_mut().radio_mut().toggle();
    until(&mut h, "it did not stop", &|a| a.radio().shared().state == State::Off);
}

/// With a HackRF plugged in: it goes on listening without a gap while another radio is looked for, while a recording is played
/// beside it as a second radio, and when that is taken away; a second one cannot have it. It only listens.
#[test]
#[ignore]
fn a_real_radio_beside_another() {
    let dir = temp("beside");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = start_with(Start { recordings: Some(dir.clone()), ..Start::default() });
    until(&mut h, "no radio found", &|a| a.radio().choice().is_some() && !a.radio().shared().looking);
    click(&mut h, "Live");
    click(&mut h, "Start");
    until(&mut h, "it did not start", &|a| a.radio().shared().state == State::On && a.radio().shared().air.now_us > 0);
    let from = h.state().radio().shared().air.now_us;
    let run = |h: &mut Harness<'static, App>, ms: u64| {
        let since = Instant::now();
        while since.elapsed() < Duration::from_millis(ms) {
            h.step();
            std::thread::sleep(Duration::from_millis(15));
        }
    };
    run(&mut h, 1_000);
    for _ in 0..3 {
        click(&mut h, "Add radio");
        until(&mut h, "still looking", &|a| a.radios.all.iter().all(|u| !u.radio.shared().looking));
        // There is no other: it cannot be had twice.
        h.state_mut().radios.toggle(false);
        run(&mut h, 400);
        println!("{:?}", h.state().told());
        click(&mut h, "Remove");
        run(&mut h, 400);
    }
    let s = h.state().radios.all[0].radio.shared();
    assert!(!h.state().radios.several() && s.state == State::On && s.trouble.is_empty());
    let rows = s.air.rows.as_ref().unwrap();
    let at: Vec<_> = rows.kept().map(|n| *rows.row(n).0).filter(|r| r.start_us >= from).collect();
    println!("{} rows over {:.2} s", at.len(), (at[at.len() - 1].end_us - at[0].start_us) as f64 / 1e6);
    assert!(at.windows(2).all(|w| w[0].end_us.abs_diff(w[1].start_us) < 3), "a gap");
    drop(s);
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// With a HackRF plugged in: started and stopped over and over, tuned in haste, every gain, taken by another program, and
/// lost and found again (`KAT_USB_RESET`: a command that resets its USB port). It only listens.
#[test]
#[ignore]
fn a_real_radio_in_hard_use() {
    let mut h = start_with(Start::default());
    let trouble = |h: &Harness<'static, App>| h.state().told();
    let on = |a: &App| a.radio().shared().state == State::On;
    let off = |a: &App| a.radio().shared().state == State::Off;
    until(&mut h, "no radio found", &|a| a.radio().shared().found.is_some() && !a.radio().shared().looking);
    click(&mut h, "Live");
    let mut waits = Vec::new();
    for _ in 0..8 {
        let before = h.state().radio().shared().air.now_us;
        let since = Instant::now();
        click(&mut h, "Start");
        until(&mut h, "it did not start", &|a| on(a) && a.radio().shared().air.now_us > before);
        waits.push(since.elapsed().as_millis());
        click(&mut h, "Stop");
        until(&mut h, "it did not stop", &off);
    }
    println!("8 starts, first samples after {waits:?} ms, {:?}", trouble(&h));
    click(&mut h, "Start");
    until(&mut h, "it did not start", &on);
    let run = |h: &mut Harness<'static, App>, ms: u64| {
        let since = Instant::now();
        while since.elapsed() < Duration::from_millis(ms) {
            h.step();
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    // As when a finger drags a frequency.
    let mut f = 300_000_000;
    for _ in 0..60 {
        f = 300_000_000 + (f - 300_000_000 + 217_310_000) % 628_000_000;
        h.state_mut().radio_mut().tuning.frequency = f;
        h.state().radio().tuned();
        run(&mut h, 40);
    }
    until(&mut h, "it did not follow", &|a| a.radio().shared().air.tuned_hz == Some(f));
    println!("60 frequencies in haste, at {f} Hz now, {:?}", trouble(&h));
    h.state_mut().radio_mut().tuning.frequency = 433_920_000;
    for (lna, vga, amp) in [(0, 0, false), (0, 20, false), (24, 20, false), (40, 20, false), (40, 40, false), (40, 62, false), (24, 20, true), (24, 20, false)] {
        let t = &mut h.state_mut().radio_mut().tuning;
        (t.lna, t.vga, t.amp) = (lna, vga, amp);
        h.state().radio().tuned();
        run(&mut h, 900);
        let s = h.state().radio().shared();
        let rows = s.air.rows.as_ref().unwrap();
        println!("LNA {lna}, VGA {vga}, amplifier {amp}: noise {:.1} dB, cut off {:.4}", rows.quiet_db(), rows.row(rows.count - 1).0.clipped);
    }
    if let Ok(reset) = std::env::var("KAT_USB_RESET") {
        let words: Vec<&str> = reset.split_whitespace().collect();
        let done = std::process::Command::new(words[0]).args(&words[1..]).output().unwrap();
        println!("{}", String::from_utf8_lossy(&done.stdout).trim());
        until(&mut h, "it did not notice", &off);
        println!("lost: {:?}", trouble(&h));
        std::thread::sleep(Duration::from_secs(2));
        h.state().radio().find();
        until(&mut h, "it was not found again", &|a| !a.radio().shared().looking);
        println!("found {:?}", h.state().radio().choice().map(|c| c.kind()));
    } else {
        click(&mut h, "Stop");
        until(&mut h, "it did not stop", &off);
    }
    // Another program has it.
    let mut other = std::process::Command::new("hackrf_transfer").args(["-r", "/dev/null", "-f", "433920000", "-s", "2000000"]).stderr(std::process::Stdio::null()).stdout(std::process::Stdio::null()).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(1_500));
    click(&mut h, "Start");
    until(&mut h, "it did not give up", &off);
    println!("taken: {:?}", trouble(&h));
    other.kill().unwrap();
    other.wait().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    click(&mut h, "Start");
    let before = h.state().radio().shared().air.now_us;
    until(&mut h, "it did not start again", &|a| on(a) && a.radio().shared().air.now_us > before + 300_000);
    click(&mut h, "Stop");
    until(&mut h, "it did not stop", &off);
    println!("works again, {:?}", trouble(&h));
}

/// `KAT_SECONDS=<n>` with a radio plugged in: it listens that long, and says what was lost and how much memory it took.
#[test]
#[ignore]
fn a_real_radio_for_long() {
    let seconds: u64 = std::env::var("KAT_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(60);
    let memory = || std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with("VmRSS")).map(str::to_string)).unwrap_or_default();
    let mut h = start_with(Start::default());
    until(&mut h, "no radio found", &|a| a.radio().shared().found.is_some() && !a.radio().shared().looking);
    click(&mut h, "Live");
    click(&mut h, "Start");
    until(&mut h, "it did not start", &|a| a.radio().shared().state == State::On && a.radio().shared().air.now_us > 0);
    let (from, since) = (h.state().radio().shared().air.now_us, Instant::now());
    let (mut seen, mut last_end, mut gaps, mut steps) = (0u64, None::<u64>, 0, 0u64);
    for part in 0.. {
        while since.elapsed().as_secs() < ((part + 1) * 30).min(seconds) {
            h.step();
            // Drawn now and then, as a window is: what it uploads to the graphics card piles up otherwise.
            steps += 1;
            if steps.is_multiple_of(30) {
                h.render().unwrap();
            }
            std::thread::sleep(Duration::from_millis(15));
            let s = h.state().radio().shared();
            let rows = s.air.rows.as_ref().unwrap();
            for n in seen.max(rows.kept().start)..rows.count {
                let r = rows.row(n).0;
                gaps += usize::from(last_end.is_some_and(|e| e.abs_diff(r.start_us) > 3));
                last_end = Some(r.end_us);
            }
            seen = rows.count;
        }
        let s = h.state().radio().shared();
        let (heard, rec) = (s.air.now_us - from, s.air.live.recording());
        println!("after {:.0} s: {:.4} s heard in a second, {gaps} gaps, {} bursts, {} presses, {}, {:?}", since.elapsed().as_secs_f64(), heard as f64 / since.elapsed().as_micros() as f64, rec.bursts.len(), rec.presses.len(), memory(), s.trouble);
        if since.elapsed().as_secs() >= seconds {
            break;
        }
    }
}

#[test]
fn what_a_radio_hears_is_shown_and_can_be_looked_at() {
    let dir = temp("live");
    let play = played(&dir, 3);
    let radio = How { play: vec![play], speed: f64::INFINITY, discover: no_radio, ..How::default() };
    let mut h = start_with(Start { dir: Some(dir.join("data")), recordings: Some(dir.join("recordings")), radio, ..Start::default() });
    assert_eq!(h.state().screen, Screen::Live, "without a file it starts with the radio");
    listen(&mut h);
    assert_eq!(h.state().radio().wanted, "", "the radio to use next time is still the last real one");
    {
        let s = h.state().radio().shared();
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
    assert_eq!(h.state().radios.front().sight.chosen, Some(1));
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
    // Opened again, it is the recording that is open already.
    let (saved, open) = (dir.join("recordings").join(&doc.rec.name), h.state().docs.len());
    h.state_mut().open(&[saved]);
    settle(&mut h);
    assert_eq!(h.state().docs.len(), open);
    // The same presses in the waterfall, and in the list beside it.
    click(&mut h, "Live");
    click(&mut h, "Waterfall");
    click(&mut h, "Go to press 1: CAME");
    assert_eq!(h.state().radios.front().sight.chosen, Some(0));
    click(&mut h, "Press 2, CAME");
    assert_eq!(h.state().radios.front().sight.chosen, Some(1));
    let docs = h.state().docs.len();
    click(&mut h, "Look at it all");
    assert!(h.state().screen == Screen::Session && h.state().docs.len() == docs + 1 && h.state().docs[docs].is_live());
    click(&mut h, "Live");
    assert_eq!(h.state().screen, Screen::Waterfall, "the radio is looked at as it was before");
    let row = h.get_by_label("Press 1, CAME").rect().center();
    double_click(&mut h, row);
    assert!(h.state().screen == Screen::Capture && h.state().docs.len() == docs + 1, "the same tab again");
    assert_eq!(h.state().docs[docs].press(), Some(0));
    click(&mut h, "Live");
    click(&mut h, "125 kHz");
    assert_eq!(h.state().radios.front().sight.zoom, 2.0);
    for _ in 0..h.state().docs.len() {
        let name = h.state().docs[0].rec.name.clone();
        click(&mut h, &format!("Close {name}"));
    }
    assert!(h.state().docs.is_empty() && h.state().screen == Screen::Waterfall);
    click(&mut h, "Timeline");
    // It is saved: when it is forgotten here, nothing is lost.
    click(&mut h, "Clear");
    assert!(h.state().radio().shared().air.live.recording().presses.is_empty() && h.query_by_label("Nothing heard yet").is_some());
    assert!(h.query_by_label_contains("Cleared: ").is_none());
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A Flipper gives pulses only.
/// Two radios at once, each played a recording of its own: what they hear is kept apart, and looked at one by one.
#[test]
fn several_radios_listen_at_once() {
    let dir = temp("several");
    let first = played(&dir, 3);
    let second = dir.join("fob_315000000Hz_250000sps.cs8");
    std::fs::rename(played(&dir.join("other"), 2), &second).unwrap();
    let radio = How { play: vec![first, second], speed: f64::INFINITY, discover: no_radio, ..How::default() };
    let mut h = start_with(Start { dir: Some(dir.join("data")), recordings: Some(dir.join("recordings")), radio, ..Start::default() });
    let heard = |a: &App| a.radios.all.iter().map(|u| u.radio.shared().air.live.recording().presses.len()).collect::<Vec<_>>();
    until(&mut h, "they are still playing", &|a| a.radios.all.iter().all(|u| u.state() == State::Off && u.radio.shared().air.now_us > 0));
    assert_eq!(heard(h.state()), [3, 2]);
    // Both are on Live; a click brings one in front, and what is looked at closer is what that one heard.
    assert_eq!(h.query_all_by_label_contains("Show fob_").count(), 2);
    click(&mut h, "Show fob_315000000Hz_250000sps.cs8");
    assert!(!h.state().radios.is_front(0) && h.state().radio().shared().air.live.recording().frequency == 315_000_000);
    click(&mut h, "Look at it all");
    settle(&mut h);
    assert!(h.state().docs[0].rec.presses.len() == 2 && h.state().docs[0].rec.name.ends_with(", 315.00 MHz"), "{}", h.state().docs[0].rec.name);
    click(&mut h, "Live");
    click(&mut h, "Waterfall");
    click(&mut h, "Radio 1: fob_433920000Hz_250000sps.cs8");
    for _ in 0..2 {
        // The second look takes the place of the first at the same radio, not of the one at the other.
        click(&mut h, "Look at it all");
        settle(&mut h);
        assert_eq!(h.state().docs.iter().map(|d| d.rec.presses.len()).collect::<Vec<_>>(), [2, 3]);
        h.state_mut().screen = Screen::Live;
        h.run_steps(2);
    }
    // The remotes of both, while nothing is open.
    click(&mut h, "Remotes");
    until(&mut h, "their remotes are missing", &|a| a.library.remotes.len() == 2);
    // Everything heard is forgotten in both; one is taken away, and the last one stays.
    click(&mut h, "Live");
    click(&mut h, "Timeline");
    click(&mut h, "Clear");
    assert_eq!(heard(h.state()), [0, 0]);
    click(&mut h, "Remove");
    assert!(!h.state().radios.several() && h.query_by_label("Remove").is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// One radio cannot be used twice. The radios used are remembered, but for those that are gone the next time.
#[test]
fn radios_are_added_and_remembered() {
    let dir = temp("added");
    let two = || kat_radio::devices::Discovery {
        radios: ["1111", "2222"].iter().map(|s| kat_radio::devices::FoundRadio::hackrf(Some(s.repeat(8)))).collect(),
        problems: Vec::new(),
    };
    let begin = |discover: fn() -> kat_radio::devices::Discovery| {
        let mut h = start_with(Start { dir: Some(dir.join("data")), radio: How { discover, ..How::default() }, ..Start::default() });
        until(&mut h, "still looking", &|a| a.radios.all.iter().all(|u| u.radio.shared().found.is_some() && !u.radio.shared().looking));
        h.run_steps(3);
        h
    };
    let mut h = begin(two);
    click(&mut h, "Live");
    click(&mut h, "Add radio");
    until(&mut h, "still looking", &|a| a.radios.all.iter().all(|u| !u.radio.shared().looking));
    let names = |h: &Harness<'static, App>| h.state().radios.all.iter().filter_map(|u| u.radio.choice()).map(|c| c.name()).collect::<Vec<_>>();
    assert_eq!(names(&h), ["HackRF …11111111", "HackRF …22222222"], "the one that is free");
    h.state_mut().radio_mut().choose(1);
    h.state_mut().radio_mut().tuning.frequency = 315_000_000;
    h.run_steps(5);
    // The same one twice does not start.
    h.state_mut().radio_mut().choose(0);
    h.run_steps(2);
    h.state_mut().radios.toggle(false);
    h.run_steps(3);
    assert!(told(&h, "in use here already").starts_with("HackRF: ") && h.state().radio().shared().state == State::Off);
    h.state_mut().radio_mut().choose(1);
    h.run_steps(5);
    drop(h);
    let h = begin(two);
    assert_eq!((names(&h).len(), h.state().radios.all[1].radio.tuning.frequency), (2, 315_000_000));
    drop(h);
    let h = begin(pretended);
    assert_eq!(names(&h), ["HackRF …deadbeef"]);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The program is closed with something heard and not saved: the next time it is offered, once.
#[test]
fn what_was_heard_is_not_lost() {
    let dir = temp("lost");
    let begin = |play: Vec<PathBuf>| {
        let radio = How { play, speed: f64::INFINITY, discover: no_radio, ..How::default() };
        start_with(Start { dir: Some(dir.join("data")), recordings: Some(dir.join("recordings")), radio, ..Start::default() })
    };
    let close = |mut h: Harness<'static, App>| eframe::App::on_exit(h.state_mut(), None);
    let left = || crate::radios::left_in(&dir.join("data/heard")).len();
    let play = played(&dir, 3);
    let mut h = begin(vec![play.clone()]);
    listen(&mut h);
    assert!(h.query_by_label("Save and open").is_none());
    close(h);
    assert_eq!(left(), 1);
    let mut h = begin(Vec::new());
    assert!(h.query_by_label_contains("What the radio heard on ").is_some());
    click(&mut h, "Save and open");
    settle(&mut h);
    assert_eq!((h.state().screen, h.state().docs[0].rec.presses.len(), left()), (Screen::Capture, 3, 0));
    assert!(h.state().docs[0].rec.path.parent().unwrap().ends_with("recordings"));
    close(h);
    // What was saved, or cleared, is not kept a second time; and what is not wanted is gone.
    let mut h = begin(vec![play.clone()]);
    listen(&mut h);
    click(&mut h, "Look at it all");
    settle(&mut h);
    click(&mut h, "Save as .sub");
    settle(&mut h);
    close(h);
    assert_eq!(left(), 0);
    let mut h = begin(vec![play.clone()]);
    listen(&mut h);
    click(&mut h, "Clear");
    close(h);
    assert_eq!(left(), 0);
    let mut h = begin(vec![play]);
    listen(&mut h);
    close(h);
    let mut h = begin(Vec::new());
    click(&mut h, "Forget");
    assert!(left() == 0 && h.query_by_label("Forget").is_none());
    // Noise alone is not worth it.
    let noise = dir.join("noise_433920000Hz_250000sps.cs8");
    let mut x = 1u32;
    let bytes: Vec<u8> = (0..1_000_000).map(|_| { x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (x >> 27) as u8 }).collect();
    std::fs::write(&noise, bytes).unwrap();
    let mut h = begin(vec![noise]);
    listen(&mut h);
    close(h);
    assert_eq!(left(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What was heard and not saved can be had back after it was cleared, until that is dismissed or the program is closed.
#[test]
fn what_was_cleared_can_be_had_back() {
    let dir = temp("cleared");
    let _ = std::fs::remove_dir_all(&dir);
    let play = played(&dir, 3);
    let begin = || {
        let radio = How { play: vec![play.clone()], speed: f64::INFINITY, discover: no_radio, ..How::default() };
        let mut h = start_with(Start { dir: Some(dir.join("data")), recordings: Some(dir.join("recordings")), radio, ..Start::default() });
        listen(&mut h);
        click(&mut h, "Clear");
        assert!(h.state().radio().shared().air.live.recording().presses.is_empty());
        assert!(told(&h, "Cleared: ").starts_with("Cleared: 3 presses that were not saved."));
        h
    };
    let left = || crate::radios::left_in(&dir.join("data/heard")).len();
    let mut h = begin();
    assert_eq!(left(), 1, "a crash now loses nothing");
    click(&mut h, "Get it back");
    settle(&mut h);
    let doc = &h.state().docs[0];
    assert!(h.state().screen == Screen::Capture && !doc.is_live() && doc.rec.presses.len() == 3 && !doc.rec.name.contains("cleared"), "{}", doc.rec.name);
    assert!(left() == 0 && doc.rec.path.parent().unwrap().ends_with("recordings") && h.query_by_label_contains("Cleared: ").is_none());
    drop(h);
    let mut h = begin();
    click(&mut h, "Dismiss");
    assert_eq!(left(), 0);
    drop(h);
    let mut h = begin();
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    assert_eq!(left(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The page the program begins with: to the radio, to a recording that was open before, to the example, and back.
#[test]
fn the_start_page_leads_on() {
    let dir = temp("start-page");
    let _ = std::fs::remove_dir_all(&dir);
    let file = made(&dir, 3);
    let begin = |discover: fn() -> kat_radio::devices::Discovery| start_with(Start { dir: Some(dir.join("data")), recordings: Some(dir.join("recordings")), radio: How { discover, ..How::default() }, ..Start::default() });
    let mut h = begin(no_radio);
    assert_eq!(h.state().screen, Screen::Start);
    until_says(&mut h, "No radio is plugged in");
    // The cards are as high as one another, with a radio and without, in a large window and in a small one: all that is in the
    // first one is in sight, and not every radio that is missing is told.
    let in_sight = |h: &mut Harness<'static, App>, last: &str| {
        for size in [egui::vec2(1440.0, 900.0), egui::vec2(1024.0, 700.0), egui::vec2(960.0, 620.0), egui::vec2(1440.0, 900.0)] {
            h.set_size(size);
            h.run_steps(4);
            let (first, third) = (h.get_by_label(last).rect().bottom(), h.get_by_label("Go to the remotes").rect().bottom());
            assert!(first <= third + 12.0, "{size:?}: {last} ends at {first}, the third card at {third}");
        }
    };
    in_sight(&mut h, "What each radio needs");
    assert!(says(&h, "RTL-SDR: not found").is_none() && says(&h, "lacks a permission or a driver").is_some());
    // A made-up key, on every screen a recording has; it is not among the recordings that were opened.
    click(&mut h, "Open the example");
    settle(&mut h);
    assert_eq!((h.state().screen, h.state().docs[0].rec.presses.len()), (Screen::Capture, 8));
    for view in ["Overview", "Timing", "Bits", "Edit and send", "Waveform"] {
        click(&mut h, view);
        h.run_steps(5);
        assert!(h.query_by_label("Press 8: Unlock").is_some(), "{view}");
    }
    h.state_mut().open(std::slice::from_ref(&file));
    settle(&mut h);
    click(&mut h, "Close made.sub");
    click(&mut h, "Close example_car_key.sub");
    assert_eq!(h.state().screen, Screen::Start, "with nothing open it is there again");
    drop(h);
    let mut h = begin(pretended);
    assert!(h.query_by_label("Open the example").is_some());
    click(&mut h, "Open made.sub, CAME, 3 presses");
    settle(&mut h);
    assert_eq!((h.state().screen, h.state().docs[0].rec.presses.len()), (Screen::Capture, 3));
    click(&mut h, "Start page");
    until_says(&mut h, "HackRF …deadbeef");
    assert!(h.query_by_label("Start listening").is_some());
    in_sight(&mut h, "Find your car");
    click(&mut h, "Find your car");
    assert_eq!(h.state().screen, Screen::Cars);
    click(&mut h, "Start page");
    // One that is gone says so once, and is off the list.
    click(&mut h, "Close made.sub");
    std::fs::remove_file(&file).unwrap();
    click(&mut h, "Open made.sub, CAME, 3 presses");
    settle(&mut h);
    assert!(told(&h, "made.sub did not open.").contains("there is no such file") && h.query_by_label("Open made.sub, CAME, 3 presses").is_none());
    assert_eq!(h.state().screen, Screen::Start);
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A recording of noise says that nothing was sent in it, on every screen that would have nothing to show.
#[test]
fn a_recording_of_noise_says_so() {
    let dir = temp("noise");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("noise_433920000Hz_250000sps.cs8");
    let mut x = 1u32;
    let bytes: Vec<u8> = (0..1_000_000).map(|_| { x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (x >> 30) as u8 }).collect();
    std::fs::write(&file, bytes).unwrap();
    let mut h = start(vec![file], None);
    for view in ["Waveform", "Timing", "Bits", "Edit and send"] {
        click(&mut h, view);
        assert!(h.query_by_label("Nothing was sent in this recording").is_some() && says(&h, "of noise around 433.920 MHz").is_some(), "{view}");
    }
    click(&mut h, "See its spectrum");
    assert!(h.state().screen == Screen::Session && h.query_by_label("Whole recording").is_some());
    click(&mut h, "Waveform");
    click(&mut h, "Listen again");
    assert_eq!(h.state().screen, Screen::Live);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_radio_without_samples_shows_its_presses() {
    let dir = temp("pulses");
    let made = kat_core::recording::open(&made(&dir, 2)).unwrap();
    let mut h = start(vec![], None);
    {
        let mut s = h.state().radio().shared();
        s.samples = false;
        let pairs = made.pulses.iter().map(|p| StoredLevelDuration { level: p.level, duration_us: p.duration_us }).collect();
        let mut c = Capture::from_pairs_with_rf(0, 433_920_000, pairs, Some(RfModulation::AM));
        c.on_air = Some(OnAir { session: 1, start_us: 0, end_us: made.length_us(), signal_us: 0 });
        s.air.live.hear(c, 0, None);
        s.air.now_us = made.length_us();
    }
    click(&mut h, "Live");
    click(&mut h, "Go to press 1: CAME");
    assert_eq!(h.state().radios.front().sight.chosen, Some(0));
    shot(&mut h, "flipper-live");
    click(&mut h, "Waterfall");
    click(&mut h, "Press 2, CAME");
    assert_eq!(h.state().radios.front().sight.chosen, Some(1));
    shot(&mut h, "flipper-waterfall");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What no decoder reads can be looked at too.
#[test]
fn an_unread_signal_is_on_the_other_screens() {
    for name in ["Waveform", "Overview"] {
        let mut h = start(vec![], None);
        {
            let mut s = h.state().radio().shared();
            let pairs = [(true, 700), (false, 700), (true, 200), (false, 1_300)].repeat(12).into_iter().map(|(level, duration_us)| StoredLevelDuration { level, duration_us }).collect();
            s.air.live.hear(Capture::from_pairs_with_rf(0, 433_920_000, pairs, Some(RfModulation::AM)), 0, None);
            assert_eq!((s.air.live.recording().bursts.len(), s.air.live.recording().presses.len()), (1, 0));
            s.air.now_us = 2_000_000;
        }
        click(&mut h, "Live");
        click(&mut h, "Look at it all");
        click(&mut h, name);
        assert!(h.state().docs.len() == 1 && h.state().docs[0].is_live() && h.state().docs[0].rec.bursts.len() == 1);
        let screen = if name == "Waveform" { Screen::Capture } else { Screen::Session };
        assert_eq!(h.state().screen, screen);
        h.run_steps(3);
    }
}

/// A remote made up here, that no decoder reads: 37 bits of a wide or a narrow pulse, three times over, one bit
/// unlike in the last; between noise, after a press of a CAME-like one.
fn unknown(dir: &Path) -> PathBuf {
    let known = std::fs::read_to_string(made(dir, 1)).unwrap();
    let mut raw: Vec<i64> = known.lines().filter_map(|l| l.strip_prefix("RAW_Data: ")).flat_map(|l| l.split(' ').map(|w| w.parse().unwrap()).collect::<Vec<i64>>()).collect();
    let mut seed = 11u32;
    let mut noise = |raw: &mut Vec<i64>| {
        for i in 0..900 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            raw.push(if i % 2 == 0 { 1 } else { -1 } * (60 + i64::from(seed >> 8) % 900));
        }
    };
    noise(&mut raw);
    for last in [0, 0, 1u64] {
        let bits = 0x125A_93C7u64 << 6 ^ 0x15 ^ last;
        raw.extend((0..37).rev().flat_map(|i| if bits >> i & 1 == 1 { [850, -250] } else { [310, -790] }));
        raw.push(-9_000);
    }
    noise(&mut raw);
    let path = dir.join("unknown.sub");
    let lines: Vec<String> = raw.chunks(400).map(|c| format!("RAW_Data: {}", c.iter().map(i64::to_string).collect::<Vec<_>>().join(" "))).collect();
    std::fs::write(&path, format!("Filetype: Flipper SubGhz RAW File\nVersion: 1\nFrequency: 433920000\nPreset: FuriHalSubGhzPresetOok650Async\nProtocol: RAW\n{}\n", lines.join("\n"))).unwrap();
    path
}

#[test]
fn a_press_and_an_unread_signal_are_analysed() {
    let dir = temp("analysis");
    let mut h = start(vec![unknown(&dir)], Some(dir.clone()));
    settle(&mut h);
    click(&mut h, "Timing");
    // What is in view in Capture: the press.
    assert!(h.query_by_label("Bursts of this press").is_some() && h.query_by_label("320.0 µs").is_some());
    assert!(h.query_by_label("CAME, 320 / 640 µs, Fits, check holds").or(h.query_by_label("CAME, 320 / 640 µs, Fits")).is_some());
    // The other one: its clock, its coding, and which copies are alike.
    click(&mut h, "Signal 2: Not read");
    h.run_steps(3);
    assert!(h.query_by_label("Pulse width (PWM)").is_some() && h.query_by_label("37 bits").is_some());
    let row = |h: &Harness<'static, App>, n: usize| h.query_all_by_role(egui::Role::Row).filter_map(|r| r.accesskit_node().label()).nth(n).unwrap();
    assert!(row(&h, 0).ends_with("Not read, 37 bits") && row(&h, 1).ends_with("Same bits as 1") && row(&h, 2).ends_with("1 bit unlike 1"), "{} {} {}", row(&h, 0), row(&h, 1), row(&h, 2));
    let third = row(&h, 2);
    click(&mut h, &third);
    assert_eq!(h.state().docs[0].burst, 2);
    // It is the one in view in Capture now.
    click(&mut h, "Waveform");
    let view = h.state().docs[0].view;
    assert_eq!(h.state().screen, Screen::Capture);
    let part = h.state().docs[0].rec.starts[h.state().docs[0].rec.pulse_at(view.middle() as u64).unwrap()] as f64;
    assert!(part > 1_000_000.0 && view.width < 60_000.0, "{view:?}");
    click(&mut h, "Timing");
    // Any stretch, chosen in Session.
    h.state_mut().docs[0].range = (0.0, 120_000.0);
    h.run_steps(2);
    click(&mut h, "Selected range");
    h.run_steps(3);
    assert!(h.query_by_label("Bursts in this stretch").is_some() && h.query_by_label("0.00 s to 0.12 s").is_some());
    // All of it as text.
    click(&mut h, "Signal 2: Not read");
    h.run_steps(3);
    h.get_by_label("Notes").focus();
    h.run_steps(2);
    h.get_by_label("Notes").type_text("The gate at the back");
    h.run_steps(2);
    click(&mut h, "Save the measurements");
    let text = std::fs::read_to_string(told(&h, "The measurements are in ").strip_prefix("The measurements are in ").unwrap()).unwrap();
    for part in ["unknown.sub", "Not read, 37 bits", "Same bits as 1", "PULSE WIDTHS", "The gate at the back"] {
        assert!(text.contains(part), "{part} is not in\n{text}");
    }
    // And all of the recording as a page, with a section for each of the two signals.
    click(&mut h, "Overview");
    click(&mut h, "Create report");
    until(&mut h, "no report", &|a| a.told().iter().any(|t| t.starts_with("Report saved to ")));
    let page = PathBuf::from(told(&h, "Report saved to ").strip_prefix("Report saved to ").unwrap());
    let text = std::fs::read_to_string(&page).unwrap();
    assert!(page.file_name().unwrap() == "unknown_report.html" && h.query_by_label("Open it").is_some());
    for part in ["<h1>unknown.sub</h1>", "<h2>CAME</h2>", "A signal that nothing reads", "The gate at the back"] {
        assert!(text.contains(part), "{part} is not in\n{}", &text[text.find("<h1>").unwrap()..]);
    }
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `KAT_GUI_SHOTS=<folder>`: a signal no decoder reads taken apart, its presses named: every screen, and Bits with each field.
#[test]
#[ignore = "writes pictures into KAT_GUI_SHOTS"]
fn shots_of_reversing() {
    let dir = temp("reversing");
    let _ = std::fs::remove_dir_all(&dir);
    for file in [checked(&dir), rolling(&dir), encrypted(&dir)] {
        let stem = file.file_stem().unwrap().to_string_lossy().into_owned();
        let mut h = start(vec![file], Some(dir.join("data")));
        // (The theme is kept: from the second recording on it is set already.)
        if std::env::var_os("KAT_LATTE").is_some() && h.query_by_label("Latte").is_some() {
            click(&mut h, "Latte");
        }
        if std::env::var_os("KAT_SMALL").is_some() {
            h.set_size(egui::vec2(960.0, 620.0));
        }
        click(&mut h, "Waveform");
        click(&mut h, "Several, or another");
        h.get_by_label("Which buttons were pressed").focus();
        h.run_steps(2);
        h.get_by_label("Which buttons were pressed").type_text(&["lock, unlock, trunk"; 4].join(", "));
        h.run_steps(3);
        click(&mut h, "Name them");
        for tab in ["Overview", "Waveform", "Timing", "Bits", "Edit and send"] {
            click(&mut h, tab);
            h.run_steps(20);
            std::thread::sleep(Duration::from_millis(500));
            h.run_steps(10);
            shot(&mut h, &format!("{stem}-{}", tab.to_lowercase().replace(' ', "-")));
        }
        click(&mut h, "Bits");
        let fields: Vec<String> = h.query_all_by_label_contains("Field ").filter_map(|n| n.accesskit_node().label()).collect();
        eprintln!("{stem} fields: {fields:?}");
        for (k, field) in fields.iter().enumerate() {
            // Fields of one name, one after the other.
            let nth = fields[..k].iter().filter(|f| *f == field).count();
            h.query_all_by_label(field).nth(nth).unwrap().click();
            h.run_steps(10);
            shot(&mut h, &format!("{stem}-bits-{k}-{}", field.trim_start_matches("Field ").to_lowercase().replace(['/', ' '], "-")));
        }
        drop(h);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Presses of a remote made up here that no decoder reads: a number of 16 bits, the button in 4, a count in 12 and
/// 16 bits that depend on it all, in Manchester behind a wake-up and a pause, three times a press.
fn rolling(dir: &Path) -> PathBuf {
    // As good as random, as an encrypted part is.
    remote(dir, "rolling", 16, |front| [(30, 0xBF58_476D_1CE4_E5B9u64), (27, 0x94D0_49BB_1331_11EB)].iter().fold(front, |x, (n, k)| (x ^ x >> n).wrapping_mul(*k)) >> 48)
}

/// The same remote with 32 bits behind its counter that are as random as an encrypted part (SplitMix64).
fn encrypted(dir: &Path) -> PathBuf {
    remote(dir, "encrypted", 32, |front| {
        let x = (front ^ 0x2545_F491_4F6C_DD1D).wrapping_add(0x9E37_79B9_7F4A_7C15);
        let x = (x ^ x >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let x = (x ^ x >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        (x ^ x >> 31) >> 32
    })
}

/// The same remote with 8 bits that say how strong its battery is, and a CRC-8/NRSC-5 over everything.
fn checked(dir: &Path) -> PathBuf {
    remote(dir, "checked", 16, |front| {
        let battery = 0x70 | front.count_ones() as u64 & 0x7;
        battery << 8 | u64::from(crc(front << 8 | battery, 40))
    })
}

/// CRC-8 with the polynomial 0x31 and 0xFF to begin with.
fn crc(data: u64, bits: u32) -> u8 {
    (0..bits).rev().fold(0xFF, |c: u8, i| c << 1 ^ if (c >> 7 == 1) != (data >> i & 1 == 1) { 0x31 } else { 0 })
}

/// `tail`: how many bits `last` gives.
fn remote(dir: &Path, name: &str, tail: u32, last: impl Fn(u64) -> u64) -> PathBuf {
    let mut raw: Vec<i64> = Vec::new();
    let mut put = |level: bool, us: i64| match raw.last_mut() {
        Some(last) if (*last > 0) == level => *last += if level { us } else { -us },
        _ => raw.push(if level { us } else { -us }),
    };
    put(false, 300_000);
    for (press, button) in [1u64, 2, 4, 1, 2, 4, 1, 2, 4, 1, 2, 4].into_iter().enumerate() {
        let front = 0x9C5E << 16 | button << 12 | (0x3FA + press as u64);
        let mix = last(front);
        for _ in 0..3 {
            for (bits, count) in [(0xAAA, 12), (1u128 << (32 + tail) | u128::from(front) << tail | u128::from(mix), 33 + tail)] {
                for i in (0..count).rev() {
                    let one = bits >> i & 1 == 1;
                    put(one, 410);
                    put(!one, 410);
                }
                put(false, if count == 12 { 4_100 } else { 26_000 });
            }
        }
        put(false, 1_400_000);
    }
    let words: Vec<String> = raw.iter().map(i64::to_string).collect();
    let lines: Vec<String> = words.chunks(400).map(|c| format!("RAW_Data: {}", c.join(" "))).collect();
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("{name}.sub"));
    std::fs::write(&path, format!("Filetype: Flipper SubGhz RAW File\nVersion: 1\nFrequency: 433920000\nPreset: FuriHalSubGhzPresetOok650Async\nProtocol: RAW\n{}\n", lines.join("\n"))).unwrap();
    path
}

/// What was sent, as the remote's receiver would read it: the frame of every copy that follows the wake-up and the pause.
fn received(m: &crate::radio::Message) -> Vec<u64> {
    let (mut frames, mut halves): (Vec<u64>, Vec<bool>) = (Vec::new(), Vec::new());
    let mut end = |halves: &mut Vec<bool>| {
        // (The frame begins with a 1 of its own, and the last half can be a part of the pause.)
        if halves.len() >= 97 {
            halves.resize(98, false);
            let bits: Vec<bool> = halves.chunks(2).map(|h| { assert_ne!(h[0], h[1], "no Manchester code"); h[0] }).collect();
            frames.push(bits[1..].iter().fold(0, |v, b| v << 1 | u64::from(*b)));
        }
        halves.clear();
    };
    for p in &m.pulses {
        let n = (f64::from(p.duration_us) / 410.0).round() as usize;
        if n > 4 {
            end(&mut halves);
        } else {
            assert!(p.duration_us.abs_diff(n as u32 * 410) < 25, "{}", p.duration_us);
            halves.extend(std::iter::repeat_n(p.level, n));
        }
    }
    end(&mut halves);
    frames
}

/// Send what Edit has ready, once it can be sent: on a busy machine the radio is found a moment later.
fn send_now(h: &mut Harness<'static, App>) {
    until(h, "it cannot be sent", &|a| a.radio().send_problem().is_none());
    h.run_steps(2);
    click(h, "Send this frame");
}

/// The text of a label that contains this.
fn says(h: &Harness<'static, App>, part: &str) -> Option<String> {
    h.query_all_by_label_contains(part).next().and_then(|n| n.accesskit_node().label().or(n.value()))
}

/// The whole way: a signal nobody has described is recorded, its checksum is found, a bit and a digit are changed, the
/// checksum follows, and it is sent.
#[test]
fn a_frame_is_changed_and_sent() {
    let dir = temp("edit");
    let (mut h, sent) = start_sending(checked(&dir), Some(dir.clone()), f64::INFINITY);
    click(&mut h, "Edit and send");
    // It opens on the first signal; another is chosen from the row over the screens.
    click(&mut h, "Signal 7: Not read");
    click(&mut h, "Signal 1: Not read");
    let since = Instant::now();
    while says(&h, "CRC-8/NRSC-5").is_none() {
        assert!(since.elapsed() < Duration::from_secs(30), "no checksum was found");
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    h.run_steps(3);
    assert!(says(&h, "It holds in all 12 presses").is_some() && says(&h, "The frame, 49 bits").is_some());
    // Bit 1 is the 1 the frame begins with, bits 2 to 17 the number, then the button, the count, the battery, the CRC.
    let front = |button: u64, count: u64, number: u64| number << 16 | button << 12 | count;
    let battery = |front: u64| 0x70 | u64::from(front.count_ones()) & 7;
    let was = front(1, 0x3FA, 0x9C5E);
    // As it is: three copies, on the frequency and in the way it was recorded.
    send_now(&mut h);
    let plain = sent.recv_timeout(Duration::from_secs(10)).unwrap();
    let first = received(&plain);
    assert_eq!(first.len(), 3);
    assert!(first.iter().all(|f| f >> 8 == was << 8 | battery(was)), "{first:X?}");
    assert_eq!((plain.frequency, plain.modulation), (433_920_000, kat_core::radio::preset::TxModulation::Ook));
    // One bit of the number is turned over with a click, and a digit of the count typed.
    let bit = |h: &Harness<'static, App>, i: usize| h.query_all_by_label_contains(&format!("Bit {i}: ")).next().and_then(|n| n.accesskit_node().label()).unwrap();
    assert!(bit(&h, 17).ends_with(": 0"));
    let label = bit(&h, 17);
    click(&mut h, &label);
    assert!(bit(&h, 17).ends_with(": 1"));
    assert!(says(&h, "bits changed").is_some(), "the checksum follows");
    until(&mut h, "it is being sent", &|a| a.radio().shared().sending.is_none());
    send_now(&mut h);
    let changed = received(&sent.recv_timeout(Duration::from_secs(10)).unwrap());
    let other = front(1, 0x3FA, 0x9C5F);
    assert_eq!(changed.len(), 3);
    let crc_of = |f: u64| f & 0xFF;
    assert!(changed.iter().all(|f| f >> 8 == other << 8 | battery(was) && crc_of(*f) != crc_of(first[0])), "{changed:X?}");
    // Every copy has the checksum the remote itself would send: over the 40 bits behind the first one.
    assert!(first.iter().chain(&changed).all(|f| crc_of(*f) == u64::from(crc(f >> 8, 40))), "{first:X?} {changed:X?}");
    // The checksum is changed by hand: it is sent as it is from then on.
    let label = bit(&h, 49);
    click(&mut h, &label);
    assert!(says(&h, " should be ").is_some());
    until(&mut h, "it is being sent", &|a| a.radio().shared().sending.is_none());
    send_now(&mut h);
    let wrong = received(&sent.recv_timeout(Duration::from_secs(10)).unwrap());
    assert!(wrong.iter().all(|f| *f == changed[0] ^ 1), "{wrong:X?}");
    click(&mut h, "Keep it right");
    assert!(says(&h, " should be ").is_none());
    // The keys: the count is typed as digits, and taken back.
    h.get_by_label("The frame").focus();
    h.run_steps(2);
    for _ in 0..3 {
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        h.run_steps(2);
    }
    // (That of the first press: the one that was on screen at first has one too.)
    let draft = |h: &Harness<'static, App>| h.state().docs[0].attempts.iter().min_by_key(|a| *a.0).unwrap().1.draft.clone();
    assert!(!draft(&h).is_changed(), "{:?}", draft(&h));
    // Digits are typed where the pointer clicked.
    let digit = says(&h, "Digit 8: ").unwrap();
    click(&mut h, &digit);
    h.event(egui::Event::Text("c5".into()));
    h.run_steps(3);
    assert_eq!(draft(&h).bits[28..36].iter().fold(0, |v, b| v << 1 | u8::from(*b == Some(true))), 0xC5);
    h.event(egui::Event::Copy);
    h.run_steps(2);
    click(&mut h, "Start over");
    assert!(!draft(&h).is_changed());
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The samples a HackRF would send of a changed frame, on-off keyed and as 2-FSK, heard by the receiver: the changed frame.
#[test]
fn a_changed_frame_is_heard_as_it_was_changed() {
    use kat_core::radio::tx::{generate_tx_iq_resting, tx_lo_frequency, TX_LO_OFFSET_HZ, TX_SAMPLE_RATE};
    let dir = temp("heard-changed");
    let (mut h, sent) = start_sending(checked(&dir), Some(dir.clone()), f64::INFINITY);
    click(&mut h, "Edit and send");
    let since = Instant::now();
    while says(&h, "CRC-8/NRSC-5").is_none() && since.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    let label = says(&h, "Bit 17: ").unwrap();
    click(&mut h, &label);
    let want = h.state().docs[0].attempts.values().next().unwrap().draft.bits.clone();
    for fm in [false, true] {
        if fm {
            click(&mut h, "2-FSK");
        }
        until(&mut h, "it is being sent", &|a| a.radio().shared().sending.is_none());
        send_now(&mut h);
        let m = sent.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(m.modulation.is_fsk(), fm);
        let mut seed = 5u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 30) as i8 - 1
        };
        // A fifth of a second of quiet on either side.
        let quiet = || std::iter::repeat_n([0i8, 0], 400_000);
        let on = generate_tx_iq_resting(&m.pulses, m.modulation, TX_SAMPLE_RATE, TX_LO_OFFSET_HZ, Some(crate::radio::REST_US));
        let bytes: Vec<u8> = quiet().chain(on.iter().map(|c| [c.re / 2, c.im / 2])).chain(quiet()).flatten().map(|v| (v + noise()) as u8).collect();
        let name = kat_radio::recorder::recording_file_name(tx_lo_frequency(m.frequency) as u32, TX_SAMPLE_RATE, m.frequency, kat_core::radio::dsp::IqFormat::Cs8);
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        let mut other = start_with(Start { radio: How { play: vec![path], speed: f64::INFINITY, discover: no_radio, ..How::default() }, ..Start::default() });
        listen(&mut other);
        {
            let s = other.state().radio().shared();
            let rec = s.air.live.recording();
            assert!(!rec.bursts.is_empty() && rec.bursts.iter().all(|b| b.carrier_hz.unwrap().abs_diff(433_920_000) < 3_000), "{:?}", rec.bursts);
            assert!(rec.bursts.iter().all(|b| (b.path == Some(RfModulation::FM)) == fm), "{:?}", rec.bursts);
        }
        click(&mut other, "Edit and send");
        until(&mut other, "it is not read", &|a| a.docs.first().is_some_and(|d| !d.attempts.is_empty()));
        let heard = other.state().docs[0].attempts.values().next().unwrap();
        assert_eq!((&heard.draft.bits, heard.fm), (&want, fm));
        // And it would go out again on the same frequency.
        assert!(heard.hz().unwrap().abs_diff(433_920_000) < 3_000);
    }
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// From the radio straight to the editor and back to the radio: the last press that was heard, with a bit of it changed. What
/// was changed stays when the recording is saved.
#[test]
fn what_was_just_heard_is_changed_and_sent() {
    let dir = temp("just-heard");
    let play = played(&dir, 3);
    let (sink, sent) = std::sync::mpsc::channel();
    let radio = How { play: vec![play], speed: f64::INFINITY, discover: no_radio, sink: Some(sink) };
    let mut quiet = start(Vec::new(), None);
    click(&mut quiet, "Live");
    assert!(quiet.get_by_label("Edit and send").accesskit_node().is_disabled(), "nothing was heard yet");
    let mut h = start_with(Start { dir: Some(dir.join("data")), recordings: Some(dir.join("recordings")), radio, ..Start::default() });
    listen(&mut h);
    click(&mut h, "Edit and send");
    until(&mut h, "it is not read", &|a| a.docs.first().is_some_and(|d| !d.attempts.is_empty()));
    assert_eq!((h.state().screen, h.state().docs[0].press()), (Screen::Edit, Some(2)));
    let bit = says(&h, "Bit 5: ").unwrap();
    click(&mut h, &bit);
    h.run_steps(5);
    let draft = |h: &Harness<'static, App>| h.state().docs[0].attempts.values().next().unwrap().draft.clone();
    assert_eq!(draft(&h).changes(), 1);
    // What the decoders make of it now.
    let since = Instant::now();
    while says(&h, "KAT reads CAME").is_none() {
        assert!(since.elapsed() < Duration::from_secs(20), "{:?}", says(&h, "KAT"));
        std::thread::sleep(Duration::from_millis(10));
        h.step();
    }
    send_now(&mut h);
    let m = sent.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(m.what.ends_with(", 1 bit changed") && m.frequency.abs_diff(433_960_000) < 2_000, "{} {}", m.what, m.frequency);
    // 4 copies of 12 bits, each a gap and a pulse: with the first pulse of each, 4 times 25 levels and the pauses.
    let again = kat_core::recording::Recording::of_pulses("again", &m.pulses, m.frequency, Some(RfModulation::AM));
    let before = &h.state().docs[0].rec;
    let of = |r: &kat_core::recording::Recording, press: usize| r.press_frame(press).unwrap().signal.data;
    assert_eq!((of(&again, 0) ^ of(before, 2)).count_ones(), 1, "{:X} {:X}", of(&again, 0), of(before, 2));
    until(&mut h, "it is being sent", &|a| a.radio().shared().sending.is_none());
    // Everything that was heard is written to a file, which takes its place here. What was changed is still there.
    let changed = draft(&h);
    click(&mut h, "Save as .sub");
    settle(&mut h);
    until(&mut h, "it is not read", &|a| !a.docs[0].is_live() && !a.docs[0].attempts.is_empty());
    h.run_steps(5);
    assert_eq!(h.state().docs[0].attempts.values().filter(|a| a.draft.is_changed()).count(), 1);
    assert_eq!(h.state().docs[0].attempts.values().find(|a| a.draft.is_changed()).unwrap().draft.bits, changed.bits);
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// What is sent can be stopped, is listed, and can be kept as a file that opens as what it was.
#[test]
fn what_is_sent_can_be_stopped_and_saved() {
    let dir = temp("stop");
    let (mut h, sent) = start_sending(checked(&dir), Some(dir.clone()), 1.0);
    click(&mut h, "Edit and send");
    h.run_steps(4);
    {
        // Half a minute of it.
        let a = h.state_mut().docs[0].attempts.values_mut().next().unwrap();
        (a.times, a.pause_ms) = (50, 400);
    }
    h.run_steps(3);
    send_now(&mut h);
    until(&mut h, "it is not being sent", &|a| a.radio().shared().sending.as_ref().is_some_and(|s| s.0.share() > 0.001));
    assert!(h.query_by_label("Send this frame").is_none(), "one at a time");
    click(&mut h, "Stop sending");
    until(&mut h, "it did not stop", &|a| a.radio().shared().sending.is_none());
    let whole = sent.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(whole.air_us() > 20_000_000 && received(&whole).len() == 150);
    let s = h.state().radio().shared().sent[0].clone();
    assert!(s.stopped && s.end_us - s.start_us < 10_000_000 && s.what == "Not read", "{s:?}");
    assert!(says(&h, "Not read, stopped").is_some());
    // All of it on screen, and one frame again.
    let view = |h: &Harness<'static, App>| h.state().docs[0].attempts.values().next().unwrap().view;
    assert_eq!(view(&h), None);
    click(&mut h, "Everything");
    assert!(view(&h).is_some_and(|v| v.start == 0.0 && v.width > 200_000.0), "{:?}", view(&h));
    click(&mut h, "One frame");
    assert_eq!(view(&h), None);
    // Saved: the same frames, whatever program or radio reads it.
    h.state_mut().docs[0].attempts.values_mut().next().unwrap().times = 2;
    h.run_steps(2);
    click(&mut h, "Save this signal");
    let told = says(&h, "Saved to ").unwrap();
    let rec = kat_core::recording::open(Path::new(told.strip_prefix("Saved to ").unwrap())).unwrap();
    let again = crate::radio::Message { pulses: rec.pulses.iter().map(|p| kat_core::radio::LevelDuration::new(p.level, p.duration_us)).collect(), ..whole };
    let first = received(&again);
    assert!(first.len() == 6 && first.iter().all(|f| *f == first[0]) && rec.frequency == 433_920_000, "{first:X?}");
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Press a button that sends a code, once one can be sent, and read what went out.
fn send_code(h: &mut Harness<'static, App>, sent: &std::sync::mpsc::Receiver<crate::radio::Message>, button: &str) -> (kat_core::recording::Frame, crate::radio::Message) {
    until(h, "it cannot be sent", &|a| a.radios.all[a.radios.sender()].radio.send_problem().is_none());
    until_says(h, "A new code");
    let since = Instant::now();
    while h.query_by_label(button).is_none() {
        assert!(since.elapsed() < Duration::from_secs(20), "there is no button {button}");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    click(h, button);
    let m = sent.recv_timeout(Duration::from_secs(10)).unwrap();
    until(h, "it is being sent", &|a| a.radio().shared().sending.is_none());
    h.run_steps(3);
    (read_back(&m), m)
}

fn until_says(h: &mut Harness<'static, App>, what: &str) {
    let since = Instant::now();
    while says(h, what).is_none() {
        assert!(since.elapsed() < Duration::from_secs(20), "it does not say {what:?}, but {:?}", h.query_all_by_label_contains(what.split(' ').next().unwrap()).filter_map(|n| n.accesskit_node().label().or(n.value())).collect::<Vec<_>>());
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
}

/// A receiver takes a code once: the next one goes on from the newest, whichever press is on screen, and still does the
/// next time the program runs. The button is that of the press on screen.
#[test]
fn the_next_code_goes_on_from_the_newest() {
    let dir = temp("next-code");
    let file = gate_recording(&dir, &[1, 2, 4, 1]);
    let (mut h, sent) = start_sending(file.clone(), Some(dir.clone()), f64::INFINITY);
    let rec = h.state().docs[0].rec.clone();
    let newest = rec.press_frame(3).unwrap().signal.counter.unwrap();
    let on = |h: &mut Harness<'static, App>, press: usize| {
        h.state_mut().docs[0].go_to(press);
        h.run_steps(4);
    };
    let is = |f: &kat_core::recording::Frame, press: usize, counter: u16| {
        let was = &rec.press_frame(press).unwrap().signal;
        assert_eq!((f.signal.serial, f.signal.button, f.signal.counter), (was.serial, was.button, Some(counter)));
    };
    click(&mut h, "Edit and send");
    on(&mut h, 1);
    until_says(&mut h, &format!("After press 4, the newest here: Button 1, counter {newest:04X}").replace("Button 1", rec.press_frame(3).unwrap().button.unwrap_or("Btn 0x1")));
    is(&send_code(&mut h, &sent, "Send next code").0, 1, newest + 1);
    assert!(says(&h, &format!("counter {:04X}", newest + 1)).is_some_and(|t| t.starts_with("After the code sent at ")));
    on(&mut h, 2);
    let (f, m) = send_code(&mut h, &sent, "Send next code");
    is(&f, 2, newest + 2);
    assert!(m.what.ends_with(&format!(", next code {:04X}", newest + 2)) && says(&h, &m.what).is_some(), "{}", m.what);
    // Another day.
    drop(h);
    let (mut h, sent) = start_sending(file.clone(), Some(dir.clone()), f64::INFINITY);
    click(&mut h, "Edit and send");
    on(&mut h, 0);
    is(&send_code(&mut h, &sent, "Send next code").0, 0, newest + 3);
    // From an older press, because the user says so, and back to the newest that was recorded.
    on(&mut h, 1);
    click(&mut h, "Go on from this press");
    until_says(&mut h, "After the one you chose");
    is(&send_code(&mut h, &sent, "Send next code").0, 1, newest - 1);
    click(&mut h, "Go on from this press");
    click(&mut h, "Go on from the newest");
    until_says(&mut h, "After press 4, the newest here");
    is(&send_code(&mut h, &sent, "Send next code").0, 1, newest + 1);
    // What did not go out is not counted.
    drop(sent);
    until(&mut h, "it cannot be sent", &|a| a.radio().send_problem().is_none());
    click(&mut h, "Send next code");
    until(&mut h, "it was sent", &|a| a.radio().shared().sending.is_none());
    h.run_steps(3);
    assert!(h.state().told().iter().any(|t| t.starts_with("It was not sent.")), "{:?}", h.state().told());
    assert!(says(&h, &format!("counter {:04X}", newest + 1)).is_some_and(|t| t.starts_with("After the code sent at ")));
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A key that was saved without its signal: its codes are sent as its file says, and it is saved again as it stands then.
#[test]
fn a_saved_key_is_sent() {
    let dir = temp("saved-key");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("key.sub");
    // 2-FSK, by its preset, on a frequency of its own.
    let text = gate_remote(&[]).0.replace("FuriHalSubGhzPresetOok650Async", "FuriHalSubGhzPreset2FSKDev476Async").replace("433920000", "434420000");
    std::fs::write(&path, &text).unwrap();
    let (mut h, sent) = start_sending(path, Some(dir.clone()), f64::INFINITY);
    let first = h.state().docs[0].rec.frames[0].signal.clone();
    click(&mut h, "Edit and send");
    until_says(&mut h, "The signal itself was not saved");
    assert!(h.query_by_label("Send this frame").is_none() && h.query_by_label("Save this signal").is_none());
    let (name, protocol) = (h.state().docs[0].rec.frames[0].button_label(), h.state().docs[0].rec.frames[0].protocol.clone());
    until_says(&mut h, &format!("After the code in the file: {name}, counter {:04X}", first.counter.unwrap()));
    let (f, m) = send_code(&mut h, &sent, "Send next code");
    assert_eq!((f.signal.serial, f.signal.button, f.signal.counter), (first.serial, first.button, first.counter.map(|c| c + 1)));
    assert!(m.frequency == 434_420_000 && matches!(m.modulation, TxModulation::Fsk { deviation_hz } if (47_000.0..48_000.0).contains(&deviation_hz)), "{:?}", m.modulation);
    // One of its other buttons.
    let other = crate::tx::actions(&protocol, &first).buttons.into_iter().find(|b| Some(b.code) != first.button).unwrap();
    let (f, _) = send_code(&mut h, &sent, &other.label);
    assert_eq!((f.signal.button, f.signal.counter), (Some(other.code), first.counter.map(|c| c + 2)));
    // A Flipper that goes on with it must not begin with the old code.
    click(&mut h, "Waveform");
    click(&mut h, "Save it as");
    assert!(says(&h, &format!("with the last code sent from here, counter {:04X}", first.counter.unwrap() + 2)).is_some());
    click(&mut h, "Flipper key");
    click(&mut h, "Save");
    let told = h.state().told().into_iter().find_map(|t| t.strip_prefix("Saved to ").map(PathBuf::from)).unwrap();
    let again = kat_core::recording::open(&told).unwrap();
    assert_eq!((again.frames[0].signal.button, again.frames[0].signal.counter), (Some(other.code), first.counter.map(|c| c + 2)));
    assert!(std::fs::read_to_string(&told).unwrap().contains("2FSKDev476"));
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A new remote for a gate: found in the list, given a name, sent, and kept with the code it is at.
#[test]
fn a_remote_is_made_and_sent() {
    let dir = temp("make");
    let sending = |dir: &Path| {
        let (sink, sent) = std::sync::mpsc::channel();
        let radio = How { discover: pretended, sink: Some(sink), speed: f64::INFINITY, ..How::default() };
        (start_with(Start { recordings: Some(dir.join("recordings")), dir: Some(dir.join("data")), radio, ..Start::default() }), sent)
    };
    let (mut h, sent) = sending(&dir);
    let choose = |h: &mut Harness<'static, App>, find: &str| {
        click(h, "Remotes");
        // (With no remote there it is offered in the middle as well.)
        h.query_all_by_label("New remote").next().unwrap().click();
        h.run_steps(3);
        h.get_by_label("Find a type").focus();
        h.run_steps(2);
        h.get_by_label("Find a type").type_text(find);
        h.run_steps(3);
    };
    let make = |h: &mut Harness<'static, App>, find: &str, name: &str| {
        choose(h, find);
        h.get_by_label("Name").focus();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run_steps(2);
        h.get_by_label("Name").type_text(name);
        h.run_steps(3);
    };
    // One that KAT cannot make says why.
    choose(&mut h, "o-code one");
    assert!(says(&h, "KAT cannot make this one: ").is_some() && h.query_by_label("Name").is_none() && h.get_by_label("Make it").accesskit_node().is_disabled());
    click(&mut h, "Cancel");
    // A rolling code, with a number of my own.
    make(&mut h, "doorhan 433", "Garage");
    let serial = h.get_by_label("Serial");
    serial.focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_label("Serial").type_text("0ABCDE1");
    h.run_steps(3);
    click(&mut h, "Make it");
    settle(&mut h);
    until(&mut h, "it was not opened", &|a| a.screen == Screen::Edit && a.docs.len() == 1);
    assert!(dir.join("recordings/Garage.sub").exists() && h.state().making.is_none());
    let (f, m) = send_code(&mut h, &sent, "Send next code");
    assert_eq!((f.protocol.as_str(), f.signal.serial, f.signal.counter, m.frequency), ("KeeLoq (DoorHan)", Some(0x00AB_CDE1), Some(4), 433_920_000));
    // A fixed one has no next code.
    make(&mut h, "princeton 433", "Shed");
    click(&mut h, "Make it");
    settle(&mut h);
    until(&mut h, "it was not opened", &|a| a.docs.len() == 2 && a.active == 1);
    until_says(&mut h, "Send its code");
    assert!(says(&h, "After the code").is_none());
    let (a, b) = (send_code(&mut h, &sent, "Send its code").0, send_code(&mut h, &sent, "Send its code").0);
    assert!(a.protocol == "Princeton" && a.signal.data == b.signal.data);
    until(&mut h, "they were not written", &|a| !a.library.has_unsaved());
    drop(h);
    // The next time both are in the list, and the garage's goes on where it was.
    let (mut h, sent) = sending(&dir);
    click(&mut h, "Remotes");
    until(&mut h, "they are not there", &|a| !a.library.is_busy() && a.library.remotes.len() == 2);
    h.run_steps(3);
    let garage = says(&h, "Garage, KeeLoq").unwrap();
    click(&mut h, &garage);
    assert!(says(&h, "counter 0004, ").is_some(), "the last code sent is told");
    click(&mut h, "Edit and send");
    settle(&mut h);
    assert_eq!(send_code(&mut h, &sent, "Send next code").0.signal.counter, Some(5));
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A remote whose key KAT does not have shows "Recover key" where it would send: a Fiat V1 key no embedded key opens.
#[test]
fn recover_key_is_offered_for_an_unknown_remote() {
    let Some(file) = library("fiat/fiat_panda.sub") else { return };
    let mut h = start(vec![file], None);
    // It reads as a HiTag2 remote KAT can only replay.
    assert_eq!(h.state().docs[0].rec.frames.first().map(|f| f.protocol.as_str()), Some("Fiat V1"));
    click(&mut h, "Edit and send");
    until_says(&mut h, "key unknown");
    let since = Instant::now();
    while h.query_by_label("Recover key").is_none() {
        assert!(since.elapsed() < Duration::from_secs(10), "no Recover key button; says {:?}", says(&h, "key"));
        std::thread::sleep(Duration::from_millis(10));
        h.step();
    }
    assert!(h.state().recovery.is_none(), "nothing starts until it is pressed");
}

/// Pictures of the Recover key button and the progress panel.
#[test]
#[ignore = "draws pictures into KAT_GUI_SHOTS"]
fn shots_of_recovery() {
    let Some(file) = library("land-rover/2017_jaguar_xj_key1_lock.sub") else { return };
    let dir = temp("shots-recover");
    for (flavour, colours) in [("mocha", None), ("latte", Some("Latte"))] {
        let mut h = start_with(Start { files: vec![file.clone()], dir: Some(dir.join(flavour)), keys: Some(dir.join("keys")), radio: How { discover: no_radio, ..How::default() }, ..Start::default() });
        if let Some(c) = colours {
            click(&mut h, c);
        }
        click(&mut h, "Edit and send");
        let since = Instant::now();
        while h.query_by_label("Recover key").is_none() && since.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(10));
            h.step();
        }
        h.run_steps(5);
        shot(&mut h, &format!("recover-edit-{flavour}"));
        let frame = h.state().docs[0].rec.press_frame(0).unwrap().clone();
        h.state_mut().recover_key("Ford V1 (JLR)", Some(0x8472), Some(frame));
        until_says(&mut h, "Recovering the Jaguar Land Rover key of");
        h.run_steps(20);
        shot(&mut h, &format!("recover-progress-{flavour}"));
        h.state().recovery.as_ref().unwrap().cancel();
        until(&mut h, "it did not stop", &|a| a.recovery.is_none());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pictures of the line along the top while a HiTag2 search times the processor and the graphics card, and when it has
/// gone on with the faster one. A release build with the graphics card that is built into an Intel processor shows the
/// processor taking over; on Linux: `VK_DRIVER_FILES=/usr/share/vulkan/icd.d/intel_icd.x86_64.json`.
#[test]
#[ignore = "draws pictures into KAT_GUI_SHOTS"]
fn shots_of_a_timed_search() {
    let Some(file) = library("opel/2008_opel_vectra.sub") else { return };
    let dir = temp("shots-timed");
    let mut h = start_with(Start { files: vec![file], dir: Some(dir.join("data")), keys: Some(dir.join("keys")), radio: How { discover: no_radio, ..How::default() }, ..Start::default() });
    let frame = h.state().docs[0].rec.press_frame(0).unwrap().clone();
    h.state_mut().recover_key(&frame.protocol.clone(), frame.signal.serial, Some(frame));
    for (line, name) in [("(timing it, then the graphics card)", "timing"), ("on the graphics card —", "card")] {
        until_says(&mut h, line);
        h.run_steps(10);
        shot(&mut h, &format!("recover-{name}"));
    }
    // A slower graphics card hands over some seconds later, a faster one keeps the search.
    let since = Instant::now();
    while says(&h, "(faster here than the graphics card)").is_none() && since.elapsed() < Duration::from_secs(12) {
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    h.run_steps(100);
    shot(&mut h, "recover-chosen");
    eprintln!("{:?}", says(&h, "Recovering"));
    h.state().recovery.as_ref().expect("the search still runs").cancel();
    until(&mut h, "it did not stop", &|a| a.recovery.is_none());
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A key search runs, shows how far it is, and can be stopped. It is started from the Edit screen (focus the button
/// and press Space, which the harness drives where a synthetic click on a panel button does not land).
#[test]
fn a_key_search_runs_and_can_be_stopped() {
    let Some(file) = library("land-rover/2017_jaguar_xj_key1_lock.sub") else { return };
    let dir = temp("recover-stop");
    let _ = std::fs::remove_dir_all(&dir);
    let mut h = start_with(Start { files: vec![file], dir: Some(dir.join("data")), keys: Some(dir.join("keys")), radio: How { discover: no_radio, ..How::default() }, ..Start::default() });
    click(&mut h, "Edit and send");
    let since = Instant::now();
    while h.query_by_label("Recover key").is_none() {
        assert!(since.elapsed() < Duration::from_secs(10), "no Recover key button");
        std::thread::sleep(Duration::from_millis(10));
        h.step();
    }
    h.get_by_label("Recover key").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Space);
    h.run_steps(3);
    // If the harness would not press the panel button, start it the way its click does.
    if h.state().recovery.is_none() {
        let frame = h.state().docs[0].rec.press_frame(0).unwrap().clone();
        h.state_mut().recover_key("Ford V1 (JLR)", Some(0x8472), Some(frame));
    }
    assert!(h.state().recovery.is_some(), "the search started");
    until_says(&mut h, "Recovering the Jaguar Land Rover key of");
    assert!(says(&h, "on the processor").is_some(), "it says what it runs on: {:?}", says(&h, "Recovering"));
    click(&mut h, "Stop");
    until(&mut h, "it did not stop", &|a| a.recovery.is_none());
    settle(&mut h);
    assert!(h.state().told().iter().any(|t| t.contains("stopped")), "{:?}", h.state().told());
    assert!(h.state().docs[0].rec.frames.iter().all(|f| !(f.protocol == "Ford V1 (JLR)" && f.signal.encoder_capable)), "no key without a finished search");
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The whole way for a Jaguar Land Rover fob: open two presses, press Recover key, and once the search finds it the
/// recording decodes with the key. The search sweeps 2^32 keys (about a minute on this machine), so it is run by hand.
#[test]
#[ignore = "runs a real key search (about a minute)"]
fn a_jlr_key_is_recovered_and_applied() {
    let Some(file) = library("land-rover/2017_jaguar_xj_key1_lock.sub") else { return };
    let dir = temp("recover-jlr");
    let _ = std::fs::remove_dir_all(&dir);
    let mut h = start_with(Start { files: vec![file], dir: Some(dir.join("data")), keys: Some(dir.join("keys")), radio: How { discover: no_radio, ..How::default() }, ..Start::default() });
    let jlr = |h: &Harness<'static, App>| h.state().docs[0].rec.frames.iter().any(|f| f.protocol == "Ford V1 (JLR)" && f.signal.encoder_capable);
    assert!(!jlr(&h), "its key is not known at first");
    let frame = h.state().docs[0].rec.press_frame(0).unwrap().clone();
    h.state_mut().recover_key("Ford V1 (JLR)", Some(0x8472), Some(frame));
    assert!(h.state().recovery.is_some(), "the search started");
    h.run_steps(3);
    until_says(&mut h, "Recovering the Jaguar Land Rover key");
    let since = Instant::now();
    while h.state().recovery.is_some() {
        assert!(since.elapsed() < Duration::from_secs(240), "the search did not finish");
        std::thread::sleep(Duration::from_millis(200));
        h.step();
    }
    settle(&mut h);
    assert!(h.state().told().iter().any(|t| t.contains("recovered")), "{:?}", h.state().told());
    assert!(jlr(&h), "the recording decodes with the key now");
    assert!(std::fs::read_to_string(dir.join("keys/jlr_keys")).unwrap().contains(':'), "the key is saved");
    drop(h);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A GitHub that is made up here: KAT-GUI 99.1.0 is out, or what the test wants. Nothing is asked for and nothing installed.
mod github {
    use crate::news::Source;
    use crate::update::{parse_release, Installed, Release, Version};
    use anyhow::{anyhow, Result};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    const NOTES: &str = "## v99.1.0 — Signals from the future\n\nWhat it is about, in\ntwo lines.\n\n### Added\n\n- **Time travel**: a press is shown before the button is\n  pressed, see [the page](https://example.org/x).\n- A second point, with `code` in it.\n\n### Fixed\n\n- Nothing. There was nothing to fix.";

    fn release(version: &str, platform: &str) -> Release {
        let file = "kat-gui-v99.1.0-x86_64-linux.tar.gz";
        // Those of a release that is being prepared, to see how they look (docs/development.md).
        let notes = std::env::var_os("KAT_GUI_NOTES").map_or(NOTES.to_string(), |f| std::fs::read_to_string(f).unwrap());
        let json = serde_json::json!({ "tag_name": format!("v{version}"), "assets": [{ "name": file }, { "name": format!("{file}.sha256") }], "body": notes });
        parse_release(&json.to_string(), Some(platform)).unwrap()
    }

    fn there() -> Result<PathBuf> {
        Ok(PathBuf::from("/opt/kat-gui"))
    }

    pub const NEWER: Source = Source {
        latest: |_: Duration| Ok(release("99.1.0", "x86_64-linux")),
        updatable: there,
        install: |r, tell| {
            tell(4_000_000, 8_000_000);
            std::thread::sleep(Duration::from_millis(400));
            tell(8_000_000, 8_000_000);
            Ok(Installed { version: r.version, path: there()? })
        },
    };
    pub const BROKEN: Source = Source { install: |_, _| Err(anyhow!("cannot write to /opt: permission denied")), ..NEWER };
    pub const FROM_SOURCE: Source = Source { updatable: || Err(anyhow!("this KAT-GUI was built from source")), ..NEWER };
    /// Its files are still being built.
    pub const TOO_EARLY: Source = Source { latest: |_| Ok(release("99.1.0", "aarch64-macos")), ..NEWER };
    pub const NEWEST: Source = Source { latest: |_| Ok(release(&Version::current().to_string(), "x86_64-linux")), ..NEWER };
    pub static ASKED: AtomicU32 = AtomicU32::new(0);
    /// No network; how often it was asked.
    pub const SILENT: Source = Source {
        latest: |_| {
            ASKED.fetch_add(1, Ordering::SeqCst);
            Err(anyhow!("cannot reach GitHub (no network?)"))
        },
        ..NEWER
    };
}

fn start_with_github(source: crate::news::Source, dir: Option<PathBuf>) -> Harness<'static, App> {
    start_with(Start { updates: Some(source), dir, radio: How { discover: no_radio, ..How::default() }, ..Start::default() })
}

/// A newer version is told about at the start, with what is new in it, and installed when the user wants that.
#[test]
fn a_new_version_is_offered_and_installed() {
    let mut h = start_with_github(github::NEWER, None);
    until_says(&mut h, "KAT-GUI 99.1.0 is out. This is ");
    click(&mut h, "Not now");
    assert!(says(&h, "99.1.0").is_none(), "it was put away");
    // It is still there in Settings.
    click(&mut h, "Settings");
    assert!(says(&h, "KAT-GUI 99.1.0 is out.").is_some());
    click(&mut h, "See what is new");
    for words in ["v99.1.0 — Signals from the future", "What it is about, in two lines.", "Time travel: a press is shown before the button is pressed, see the page.", "A second point, with code in it."] {
        assert!(h.query_by_label(words).is_some(), "{words}");
    }
    click(&mut h, "Close");
    assert!(h.query_by_label("Install").is_none());
    click(&mut h, "See what is new");
    click(&mut h, "Install");
    until_says(&mut h, "Downloading KAT-GUI 99.1.0, 50%");
    until_says(&mut h, "KAT-GUI 99.1.0 is installed. Close KAT-GUI and open it again to use it.");
    assert!(h.query_by_label("What is new").is_none() && h.query_by_label("Install").is_none(), "once is enough");
    click(&mut h, "Dismiss");
    assert!(says(&h, "is installed.").is_none() && says(&h, "starts the next time").is_some());
}

/// What goes wrong with it is said, and it can be tried again. What cannot work is said before anything is downloaded.
#[test]
fn a_new_version_that_cannot_be_installed_says_why() {
    let mut h = start_with_github(github::BROKEN, None);
    until_says(&mut h, "is out. This is ");
    click(&mut h, "What is new");
    click(&mut h, "Install");
    until_says(&mut h, "KAT-GUI 99.1.0 was not installed: cannot write to /opt: permission denied.");
    assert!(h.query_by_label("What is new").is_some());
    for (source, why) in [(github::FROM_SOURCE, "this KAT-GUI was built from source"), (github::TOO_EARLY, "It has no download for this computer yet")] {
        let mut h = start_with_github(source, None);
        until_says(&mut h, "is out. This is ");
        click(&mut h, "What is new");
        assert!(says(&h, why).is_some() && h.query_by_label("Install").is_none(), "{why}");
    }
}

/// Without a network nothing is said at the start, and the reason when the user asks. It is not asked at the start once that
/// is switched off, nor by a program that was given nobody to ask.
#[test]
fn whether_there_is_a_new_version_is_asked_as_the_user_wants() {
    use std::sync::atomic::Ordering;
    let dir = temp("versions");
    let mut h = start_with_github(github::SILENT, Some(dir.clone()));
    click(&mut h, "Settings");
    until(&mut h, "it was not asked", &|_| github::ASKED.load(Ordering::SeqCst) == 1);
    std::thread::sleep(Duration::from_millis(50));
    h.run_steps(3);
    assert!(says(&h, "There was no answer").is_none() && h.state().told().is_empty());
    click(&mut h, "Look for a new version");
    until_says(&mut h, "There was no answer: cannot reach GitHub");
    assert_eq!(github::ASKED.load(Ordering::SeqCst), 2);
    click(&mut h, "Look for one whenever KAT-GUI starts");
    drop(h);
    let mut h = start_with_github(github::SILENT, Some(dir.clone()));
    click(&mut h, "Settings");
    std::thread::sleep(Duration::from_millis(50));
    h.run_steps(3);
    assert_eq!(github::ASKED.load(Ordering::SeqCst), 2, "it was switched off");
    drop(h);
    let mut h = start_with_github(github::NEWEST, None);
    click(&mut h, "Settings");
    until_says(&mut h, "This is the newest one.");
    let mut h = start(Vec::new(), None);
    click(&mut h, "Settings");
    assert!(h.query_by_label("Look for a new version").is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Pictures of a new version: the line, the window, and Settings.
#[test]
#[ignore = "draws pictures into KAT_GUI_SHOTS"]
fn shots_of_a_new_version() {
    for (flavour, colours) in [("mocha", None), ("latte", Some("Latte"))] {
        let mut h = start_with_github(github::NEWER, None);
        if let Some(c) = colours {
            click(&mut h, c);
        }
        until_says(&mut h, "is out. This is ");
        shot(&mut h, &format!("version-line-{flavour}"));
        click(&mut h, "What is new");
        shot(&mut h, &format!("version-window-{flavour}"));
        click(&mut h, "Close");
        click(&mut h, "Settings");
        shot(&mut h, &format!("version-settings-{flavour}"));
        click(&mut h, "See what is new");
        click(&mut h, "Install");
        until_says(&mut h, "50%");
        shot(&mut h, &format!("version-installing-{flavour}"));
    }
}

/// A picture of the hop controls.
#[test]
#[ignore = "draws pictures into KAT_GUI_SHOTS"]
fn shots_of_hopping() {
    for (flavour, colours) in [("mocha", None), ("latte", Some("Latte"))] {
        let mut h = start_with(Start { radio: How { discover: pretended, ..How::default() }, ..Start::default() });
        if let Some(c) = colours {
            click(&mut h, c);
        }
        click(&mut h, "Live");
        until(&mut h, "no radio", &|a| a.radio().shared().found.as_ref().is_some_and(|f| !f.is_empty()));
        click(&mut h, "Hop over frequencies");
        // Eight seconds, with signals on 433.92 MHz and one on 868.35.
        hopped(&mut h, &[315_000_000, 433_920_000, 868_350_000], 80, 49..52);
        shot(&mut h, &format!("hopping-{flavour}"));
        click(&mut h, "Waterfall");
        shot(&mut h, &format!("hopping-waterfall-{flavour}"));
    }
}

/// With a HackRF or an RTL-SDR plugged in: it goes over the frequencies in turn, does not record while it does, and a
/// recording ends when the radio is tuned to another frequency. It only listens.
#[test]
#[ignore]
fn a_real_radio_hops() {
    let dir = temp("hopping");
    let mut h = start_with(Start { recordings: Some(dir.clone()), ..Start::default() });
    until(&mut h, "no radio found", &|a| a.radio().shared().found.is_some() && !a.radio().shared().looking);
    println!("found {:?}", h.state().radio().choice().map(|c| c.name()));
    assert!(h.state().radio().choice().is_some_and(|c| c.can_hop()), "a HackRF or an RTL-SDR is needed");
    let run = |h: &mut Harness<'static, App>, ms: u64| {
        let since = Instant::now();
        while since.elapsed() < Duration::from_millis(ms) {
            h.step();
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let list = vec![315_000_000, 433_920_000, 868_350_000];
    let t = &mut h.state_mut().radio_mut().tuning;
    (t.hop, t.hop_frequencies) = (true, list.clone());
    click(&mut h, "Live");
    click(&mut h, "Start");
    until(&mut h, "it did not start", &|a| a.radio().shared().state == State::On && a.radio().shared().air.now_us > 0);
    let (mut seen, since) = (Vec::new(), Instant::now());
    while seen.len() < 60 && since.elapsed() < Duration::from_secs(10) {
        let at = h.state().radio().shared().air.tuned_hz;
        if seen.last() != at.as_ref() {
            seen.extend(at);
        }
        run(&mut h, 10);
    }
    println!("{} frequencies in {:.1} s", seen.len(), since.elapsed().as_secs_f64());
    // In turn, and round again. (It starts where it is tuned to, and one can be missed between two looks.)
    assert!(seen.len() > 30 && list.iter().all(|f| seen.iter().filter(|s| *s == f).count() > 8), "{seen:?}");
    for name in ["hops-live-1", "hops-live-2", "hops-live-3"] {
        run(&mut h, 70);
        shot(&mut h, name);
    }
    click(&mut h, "Waterfall");
    for name in ["hops-waterfall-1", "hops-waterfall-2"] {
        run(&mut h, 170);
        shot(&mut h, name);
    }
    // Asked for all the same, it is not recorded.
    h.state().radio().record(dir.clone());
    until(&mut h, "it does not say why", &|a| a.told().iter().any(|t| t.contains("a recording has one frequency")));
    assert!(h.state().radio().shared().recording.is_none() && !dir.exists());
    click(&mut h, "433.920");
    until(&mut h, "it hops on", &|a| a.radio().shared().air.tuned_hz == Some(433_920_000));
    click(&mut h, "Record IQ");
    until(&mut h, "it did not record", &|a| a.radio().shared().recording.as_ref().is_some_and(|r| r.bytes > 4_000_000));
    click(&mut h, "868.350");
    until(&mut h, "the recording did not end", &|a| a.docs.len() == 1);
    let doc = &h.state().docs[0];
    println!("recorded {}, {:.1} s", doc.rec.name, doc.rec.length_us() as f64 / 1e6);
    assert!(doc.rec.name.contains("433670000Hz") && doc.rec.length_us() > 900_000);
    run(&mut h, 700);
    {
        let s = h.state().radio().shared();
        assert!(s.air.tuned_hz == Some(868_350_000) && s.recording.is_none(), "{:?}", s.air.tuned_hz);
    }
    click(&mut h, "Stop");
    until(&mut h, "it did not stop", &|a| a.radio().shared().state == State::Off);
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// An SDR can hop over frequencies: the switch and the list are on the receiver panel, and picking one frequency turns
/// hopping off. (A pretended HackRF, so no radio is opened.)
#[test]
fn an_sdr_hops_over_frequencies() {
    let mut h = start_with(Start { radio: How { discover: pretended, ..How::default() }, ..Start::default() });
    click(&mut h, "Live");
    until(&mut h, "no radio found", &|a| a.radio().shared().found.as_ref().is_some_and(|f| !f.is_empty()));
    h.run_steps(3);
    // A HackRF hops, so the switch is there.
    assert!(h.query_by_label("Hop over frequencies").is_some(), "the hop switch is shown for a HackRF");
    click(&mut h, "Hop over frequencies");
    assert!(h.state().radio().tuning.hop && h.state().radio().tuning.hop_plan().is_some_and(|p| p.frequencies.len() >= 2));
    assert!(says(&h, "Hopping over 7 frequencies").is_some(), "the header says it is hopping");
    // Looking into the frequency field and leaving it chooses nothing.
    h.get_by_label("Frequency, MHz").focus();
    h.run_steps(2);
    h.get_by_label("Over, MHz").focus();
    h.run_steps(3);
    assert!(h.state().radio().tuning.hop, "still hopping");
    // 433 is 433.000 MHz, where a remote on 433.92 is not heard.
    assert!(says(&h, "is not heard on").is_none());
    h.state_mut().radio_mut().tuning.hop_frequencies = vec![315_000_000, 433_000_000];
    h.run_steps(3);
    assert!(says(&h, "A remote on 433.92 MHz is not heard on 433.000 MHz").is_some());
    // Picking one frequency stops hopping.
    click(&mut h, "433.920");
    assert!(!h.state().radio().tuning.hop && h.state().radio().tuning.frequency == 433_920_000);
    assert!(says(&h, "is not heard on").is_none() && says(&h, "Hopping").is_none());
}

/// Samples of a radio that is tuned to each of `on` in turn, a tenth of a second at a time: noise, and in the `loud` ones
/// of these times a carrier where a remote on that frequency would be.
fn hopped(h: &mut Harness<'static, App>, on: &[u32], times: usize, loud: std::ops::Range<usize>) {
    use kat_core::radio::dsp::IqFormat;
    const RATE: u32 = 2_000_000;
    let mut tap = h.state().radio().pretend_to_hear(&h.ctx.clone(), on.len() > 1);
    let (session, step) = (kat_radio::rx::new_session(), RATE as usize / 10);
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    for n in 0..times {
        let target = on[n % on.len()];
        let bytes: Vec<u8> = (0..step)
            .flat_map(|i| {
                let noise = [0, 8].map(|k| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    ((x >> (50 + k)) & 3) as f64 - 1.5
                });
                let turn = i as f64 * 250_000.0 / f64::from(RATE) * std::f64::consts::TAU;
                let carrier = if loud.contains(&n) && i % 1_000 < 500 { 60.0 } else { 0.0 };
                [(noise[0] + carrier * turn.cos()) as i8 as u8, (noise[1] + carrier * turn.sin()) as i8 as u8]
            })
            .collect();
        tap(&kat_radio::rx::Samples { bytes: &bytes, format: IqFormat::Cs8, sample_rate: RATE, centre_hz: kat_radio::rx::lo_for(target, RATE), target_hz: target, session, at: (n * step) as u64 });
    }
    h.run_steps(3);
}

/// While it hops the picture stands still, and what was sent on any of the frequencies stays in it. What it hears is not
/// recorded, as a recording has one frequency, and a recording that runs is not hopped away from.
#[test]
fn a_hopping_radio_is_shown_and_not_recorded() {
    let dir = temp("hops");
    let mut h = start_with(Start { recordings: Some(dir.clone()), radio: How { discover: pretended, ..How::default() }, ..Start::default() });
    until(&mut h, "no radio found", &|a| a.radio().choice().is_some());
    click(&mut h, "Live");
    click(&mut h, "Hop over frequencies");
    hopped(&mut h, &[315_000_000, 433_920_000, 868_350_000], 10, 4..5);
    {
        let s = h.state().radio().shared();
        let rows = s.air.rows.as_ref().unwrap();
        // The carrier, on 433.92 MHz: an eighth of the band above its middle, in the peaks still after five more hops.
        let at = rows.bins * 5 / 8;
        assert!(rows.peak[at - 2..at + 2].iter().any(|db| *db > rows.quiet_db() + 40.0), "the peak is gone");
        assert_eq!((rows.band().start, rows.zero_at(450_000.0)), (-1_250_000.0, 433_920_000.0));
    }
    assert!(h.get_by_label("Record IQ").accesskit_node().is_disabled());
    assert!(!h.get_by_label("Hop over frequencies").accesskit_node().is_disabled());
    // Chosen on the waterfall, a frequency is the only one from then on.
    click(&mut h, "Waterfall");
    assert!(says(&h, "Hopping over 7 frequencies").is_some());
    h.state_mut().radio_mut().tuning.hop = false;
    h.run_steps(3);
    assert!(!h.get_by_label("Record IQ").accesskit_node().is_disabled());
    h.state().radio().shared().recording = Some(kat_radio::recorder::RecordingStatus { path: dir.join("x.cs8"), bytes: 1, dropped_buffers: 0 });
    h.run_steps(3);
    assert!(h.get_by_label("Hop over frequencies").accesskit_node().is_disabled());
}

/// A remote heard while the radio hops: one click stays on the frequency it was heard on, and it can be recorded there.
#[test]
fn a_hopping_radio_stays_where_a_remote_was_heard() {
    let dir = temp("stay");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = start_with(Start { recordings: Some(dir.clone()), radio: How { discover: pretended, ..How::default() }, ..Start::default() });
    until(&mut h, "no radio found", &|a| a.radio().choice().is_some());
    click(&mut h, "Live");
    click(&mut h, "Hop over frequencies");
    hopped(&mut h, &[315_000_000, 433_920_000, 868_350_000], 10, 4..5);
    assert!(h.query_by_label_contains("Stay on").is_none(), "nothing was heard yet");
    // A remote, heard while the radio stood on 433.92 MHz: its fifth stop, from 0.4 to 0.5 s.
    {
        let made = kat_core::recording::open(&made(&dir, 1)).unwrap();
        let pairs = made.pulses.iter().map(|p| StoredLevelDuration { level: p.level, duration_us: p.duration_us }).collect();
        let mut c = Capture::from_pairs_with_rf(0, 433_920_000, pairs, Some(RfModulation::AM));
        c.on_air = Some(OnAir { session: 1, start_us: 0, end_us: made.length_us(), signal_us: 0 });
        h.state().radio().shared().air.live.hear(c, 420_000, None);
    }
    h.run_steps(3);
    assert!(h.get_by_label("Record IQ").accesskit_node().is_disabled());
    shot(&mut h, "stay");
    click(&mut h, "Stay on 433.920 MHz");
    let t = &h.state().radio().tuning;
    assert_eq!((t.hop, t.frequency), (false, 433_920_000));
    assert!(!h.get_by_label("Record IQ").accesskit_node().is_disabled() && h.query_by_label_contains("Stay on").is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A remote's car is offered from the name of its recording, as the library names its files, and once taken it is its car;
/// a press saved as a file of its own has it too.
#[test]
fn the_car_is_offered_from_the_recordings_name() {
    let dir = temp("car-from-name");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("2016_ford_escape_l2_u1.sub");
    std::fs::rename(made(&dir, 3), &file).unwrap();
    let mut h = start(vec![file], Some(dir.join("data")));
    click(&mut h, "Save press");
    assert_eq!(h.state().keeping.as_ref().map(|k| k.car_title()), Some("2016 Ford Escape".to_string()));
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    click(&mut h, "Remotes");
    assert!(says(&h, "Its recording's name says: 2016 Ford Escape.").is_some());
    click(&mut h, "Take it");
    assert_eq!(h.state().library.remotes[0].car.title(), "2016 Ford Escape");
    assert!(h.query_by_label("Take it").is_none() && h.state().library.is_kept(&h.state().library.remotes[0].key()));
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The buttons a file's name says were pressed name its presses in one go, as the library names its recordings; where the
/// name says more or fewer, that is told.
#[test]
fn the_files_name_names_the_presses() {
    let dir = temp("named-by-file");
    let _ = std::fs::remove_dir_all(&dir);
    for (presses, name, offered) in [(3, "2020_made_up_gate_l2_u1.sub", true), (2, "2020_made_up_gate_l2_u1.sub", false)] {
        let file = dir.join(format!("{presses}")).join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::rename(made(file.parent().unwrap(), presses), &file).unwrap();
        let mut h = start(vec![file], Some(dir.join(format!("data-{presses}"))));
        click(&mut h, "Waveform");
        assert!(says(&h, "Its name says: Lock twice, Unlock.").is_some(), "{presses}");
        assert_eq!(h.query_by_label("Name them so").is_some(), offered, "{presses}");
        if offered {
            click(&mut h, "Name them so");
            let names: Vec<&str> = h.state().docs[0].notes.buttons.iter().map(|b| b.1.as_str()).collect();
            assert_eq!(names, ["Lock", "Lock", "Unlock"]);
            assert!(h.query_by_label("Its name says: Lock twice, Unlock.").is_none(), "once named, it is not offered again");
        } else {
            assert!(says(&h, "Those are 3 presses, and it has 2 presses: name them one by one.").is_some());
            click(&mut h, "Several, or another");
            assert!(says(&h, "Lock twice, Unlock").is_some(), "the window has the name's buttons");
        }
        drop(h);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A long part that changes as random bits do is told to be most likely encrypted; a short one, or one that counts, is not.
/// Beside the waveform what Bits found is told, and that it says the signal is a remote.
#[test]
fn an_encrypted_part_is_told() {
    let dir = temp("encrypted");
    let _ = std::fs::remove_dir_all(&dir);
    for (file, last, encrypted) in [(encrypted(&dir), "Field Changes", true), (checked(&dir), "Field Changes", false)] {
        let mut h = start(vec![file], Some(dir.join("data")));
        click(&mut h, "Waveform");
        click(&mut h, "Several, or another");
        h.get_by_label("Which buttons were pressed").focus();
        h.run_steps(2);
        h.get_by_label("Which buttons were pressed").type_text(&["lock, unlock, trunk"; 4].join(", "));
        h.run_steps(3);
        click(&mut h, "Name them");
        click(&mut h, "Bits");
        h.run_steps(8);
        h.query_all_by_label(last).last().unwrap().click();
        h.run_steps(5);
        assert_eq!(says(&h, "Most likely it is encrypted, a rolling code.").is_some(), encrypted);
        if encrypted {
            assert!(says(&h, "of its 32 bits change, as many as when they are random").is_some());
        }
        // What Bits found is told beside the waveform too, and it says that this is a remote.
        click(&mut h, "Waveform");
        h.run_steps(5);
        let (found, why) = if encrypted {
            ("What seems to be the button in bits 19 to 21, a counter in bits 23 to 33 and bits 34 to 65 that change as random ones do, most likely encrypted.", "but it counts from press to press: it is a remote KAT does not know yet.")
        } else {
            ("a CRC-8/NRSC-5 in bits 42 to 49 that holds in all 12 presses.", "but a checksum holds in every press of it: it is a remote KAT does not know yet.")
        };
        assert!(says(&h, found).is_some() && says(&h, why).is_some(), "{found}");
        drop(h);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A press whose check fails came in damaged, and a key recorded button by button has it pressed again; one whose first copy
/// failed and whose next held came in whole.
#[test]
fn a_damaged_press_is_told() {
    let dir = temp("damaged");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, sent, damaged) in [("whole", &[(0x49, 8), (0x49, 8)][..], false), ("damaged-first", &[(0x41, 8), (0x49, 3), (0x49, 8)], false), ("damaged", &[(0x41, 8), (0x41, 8)], true)] {
        let rec = kat_core::recording::open(&copies(&dir, name, sent)).unwrap();
        let heard = crate::guide::heard(&rec, 0, rec.length_us() + crate::guide::DONE_US);
        assert_eq!(heard.iter().map(|h| h.damaged).collect::<Vec<_>>(), [damaged], "{name}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A key recorded button by button: KAT-GUI asks for each button in turn and takes the presses it hears for it; at the end it
/// saves one recording, named after the car and the buttons, which opens with each press named and a note of what was pressed.
#[test]
fn a_key_is_recorded_button_by_button() {
    let dir = temp("guide");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let into = dir.join("recordings");
    let mut h = start_with(Start { recordings: Some(into.clone()), radio: How { discover: pretended, ..How::default() }, ..Start::default() });
    until(&mut h, "no radio found", &|a| a.radio().choice().is_some());
    if std::env::var_os("KAT_SMALL").is_some() {
        h.set_size(egui::vec2(960.0, 620.0));
        h.run_steps(3);
    }
    click(&mut h, "Live");
    let ctx = h.ctx.clone();
    let _tap = h.state().radio().pretend_to_hear(&ctx, false);
    shot(&mut h, "guide-live");
    click(&mut h, "Record a key, button by button");
    h.get_by_label("Car").focus();
    h.run_steps(2);
    h.get_by_label("Car").type_text("2016 Subaru BRZ");
    h.run_steps(2);
    click(&mut h, "Button Trunk");
    shot(&mut h, "guide-plan");
    click(&mut h, "Start");
    assert!(h.query_by_label("Press Lock").is_some() && h.get_by_label("Record IQ").accesskit_node().is_disabled());
    // A made-up remote: three presses of one button, then three of another, 1.3 s apart.
    let pulses = gate_remote(&[1, 1, 1, 2, 2, 2]).1;
    let length: u64 = pulses.iter().map(|p| u64::from(p.duration_us)).sum();
    let pairs = pulses.iter().map(|p| StoredLevelDuration { level: p.level, duration_us: p.duration_us }).collect();
    let mut c = Capture::from_pairs_with_rf(0, 433_920_000, pairs, Some(RfModulation::AM));
    c.on_air = Some(OnAir { session: 1, start_us: 0, end_us: length, signal_us: 0 });
    let ends: Vec<u64> = {
        let mut s = h.state().radio().shared();
        s.air.live.hear(c, 500_000, None);
        s.air.live.recording().presses.iter().map(|p| p.end_us).collect()
    };
    assert_eq!(ends.len(), 6);
    // Time goes on: a press counts once nothing more of it can come.
    let time = |h: &mut Harness<'static, App>, us: u64| {
        h.state().radio().shared().air.now_us = us;
        h.run_steps(3);
    };
    time(&mut h, ends[1] + 100_000);
    assert!(h.query_by_label("Once more.").is_none() && h.query_by_label("2 more times.").is_some(), "the second press is not done yet");
    time(&mut h, ends[2] + 800_000);
    assert!(h.query_by_label("Press Unlock").is_some() && h.query_by_label("Lock: 3 times").is_some());
    shot(&mut h, "guide-ask");
    time(&mut h, ends[5] + 800_000);
    assert!(h.query_by_label("That was all").is_some());
    time(&mut h, ends[5] + 2_500_000);
    until(&mut h, "the recording was not opened and named", &|a| a.docs.iter().any(|d| d.notes.buttons.len() == 6));
    let doc = h.state().docs.iter().find(|d| d.notes.buttons.len() == 6).unwrap();
    assert!(doc.rec.path.ends_with("2016_subaru_brz_key1_l3_u3.sub"), "{}", doc.rec.path.display());
    let names: Vec<&str> = doc.notes.buttons.iter().map(|b| b.1.as_str()).collect();
    assert_eq!(names, ["Lock", "Lock", "Lock", "Unlock", "Unlock", "Unlock"]);
    assert_eq!(doc.notes.text, "2016 Subaru BRZ, key 1, recorded button by button: Lock 3 times and Unlock 3 times.");
    assert!(h.query_by_label("Saved").is_some() && h.query_by_label("Next key").is_some());
    shot(&mut h, "guide-saved");
    click(&mut h, "Close");
    shot(&mut h, "guide-closed");
    assert!(h.query_by_label("Record a key, button by button").is_some() && !h.get_by_label("Record IQ").accesskit_node().is_disabled());
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A remote whose frames have no checksum: how many copies of each press read alike says that it came in whole, on Waveform,
/// in the words, in the row of presses, in Remotes and in the report.
#[test]
fn copies_say_whether_a_press_came_in_whole() {
    let dir = temp("copies");
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = start(vec![made(&dir, 3)], Some(dir.join("data")));
    click(&mut h, "Waveform");
    assert_eq!(h.state().docs[0].rec.copies_alike(0), Some((2, 2)));
    assert!(says(&h, "None. 2 copies alike").is_some());
    assert!(says(&h, "but every press was read the same in two copies or more, so they came in whole").is_some());
    let ctx = h.ctx.clone();
    let chips = h.state_mut().docs[0].chips(&ctx).unwrap();
    assert!(chips.iter().all(|c| c.about.ends_with("\n2 copies alike")), "{:?}", chips[0].about);
    until(&mut h, "the remote is not listed", &|a| !a.library.remotes.is_empty());
    let press = &h.state().library.remotes[0].sources[0].presses[0];
    assert_eq!((press.alike, press.checked().as_str()), (Some((2, 2)), "2 copies alike"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Without a radio that can send, nothing is, and the screen says why. A recording that nothing reads the bits of can
/// still be sent as it is.
#[test]
fn sending_says_why_it_cannot() {
    let dir = temp("cannot");
    let mut h = start(vec![checked(&dir)], None);
    click(&mut h, "Edit and send");
    until(&mut h, "radios were not looked for", &|a| a.radio().shared().found.is_some());
    assert!(says(&h, "No radio is plugged in").is_some() && says(&h, "No radio found").is_some());
    let why = |h: &Harness<'static, App>| h.state().radio().send_problem();
    assert!(why(&h).is_some());
    h.get_by_label("Send this frame").click();
    h.run_steps(3);
    assert!(h.state().radio().shared().sending.is_none() && h.state().radio().shared().sent.is_empty());
    // A frequency no radio may send on.
    let a = h.state_mut().docs[0].attempts.values_mut().next().unwrap();
    a.frequency = "1575.42".into();
    h.run_steps(3);
    assert!(says(&h, "KAT-GUI sends between 300 and 928 MHz").is_some());
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A checksum set by hand: it is counted at once in how many presses it holds, kept in the notes, and forgotten again.
#[test]
fn a_checksum_is_set_by_hand() {
    let dir = temp("by-hand");
    let file = checked(&dir);
    let mut h = start(vec![file.clone()], Some(dir.clone()));
    let wait = |h: &mut Harness<'static, App>, what: &str| {
        let since = Instant::now();
        while says(h, what).is_none() {
            assert!(since.elapsed() < Duration::from_secs(30), "{what}");
            std::thread::sleep(Duration::from_millis(20));
            h.step();
        }
        h.run_steps(2);
    };
    click(&mut h, "Edit and send");
    wait(&mut h, "CRC-8/NRSC-5");
    click(&mut h, "Set by hand");
    assert!(says(&h, "It holds in all 12 presses.").is_some());
    let init = h.get_by_label("Init");
    init.focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_label("Init").type_text("0");
    h.run_steps(3);
    assert!(says(&h, "It holds in 0 of 12 presses.").is_some());
    click(&mut h, "Use it");
    assert!(says(&h, " should be ").is_some() || says(&h, " is right").is_some());
    until(&mut h, "the notes were not written", &|a| !a.docs[0].unsaved());
    drop(h);
    let mut h = start(vec![file], Some(dir.clone()));
    click(&mut h, "Edit and send");
    h.run_steps(5);
    wait(&mut h, "It holds in 0 of 12 presses");
    click(&mut h, "Find it");
    wait(&mut h, "It holds in all 12 presses");
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// An unknown signal taken apart: read without help, a field picked and named, a setting spoiled and put back,
/// everything kept for the next time, and exported.
#[test]
fn an_unknown_signal_is_taken_apart() {
    let dir = temp("reverse");
    let file = rolling(&dir);
    let mut h = start(vec![file.clone()], Some(dir.clone()));
    settle(&mut h);
    assert!(h.state().docs[0].rec.presses.is_empty(), "no decoder reads it");
    click(&mut h, "Bits");
    h.run_steps(5);
    let label = |h: &Harness<'static, App>, text: &str| h.query_all_by_label(text).next().is_some();
    for text in ["36 bursts, 12 signals", "These settings fit the signal.", "after the 4.1 ms pause"] {
        assert!(label(&h, text), "{text} is not among {:?}", h.query_all_by_role(egui::Role::Label).map(|n| n.value()).collect::<Vec<_>>());
    }
    // What the bits do was found: they stay, they count, they change.
    assert!(h.query_all_by_label("Field Same").count() >= 1 && label(&h, "Field Counts") && h.query_all_by_label("Field Changes").count() >= 1);
    click(&mut h, "Field Counts");
    assert!(h.query_by_label_contains("count up by 1 from press to press").is_some(), "{:?}", h.query_all_by_label_contains("press").map(|n| n.accesskit_node().label().or(n.value())).collect::<Vec<_>>());
    // Drag across bits 22 to 33 of any burst: the count.
    let across = h.get_by_label("Every burst").rect();
    let at = |bit: f32| egui::pos2(across.left() + across.width() * bit / 49.0, across.top() + 20.0);
    h.drag_at(at(21.5));
    h.run_steps(2);
    h.hover_at(at(27.0));
    h.run_steps(2);
    h.drop_at(at(32.5));
    h.run_steps(3);
    assert!(label(&h, "Bits 22 to 33") && label(&h, "12 different values in 12 signals"));
    let row = |h: &Harness<'static, App>, n: usize| h.query_all_by_role(egui::Role::Row).filter_map(|r| r.accesskit_node().label()).nth(n).unwrap();
    assert!(row(&h, 0).ends_with("3FA") && row(&h, 11).is_empty() || row(&h, 1).ends_with("3FB"), "{} {}", row(&h, 0), row(&h, 1));
    h.get_by_label("Name this field").focus();
    h.run_steps(2);
    h.get_by_label("Name this field").type_text("count");
    h.run_steps(2);
    click(&mut h, "Add field");
    assert!(label(&h, "Field count") && label(&h, "Rename"));
    // The wrong line code is seen to be wrong, and the way back is one click.
    click(&mut h, "A long pulse is 1");
    assert!(!label(&h, "These settings fit the signal."));
    click(&mut h, "Start over");
    assert!(label(&h, "These settings fit the signal."));
    click(&mut h, "Swap 0 and 1");
    click(&mut h, "Field count");
    assert!(row(&h, 0).ends_with("C05"), "{}", row(&h, 0));
    click(&mut h, "Export bits");
    let told = h.query_by_label_contains("The bits are in ").and_then(|n| n.accesskit_node().label().or(n.value())).unwrap();
    let text = std::fs::read_to_string(told.strip_prefix("The bits are in ").unwrap()).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.len() == 37 && lines[0] == "press,button,burst,starts_s,bits,count" && lines[1].ends_with(",C05") && lines[4].starts_with("2,Not read,1,"), "{}", &text[..300]);
    // The notes are written once the hand has rested.
    until(&mut h, "the notes were not written", &|a| !a.docs[0].unsaved());
    drop(h);
    // The next time it is as it was left.
    let mut h = start(vec![file], Some(dir.clone()));
    settle(&mut h);
    click(&mut h, "Bits");
    h.run_steps(5);
    click(&mut h, "Field count");
    assert!(row(&h, 0).ends_with("C05"));
    // Where a bit is in the signal.
    let across = h.get_by_label("Every burst").rect();
    double_click(&mut h, egui::pos2(across.left() + across.width() * 0.5, across.top() + 3.0));
    assert_eq!(h.state().screen, Screen::Capture);
    let view = h.state().docs[0].view;
    assert!(view.width <= 12_000.0 && (300_000.0..400_000.0).contains(&view.middle()), "{view:?}");
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn nothing_to_analyse_is_said() {
    let dir = temp("nothing");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("noise.sub");
    let mut seed = 3u32;
    let raw: Vec<String> = (0..2_000).map(|i| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (if i % 2 == 0 { 1 } else { -1 } * (60 + i64::from(seed >> 8) % 900)).to_string()
    }).collect();
    std::fs::write(&path, format!("Filetype: Flipper SubGhz RAW File\nVersion: 1\nFrequency: 433920000\nPreset: FuriHalSubGhzPresetOok650Async\nProtocol: RAW\nRAW_Data: {}\n", raw.join(" "))).unwrap();
    let mut h = start(vec![path], None);
    settle(&mut h);
    click(&mut h, "Timing");
    h.run_steps(5);
    // Noise is measured as the whole recording: it keeps no clock, and no protocol sends like it.
    assert!(h.query_all_by_label("Whole recording").count() >= 1 && h.query_by_label("Not clear").is_some());
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_receivers_settings_are_kept() {
    let dir = temp("tuning");
    let mut h = start(vec![], Some(dir.clone()));
    click(&mut h, "Live");
    let since = Instant::now();
    while h.query_by_label("No radio found").is_none() {
        assert!(since.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    assert!(h.query_by_label("RTL-SDR: not found").is_some());
    click(&mut h, "868.350");
    assert_eq!(h.state().radio().tuning.frequency, 868_350_000);
    h.get_by_label("Frequency, MHz").focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_label("Frequency, MHz").type_text("434,42");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().radio().tuning.frequency, 434_420_000);
    click(&mut h, "FM");
    click(&mut h, "Zoom out");
    drop(h);
    let h = start(vec![], Some(dir.clone()));
    let app = h.state();
    assert_eq!((app.radio().tuning.frequency, app.radio().tuning.demodulation, app.radios.front().sight.window), (434_420_000, crate::radio::Demodulation::Fm, 20.0));
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_saved_key_says_what_it_holds() {
    let Some(file) = library("kia-hyundai/hyu_v0_n1.sub") else { return };
    let mut h = start(vec![file], None);
    for screen in ["Overview", "Waveform"] {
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
    // The buttons beside them stay in the window; those with no room are in a list, and the one on screen can be closed.
    let (open, last) = (h.get_by_label("Open").rect(), h.get_by_label("Settings").rect());
    assert!(open.left() > 700.0 && last.right() <= 1440.0, "{open:?} {last:?}");
    let shut = h.get_by_label("Close recording_number_4_of_nine.sub").rect();
    assert!(shut.right() < open.left(), "{shut:?}");
    click(&mut h, "All 9");
    click(&mut h, "recording_number_7_of_nine.sub");
    assert_eq!(h.state().active, 7);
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
    let mut h = start_with(Start { files, recordings: Some(dir.clone()), radio: How { discover: no_radio, ..How::default() }, ..Start::default() });
    for flavour in ["mocha", "latte"] {
        h.state_mut().active = 0;
        h.state_mut().screen = Screen::Capture;
        h.run_steps(2);
        click(&mut h, "Press 3: Lock");
        h.state_mut().docs[0].with = With::Next;
        let doc = &mut h.state_mut().docs[0];
        doc.view.width = 17_000.0;
        doc.go_to(2);
        shot(&mut h, &format!("capture-{flavour}"));
        h.state_mut().docs[0].show_burst(2);
        shot(&mut h, &format!("capture-burst-{flavour}"));
        h.state_mut().screen = Screen::Session;
        shot(&mut h, &format!("session-pulses-{flavour}"));
        h.state_mut().screen = Screen::Analysis;
        h.run_steps(3);
        click(&mut h, "Press 1: Remote start");
        h.run_steps(20);
        shot(&mut h, &format!("analysis-{flavour}"));
        h.state_mut().screen = Screen::Reverse;
        h.run_steps(20);
        shot(&mut h, &format!("reverse-{flavour}"));
        if iq {
            (h.state_mut().active, h.state_mut().screen) = (1, Screen::Session);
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
            h.state_mut().screen = Screen::Analysis;
            h.run_steps(20);
            shot(&mut h, &format!("analysis-iq-{flavour}"));
            h.state_mut().screen = Screen::Reverse;
            h.run_steps(20);
            shot(&mut h, &format!("reverse-iq-{flavour}"));
        }
        // A few more, as from an import.
        h.state_mut().library.import(["honda/2019_honda_civic_ex_lock_x3_unlock_x2.sub", "stellantis-us/2019_chrysler_pacifica_ul2_l2_t2_rs2_sd2_sd2_p2_t2.sub", "suzuki/suzuki_ts002_unlock_lock_x10.sub"].into_iter().filter_map(library).collect());
        until(&mut h, "still importing", &|a| !a.is_busy());
        for (remote, name) in [("FCA7C7BF", "2016 Ford Escape"), ("B1B2F7CA", "2026 VW Amarok"), ("Honda", "2019 Honda Civic EX"), ("Fiat", "2019 Chrysler Pacifica"), ("Suzuki", "Suzuki key")] {
            let library = &mut h.state_mut().library;
            if let Some(i) = library.remotes.iter().position(|r| r.has(remote)) {
                library.edit(i, |r| r.name = name.into());
                if remote == "FCA7C7BF" {
                    library.edit(i, |r| r.car = crate::library::Car { year: "2016".into(), make: "Ford".into(), model: "Escape".into(), region: "NA".into() });
                }
            }
        }
        (h.state_mut().active, h.state_mut().screen) = (0, Screen::Capture);
        h.run_steps(2);
        click(&mut h, "Dismiss");
        click(&mut h, "Remotes");
        shot(&mut h, &format!("remotes-{flavour}"));
        click(&mut h, "Bits");
        shot(&mut h, &format!("remotes-bits-{flavour}"));
        click(&mut h, "Hex");
        if iq {
            click(&mut h, "2026 VW Amarok, Ford V3");
            shot(&mut h, &format!("remotes-iq-{flavour}"));
        }
        if flavour == "mocha" {
            click(&mut h, "Latte");
        }
    }
    // A remote with every kind of field in its frame.
    if let Some(file) = library("stellantis-us/2019_chrysler_pacifica_ul2_l2_t2_rs2_sd2_sd2_p2_t2.sub") {
        let mut h = start_with(Start { files: vec![file], recordings: Some(dir.clone()), radio: How { discover: no_radio, ..How::default() }, ..Start::default() });
        h.run_steps(5);
        h.state_mut().library.edit(0, |r| r.name = "2019 Chrysler Pacifica".into());
        click(&mut h, "Remotes");
        shot(&mut h, "remotes-fields");
        click(&mut h, "Latte");
        click(&mut h, "Bits");
        h.run_steps(20);
        shot(&mut h, "reverse-fields");
    }
    if let Some(play) = std::env::var_os("KAT_GUI_IQ").map(PathBuf::from) {
        let mut h = start(vec![], None);
        h.run_steps(20);
        shot(&mut h, "live-off");
        let radio = How { play: vec![play], speed: f64::INFINITY, discover: no_radio, ..How::default() };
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
    for (screen, name) in [(Screen::Capture, "small-capture"), (Screen::Session, "small-session"), (Screen::Analysis, "small-analysis"), (Screen::Reverse, "small-reverse"), (Screen::Remotes, "small-remotes")] {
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
    click(&mut other, "Overview");
    click(&mut other, "Change frequency or rate");
    shot(&mut other, "plain-session");
    if let Some(key) = library("kia-hyundai/hyu_v0_n1.sub") {
        let mut h = start(vec![key, dir.join("missing.sub")], None);
        shot(&mut h, "key");
        click(&mut h, "Close hyu_v0_n1.sub");
        shot(&mut h, "welcome");
    }
}

/// Peugeot / Citroën (PSA) presses that KAT could not decrypt are read once the key is found, as desktop KAT does on its
/// own: the remote is searched once and its other presses are read at once, so each shows its button and counter.
#[test]
fn psa_presses_show_their_button_and_counter() {
    let Some(file) = library("psa/delphi_remote_lock_x10.sub") else { return };
    let mut h = start(vec![file], None);
    let rec = h.state().docs[0].rec.clone();
    let psa: Vec<_> = rec.frames.iter().filter(|f| f.protocol == "PSA").collect();
    assert!(psa.len() >= 10, "ten Lock presses of one remote");
    // Every one is decrypted: one search, then its siblings for free.
    assert!(psa.iter().all(|f| f.signal.serial == Some(0x725335) && f.signal.counter.is_some() && f.check == Some(true)), "all decrypted");
    assert!(psa.iter().all(|f| f.button_label() == "Lock"), "the button shows");
    // The press on screen shows it too.
    click(&mut h, "Press 1: Lock");
    assert!(says(&h, "725335").is_some() && h.state().docs[0].rec.press_frame(0).unwrap().counter().is_some());
}
