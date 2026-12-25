//! What the user writes about a recording: kept in the program's own data folder, under the hash of
//! the recording's contents, so that a renamed or moved file finds its notes again and the recording
//! itself is never touched.

use kat_core::analysis::check::Check;
use kat_core::analysis::reverse::Rules;
use kat_core::recording::IqSettings;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// A remark at a place in the recording.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub at_us: u64,
    pub text: String,
}

/// A field of a frame that was given a name: its first and its last bit, counted from 0.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldNote {
    pub name: String,
    pub first: usize,
    pub last: usize,
}

/// How one kind of signal in the recording is read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    /// The remote, or the unread signal, it is about.
    pub signal: String,
    pub pause_us: u32,
    pub rules: Rules,
    #[serde(default)]
    pub fields: Vec<FieldNote>,
    /// The checksums of the frame, where they were set by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<Vec<Check>>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Notes {
    pub text: String,
    pub marks: Vec<Mark>,
    /// How signals were read by hand in Reverse, and the fields found in them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub readings: Vec<Reading>,
    /// Which button presses were, as the user says it, by when each begins (µs).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<(u64, String)>,
    /// An IQ recording's frequency and sample rate, where the user had to say them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iq: Option<IqSettings>,
}

/// KAT-GUI's data folder, if the system names one.
pub fn data_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("kat-gui"))
}

fn file(dir: &Path, id: &str) -> PathBuf {
    dir.join("notes").join(format!("{id}.json"))
}

impl Notes {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.marks.is_empty() && self.readings.is_empty() && self.buttons.is_empty() && self.iq.is_none()
    }

    /// The notes of recording `id`; none yet, or a file that cannot be read, is no notes.
    pub fn load(dir: &Path, id: &str) -> Self {
        std::fs::read(file(dir, id)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Write them in one step, so that a crash leaves the old notes or the new. Empty notes leave no
    /// file.
    pub fn save(&self, dir: &Path, id: &str) -> std::io::Result<()> {
        let path = file(dir, id);
        if self.is_empty() {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        std::fs::create_dir_all(dir.join("notes"))?;
        let part = path.with_extension("json.part");
        std::fs::write(&part, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&part, &path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_come_back_and_empty_ones_leave_nothing() {
        let dir = std::env::temp_dir().join(format!("kat-gui-notes-{}", std::process::id()));
        let notes = Notes { text: "Key on the desk".into(), marks: vec![Mark { at_us: 950_000, text: "Middle burst".into() }], ..Notes::default() };
        assert_eq!(Notes::load(&dir, "ab"), Notes::default());
        notes.save(&dir, "ab").unwrap();
        assert_eq!(Notes::load(&dir, "ab"), notes);
        assert_eq!(Notes::load(&dir, "cd"), Notes::default());
        std::fs::write(dir.join("notes/cd.json"), "{broken").unwrap();
        assert_eq!(Notes::load(&dir, "cd"), Notes::default());
        let set = Notes { iq: Some(IqSettings { centre_hz: 315_000_000, sample_rate: 250_000 }), ..Notes::default() };
        set.save(&dir, "ab").unwrap();
        assert_eq!(Notes::load(&dir, "ab"), set);
        Notes { text: "  ".into(), ..Notes::default() }.save(&dir, "ab").unwrap();
        assert!(!dir.join("notes/ab.json").exists());
        Notes::default().save(&dir, "never").unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
