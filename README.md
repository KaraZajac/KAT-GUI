# KAT-GUI

The desktop interface of [KAT](https://github.com/KaraZajac/KAT), the Keyfob Analysis Toolkit: one place to
capture, analyze and reverse engineer the signals of car keys, gate remotes and other sub-GHz transmitters.
It works like a logic analyzer, with KAT's protocol decoders underneath.

![The Capture screen: a car key's carrier, with its bits, bytes and frame lined up below, and the next press under it](docs/images/capture-mocha.png)

**This is an early version, from source only.** It opens saved recordings. It does not open a radio, and it
cannot transmit. So far it has been run on Linux only.

## What works

**Capture** draws every pulse of a recording.

- Scroll to zoom from the whole recording down to one pulse, drag to move, double-click a burst to fill the
  screen with it. Point at a pulse to read its width. The arrow keys go from press to press.
- Bits, bytes and frames are lined up under the carrier, each bit at its place in time. They are the decoder's
  own bits, or, where a protocol scrambles or turns them, the bits as they were sent (the lane says which). A
  few protocols have no bits lane yet.
- The next press can be lined up below, with the bytes that changed marked.

**Session** lays the whole recording out in time.

- An IQ recording shows its spectrum and level; point at the spectrum to read a frequency. Bursts that no
  decoder read are outlined in orange.
- Drag across a stretch to count its presses and bursts, and to measure the time between presses.
- Double-click a press to see it in Capture.
- Play the recording, and pin notes to places in it.

A recording is never changed. Notes are kept in KAT-GUI's own folder, under the recording's checksum, so they
are found again when the file is moved or renamed: `~/.local/share/kat-gui` on Linux, `%APPDATA%\kat-gui` on
Windows, `~/Library/Application Support/kat-gui` on macOS.

![The Session screen: spectrum, level, bursts, presses and notes over time](docs/images/session-latte.png)

Colours are Catppuccin Mocha or Latte; the button in the bar changes them.

## What it opens

| Files | From |
|---|---|
| `.sub` | Flipper Zero, RAW recordings and saved keys |
| `.cs8`, `.cu8`, `.cf32`, `.C8`, `.C16` | IQ from a HackRF, an RTL-SDR, a PortaPack, GNU Radio or URH |

An IQ file's frequency and sample rate are read from its name (`…_433920000Hz_2000000sps.cs8`) or from the
`.TXT` a PortaPack writes beside it. If neither says them, KAT-GUI tells you what it assumes and lets you change
it. [KAT-Recordings](https://github.com/KaraZajac/KAT-Recordings) has some
700 recordings to try.

## Build and run

It needs [Rust](https://rustup.rs) 1.95 or later.

```
git clone https://github.com/KaraZajac/KAT-GUI
cd KAT-GUI
cargo run --release -- recording.sub
```

Recordings can also be opened with the **Open** button, or dropped on the window (not on Linux under Wayland
yet).

To have it in the menu of a Linux desktop, with its icon:

```
cargo install --path crates/kat-gui
install -Dm644 crates/kat-gui/assets/kat-gui.svg ~/.local/share/icons/hicolor/scalable/apps/kat-gui.svg
install -Dm644 crates/kat-gui/assets/kat-gui.desktop ~/.local/share/applications/kat-gui.desktop
```

## Planned

Live reception with a waterfall, a screen for pulse and timing analysis, one for working out unknown signals
bit by bit, a library of the remotes you have heard, and the rest of what
[KAT Mobile](https://github.com/KaraZajac/KAT-Mobile) does. The greyed-out tabs are these.

## Security and legal disclaimer

**Use KAT-GUI only on systems and vehicles you own or have explicit, written permission to test.** Capturing
and decoding keyfob and vehicle-access signals without authorization may be illegal in your jurisdiction. You
are solely responsible for ensuring your use complies with all applicable laws. KAT-GUI is intended for
security research, authorized penetration testing, education and testing your own equipment. The authors and
contributors assume no liability for misuse or damage arising from its use.

## Credits and license

The decoders, the receive pipeline and the signal analysis are [kat-core](https://github.com/KaraZajac/kat-core)'s, the
library KAT-GUI shares with KAT and KAT Mobile ([KAT's credits](https://github.com/KaraZajac/KAT#credits) name the
projects they build on). KAT-GUI is released under the [BSD 3-Clause License](LICENSE).

The interface uses [egui](https://github.com/emilk/egui), the [Catppuccin](https://catppuccin.com) colours, and
the fonts [Inter](https://rsms.me/inter/) and [JetBrains Mono](https://www.jetbrains.com/lp/mono/), both under
the SIL Open Font License ([crates/kat-gui/assets/fonts](crates/kat-gui/assets/fonts)).
