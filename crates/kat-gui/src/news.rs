//! A newer KAT-GUI: the line that says it is out, the window that tells what is new in it, and installing it. The work is
//! done in update.rs.

use crate::theme::{bold, primary, warning, Palette};
use crate::update::{self, Installed, Release, Version, RELEASES_PAGE};
use eframe::egui::{self, Button, Context, Id, Label, Margin, Modal, Panel, RichText, ScrollArea, Ui};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

/// How long GitHub may take to say which version is the newest.
const PATIENCE: Duration = Duration::from_secs(20);
/// How long the program waits at its end for a version that is just being put in place: that is tried out first.
const LAST: Duration = Duration::from_secs(40);

/// Told how much of a download has come, and of how much (bytes; 0: not known).
type Tell<'a> = &'a mut dyn FnMut(u64, u64);

/// Where new versions come from. A test has one of its own.
#[derive(Clone, Copy)]
pub struct Source {
    pub latest: fn(Duration) -> anyhow::Result<Release>,
    /// Whether this KAT-GUI can be replaced, or why not.
    pub updatable: fn() -> anyhow::Result<PathBuf>,
    pub install: fn(&Release, Tell<'_>) -> anyhow::Result<Installed>,
}

/// KAT-GUI's releases.
pub const GITHUB: Source = Source { latest: update::latest, updatable: update::updatable, install: update::install };

enum State {
    /// Nobody has asked, or there was no answer: why, if it was the user who asked. A network may well be absent.
    Unknown(Option<String>),
    Asking { answer: Receiver<anyhow::Result<Release>>, by_hand: bool },
    Newest,
    Out(Release),
    /// How much of it has come, and of how much (bytes; 0: not known).
    Installing { release: Release, come: Arc<(AtomicU64, AtomicU64)>, answer: Receiver<anyhow::Result<Installed>> },
    /// It starts the next time.
    Installed(Version),
}

pub struct News {
    /// None: nobody is ever asked.
    source: Option<Source>,
    /// Ask when the program starts.
    pub at_start: bool,
    state: State,
    /// The user has put the line away.
    away: bool,
    /// The window is open.
    open: bool,
}

impl News {
    pub fn new(ctx: &Context, source: Option<Source>, at_start: bool) -> Self {
        let mut news = Self { source, at_start, state: State::Unknown(None), away: false, open: false };
        if at_start {
            news.ask(ctx, false);
        }
        news
    }

