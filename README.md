# KAT-GUI

The desktop interface of [KAT](https://github.com/KaraZajac/KAT), the Keyfob Analysis Toolkit: one place to
capture, analyze and reverse engineer the signals of car keys, gate remotes and other sub-GHz transmitters.
It works like a logic analyzer, with KAT's protocol decoders underneath.

![The Capture screen: a car key's carrier, with its bits, bytes and frame lined up below, and the next press under it](docs/images/capture-mocha.png)

**This is an early version, from source only.** It listens with a radio and opens saved recordings. It cannot
transmit: the code for that is left out when it is built. So far it has been run on Linux only.

## What works

**Live** shows what a radio hears, as it comes.

- The spectrum, its level, every burst, and the presses of each remote run along on one time line. The latest
  press is told about in large: its button, the remote's number, the counter.
- Two of its bursts are drawn up close, to see how clean the signal is.
- Double-click a press to look at it in Capture while the radio goes on listening.

![The Live screen: spectrum, level, bursts and presses running along, with two bursts up close](docs/images/live-mocha.png)

**Waterfall** shows where in the band something is sent.

- The spectrum now, the highest it has been, and the noise, with the last seconds falling below. Each press is
  framed at its frequency.
- Zoom into the band, point at a signal to read its frequency, double-click to tune there.

![The Waterfall screen: the band's spectrum, with the presses of a car key framed below it](docs/images/waterfall-latte.png)

**Record IQ** on either screen keeps the raw samples in a file, in the folder `KAT` in your documents; it is
opened when you stop. What was heard can also be saved as a Flipper `.sub`.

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

![The Session screen: spectrum, level, bursts, presses and notes over time](docs/images/session-latte.png)

**Analysis** measures one press, or a signal that no decoder reads.

- How long its pulses are, how far each change is off the clock, its line code and speed, and what the receiver did
  to the pulses.
- Its bursts, one by one, and the protocols that send pulses of that length.
- *Create report* writes everything it measured to a text file.

![The Analysis screen: pulse widths, edges against the clock, bursts, and protocols with this timing](docs/images/analysis-mocha.png)

**Reverse** takes an unknown signal apart, bit by bit.

- Cut it into bursts, then set the clock, the line code and where the bits begin, or let KAT-GUI find all of that.
  Every burst is drawn bit under bit; what makes no sense is red.
- KAT-GUI tells which bits stay the same, which count, which belong to the button, and which change without a
  pattern. Drag across bits to read their value in every press, and give them a name.
- *Export the bits* writes them to a CSV file.

![The Reverse screen: a car key's presses bit under bit, with the bits that tell the button picked](docs/images/reverse-latte.png)

**Remotes** lists the remotes in the recordings you open, and those the radio hears.

- Every press of a remote by button and counter, from all its recordings, with the frames lined up and the bytes that
  changed marked.
- Give a remote a name or a note, or press *Keep*, and it stays in the list with its presses when its recordings are
  closed. Live and Capture call it by its name from then on, and it grows with every recording of it that you open.
- *Import recordings* reads files or a whole folder and keeps every remote in them.

![The Remotes screen: a car key's presses by button and counter, and its frames lined up](docs/images/remotes-mocha.png)

A recording is never changed. Your notes and the remotes you keep are in KAT-GUI's own folder on your computer:
`~/.local/share/kat-gui` on Linux, `%APPDATA%\kat-gui` on Windows, `~/Library/Application Support/kat-gui` on macOS.
Notes are filed under the recording's checksum, so they are found again when the file is moved or renamed.

Colours are Catppuccin Mocha or Latte; the button in the bar changes them.

## Radios

| Radio | What it gives |
|---|---|
| HackRF One | Spectrum, presses and IQ recordings, 2 MHz of the band at a time |
| RTL-SDR | The same |
| A radio that [SoapySDR](https://github.com/pothosware/SoapySDR) drives, such as an Airspy or a LimeSDR | The same, with SoapySDR and the radio's module installed |
| Flipper Zero on USB | Bursts and presses on the Live screen; it sends no raw samples, so there is no spectrum |

KAT-GUI has been tried with a HackRF One. The others run on the code KAT uses them with
([its radio hardware section](https://github.com/KaraZajac/KAT#radio-hardware) says what each needs, and which USB
permissions or drivers), but have not been tried in KAT-GUI yet.

Without a radio, `kat-gui --play recording.cs8` plays an IQ recording as if one heard it.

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

It needs [Rust](https://rustup.rs) 1.95 or later, and the HackRF library:

```
sudo apt install libhackrf-dev pkg-config libusb-1.0-0-dev   # Debian / Ubuntu
sudo dnf install hackrf-devel pkg-config libusb1-devel       # Fedora
brew install hackrf                                          # macOS
```

```
git clone https://github.com/KaraZajac/KAT-GUI
cd KAT-GUI
cargo run --release
```

To build it without HackRF support, and so without that library, add
`--no-default-features --features gpl-tuners`. Files can be named at the end: `cargo run --release -- recording.sub`.

Recordings can also be opened with the **Open** button, or dropped on the window (not on Linux under Wayland
yet).

To have it in the menu of a Linux desktop, with its icon:

```
cargo install --path crates/kat-gui
install -Dm644 crates/kat-gui/assets/kat-gui.svg ~/.local/share/icons/hicolor/scalable/apps/kat-gui.svg
install -Dm644 crates/kat-gui/assets/kat-gui.desktop ~/.local/share/applications/kat-gui.desktop
```

## Planned

Hopping between frequencies, and the rest of what [KAT Mobile](https://github.com/KaraZajac/KAT-Mobile) does.

## Security and legal disclaimer

**Use KAT-GUI only on systems and vehicles you own or have explicit, written permission to test.** Capturing
and decoding keyfob and vehicle-access signals without authorization may be illegal in your jurisdiction. You
are solely responsible for ensuring your use complies with all applicable laws. KAT-GUI is intended for
security research, authorized penetration testing, education and testing your own equipment. The authors and
contributors assume no liability for misuse or damage arising from its use.

## Credits and license

The decoders, the receive pipeline, the signal analysis and the radios are [kat-core](https://github.com/KaraZajac/kat-core)'s,
which KAT-GUI shares with KAT and KAT Mobile ([KAT's credits](https://github.com/KaraZajac/KAT#credits) name the
projects they build on).

KAT-GUI's own code is released under the [BSD 3-Clause License](LICENSE). Built as above it also contains drivers
for RTL-SDR dongles with an E4000, FC0012, FC0013 or FC2580 tuner, which are under the GNU General Public License,
version 2 or later. A KAT-GUI built with them is distributed under the [GNU General Public License, version 3 or
later](COPYING): version 3 because some of the interface's libraries are under the Apache License 2.0, which version
2 does not admit. `--no-default-features --features hackrf` builds it without those drivers, under the BSD license
and its libraries' own.

The interface uses [egui](https://github.com/emilk/egui), the [Catppuccin](https://catppuccin.com) colours, and
the fonts [Inter](https://rsms.me/inter/) and [JetBrains Mono](https://www.jetbrains.com/lp/mono/), both under
the SIL Open Font License ([crates/kat-gui/assets/fonts](crates/kat-gui/assets/fonts)).
