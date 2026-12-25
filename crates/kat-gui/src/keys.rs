//! The keys that do something wherever one is, and the window that lists all of them.

use crate::theme::{bold, mono_bold, Palette};
use eframe::egui::{self, Context, Id, Key, KeyboardShortcut, Margin, Modal, Modifiers, RichText};

/// What a key leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Go {
    Open,
    Close,
    Live,
    /// The next recording, or the one before.
    Recording(bool),
    /// The first, second, ... way to look at what is in front.
    View(usize),
    List,
}

const VIEWS: [Key; 5] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5];

/// Ctrl, or on a Mac the command key, and this one.
fn with_command(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND, key)
}

/// Ctrl and Tab, on a Mac too: with the command key it goes from program to program there.
const NEXT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::CTRL, Key::Tab);
const BEFORE: KeyboardShortcut = KeyboardShortcut::new(Modifiers { shift: true, ..Modifiers::CTRL }, Key::Tab);

/// The key that was pressed, if it is one of these.
pub fn pressed(ctx: &Context) -> Option<Go> {
    let types = ctx.memory(|m| m.focused().is_some());
    ctx.input_mut(|i| {
        if let Some(n) = VIEWS.iter().position(|k| i.consume_shortcut(&with_command(*k))) {
            return Some(Go::View(n));
        }
        // (With Shift first: without it the other would be taken for it.)
        for (keys, go) in [
            (BEFORE, Go::Recording(false)),
            (NEXT, Go::Recording(true)),
            (with_command(Key::O), Go::Open),
            (with_command(Key::W), Go::Close),
            (with_command(Key::L), Go::Live),
            (KeyboardShortcut::new(Modifiers::NONE, Key::F1), Go::List),
        ] {
            // (Where one types, it takes back a word.)
            if (go != Go::Close || !types) && i.consume_shortcut(&keys) {
                return Some(go);
            }
        }
        None
    })
}

/// How view `n` is reached by the keyboard, to be told beside its name.
pub fn of_view(ctx: &Context, n: usize) -> String {
    VIEWS.get(n).map_or(String::new(), |k| ctx.format_shortcut(&with_command(*k)))
}

/// The window with all of them. Whether it is to be closed.
pub fn list(ctx: &Context, p: &Palette) -> bool {
    let command = |k: Key| ctx.format_shortcut(&with_command(k));
    let one = command(Key::Num1);
    let all: [(&str, Vec<(String, &str)>); 4] = [
        ("Everywhere", vec![
            (command(Key::O), "Open a recording"),
            (command(Key::W), "Close the one in front"),
            (ctx.format_shortcut(&NEXT), "Go to the next recording"),
            (command(Key::L), "Go to Live"),
            (format!("{one} to {}", VIEWS.len()), "Overview, Waveform, Timing, Bits, Edit and send; on Live, Timeline and Waterfall"),
            ("F1".into(), "This list"),
        ]),
        ("On a recording", vec![
            ("← →".into(), "The press before, the next press"),
            ("+ −".into(), "Waveform: closer, further away"),
        ]),
        ("On Edit, in the frame", vec![
            ("0 to F".into(), "Type over the digit, or the bit, that is picked"),
            ("Space".into(), "Turn the picked bits over"),
            (command(Key::Z), "Take back; with Shift, do it again"),
            (format!("{}, {}", command(Key::C), command(Key::V)), "Copy, paste"),
        ]),
        ("On Live, and on Remotes", vec![
            ("Space".into(), "Live: start or stop the radio"),
            ("↑ ↓".into(), "Remotes: from press to press; Enter shows its waveform"),
        ]),
    ];
    let frame = egui::Frame::new().fill(p.mantle).corner_radius(14.0).inner_margin(Margin::same(22)).stroke(egui::Stroke::new(1.0, p.surface1));
    let mut shut = false;
    let window = Modal::new(Id::unique("keys")).frame(frame).show(ctx, |ui| {
        ui.set_width(560.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.label(RichText::new("Keys").font(bold(22.0)));
        for (title, keys) in all {
            ui.add_space(4.0);
            ui.label(RichText::new(title).font(bold(14.0)));
            egui::Grid::new(title).num_columns(2).min_col_width(126.0).min_row_height(20.0).spacing([18.0, 4.0]).show(ui, |ui| {
                for (key, does) in keys {
                    ui.label(RichText::new(key).font(mono_bold(13.0)));
                    ui.add(egui::Label::new(RichText::new(does).color(p.subtext)).wrap());
                    ui.end_row();
                }
            });
        }
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| shut = ui.button("Close").clicked());
        });
    });
    shut || window.should_close()
}