    fn ask(&mut self, ctx: &Context, by_hand: bool) {
        let Some(source) = self.source else { return };
        let (tell, answer) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            drop(tell.send((source.latest)(PATIENCE)));
            ctx.request_repaint();
        });
        self.state = State::Asking { answer, by_hand };
    }

    fn install(&mut self, ctx: &Context) {
        let (Some(source), State::Out(release)) = (self.source, &self.state) else { return };
        let (tell, answer) = channel();
        let (release, come, ctx) = (release.clone(), Arc::new((AtomicU64::new(0), AtomicU64::new(0))), ctx.clone());
        let (wanted, count) = (release.clone(), come.clone());
        std::thread::spawn(move || {
            let done = (source.install)(&wanted, &mut |got, of| {
                count.0.store(got, Ordering::Relaxed);
                count.1.store(of, Ordering::Relaxed);
                ctx.request_repaint();
            });
            drop(tell.send(done));
            ctx.request_repaint();
        });
        (self.state, self.open) = (State::Installing { release, come, answer }, false);
    }

    /// Take the answers that have come. What the user has to be told: it could not be installed.
    pub fn arrivals(&mut self) -> Option<String> {
        match &self.state {
            State::Asking { answer, by_hand } => {
                let answer = match answer.try_recv() {
                    Err(TryRecvError::Empty) => return None,
                    Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("the search ended")),
                    Ok(answer) => answer,
                };
                self.state = match answer {
                    Ok(release) if release.is_newer() => State::Out(release),
                    Ok(_) => State::Newest,
                    Err(e) => State::Unknown(by_hand.then(|| format!("{e:#}"))),
                };
                self.away = false;
                None
            }
            State::Installing { release, answer, .. } => {
                let answer = match answer.try_recv() {
                    Err(TryRecvError::Empty) => return None,
                    Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("the download ended")),
                    Ok(answer) => answer,
                };
                self.away = false;
                match answer {
                    Ok(installed) => {
                        self.state = State::Installed(installed.version);
                        None
                    }
                    Err(e) => {
                        let why = format!("KAT-GUI {} was not installed: {e:#}.", release.version);
                        self.state = State::Out(release.clone());
                        Some(why)
                    }
                }
            }
            _ => None,
        }
    }

    /// The program ends. What is being downloaded is given up, and nothing has been changed; but what is being put in place
    /// is waited for.
    pub fn finish(&mut self) {
        if let State::Installing { come, answer, .. } = &self.state {
            let (got, of) = (come.0.load(Ordering::Relaxed), come.1.load(Ordering::Relaxed));
            if of > 0 && got == of {
                let _ = answer.recv_timeout(LAST);
            }
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The line over the screens.
    pub fn line(&mut self, ui: &mut Ui, p: &Palette) {
        let (words, share) = match &self.state {
            State::Out(r) if !self.away => (format!("KAT-GUI {} is out. This is {}.", r.version, Version::current()), None),
            State::Installed(v) if !self.away => (format!("KAT-GUI {v} is installed. Close KAT-GUI and open it again to use it."), None),
            State::Installing { release, come, .. } => {
                let (got, of) = (come.0.load(Ordering::Relaxed), come.1.load(Ordering::Relaxed));
                let share = if of > 0 { got as f32 / of as f32 } else { 0.0 };
                let words = if share < 1.0 { format!("Downloading KAT-GUI {}, {:.0}%", release.version, share * 100.0) } else { format!("Installing KAT-GUI {}", release.version) };
                (words, Some(share))
            }
            _ => return,
        };
        let out = matches!(self.state, State::Out(_));
        Panel::top("news").frame(egui::Frame::new().fill(p.tint(p.blue, 0.18)).inner_margin(Margin::symmetric(16, 7))).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if share.is_none() && ui.button(if out { "Not now" } else { "Dismiss" }).clicked() {
                        self.away = true;
                    }
                    if out && ui.button("What is new").clicked() {
                        self.open = true;
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(Label::new(words).truncate()));
                });
            });
            if let Some(share) = share {
                ui.add(egui::ProgressBar::new(share).fill(p.blue).desired_height(6.0));
            }
        });
    }

    /// The window that tells what is new.
    pub fn window(&mut self, ctx: &Context, p: &Palette) {
        let (State::Out(release), Some(source), true) = (&self.state, self.source, self.open) else {
            self.open = false;
            return;
        };
        let (mut install, mut close) = (false, false);
        let frame = egui::Frame::new().fill(p.mantle).corner_radius(14.0).inner_margin(Margin::same(22)).stroke(egui::Stroke::new(1.0, p.surface1));
        let window = Modal::new(Id::unique("what-is-new")).frame(frame).show(ctx, |ui| {
            ui.set_width(640.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(RichText::new(format!("KAT-GUI {}", release.version)).font(bold(22.0)));
            ui.label(RichText::new(format!("This is {}.", Version::current())).color(p.subtext));
            ScrollArea::vertical().max_height(380.0).auto_shrink([false, true]).show(ui, |ui| {
                for piece in pieces(&release.notes) {
                    match piece {
                        Piece::Title(t) => {
                            ui.add_space(6.0);
                            ui.add(Label::new(RichText::new(t).font(bold(16.0))).wrap());
                        }
                        Piece::Point(t) => {
                            ui.horizontal_top(|ui| {
                                ui.label(RichText::new("•").color(p.subtext));
                                ui.add(Label::new(t).wrap());
                            });
                        }
                        Piece::Text(t) => {
                            ui.add(Label::new(t).wrap());
                        }
                    }
                }
            });
            ui.add_space(6.0);
            // Said before anything is downloaded.
            let why = match (source.updatable)() {
                Err(e) => Some(format!("It cannot be installed from here: {e:#}.")),
                Ok(_) if !release.is_for_here() => Some("It has no download for this computer yet. Those are added a while after a version is out.".to_string()),
                Ok(_) => None,
            };
            if let Some(why) = &why {
                warning(ui, p, why);
            }
            ui.horizontal(|ui| {
                ui.hyperlink_to(RichText::new("On GitHub").color(p.blue).underline(), RELEASES_PAGE).on_hover_text(RELEASES_PAGE);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if why.is_none() {
                        install = primary(ui, p, "Install").clicked();
                    }
                    close = ui.button("Close").clicked();
                });
            });
        });
        if install {
            self.install(ctx);
        } else if close || window.should_close() {
            self.open = false;
        }
    }

    /// Its part of the Settings screen.
    pub fn settings(&mut self, ui: &mut Ui, p: &Palette) {
        if self.source.is_none() {
            return;
        }
        ui.horizontal(|ui| {
            let busy = matches!(self.state, State::Asking { .. } | State::Installing { .. } | State::Installed(_));
            let ask = ui.add_enabled(!busy, Button::new("Look for a new version")).clicked();
            match &self.state {
                State::Unknown(Some(why)) => {
                    ui.add(Label::new(RichText::new(format!("There was no answer: {why}.")).color(p.red)).wrap());
                }
                State::Unknown(None) => {}
                State::Asking { .. } => {
                    ui.spinner();
                }
                State::Newest => {
                    ui.label(RichText::new("This is the newest one.").color(p.subtext));
                }
                State::Out(r) => {
                    ui.label(format!("KAT-GUI {} is out.", r.version));
                    if ui.button("See what is new").clicked() {
                        self.open = true;
                    }
                }
                State::Installing { release, .. } => {
                    ui.label(RichText::new(format!("KAT-GUI {} is being installed.", release.version)).color(p.subtext));
                }
                State::Installed(v) => {
                    ui.label(RichText::new(format!("KAT-GUI {v} is there, and starts the next time.")).color(p.subtext));
                }
            }
            if ask {
                self.ask(&ui.ctx().clone(), true);
            }
        });
        ui.checkbox(&mut self.at_start, "Look for one whenever KAT-GUI starts").on_hover_text("GitHub is asked, and told the version of this KAT-GUI and nothing else");
    }
}

