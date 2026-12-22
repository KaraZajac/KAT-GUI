# Changelog

All notable changes to KAT-GUI are documented here.

## [Unreleased]

### Added

- **Live**: what a radio hears as it comes, with spectrum, level, bursts and the presses of each remote on one
  time line, and two bursts up close.
- **Waterfall**: the band's spectrum with its peaks and noise, and the last seconds of it with every press framed at
  its frequency.
- Radios: HackRF, RTL-SDR, Flipper Zero on USB, and what SoapySDR drives. KAT-GUI only receives; the code that
  could transmit is left out when it is built.
- Recording IQ. What was heard can be looked at in Capture and Session at any time, and saved as a `.sub`.
- `--play`: an IQ recording played as if a radio heard it.
- **Capture**: every pulse of a recording, from the whole of it down to one pulse, with bits, bytes and frames
  lined up below and the next press for comparison.
- **Session**: a whole recording in time, with its spectrum and level (IQ), bursts, remotes and notes, a range
  to measure, and playback.
- Flipper `.sub` files and IQ recordings, decoded by KAT's decoders.
- Notes per recording, kept apart from it.
- Catppuccin Mocha and Latte.
- The signal work and the radios are [kat-core](https://github.com/KaraZajac/kat-core)'s, which KAT-GUI shares with
  KAT and KAT Mobile.
