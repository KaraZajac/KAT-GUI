# Changelog

All notable changes to KAT-GUI are documented here.

## [Unreleased]

### Added

- **Live**: what a radio hears as it comes, with spectrum, level, bursts and the presses of each remote on one
  time line, and two bursts up close.
- **Waterfall**: the band's spectrum with its peaks and noise, and the last seconds of it with every press framed at
  its frequency.
- Radios: HackRF, RTL-SDR, Flipper Zero on USB, and what SoapySDR drives.
- Recording IQ. What was heard can be looked at in Capture and Session at any time, and saved as a `.sub`.
- `--play`: an IQ recording played as if a radio heard it.
- **Capture**: every pulse of a recording, from the whole of it down to one pulse, with bits, bytes, fields and frames
  lined up below, the checksum marked where it holds or fails, and the next press for comparison.
- **Session**: a whole recording in time, with its spectrum and level (IQ), bursts, remotes and notes, a range
  to measure, and playback.
- **Analysis**: one press or unknown signal, measured: pulse widths, every edge against the clock, its bursts, its
  line code, and the protocols that send like it. A report as a text file.
- **Reverse**: an unknown signal taken apart by hand or by itself: bursts, clock, line code and start of the bits, with
  every burst bit under bit, fields that count or belong to the button found, checksums found, and the bits exported
  as CSV.
- **Edit**: a press changed in hex or bit by bit, with its checksum worked out again, and sent with a HackRF or a Flipper
  Zero, or saved as a `.sub`. What is to be sent is drawn, and read by KAT's decoders, first.
- **Remotes**: every remote that was heard, with its presses by button and counter and its frames lined up. Remotes can
  be named, noted and kept, and whole folders of recordings imported.
- Flipper `.sub` files and IQ recordings, decoded by KAT's decoders.
- Notes per recording, kept apart from it.
- Catppuccin Mocha and Latte.
- The signal work and the radios are [kat-core](https://github.com/KaraZajac/kat-core)'s, which KAT-GUI shares with
  KAT and KAT Mobile.
