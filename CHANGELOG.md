# Changelog

All notable changes to KAT-GUI are documented here.

## [2.5.2] - 2026-12-31

KAT-GUI hears more exactly next to a strong key: one signal for it, and the weaker key beside it. The decoders are as in 2.5.1
(kat-core 2.5.2). [KAT Mobile 2.5.2](https://github.com/KaraZajac/KAT-Mobile/releases/tag/v2.5.2), the Android app, works with
more RTL-SDR dongles.

### Fixed

- **A key close to the receiver gives one signal in the list, not several.** KAT-GUI also listed weak echoes of it on other
  frequencies as unknown signals. They are recognised now and left out.
- **A weaker key pressed while a strong one is on is received**, also when their frequencies are close: within some 400 kHz
  it was mostly lost, or came out as a second copy of the strong one.

## [2.5.1] - 2026-12-26

KAT-GUI is as in 2.5.0, and so are its decoders (kat-core 2.5.1): KAT, KAT-GUI, KAT Mobile and kat-core keep one version
number. [KAT Mobile 2.5.1](https://github.com/KaraZajac/KAT-Mobile/releases/tag/v2.5.1), the Android app, runs on 32-bit
phones too, as many small phones with Android Go are.

## [2.5.0] - 2026-12-26

The key of a 2019 Hyundai Ioniq is read (kat-core 2.5.0), and KAT-GUI finds and installs its updates where GitHub's API
refuses.

### Added

- **The key of a 2019 Hyundai Ioniq is read** (Europe, 433.92 MHz, 2-FSK), by Kia Mobis: the counter, the button and whether the
  check holds; decode only. The presses came from sdebby, through the
  [FOB Research Library](https://github.com/KaraZajac/FOB_Research_Library).

### Fixed

- Kia Mobis finds presses it missed: a Kia Niro's and a Kia Sportage's recording give all ten.
- **The check for a new version, and the update, work where GitHub's API refuses**, as it does once 60 questions an hour have
  come from one address: in an office, on a mobile network. KAT-GUI then asks GitHub's website.

## [2.4.0] - 2026-12-26

KAT-GUI is as in 2.3.1, and so are its decoders (kat-core 2.4.0): KAT, KAT-GUI, KAT Mobile and kat-core keep one version
number. [KAT Mobile 2.4.0](https://github.com/KaraZajac/KAT-Mobile/releases/tag/v2.4.0), the Android app, shows and controls a
Flipper's screen and installs KAT Pocket Remote over Bluetooth.

## [2.3.1] - 2026-12-26

Hopping goes on where a receiver hears noise all the time (kat-core 2.3.1).

### Fixed

- **Hopping no longer stays on one frequency for good where noise keeps the squelch open**, as at a high gain
  ([kat-core#1](https://github.com/KaraZajac/kat-core/pull/1)): with 32 dB of LNA and of VGA gain a HackRF One never left 390
  MHz. A signal that nothing decodes holds a frequency for four seconds at most, or for the dwell if that is longer.
- Moving a gain while hopping no longer keeps the radio on a frequency, nor ends the pause after a decode
  ([kat-core#1](https://github.com/KaraZajac/kat-core/pull/1)).

## [2.3.0] - 2026-12-25

A key can be recorded button by button; Bits says what it finds in a signal no decoder reads, an encrypted part too;
the names of recordings give their buttons and car; and Bits has room in a small window.

### Added

- **Record a key, button by button**, on Live. KAT-GUI asks for one button at a time ("Press Lock", three times, then Unlock,
  …), takes each press it hears of that key for the button it asked for, and asks again for one that came in damaged: its
  check fails, or its copies differ. A radio that hops stays where the key was heard first. At the end it saves one recording,
  named as the library names its files (`2016_subaru_brz_key1_l3_u3_t3.sub`), which opens with each press named after its
  button and a note of the car and what was pressed. Its raw samples can be kept too, under the same name. The car is the one
  the radio was last set for on Cars.
- **What Bits found is told**, beside the waveform and in reports: "The button in bits 19 to 21, a counter in bits 23 to 33 and
  a CRC-8/NRSC-5 in bits 42 to 49 that holds in all 12 presses". A checksum that holds in every press, or a counter, says that a
  signal no decoder reads is a remote KAT does not know yet, and not noise.
- **An encrypted part is told**: in a signal no decoder reads, a part of 16 bits or more that changes as random bits do is most
  likely encrypted, and Bits says how many of its bits change from press to press.
- **The names of recordings are read**, as the library names its files. The buttons at the end (`l3_u3_t3`, `lock_x3_unlock_x2`)
  name its presses in one click on Waveform, and the window that names several starts with them. The year, make and model at
  the start are offered as the remote's car on Remotes, which lists the weaknesses published of it, and *Save press* fills
  them in.

### Changed

- Values of 9 to 16 bits are written as numbers: a counter of 11 bits reads 3FA, not 01111111010. A counter that is sent with
  its low bit first says so.
- Waveform's Frame lane shows a signal that no decoder reads too: "Not read, 49 bits".
- In a small window, Bits keeps its five setting boxes in one row that is scrolled sideways, so that the bits below get the
  room; before, they took two rows and left the bits about one. The line codes stay on one line each.
- A row of bits on Waveform has digits in every cell or in none: where a 0 is too narrow for one, they are smaller for all.

## [2.2.0] - 2026-12-24

Where a protocol has no checksum, the copies of a press say whether it came in whole; *Stay on … MHz* stops hopping where a
remote was heard; and Honda V6's frames have their bits.

### Added

- **The copies of a press say whether it came in whole**, where its protocol has no checksum. Waveform, the summary in words,
  the row of presses, Remotes and the reports say how many of a press's copies read alike: "None. 3 copies alike". A press read
  once is said to be so, and nothing confirms it. A Subaru V2 key sends its copies in one burst without a pause; each of them is
  read now, so that they can be compared (kat-core).
- **Stay on … MHz**, on Live: while the radio hops, one click stops it on the frequency where the remote that is told about was
  heard, so that it can be recorded there.
- **Bits for Honda V6 and HondaV2&V3.** Waveform lays a Honda V6 frame's 64 bits on its pulses, and Bits reads its bursts in
  their line code, Miller (delay modulation), one more among the codes to choose from. A HondaV2&V3 frame's bits are shown as
  sent. Up to now no frame of either had bits on Waveform (kat-core).

### Fixed

- A Kia V0 press is no longer listed as a Peugeot remote's as well, which now and then it was: 6 of 400 made-up presses passed
  PSA's four-bit checksum (kat-core).

## [2.1.0] - 2026-12-24

The window is laid out anew, so that one thing leads to the next, and says in words what you are looking at.

### Added

- **A start page**: listen to a remote, open a recording, or look around first. The recordings you opened last are listed, and
  there is an example to try, the key of a car that never was. *KAT*, at the top left, leads back to it.
- **Every press in a row**, over all the screens of a recording and in the colour of its button. The press you choose there, or go
  to with the arrow keys, is what every screen is about. Signals that no decoder reads are among them.
- **A recording in words**, on Overview and Waveform: what kind of remote it is and what KAT reads of it, what its presses show
  together, and what you can do with it. For a signal nothing reads: what it looks like, and where to go on.
- **Which button was it?** Where KAT does not read the button of a press, you can say it: one by one, or all of them as you wrote
  them down ("3 unlocks, 3 trunks, 1 lock"). The names are kept with the recording and shown on every screen, in Remotes and in the
  reports, and with them Bits finds which bits of an unknown signal belong to the button.
- **Fields have the names KAT knows**, on Waveform, Bits and Edit: for 75 protocols the number, the button and the counter are named
  also when nothing in the recording tells them, and for some the sync, the rolling part and the checksum. Protocols draws the frame.
- **Cars**: what the keys of a car send on, by its years, whether KAT reads them, and *Listen*, which sets the radio for them. It is
  found as one types it, "2016 Ford Escape". From KAT's data about the keys filed at the US FCC, for some 230 models.
- **Save last 30 s**, on Live: what was just heard, as IQ, though nothing was recording. The samples of the last half minute stay in
  memory while a radio listens, up to 128 MB for each.
- **Compare** a press with any other, of the same recording or of another that is open, and signals nothing reads too. The bits that are
  different are marked, and a box says what they are: "Counter, 1 later".
- **Reports with pictures**: *Create report*, on Overview and on Remotes, makes a page that any browser shows and prints.
- **KAT's pages in the program**: *In full*, on Protocols, is all that KAT's website says about a protocol, also without a network.
- Terms are explained when you point at them.
- Keys that work everywhere, listed by F1: Ctrl+1 to 5 for the ways to look at a recording, Ctrl+O, Ctrl+W, Ctrl+Tab, Ctrl+L.
- A click with the right button copies the frame of a press, in hex or bits, and names the press.
- Waveform shows the bits that were sent before and after those the decoder reads, in grey, and the bits of signals nothing reads.
- A recording in which nothing was sent says so, and what to try.
- *Clear* on Live can be taken back: what was heard and not saved can be had back until the line that says so is dismissed.
- What is told at the top can be acted on: *Show it*, *Open the folder*, *Get it back*.
- With many recordings open, all of them are in a list, and a click with the middle button closes one.
- On Overview the remotes of a recording are listed by their names, and a click goes to the first press of one.
- **Subaru V2: the button is read** (kat-core 2.1.0), as Lock, Unlock or Trunk.

### Changed

- **Two lines instead of nine tabs.** The first is what is open: the radio, each recording, Cars, Remotes and Protocols. The second is
  how to look at it. The screens of a recording have plainer names: *Session* is now **Overview**, *Capture* **Waveform**, *Analysis*
  **Timing**, *Reverse* **Bits**, and *Edit* **Edit and send**. Live has **Timeline** and **Waterfall**.
- **Sending has two cards**: *A new code* of the remote, as if one of its buttons was pressed, or *This frame*, the very one on
  screen. *Send now* is called *Send this frame*. Every button that puts something on the air has the sign of a transmitter, and
  *This frame* says when a later code of the remote has been recorded already.
- A saved KeeLoq remote shows the buttons that have a name, in order; the other codes it could send are under *More*.
- A frame with a long wake-up opens on its bits.
- *Create report* on Timing is called *Save the measurements*; it is a text file as before. The report on a remote is a page now, not a
  text file.

### Fixed

- A recording of a 2016 Subaru BRZ's key (2-FSK) that KAT-GUI had read live read nothing when it was opened again (kat-core 2.1.0).
- *Clear* on Live deleted everything heard at one click, with its safety copy.
- Edit said that no checksum was found of frames whose checksum KAT's own decoder checks. It says now that it holds.
- Edit and Waveform gave different lengths of the same frame, without a word. Edit says which of its bits KAT's decoder reads, and
  Waveform how many more were sent.
- A few frames whose bits could not be laid out were shown as a stub of two bits, to be changed and sent. Edit says so instead.
- With the whole recording on screen, choosing a press did not choose it.
- Without a radio Live asked to press *Start*, which could not be pressed.
- The button that closes a recording was out of reach when the names of several filled the line.
- In a short lane a press without room for its name was a grey box. It shows as much as there is room for.
- *Send this frame* names what is wrong with a frequency also when no radio is plugged in.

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
