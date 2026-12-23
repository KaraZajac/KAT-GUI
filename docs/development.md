# Development

## Layout

KAT-GUI is the interface; the signal work and the radios are [kat-core](https://github.com/KaraZajac/kat-core)'s,
which holds two libraries, kat-core and kat-radio. `Cargo.toml` names the version it uses, the same for both. A
decoder is added or fixed there; its README says how, and how to build KAT-GUI with a core you are changing:

```
cargo run --release --config 'patch."https://github.com/KaraZajac/kat-core".kat-core.path="../kat-core"' \
                    --config 'patch."https://github.com/KaraZajac/kat-core".kat-radio.path="../kat-core/radio"'
```

kat-radio's feature `transmit` is on: `radio.rs` sends what the Edit screen hands it when its button is pressed, and
nothing else does.

In `crates/kat-gui/src`:

| Files | What they are |
|---|---|
| `live.rs`, `waterfall.rs`, `session.rs`, `capture.rs`, `analysis.rs`, `reverse.rs`, `edit.rs`, `remotes.rs` | One module per screen |
| `radio.rs`, `playback.rs` | The radio, on threads of its own: finding, starting and tuning it, what it hears, kept for the screens (`Shared`), and sending. A recording played as a radio |
| `receiver.rs`, `fall.rs` | What the two live screens share: the panel on the right, and the moving picture of the spectrum |
| `widths.rs`, `bench.rs` | Analysis: how many pulses there are of each length. Reverse and Edit: a signal, the rules it is read by, its fields and its checksums |
| `frame.rs` | Edit: a frame that is being changed, and the hex and bits it is changed in |
| `library.rs` | Remotes: every remote that was heard, those that are kept, and importing recordings |
| `lanes.rs`, `wave.rs`, `time.rs`, `theme.rs` | What all screens share: lanes, the carrier's line, the stretch of time on screen, colours and fonts |
| `doc.rs`, `notes.rs` | An open recording and how it is being looked at; what the user writes about it |
| `app.rs` | Which recordings are open, which screen is shown, opening files |

## Tests

```
cargo test
```

Some tests open recordings of [KAT-Recordings](https://github.com/KaraZajac/KAT-Recordings), and skip themselves
without them. To run these too, link a checkout of it:

```
ln -s /path/to/KAT-Recordings IMPORTS
```

The interface is tested without a window, and without a radio: a recording is played instead, what is sent goes to
the test (`How::sink`), and no radio that is plugged in is touched. A few tools are kept among the tests:

```
# Draw the screens into a folder, to look at or for the README
KAT_GUI_SHOTS=/tmp/shots KAT_GUI_IQ=/path/to/recording.C16 cargo test shots -- --ignored
# Draw every screen with one recording
KAT_GUI_SHOTS=/tmp/shots KAT_OPEN=/path/to/recording.sub cargo test screens_of -- --ignored
# Import a folder of recordings into Remotes, and what it finds
KAT_OPEN=/path/to/folder cargo test --release a_whole_library -- --ignored --nocapture
# How long one drawing of each screen takes with a recording
KAT_OPEN=/path/to/recording.sub cargo test frame_times -- --ignored --nocapture
# Listen with the radio that is plugged in: two frequencies, a recording, and whether samples are lost
cargo test a_real_radio -- --ignored --nocapture --skip sends
# Send with the HackRF that is plugged in: a frame made up here, on 915 MHz, at the lowest strength, under a second
cargo test a_real_radio_sends -- --ignored --nocapture
```

What a folder of recordings opens to (presses, frames, bursts, and how many frames have their bits placed) is
printed by kat-core: `KAT_OPEN=/path/to/folder cargo test open_them -- --ignored --nocapture`.
