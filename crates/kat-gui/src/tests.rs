//! The interface, run without a window.

use crate::app::{App, Screen};
use crate::session::measure;
use eframe::egui;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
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

fn start(files: Vec<PathBuf>, dir: Option<PathBuf>) -> Harness<'static, App> {
    let mut h = Harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_eframe(move |cc| App::with_dir(&cc.egui_ctx, &files, dir));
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
    let h = start(vec![], Some(data));
    assert!(h.query_by_label("Mocha").is_some() && h.query_by_label("Choose a file").is_some());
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
    h.input_mut().dropped_files.push(std::sync::Arc::new(Dropped(dir.join(".").join(&given[4]))));
    settle(&mut h);
    assert_eq!((names(&h), h.state().active), (given, 4));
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
    let shot = |h: &mut Harness<'static, App>, name: &str| {
        if name != "session-notes" {
            h.remove_cursor();
        }
        h.run_steps(3);
        h.render().unwrap().save(dir.join(format!("{name}.png"))).unwrap();
    };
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
