# CHORDIA

[한국어](README.md) | **English**

Type a chord chart, get playable voicings with smooth voice leading, then edit every note in a piano roll and export MIDI.

![CHORDIA editor: chord chart, chord lane with voiced notes, piano roll and velocity lane](docs/chordia-ui.png)

*Rendered by the editor's own UI code with a demo chart.*

## Download

**[Download the latest release](https://github.com/EEF-SOWA/chordia/releases/latest)**

| Platform | File | Format |
| --- | --- | --- |
| macOS (Apple silicon) | `CHORDIA-macOS.zip` | VST3 |
| Windows x64 | `CHORDIA-Windows-x64.zip` | VST3 |

Each ZIP includes `INSTALL.txt` with install steps. The macOS build is ad-hoc signed, not notarized, so macOS can block it at first.

If you installed an older build named `Chord Voicer.vst3`, remove it first: both have the same plugin ID, so sessions keep working.

## Overview

One Rust workspace builds a desktop app, a web app and a VST3 MIDI plugin from the same engine and editor.

## Features

- **Chord charts as text**: tensions, alterations and slash basses, with several chords per bar.
- **Voice leading over the whole progression**: six presets (Jazz rootless, Jazz shell, Jazz drop 2, Pop close, Pop spread, Pop open triad).
- **Up to eight voicings per chord**: click a chord to change its voicing, bass note or inversion, and hear it.
- **Piano roll and velocity lane**: move, resize, draw, copy and transpose notes, with undo and redo.
- **Progression ideas**: generate a chart in a key and style, or add one suggested chord at a time.
- **MIDI import and export**, and JSON project files.
- **Song analysis (desktop and web)**: transcribe an audio file into a chart and play the original with your chords. The desktop app also accepts links; page links such as YouTube need `yt-dlp` and `ffmpeg`.
- **Playback (desktop and web)**: a built-in synth, or your own `.sf2` SoundFont.

## Targets

| Target | What it is | Playback |
| --- | --- | --- |
| Desktop app | eframe app | Built-in synth, SF2 or the original audio |
| Web app | The same app compiled to WebAssembly with Trunk | Same as desktop, without link analysis |
| VST3 plugin | Instrument with MIDI output and a silent stereo output | Follows the host transport and loops the project |

## Chord syntax

Separate bars with `|`. Chords separated by a space share a bar equally.

```text
Dm9 | G7(b9) | Cmaj9/E | Dm11 G13
```

| Kind | Examples |
| --- | --- |
| Triads, sixths | `C`, `Cm`, `Cdim`, `Caug`, `C6`, `C6/9` |
| Sevenths | `Cmaj7`, `CM7`, `C7`, `Cm7`, `CmMaj7`, `Cø7`, `Cdim7` |
| Extensions | `Dm9`, `Dm11`, `G13`, `Cmaj9` |
| Alterations | `G7(b9)`, `E7(#9)`, `Fmaj7(#11)`, `A7(b13)`, `C7b5` |
| Sus, add, omit | `Gsus4`, `G7sus4`, `Cadd9`, `C7no5` |
| Slash bass | `Cmaj9/E`, `F/G` |

## Controls

| Action | Input |
| --- | --- |
| Apply the chart and revoice | `Enter` in the chart field |
| Voicings, bass and inversion of a chord | Click it in the chord lane |
| Play or stop | `Space` (in the plugin, the host transport drives playback) |
| Select notes | Click, `Shift`+click to add, or drag over empty space |
| Select all | `Cmd/Ctrl+A` |
| Move or resize a note | Drag it, or drag its right edge |
| Draw a note | Double-click empty space |
| Transpose the selection | `Up` / `Down`, with `Shift` for an octave |
| Copy, paste | `Cmd/Ctrl+C`, `Cmd/Ctrl+V` (at the playhead, or after the selection) |
| Delete the selection | `Delete` or `Backspace` |
| Undo, redo | `Cmd/Ctrl+Z`, `Shift+Cmd/Ctrl+Z` |
| Change velocity | Drag a bar in the velocity lane; selected notes win when bars overlap |

Changing the key, style or preset never overwrites edited notes. **Revoice all** and applying a chart do.

If an analyzed song drifts from the chart, set the BPM (drag it or press **Tap** with the beat), set **Bar 1 at**, then press **Re-split chart**.

## Using the plugin in Ableton Live

1. Put CHORDIA on a MIDI track.
2. On a second MIDI track, set **MIDI From** to the first track (Post FX).
3. Arm the second track to record the notes or play a synth.

The plugin is an instrument because Live only routes MIDI out of instruments. This route has not been tested end to end in Live yet.

## Build

Needs Rust 1.88 or later. The web build also needs [Trunk](https://trunkrs.dev) and the `wasm32-unknown-unknown` target.

```sh
cargo run --release -p chord_voicer_app                   # desktop
(cd app && trunk serve --release)                         # web, then open the printed URL
cargo xtask bundle chord_voicer_plugin --release          # target/bundled/CHORDIA.vst3
scripts/bundle_app.sh                                     # macOS .app and zip in target/standalone
```

The macOS app is ad-hoc signed, not notarized, and built for the host architecture only. macOS can block its first launch; allow it in **System Settings › Privacy & Security › Open Anyway**.

On Linux, the desktop app and the plugin need at least the `wayland-client` and ALSA development packages. They have not been built there yet.

## Test

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
pluginval --strictness-level 10 --validate "target/bundled/CHORDIA.vst3"
```

The screenshot needs no window or GPU:

```sh
cargo run -p chord_voicer_ui --example snapshot -- docs/chordia-ui.png 1280 820 2
```

## Validation status

Checked for the current editor on macOS arm64 and Linux x86_64 (2026-12-27):

| Gate | Result |
| --- | --- |
| `cargo test --workspace` | Passed (macOS arm64) |
| `cargo clippy --workspace --all-targets` | No warnings (macOS arm64) |
| `cargo clippy --target wasm32-unknown-unknown -p chord_voicer_app` | No warnings (Linux x86_64) |
| `pluginval --strictness-level 10` (VST3) | Passed (macOS arm64) |
| Host playback in Ableton Live | Not run for this version |

## Repository layout

| Path | Contents |
| --- | --- |
| `core/` | Chord parser, voicing engine, generator, project model, MIDI files, schedule, preview synth |
| `ui/` | egui editor shared by all targets |
| `app/` | Desktop and web app |
| `plugin/` | VST3 plugin (nice-plug) |
| `transcribe/` | Audio decoding, beat tracking and chord recognition |
| `xtask/` | Plugin bundler |

## License

Licensed under the GNU General Public License v3.0 or later (`GPL-3.0-or-later`); see [LICENSE](LICENSE) (also declared in `Cargo.toml`).
