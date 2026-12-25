//! What the terms on the screens mean, for whoever points at one.

use eframe::egui::{CursorIcon, Id, Rect, Response, Sense, Ui};

const ALL: &[(&str, &str)] = &[
    // How a signal is made.
    ("Frequency", "Where in the band the remote sends"),
    ("Signal", "How the bits are put on the carrier. On-off keying switches it on and off; 2-FSK leaves it on and moves it between two tones"),
    ("Coding", "How a bit is made of pulses. Manchester: the level changes in the middle of every bit. Miller: it changes in the middle of a 1, and between two 0s. Pulse width: a long pulse or a short one. Gap length: the pulses are alike, and the gaps between them tell"),
    ("Line code", "How a bit is made of pulses. Manchester: the level changes in the middle of every bit. Miller: it changes in the middle of a 1, and between two 0s. Pulse width: a long pulse or a short one. Gap length: the pulses are alike, and the gaps between them tell"),
    ("Clock", "The step in time that every pulse is a multiple of: half a bit in Manchester and Miller code, the short pulse in most others"),
    ("Speed", "How many bits are sent in a second"),
    ("Short on", "How long the short pulses came in, with the carrier on. Receivers make them a little longer or shorter than they were sent"),
    ("Short off", "How long the short gaps came in. What the pulses are too long, the gaps are too short"),
    ("Short high", "How long the short stretches on the upper tone came in"),
    ("Short low", "How long the short stretches on the lower tone came in"),
    ("Frame", "One message of the remote: its number, the button, the counter and a checksum, or an encrypted block in place of some of them"),
    ("Length", "From its first pulse to its last"),
    ("Preset", "How the receiver was set. AM650 is on-off keying, 650 kHz wide; FM476 is 2-FSK with tones 47.6 kHz beside the middle"),
    ("Centre", "The middle of the band that was recorded"),
    ("Rate", "Samples in a second. As many Hz of the band are in the recording"),
    ("Bursts read", "A burst is one copy of what a remote sends. Most send several with each press, in case one gets lost"),
    ("Bursts not read", "Bursts that no decoder of KAT makes sense of: too weak, damaged, or of a remote KAT does not know"),
    ("Code", "Whether every press sends another code. A rolling one is good only once, a fixed one always"),
    ("Checksum", "Bits that are worked out from the others. Where they do not fit, the frame came in damaged"),
    // The lanes.
    ("Carrier", "What was on the air: up is on, or the upper tone; down is off, or the lower one"),
    ("Spectrum", "The band over time: the brighter, the stronger. Frequencies run upwards"),
    ("Level", "How strong everything in the band is together"),
    ("Bursts", "One copy each of what a remote sent. Filled: a decoder read it. Outlined: none did"),
    ("Bits", "The bits in the pulses above them. Blue: those KAT's decoder reads. Grey: what was sent beside them"),
    ("Bytes", "The same bits, eight at a time, in hex"),
    ("Fields", "What the bits are for, as far as it is known, and what the others do from press to press"),
    ("Remotes", "Every press, in a lane for each remote"),
    // The charts of Timing.
    ("Pulse widths", "How many pulses there are of each length. Two narrow heaps, one for the short pulses and one for the long, are a clean signal"),
    ("How far each edge is off the clock", "Each dot is a place where the level changes. On the line in the middle it came exactly when it should have"),
    ("Protocols with this timing", "Those KAT knows to send pulses of this length. The one that reads this signal comes first"),
];

pub fn about(term: &str) -> Option<&'static str> {
    ALL.iter().find(|(t, _)| *t == term).map(|(_, a)| *a)
}

/// Explain a term to whoever points at it.
pub fn explain(response: Response, term: &str) -> Response {
    match about(term) {
        Some(words) => response.on_hover_cursor(CursorIcon::Help).on_hover_text(words),
        None => response,
    }
}

/// The same for a term that is drawn at `rect`.
pub fn explain_at(ui: &Ui, rect: Rect, term: &str) {
    if about(term).is_some() {
        explain(ui.interact(rect, Id::unique(("term", term, rect.top() as i32)), Sense::hover()), term);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_term_is_explained_once() {
        for (i, (term, words)) in ALL.iter().enumerate() {
            assert!(ALL[..i].iter().all(|o| o.0 != *term), "{term} twice");
            assert!(words.len() > 20 && !words.ends_with('.'), "{term}");
        }
        assert!(about("Clock").is_some() && about("No such word").is_none());
    }
}