/// A piece of a release's notes.
#[derive(Debug, PartialEq)]
enum Piece {
    Title(String),
    Point(String),
    Text(String),
}

/// The notes of a release, which are written in Markdown: its titles, points and paragraphs, each in one line and without
/// the marks.
fn pieces(notes: &str) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    // Whether the next line goes on with the last piece.
    let mut goes_on = false;
    for line in notes.lines().map(str::trim) {
        let title = line.trim_start_matches('#');
        if line.is_empty() {
            goes_on = false;
        } else if title.len() < line.len() && title.starts_with(' ') {
            out.push(Piece::Title(plain(title.trim())));
            goes_on = false;
        } else if let Some(point) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            out.push(Piece::Point(plain(point)));
            goes_on = true;
        } else {
            match out.last_mut() {
                Some(Piece::Point(t) | Piece::Text(t)) if goes_on => {
                    t.push(' ');
                    t.push_str(&plain(line));
                }
                _ => out.push(Piece::Text(plain(line))),
            }
            goes_on = true;
        }
    }
    out
}

/// A line without the marks of bold text and code, and of each link its words.
fn plain(line: &str) -> String {
    let line = line.replace("**", "").replace('`', "");
    let (mut out, mut rest) = (String::new(), line.as_str());
    while let Some((before, after)) = rest.split_once('[') {
        let link = after.split_once("](").and_then(|(words, more)| Some((words, more.split_once(')')?.1)));
        out.push_str(before);
        match link.filter(|(words, _)| !words.contains('[')) {
            Some((words, more)) => {
                out.push_str(words);
                rest = more;
            }
            None => {
                out.push('[');
                rest = after;
            }
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_shown_without_their_marks() {
        let notes = "## v0.2.0 — a subtitle\n\nWhat it is about,\nin two lines.\n\n### Added\n\n- **Hopping**: over `315` and\n  433.92 MHz, see [the page](https://x.y/a) and [KAT](https://z).\n- Another [one], still open.\n#5 is no title.\n";
        assert_eq!(
            pieces(notes),
            [
                Piece::Title("v0.2.0 — a subtitle".into()),
                Piece::Text("What it is about, in two lines.".into()),
                Piece::Title("Added".into()),
                Piece::Point("Hopping: over 315 and 433.92 MHz, see the page and KAT.".into()),
                Piece::Point("Another [one], still open. #5 is no title.".into()),
            ]
        );
        assert!(pieces("").is_empty());
    }
}
