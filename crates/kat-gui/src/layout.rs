//! What stands where in the frames of each protocol, as far as KAT knows it: the names of the fields on Waveform, Bits and
//! Edit, and the drawing on Protocols. The data is KAT's website's (`scripts/frames.py`).

use kat_core::protocols::info::strip_variant;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

/// What a field is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Serial,
    Button,
    Counter,
    Check,
    /// What rolls, or what nobody has read yet.
    Code,
    Fixed,
}

/// A field of the data word, by its lowest bit; bit 0 is the word's last.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Field {
    pub kind: Kind,
    pub name: String,
    pub offset: usize,
    pub width: usize,
    /// Its last bit is the highest.
    #[serde(default)]
    pub reversed: bool,
    #[serde(default)]
    pub note: String,
}

/// The data word of a protocol, up to 64 bits long.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Word {
    pub bits: usize,
    #[serde(default)]
    pub note: String,
    pub fields: Vec<Field>,
}

impl Field {
    /// Its first and its last bit in a word of `bits`, counted from the word's first.
    pub fn place(&self, bits: usize) -> Option<(usize, usize)> {
        let end = bits.checked_sub(self.offset)?;
        Some((end.checked_sub(self.width)?, end.checked_sub(1)?))
    }

    /// What it says in a word.
    pub fn read(&self, word: u64) -> u64 {
        let v = word >> self.offset & (u64::MAX >> (64 - self.width.clamp(1, 64)));
        if self.reversed { v.reverse_bits() >> (64 - self.width.clamp(1, 64)) } else { v }
    }
}

/// What KAT knows of a protocol's data word, by the name a frame is shown with.
pub fn of(protocol: &str) -> Option<&'static Word> {
    static ALL: OnceLock<HashMap<String, Word>> = OnceLock::new();
    let all = ALL.get_or_init(|| serde_json::from_str(include_str!("../assets/frames.json")).unwrap_or_default());
    // "KeeLoq (DoorHan)" and "VAG Polo [Atlas]" are laid out as the protocol is.
    let short = strip_variant(protocol);
    all.get(protocol).or_else(|| all.get(short)).or_else(|| all.get(short.split(" (").next().unwrap_or(short)))
}

/// So many of a word's first bits need not have been sent: the decoder knows them (Kia V0's first).
const UNSENT: isize = 4;

/// Where a data word can stand among the bits of a frame: how far behind the frame's first bit, below 0 where its own first
/// bits were not sent, and whether every bit is turned over there.
pub fn find(frame: &[bool], word: u64, bits: usize) -> Vec<(isize, bool)> {
    let (long, bits) = (frame.len() as isize, bits as isize);
    if bits < 8 {
        return Vec::new();
    }
    let fits = |&(d, turned): &(isize, bool)| (0.max(-d)..bits).all(|k| (frame[(d + k) as usize] != turned) == (word >> (bits - 1 - k) & 1 == 1));
    (-UNSENT.min(bits / 4)..=long - bits).flat_map(|d| [(d, false), (d, true)]).filter(fits).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layouts_are_read() {
        let suzuki = of("Suzuki V0").unwrap();
        let named = |k: Kind| suzuki.fields.iter().find(|f| f.kind == k).unwrap();
        // F00 | counter | number | button | CRC, a digit at the end.
        assert_eq!((named(Kind::Counter).read(0xF001_9153_0242_3C10), named(Kind::Serial).read(0xF001_9153_0242_3C10), named(Kind::Button).read(0xF001_9153_0242_3C10)), (0x19, 0x153_0242, 3));
        assert_eq!(named(Kind::Button).place(64), Some((48, 51)));
        assert!(of("KeeLoq (DoorHan)").is_some_and(|w| w.fields.iter().any(|f| f.reversed)));
        assert!(of("BMW FZV").is_some_and(|w| w.fields.len() == 4 && w.fields[1].name == "Rolling code"));
        assert!(of("No such thing").is_none());
        // Every field lies in its word, and none on another.
        let all: HashMap<String, Word> = serde_json::from_str(include_str!("../assets/frames.json")).unwrap();
        assert!(all.len() > 60);
        for (name, w) in &all {
            let mut free = vec![true; w.bits];
            for f in &w.fields {
                let (a, z) = f.place(w.bits).unwrap_or_else(|| panic!("{name}: {f:?}"));
                assert!(a <= z && !f.name.is_empty() && !f.note.contains(['`', '[']), "{name}: {f:?}");
                free[a..=z].iter_mut().for_each(|b| assert!(std::mem::take(b), "{name}: {f:?} lies on another"));
            }
        }
    }

    #[test]
    fn a_word_is_found_in_its_frame() {
        let word = 0x5A5Au64;
        let bits: Vec<bool> = [true, true, false].into_iter().chain((0..16).rev().map(|i| word >> i & 1 == 1)).chain([true]).collect();
        assert_eq!(find(&bits, word, 16), [(3, false)]);
        assert_eq!(find(&bits[..10], word, 16), []);
        // Its first bit was not sent; and all of it the other way round.
        assert_eq!(find(&bits[4..], word, 16), [(-1, false)]);
        let turned: Vec<bool> = bits.iter().map(|b| !b).collect();
        assert_eq!(find(&turned, word, 16), [(3, true)]);
    }
}
