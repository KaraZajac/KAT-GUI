# Development

## Layout

| Folder | What it is |
|---|---|
| `crates/kat-core` | KAT's signal core as a library: decoders, receive pipeline, file formats, analysis. No interface, no radio drivers. |
| `crates/kat-gui` | The program: one module per screen (`capture.rs`, `session.rs`), what they share (`lanes.rs`, `wave.rs`, `time.rs`, `theme.rs`), open recordings (`doc.rs`) and notes (`notes.rs`). |

## Where the core comes from

`kat-core` was taken from KAT at commit `ce06d51` (1.61.0 and what followed it). KAT and KAT Mobile still
have copies of their own, so a decoder fix has to be made in each until they use this library.

Changed on the way:

- `radio/iq_file.rs` lost the background job that fed KAT's terminal interface, and `find_file`.
- `storage.rs` is new: the program names the folder of the user's key files, if any. KAT-GUI names none, so
  it runs on the embedded keys alone.
- Two tests (`microchip_hcs361.rs`, `microchip_hcs362.rs`) read their recordings through `recording::open`, and
  one (`tx_copies.rs`) passes without the recordings.
- The radio drivers, the terminal interface, sessions, updates and the simulator stayed in KAT.

New in the library: `recording` (a file as pulses, frames and presses on one time line), `lines` (where each
bit of a frame lies in time) and `spectrum` (an IQ file's spectrum over time).

## Tests

```
cargo test -p kat-gui
cargo test -p kat-core --release
```

Many of the core's tests decode [KAT-Recordings](https://github.com/KaraZajac/KAT-Recordings), and skip what
they do not find. For all of them, link a checkout of it:

```
ln -s /path/to/KAT-Recordings crates/kat-core/IMPORTS
```

The interface is tested without a window. Three tools are kept among the tests:

```
# Draw the screens into a folder, to look at or for the README
KAT_GUI_SHOTS=/tmp/shots KAT_GUI_IQ=/path/to/recording.C16 cargo test -p kat-gui shots -- --ignored
# How long one drawing of each screen takes with a recording
KAT_OPEN=/path/to/recording.sub cargo test -p kat-gui frame_times -- --ignored --nocapture
# What a folder of recordings opens to: presses, frames, bursts, and how many frames have their bits placed
KAT_OPEN=/path/to/folder cargo test -p kat-core open_them -- --ignored --nocapture
```
