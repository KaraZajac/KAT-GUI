# Development

## Layout

KAT-GUI is the interface; the signal work and the radios are [kat-core](https://github.com/KaraZajac/kat-core)'s,
which holds two libraries, kat-core and kat-radio. `Cargo.toml` names the version it uses, the same for both. A
decoder is added or fixed there; its README says how, and how to build KAT-GUI with a core you are changing:

```
cargo run --release --config 'patch."https://github.com/KaraZajac/kat-core".kat-core.path="../kat-core"' \
                    --config 'patch."https://github.com/KaraZajac/kat-core".kat-radio.path="../kat-core/radio"'
```

kat-core's feature `gpu` is on, so key recovery runs on the graphics card (Vulkan / Metal / DX12), as desktop KAT does;
it falls back to the CPU. kat-radio's feature `transmit` is on: `radio.rs` sends what the Edit screen hands it when its button is pressed, and
nothing else does.

In `crates/kat-gui/src`:

| Files | What they are |
|---|---|
| `live.rs`, `waterfall.rs`, `session.rs`, `capture.rs`, `analysis.rs`, `reverse.rs`, `edit.rs`, `remotes.rs`, `protocols.rs`, `settings.rs` | One module per screen |
| `radio.rs`, `playback.rs` | A radio, on threads of its own: finding, starting and tuning it, what it hears, kept for the screens (`Shared`), and sending. A recording played as a radio |
| `radios.rs` | All the radios there are (one, or several at once), which of them is in front, and what they heard written down for the next start |
| `receiver.rs`, `fall.rs` | What the two live screens share: the panel on the right, and the moving picture of the spectrum |
| `widths.rs`, `bench.rs` | Analysis: how many pulses there are of each length. Reverse and Edit: a signal, the rules it is read by, its fields and its checksums |
| `frame.rs` | Edit: a frame that is being changed, and the hex and bits it is changed in |
| `tx.rs`, `codes.rs` | Edit: the protocol encoders (kat-core's `transmission` and `transmission_native`, with the glue KAT keeps in `app/tx.rs` and Mobile in `native/src/mobile_tx.rs`), and which code of a remote the next one goes on from: the newest that was recorded, or the last that was sent, kept in `codes.json` |
| `create.rs` | Remotes: the window that makes a new gate remote (kat-core's `add_manually`) |
| `recover.rs` | Edit: "Recover key" — which search fits a remote (`engine_for`), its presses into the engine's input, and the running search, following KAT's `app/*_bf.rs` and Mobile's `native/src/mobile_recover.rs`. kat-core's HiTag2 Hell, KeeLoq, JLR and FAAC engines; the key is saved in `~/.config/KAT` and added to the keys in use, and `app.rs` reads the recording again |
| `library.rs` | Remotes: every remote that was heard, those that are kept, their cars, and importing recordings |
| `keep.rs` | The window that saves one press to a file of its own |
| `lanes.rs`, `wave.rs`, `time.rs`, `theme.rs` | What all screens share: lanes, the carrier's line, the stretch of time on screen, colours and fonts |
| `update.rs`, `news.rs` | Newer versions: finding, checking and installing one, which is KAT's `src/update.rs` with this program's names (what is fixed in one belongs in the other); and the line, the window and the settings about it |
| `doc.rs`, `notes.rs` | An open recording and how it is being looked at (`decrypt_psa` searches a Peugeot / Citroën remote's key on open and reads its presses); what the user writes about it |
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
the test (`How::sink`), and no radio that is plugged in is touched. The tests share one set of keys, so none of them
loads a key file (`Start::keys` stays empty), and none asks GitHub for a newer version (`Start::updates`). A few tools are kept among the tests:

```
# Draw the screens into a folder, to look at or for the README
KAT_GUI_SHOTS=/tmp/shots KAT_GUI_IQ=/path/to/recording.C16 cargo test shots -- --ignored
# Draw every screen with one recording
KAT_GUI_SHOTS=/tmp/shots KAT_OPEN=/path/to/recording.sub cargo test screens_of -- --ignored
# The panel that sends a remote's codes, and the window that makes a remote
KAT_GUI_SHOTS=/tmp/shots cargo test shots_of_codes -- --ignored
# Every button of every remote in the library: whether its next code is that button's, and comes after the newest press
cargo test imports_encode_round_trip -- --ignored --nocapture
# A new version: the line, the window (with the notes in a file, to see how those of the next release look) and Settings;
# and downloading the newest one from GitHub into a folder of its own
KAT_GUI_SHOTS=/tmp/shots KAT_GUI_NOTES=/path/to/notes.md cargo test shots_of_a_new_version -- --ignored
cargo test from_github -- --ignored
# Whether an update can take an archive of the release workflow, such as one of a trial (its .sha256 beside it)
KAT_GUI_ARCHIVE=/path/to/kat-gui-trial-x86_64-linux.tar.gz cargo test an_archive_of_the_workflow -- --ignored --nocapture
# The Recover key button and the progress panel
KAT_GUI_SHOTS=/tmp/shots cargo test shots_of_recovery -- --ignored
# The whole way: recover a Jaguar Land Rover fob's key and decode its recording with it (a real ~1-minute search)
cargo test a_jlr_key_is_recovered_and_applied -- --ignored --nocapture
# Import a folder of recordings into Remotes, and what it finds
KAT_OPEN=/path/to/folder cargo test --release a_whole_library -- --ignored --nocapture
# Hopping, as it is drawn, with samples made up here; and with the radio that is plugged in (it only listens)
KAT_GUI_SHOTS=/tmp/shots cargo test shots_of_hopping -- --ignored
cargo test a_real_radio_hops -- --ignored --nocapture
# How long one drawing of each screen takes with a recording
KAT_OPEN=/path/to/recording.sub cargo test frame_times -- --ignored --nocapture
# Listen with the radio that is plugged in: two frequencies, a recording, and whether samples are lost
cargo test a_real_radio -- --ignored --nocapture --skip sends
# The same radio while another is looked for and taken away
cargo test a_real_radio_beside -- --ignored --nocapture
# Live and Waterfall with as many radios as there are recordings
KAT_GUI_SHOTS=/tmp/shots KAT_GUI_IQ=/path/to/one.cs8:/path/to/another.cs8 cargo test shots_of_several -- --ignored
# Send with the HackRF that is plugged in: a frame made up here, on 915 MHz, at the lowest strength, under a second
cargo test a_real_radio_sends -- --ignored --nocapture
```

What a folder of recordings opens to (presses, frames, bursts, and how many frames have their bits placed) is
printed by kat-core: `KAT_OPEN=/path/to/folder cargo test open_them -- --ignored --nocapture`.

## Releases

CI (`.github/workflows/ci.yml`) tests every push to `main` on Linux and on Windows. `release.yml` builds
the archives for Linux (Intel and ARM), macOS and Windows and attaches them to a release when that is published. Started by
hand it builds them as a trial, which publishes nothing:

```
gh workflow run release.yml
```

On Linux and macOS it also opens the window, and keeps a picture of it with the run. Windows on GitHub's machines has no
OpenGL, so there it only asks for the version. (With Mesa's `opengl32.dll` beside it, it was seen to run there.)

KAT-GUI, KAT, KAT Mobile and kat-core carry one version number and are released together: kat-core is tagged first, and the
programs name that tag. A release:

1. Set the version, and the tag of kat-core and kat-radio, in `crates/kat-gui/Cargo.toml`, run `cargo check` so that `Cargo.lock` has it too, and give *Unreleased*
   in the changelog that version and the date.
2. Push that to `main`, and wait for CI.
3. Tag it with a `v` before the version, and publish: `git tag -a v2.0.1 -m "..."`, `git push origin v2.0.1`,
   `gh release create v2.0.1 --verify-tag --title "..." --notes-file notes.md`. The notes are what the changelog says of
   it. KAT-GUI shows them in its window as titles, points and paragraphs, so they need nothing else of Markdown.
4. Some minutes later the release has eight files, an archive and its `.sha256` for each platform. `cargo test from_github --
   --ignored` downloads the one for this computer as the program does.

Every KAT-GUI looks for the newest release, never a draft or a pre-release, and installs an archive only when its SHA-256 is
the one the release gives and the binary in it says that it is that version.
