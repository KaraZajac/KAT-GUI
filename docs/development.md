# Development

## Layout

KAT-GUI is the interface; the signal work is done by [kat-core](https://github.com/KaraZajac/kat-core), the
library it shares with KAT and KAT Mobile. `Cargo.toml` names the version it uses. A decoder is added or fixed
there; its README says how, and how to build KAT-GUI with a core you are changing:

```
cargo run --release --config 'patch."https://github.com/KaraZajac/kat-core".kat-core.path="../kat-core"'
```

In `crates/kat-gui/src`:

| Files | What they are |
|---|---|
| `capture.rs`, `session.rs` | One module per screen |
| `lanes.rs`, `wave.rs`, `time.rs`, `theme.rs` | What the screens share: lanes, the carrier's line, the stretch of time on screen, colours and fonts |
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

The interface is tested without a window. Two tools are kept among the tests:

```
# Draw the screens into a folder, to look at or for the README
KAT_GUI_SHOTS=/tmp/shots KAT_GUI_IQ=/path/to/recording.C16 cargo test shots -- --ignored
# How long one drawing of each screen takes with a recording
KAT_OPEN=/path/to/recording.sub cargo test frame_times -- --ignored --nocapture
```

What a folder of recordings opens to (presses, frames, bursts, and how many frames have their bits placed) is
printed by kat-core: `KAT_OPEN=/path/to/folder cargo test open_them -- --ignored --nocapture`.
