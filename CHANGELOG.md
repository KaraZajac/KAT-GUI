# Changelog

All notable changes to KAT-GUI are documented here.

## [2.0.1] - 2026-12-24

Recover key no longer takes the graphics card where the processor is the faster of the two. Everything else is as in 2.0.0.

### Changed

- **Recover key uses the faster of graphics card and processor** (HiTag2 and KeeLoq). KAT-GUI took the graphics card whenever
  there was one, but one that is built into the processor can be the slower of the two. A search now times both for a few
  seconds, trying keys all the while, and goes on with the faster one; the line at the top says which.

## [2.0.0] - 2026-12-24

The first release of KAT-GUI. It has the number of [KAT](https://github.com/KaraZajac/KAT),
[KAT Mobile](https://github.com/KaraZajac/KAT-Mobile) and [kat-core](https://github.com/KaraZajac/kat-core), the library with
the decoders of all three.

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
- The codes of a remote, on Edit: its next rolling code, a car's Lock, Unlock, Trunk and Panic, or a gate remote's own buttons.
  The next code goes on from the newest press recorded, or from the last code sent, which is remembered when KAT-GUI is
  closed. Keys that were saved without their signal can be sent too.
- **New remote**: a remote for a gate, a garage door or a barrier is made, saved as a Flipper key file, and sent.
- Peugeot / Citroën (PSA) presses KAT could not decrypt are read when the recording is opened, by searching the remote's
  key once and reading its other presses at once (desktop KAT's `autobf`), so they show their button and counter.
- **Recover key**: the key of a remote KAT does not have — HiTag2 (Fiat V1, Renault V1, Fiat V2), KeeLoq magic serial,
  Jaguar Land Rover or FAAC SLH — is found from several presses, on the graphics card or else every core, saved in the
  key folder, and the recording then decodes and sends. The search shows its progress and can be stopped.
- A Flipper Zero can use the external CC1101 on its header.
- **Remotes**: every remote that was heard, with its presses by button and counter and its frames lined up. Remotes can
  be named, noted and kept, and whole folders of recordings imported. With the car a remote is of, the weaknesses that
  were published of it.
- **Protocols**: what KAT knows of every protocol it reads, and the remotes heard that use it.
- **Settings**: the key files KAT-GUI shares with KAT, what is in each, and a line to add to one.
- KAT-GUI says at its start when a newer version is out, shows what is new in it, and installs it when you want that. It
  asks GitHub for that, which can be switched off in Settings. `kat-gui --update` does the same on the command line.
- Several radios at once, each with its own frequency, settings and time line.
- Hopping between frequencies: the radio listens on several in turn, and stays on one while a signal is on the air and for
  a while after a remote was read.
- An IQ recording ends when the radio is tuned to another frequency, as its file has one.
- One press saved to a file of its own: a `.fob`, a Flipper RAW file or a Flipper key file.
- The remote's number, the button and the counter are shown where they stand in the frame, on Capture, Reverse and Edit.
- What many remotes send when a button is let go is listed as "Release". Live goes on telling about the press before it.
- What a radio heard and nobody saved is kept, and offered at the next start.
- Flipper `.sub` files, KAT's `.fob` files and IQ recordings, decoded by KAT's decoders.
- Notes per recording, kept apart from it.
- Catppuccin Mocha and Latte.
- Downloads for Linux (Intel and ARM), Windows and macOS, and a guide and a script to build it on Windows with Visual
  Studio (#1).
- The signal work and the radios are [kat-core](https://github.com/KaraZajac/kat-core)'s, which KAT-GUI shares with
  KAT and KAT Mobile.
