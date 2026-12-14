# Chord Voicer

Type a chord chart with tensions and slash basses (`Dm9 | G7(b9) | Cmaj9/E`), get voicings with smooth voice leading, then edit every note in a piano roll and export MIDI. One Rust workspace builds a desktop app, a web app and a VST3 MIDI plugin from the same engine and editor.

## Layout

- core: chord parser and spelling, voicing presets with whole-progression voice leading (Viterbi), progression suggestion and generation, project model, MIDI file I/O, event schedule, preview synth.
- ui: egui editor shared by all targets (toolbar, chart, chord lane with voicing alternatives, piano roll, velocity lane).
- app: eframe desktop app and the same app for the web (trunk). Built-in synth for preview.
- plugin: nice-plug VST3 instrument that plays the edited notes as MIDI, looped and synced to the host transport.

## Build

    cargo test --workspace --exclude xtask
    cargo run -p chord_voicer_app --bin chord-voicer          # desktop
    cd app && trunk serve --release                          # web, then open the printed URL
    cargo xtask bundle chord_voicer_plugin --release          # target/bundled/Chord Voicer.vst3
    pluginval --strictness-level 10 --validate "target/bundled/Chord Voicer.vst3"

## Standalone app (macOS)

    scripts/bundle_app.sh    # target/standalone/Chord Voicer.app + Chord-Voicer-<version>-macos.zip

The bundle is ad-hoc signed, not notarized. On another Mac, right-click > Open the first time, or run
`xattr -dr com.apple.quarantine "Chord Voicer.app"`. It is built for the host architecture only.

## Using it

- Chart: bars separated by `|`; two symbols in one bar split it. Enter applies and revoices.
- Preset, key and style changes never overwrite edited notes. Use Revoice all, or click a chord cell to pick a voicing for that bar.
- Roll: click selects (Shift adds), drag empty space to box-select, drag a note to move, drag its right edge to resize, double-click to draw, Delete removes, arrows transpose (Shift = octave), Cmd+Z / Shift+Cmd+Z undo and redo, Space plays.
- Velocity lane: drag a bar; the selected note wins when bars overlap.

- Song: analyze a file, enable **Original audio**, then press **Play**. Playback starts at the estimated downbeat and runs once, mixed with the chord notes, while the chart playhead follows the song. Turn the option off to loop the edited notes. Desktop also supports audio analyzed from a link.
- Tempo fix: if the chart drifts from the song, set the BPM (drag it or press **Tap** along with the beat), set **Bar 1 at** to the second where bar 1 starts, then press **Re-split chart**. The chart is rebuilt from the analysis and Original audio starts at the new bar 1.

## Ableton Live

The plugin is an instrument with a silent stereo output because Live only routes MIDI out of instruments. Put Chord Voicer on a MIDI track, then on another MIDI track set MIDI From to that track (Post FX) and arm it to record or play a synth. The project loops over whole bars and follows the Live transport. Play and Stop buttons in the plugin window do nothing; Live's transport drives playback.
