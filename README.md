# KAT-GUI

The desktop interface of [KAT](https://github.com/KaraZajac/KAT), the Keyfob Analysis Toolkit: one place to
capture, analyze and reverse engineer the signals of car keys, gate remotes and other sub-GHz transmitters.
It works like a logic analyzer, with KAT's protocol decoders underneath.

![Waveform: a car key's carrier with its bits, bytes and frame lined up below, every press in a row above, and beside it what the recording is, in words](docs/images/waveform-mocha.png)

It listens with a radio, opens saved recordings, changes a signal bit by bit, and sends it. **[Downloads](#install)** are
there for Linux, Windows and macOS.

KAT-GUI is new: its first release was 2.0.0. It has the number of KAT and
[KAT Mobile](https://github.com/KaraZajac/KAT-Mobile), whose decoders it shares. It is used on Linux, and it has received
with a HackRF One on Windows. On macOS only its window has been seen so far: tell us
[how it goes there](https://github.com/KaraZajac/KAT-GUI/issues).

## What works

It begins with a page that leads on: listen to a remote, open a recording (the last ones are listed), or look around first with
an example, the key of a car that never was. A click on *KAT*, at the top, comes back to it.

![The start page: listen to a remote, open a recording, or look around first](docs/images/start-mocha.png)

The first line of the window is what is open: the radio, each recording, and the three books *Cars*, *Remotes* and *Protocols*. The
second line is how to look at it. A recording has five ways, from the whole of it to its bits: *Overview*, *Waveform*, *Timing*, *Bits*,
and *Edit and send*. Beside them every press stands in a row, in the colour of its button. The one you choose there, or go to with
the arrow keys, is what all five are about. What no decoder reads is among them, outlined in orange.

Point at a term to read what it means. **F1** lists the keys: Ctrl+1 to 5 for the ways to look at a recording, Ctrl+O to open one,
Ctrl+Tab to go to the next.

### Live

**Timeline** shows what a radio hears, as it comes.

- The spectrum, its level, every burst, and the presses of each remote run along on one time line. The latest
  press is told about in large: its button, the remote's number, the counter.
- Two of its bursts are drawn up close, to see how clean the signal is.
- Double-click a press to see its waveform while the radio goes on listening, press *Edit and send* to work on it right away, or
  *Look at it all* for everything heard so far, as a recording.
- *Add radio* lets up to four radios listen at the same time, each on a frequency of its own, their time lines one
  under the other.
- *Hop over frequencies* (not with a Flipper) listens on several frequencies in turn, the usual ones of remotes unless
  you name others. It stays on one while a signal is on the air, and for five seconds after a remote was read. The
  spectrum then shows how far a signal is from the frequency the radio was on. Choosing one frequency ends it, and so does
  *Stay on … MHz*, which appears once a remote was heard: on the frequency it was heard on. IQ is not recorded while it
  hops, as a recording has one frequency.
- *Clear* begins anew. What was cleared and not saved can be had back until you dismiss the line that says so. What was
  heard and not saved when you close KAT-GUI is offered again the next time, also after a crash.

![Timeline: spectrum, level, bursts and presses running along, with two bursts up close](docs/images/live-mocha.png)

![Two radios at once: a car key on 434.25 MHz above, another on 433.92 MHz below](docs/images/radios-mocha.png)

**Waterfall** shows where in the band something is sent.

- The spectrum now, the highest it has been, and the noise, with the last seconds falling below. Each press is
  framed at its frequency.
- Zoom into the band, point at a signal to read its frequency, double-click to tune there.

![Waterfall: the band's spectrum, with the presses of a car key framed below it](docs/images/waterfall-latte.png)

**Record IQ** on either keeps the raw samples in a file, in the folder `KAT` in your documents; it is
opened when you stop. **Save last 30 s** does the same for what was just heard, though nothing was recording: while a radio listens,
the last half minute of its samples stays in memory (up to 128 MB for each radio). What was heard can also be saved as a Flipper
`.sub`.

**Record a key, button by button** asks for one button at a time: "Press Lock", three times, then Unlock, and so on, as you
chose. Each press it hears of that key is taken for the button it asked for, and one whose check fails, or whose copies differ,
is asked for again. A radio that hops stays where the key was heard first. At the end KAT-GUI saves one Flipper `.sub`, named
as the library names its files (`2016_subaru_brz_key1_l3_u3_t3.sub`), and opens it with each press named and a note of the car
and what was pressed. *Also keep the raw samples* records the IQ beside it, under the same name.

### A recording

**Overview** lays the whole recording out in time, and says in words what it is.

- What kind of remote it is and what KAT reads of it, what its presses show together (the buttons, how the counter runs,
  whether the code rolls), and what you can do with it.
- An IQ recording shows its spectrum and level; point at the spectrum to read a frequency. Bursts that no
  decoder read are outlined in orange.
- Drag across a stretch to count its presses and bursts, and to measure the time between presses. The other views then look at
  that stretch when you choose *Selected range* in the row of presses.
- Double-click a press to see its waveform.
- Go through the recording as it was sent, and pin notes to places in it.
- **Create report** makes a page of all of it, with pictures, that any browser shows and prints: the whole recording, and of every
  remote in it what it is, a burst with its bits and fields, and every press, bit under bit.

![Overview: spectrum, level, bursts, presses and notes over time, and below them the recording in words](docs/images/overview-latte.png)

**Waveform** draws every pulse.

- Scroll to zoom from the whole recording down to one pulse, drag to move, double-click a burst to fill the
  screen with it. Point at a pulse to read its width.
- Bits, bytes and frames are lined up under the carrier, each bit at its place in time. They are the decoder's
  own bits, or, where a protocol scrambles or turns them, the bits as they were sent (the lane says which). What was sent before
  and after those the decoder reads is there too, in grey, and so are the bits of a signal nothing reads.
- The *Fields* lane says what the bits are: the remote's number, the button, the counter and whatever else KAT knows of the
  protocol's frame, the fields you named in Bits, and the checksum, green where it holds and red where it fails. Of a
  signal no decoder reads it says what counts, changes or stays.
- Where a protocol has no checksum, what says that a press came in whole is its copies: how many of them read alike is on
  every screen that tells of the press.
- **Which button was it?** Where KAT does not read the button, say it: one press at a time, or all of them as you wrote them down,
  "3 unlocks, 3 trunks, 1 lock". The names are on every screen and in the reports, and with them Bits finds which bits belong to the
  button. A click with the right button on a press names it as well, and copies its frame. A recording named as the library names
  its files (`2016_ford_escape_rs2_l2_u2_t2_p2.sub`) is named from its name in one click, and Remotes takes its car from it.
- **Compare** lines another press up below, the bits that are different marked, and says what those are: "Counter, 1 later". It is
  the next press, or any other you choose, of this recording or of another that is open. A click with the right button on a press
  compares it too.
- *Save press* makes a file of one press: a `.fob` of KAT with the car it is of, or a `.sub` for a Flipper Zero, with
  the pulses or with the frame alone.

**Timing** measures one press, or a signal that no decoder reads.

- How long its pulses are, how far each change is off the clock, its line code and speed, and what the receiver did
  to the pulses.
- Its bursts, one by one, and the protocols that send pulses of that length.
- *Save the measurements* writes everything it measured to a text file.

![Timing: pulse widths, edges against the clock, bursts, and protocols with this timing](docs/images/timing-mocha.png)

**Bits** takes an unknown signal apart, bit by bit.

- Cut it into bursts, then set the clock, the line code and where the bits begin, or let KAT-GUI find all of that.
  Every burst is drawn bit under bit; what makes no sense is red. Where a decoder of KAT has read a frame, the bursts
  are lined up by it.
- KAT-GUI tells which bits stay the same, which count, which belong to the button, and which change without a
  pattern. Of a signal no decoder reads, say first which buttons were pressed. Drag across bits to read their value in every
  press, and give them a name. A long part that changes as random bits do is most likely encrypted, and it says so.
- What it found is told beside the waveform and in the report: "The button in bits 19 to 21, a counter in bits 23 to 33 and a
  CRC-8 in bits 42 to 49 that holds in all 12 presses". A checksum that holds, or a counter, says that a signal nothing reads is a
  remote KAT does not know yet, and not noise.
- It looks for the checksum by itself: CRCs of any polynomial, sums, and XORed bytes, wherever in the frame they
  stand. It takes four different presses or more.
- *Export bits* writes them to a CSV file.

![Bits: a car key's presses bit under bit, with its counter, its number, the button and the checksum named above them](docs/images/bits-latte.png)

**Edit and send** changes a press, and sends it or the next code of its remote.

- The frame is shown in hex and in bits, and which of them KAT's decoder reads. Click a bit to turn it over, or a digit and type;
  copy, paste, undo and redo work as anywhere. The value of any field can be typed or counted up and down.
- The checksum follows every change. If KAT-GUI has not found one, set it by hand: it counts at once in how many of
  your presses it holds. Where KAT's decoder checks the frame by a rule of its own, that is said.
- The wake-up, the pauses and the marks of the recording stay, every copy of the frame gets the change, and each pulse
  gets the length it was meant to have. What goes out is drawn under what was recorded.
- There are two things to send, each on a card of its own; whatever puts something on the air has the sign of a transmitter.
- **A new code**: for a remote whose codes KAT can build, *Send next code* sends the one that comes after its newest: after
  the last press that was recorded of it, whichever press is on screen, or after the last code sent from here. KAT-GUI
  remembers that one, also when it is closed: a receiver takes a rolling code only once. The card says which it goes
  on from, and lets you choose another. The buttons below it send a car's Lock, Unlock, Trunk or Panic, or a gate or Fiat-style
  remote's own. The encoders are those of KAT and KAT Mobile; what they make is read again before it is sent.
- **This frame**: the very frame on the left, as you changed it or as it was recorded. KAT's decoders read what is to be sent,
  and say what a receiver would make of it, and whether a later code has been recorded already. A signal whose bits are not known
  can be sent as it was recorded.
- Send with a HackRF One or a Flipper Zero, on-off keyed or as 2-FSK, as often as you like, or save it as a `.sub`.
- A key that was saved without its signal (a Flipper key file, or such a `.fob`) can be sent in the same way.
- **Recover key**: a remote whose key KAT does not have — a Fiat V1, Renault V1 or Fiat V2 (HiTag2), a KeeLoq remote with
  no manufacturer key, a Jaguar Land Rover fob or a FAAC SLH gate remote — shows *Recover key* in place of its codes. From
  several presses of it, KAT finds the key on the graphics card or on every core, whichever is faster, saves it in your
  key folder, and the remote's recordings then decode and send. The search runs along the top with how far it is, and can
  be stopped. The key itself is never shown.

Send only to what is yours, or what you may test, and mind what may be sent where you live. Nothing is sent unless
you press a send button here.

![Edit and send: a frame in hex and bits with a digit changed, its CRC worked out again, and the cards that send a new code or this frame](docs/images/edit-mocha.png)

### Cars, remotes and protocols

**Cars** tells what the keys of a car send on, and sets the radio for them.

- Type a car as you would say it, "2016 Ford Escape", or choose its make. Its keys are listed by their years: the frequency, whether
  KAT reads them and with which protocol. *Listen* sets the radio, to go over two frequencies in turn where a key uses both.
- That is known of the keys of some 230 models sold in North America, from the filings at the US FCC and parts catalogues. Of the
  others, and of cars sold elsewhere, it says what most of them send on.
- KAT's protocols for the make, the remotes of it you have, and the weaknesses that were published of the car are there too.

![Cars: what the keys of a Honda Civic send on, year by year, and whether KAT reads them](docs/images/cars-mocha.png)

**Remotes** lists the remotes in the recordings you open, and those the radio hears.

- Every press of a remote by button and counter, from all its recordings, with the frames lined up and the bytes that
  changed marked. What many remotes send when a button is let go is listed too, as *Release*.
- Give a remote a name or a note, or press *Keep*, and it stays in the list with its presses when its recordings are
  closed. Every screen calls it by its name from then on, and it grows with every recording of it that you open.
- Say which car it is of, and the weaknesses that were published of that car (CVE) are listed.
- *Import recordings* reads files or a whole folder and keeps every remote in them.
- *Create report* makes a page with pictures of what is known of a remote.
- *New remote* makes one that never existed, for a gate, a garage door or a barrier of yours: about 90 types, the ones in the
  Flipper firmwares' "Add Manually". It gets a number of its own, is saved as a Flipper key file, and is taught to the
  receiver like any other remote.

![The Remotes screen: a car key's presses by button and counter, and its frames lined up](docs/images/remotes-mocha.png)

A Peugeot or Citroën (PSA) press that KAT cannot decrypt on its own is read by searching the remote's key, once per remote,
when the recording is opened — so its button and counter show, as in KAT. The key is not kept.

**Protocols** says what KAT knows of each protocol it reads, more than 170 of them.

- Where its remotes send, how, with what kind of code, which buttons they have, whether KAT checks a checksum, and
  the remotes you have that use it.
- What stands where in its frame, drawn, for the 75 protocols KAT has that of.
- *In full* is the whole page of [KAT's documentation](https://kat.karazajac.io) on it, here in the window and without a network.
- Search by name, make or kind of code, or click a protocol's name on another screen.

![The Protocols screen: how a car key's protocol sends, its buttons, and published weaknesses](docs/images/protocols-latte.png)

**Settings** (the sliders in the bar) lists your key files. KAT-GUI uses the ones KAT has, in `~/.config/KAT`: with a key
of yours it reads the remotes that need it. It shows how many keys are in each file, what they are called and which
lines cannot be read, never the keys themselves, and it can add one.

A recording is never changed. Your notes, the remotes you keep, the last code sent of each and the list of the recordings you opened last are in KAT-GUI's
own folder on your computer:
`~/.local/share/kat-gui` on Linux, `%APPDATA%\kat-gui` on Windows, `~/Library/Application Support/kat-gui` on macOS.
Notes are filed under the recording's checksum, so they are found again when the file is moved or renamed.

Colours are Catppuccin Mocha or Latte; the half-filled disc in the bar changes them.

## Radios

| Radio | What it hears | Sends |
|---|---|---|
| HackRF One | Spectrum, presses and IQ recordings, 2 MHz of the band at a time | Yes |
| RTL-SDR | The same | No |
| A radio that [SoapySDR](https://github.com/pothosware/SoapySDR) drives, such as an Airspy or a LimeSDR | The same, with SoapySDR and the radio's module installed | No |
| Flipper Zero on USB | Bursts and presses on Timeline; it gives no raw samples, so there is no spectrum | Yes, also with an external CC1101 |

A radio cannot hear while it sends: listening stops for that moment and goes on by itself.

KAT-GUI has been tried with a HackRF One, and several radios at once with that one and played recordings. The others run on the code KAT uses them with
([its radio hardware section](https://github.com/KaraZajac/KAT#radio-hardware) says what each needs, and which USB
permissions or drivers), but have not been tried in KAT-GUI yet.

Without a radio, `kat-gui --play recording.cs8` plays an IQ recording as if one heard it. Given twice, `--play` plays
two at once, as if two radios did.

## What it opens

| Files | From |
|---|---|
| `.sub` | Flipper Zero, RAW recordings and saved keys |
| `.fob` | KAT, KAT Mobile and KAT-GUI: one press with everything that is known of it |
| `.cs8`, `.cu8`, `.cf32`, `.C8`, `.C16` | IQ from a HackRF, an RTL-SDR, a PortaPack, GNU Radio or URH |

An IQ file's frequency and sample rate are read from its name (`…_433920000Hz_2000000sps.cs8`) or from the
`.TXT` a PortaPack writes beside it. If neither says them, KAT-GUI tells you what it assumes and lets you change
it. [KAT-Recordings](https://github.com/KaraZajac/KAT-Recordings) has some
700 recordings to try.

## Install

Take the archive for your computer from the [latest release](https://github.com/KaraZajac/KAT-GUI/releases/latest):

| Archive | For |
|---|---|
| `...-x86_64-linux.tar.gz` | Linux on Intel or AMD, 64 bit, with glibc 2.35 or later (Ubuntu 22.04, Debian 12) |
| `...-aarch64-linux.tar.gz` | Linux on ARM, 64 bit, such as Raspberry Pi OS |
| `...-x86_64-windows.zip` | Windows 10 and 11, 64 bit. It is not signed, so SmartScreen may stop its first start: *More info*, then *Run anyway* |
| `...-aarch64-macos.tar.gz` | Macs with Apple silicon. It is not notarized: `xattr -d com.apple.quarantine kat-gui` clears the block |

Beside each is a `.sha256` file to check it with (`sha256sum -c`, on macOS `shasum -a 256 -c`). Unpack it and start
`kat-gui`. On Linux and macOS it needs the HackRF library, whichever radio you use, or none:

```
sudo apt install libhackrf0     # Debian / Ubuntu / Raspberry Pi OS
sudo dnf install hackrf         # Fedora
brew install hackrf             # macOS
```

What a radio needs (USB permission on Linux, a WinUSB driver on Windows) is on
[KAT's page about installing](https://kat.karazajac.io/install.html#radios); it is the same for KAT-GUI.

To have it in the menu of a Linux desktop, with its icon, in the unpacked folder:

```
install -D kat-gui ~/.local/bin/kat-gui
install -Dm644 kat-gui.svg ~/.local/share/icons/hicolor/scalable/apps/kat-gui.svg
install -Dm644 kat-gui.desktop ~/.local/share/applications/kat-gui.desktop
```

### New versions

KAT-GUI asks GitHub at its start whether there is a newer version, and says so at the top of its window. *What is new*
tells about it. *Install* downloads it, checks it against the SHA-256 that the release gives, tries whether it starts on
your computer, and puts it in the place of the one you run; close KAT-GUI and open it again to use it.

- GitHub is told the version of your KAT-GUI and nothing else. *Settings* has a switch for it, and a button that looks at
  once.
- Where the folder is not yours to write in, run `sudo kat-gui --update`, or on Windows as an administrator.
- A KAT-GUI that you built yourself is updated with `git pull` and `cargo build --release`.

## Build it yourself

On Windows with Visual Studio, see [Build on Windows](docs/windows.md).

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

More of what [KAT Mobile](https://github.com/KaraZajac/KAT-Mobile) does with IQ recordings.

## Security and legal disclaimer

**Use KAT-GUI only on systems and vehicles you own or have explicit, written permission to test.** Capturing
and decoding keyfob and vehicle-access signals without authorization may be illegal in your jurisdiction. You
are solely responsible for ensuring your use complies with all applicable laws. KAT-GUI is intended for
security research, authorized penetration testing, education and testing your own equipment. The authors and
contributors assume no liability for misuse or damage arising from its use.

## Credits and license

The decoders, the receive pipeline, the signal analysis and the radios are [kat-core](https://github.com/KaraZajac/kat-core)'s,
which KAT-GUI shares with KAT and KAT Mobile ([KAT's credits](https://github.com/KaraZajac/KAT#credits) name the
projects they build on). Updates come over HTTPS with ureq and rustls, trusting Mozilla's root certificates from
webpki-roots ([CDLA-Permissive-2.0](https://cdla.dev/permissive-2-0/)).

KAT-GUI's own code is released under the [BSD 3-Clause License](LICENSE). Built as above it also contains drivers
for RTL-SDR dongles with an E4000, FC0012, FC0013 or FC2580 tuner, which are under the GNU General Public License,
version 2 or later. A KAT-GUI built with them is distributed under the [GNU General Public License, version 3 or
later](COPYING): version 3 because some of the interface's libraries are under the Apache License 2.0, which version
2 does not admit. `--no-default-features --features hackrf` builds it without those drivers, under the BSD license
and its libraries' own.

The interface uses [egui](https://github.com/emilk/egui), the [Catppuccin](https://catppuccin.com) colours, and
the fonts [Inter](https://rsms.me/inter/) and [JetBrains Mono](https://www.jetbrains.com/lp/mono/), both under
the SIL Open Font License ([crates/kat-gui/assets/fonts](crates/kat-gui/assets/fonts)).
