# Changelog

All notable changes to KAT-GUI are documented here.

## [Unreleased]

### Added

- **Capture**: every pulse of a recording, from the whole of it down to one pulse, with bits, bytes and frames
  lined up below and the next press for comparison.
- **Session**: a whole recording in time, with its spectrum and level (IQ), bursts, remotes and notes, a range
  to measure, and playback.
- Flipper `.sub` files and IQ recordings, decoded by KAT's decoders.
- Notes per recording, kept apart from it.
- Catppuccin Mocha and Latte.
- The signal work is done by [kat-core](https://github.com/KaraZajac/kat-core), the library KAT-GUI shares with KAT
  and KAT Mobile.
