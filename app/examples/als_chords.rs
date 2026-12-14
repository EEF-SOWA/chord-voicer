//! Chord labels from the MIDI clips of an Ableton .als set, and DSP vs BTC scores on an SF2 render of the same notes.
//! cargo run --release -p chord_voicer_app --example als_chords -- label song.als > song.tsv
//! cargo run --release -p chord_voicer_app --example als_chords -- score song.als song.tsv [piano.sf2]
//! TSV rows are start beat, end beat, label, notes. A label may list alternatives with commas; "?" rows are skipped.
use std::io::Read;

use chord_voicer_core::parse;
use chord_voicer_transcribe as tr;

/// Beats per label cell (half a 4/4 bar).
const HALF: f64 = 2.0;
const SR: u32 = 44_100;
const NAMES: [&str; 12] = [
    "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
];
/// Suffix and semitones above the root, tried in this order for each root.
const SHAPES: &[(&str, &[u8])] = &[
    ("", &[0, 4, 7]),
    ("m", &[0, 3, 7]),
    ("7", &[0, 4, 7, 10]),
    ("maj7", &[0, 4, 7, 11]),
    ("m7", &[0, 3, 7, 10]),
    ("6", &[0, 4, 7, 9]),
    ("m6", &[0, 3, 7, 9]),
    ("m7b5", &[0, 3, 6, 10]),
    ("dim", &[0, 3, 6]),
    ("dim7", &[0, 3, 6, 9]),
    ("aug", &[0, 4, 8]),
    ("sus4", &[0, 5, 7]),
    ("sus2", &[0, 2, 7]),
    ("7sus4", &[0, 5, 7, 10]),
    ("add9", &[0, 2, 4, 7]),
    ("madd9", &[0, 2, 3, 7]),
    ("9", &[0, 2, 4, 7, 10]),
    ("maj9", &[0, 2, 4, 7, 11]),
    ("m9", &[0, 2, 3, 7, 10]),
    ("m11", &[0, 2, 3, 5, 7, 10]),
    ("maj7#11", &[0, 4, 6, 7, 11]),
    ("13", &[0, 4, 7, 9, 10]),
];

#[derive(Clone, Copy)]
struct Note {
    start: f64,
    end: f64,
    pitch: u8,
    velocity: u8,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["label", als] => label(als),
        ["score", als, tsv] => score(als, tsv, &default_sf2()),
        ["score", als, tsv, sf2] => score(als, tsv, sf2),
        _ => panic!("usage: als_chords label <set.als> | score <set.als> <labels.tsv> [piano.sf2]"),
    }
}

fn default_sf2() -> String {
    format!(
        "{}/Library/Application Support/Chord Voicer/default.sf2",
        std::env::var("HOME").unwrap_or_default()
    )
}

/// Number right after key, up to the closing quote.
fn num(text: &str, key: &str) -> Option<f64> {
    let at = text.find(key)? + key.len();
    let rest = &text[at..];
    rest[..rest.find('"')?].parse().ok()
}

fn value(block: &str, tag: &str) -> Option<f64> {
    num(block, &format!("<{tag} Value=\""))
}

/// Tempo and the arrangement notes of every MIDI track, in beats.
fn read_als(path: &str) -> (f64, Vec<Note>) {
    let mut xml = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).expect("open .als"))
        .read_to_string(&mut xml)
        .expect("gunzip .als");
    let tempo = xml
        .find("<Tempo>")
        .and_then(|i| value(&xml[i..], "Manual"))
        .expect("tempo");
    let mut notes = Vec::new();
    // Arrangement clips sit in ArrangerAutomation; session clips (ClipSlot) are skipped.
    for section in xml.split("<ArrangerAutomation>").skip(1) {
        let section = &section[..section
            .find("</ArrangerAutomation>")
            .unwrap_or(section.len())];
        for clip in section.split("<MidiClip ").skip(1) {
            read_clip(clip, &mut notes);
        }
    }
    notes.sort_by(|a, b| a.start.total_cmp(&b.start));
    (tempo, notes)
}

fn read_clip(clip: &str, out: &mut Vec<Note>) {
    let start = value(clip, "CurrentStart").expect("CurrentStart");
    let end = value(clip, "CurrentEnd").expect("CurrentEnd");
    let loop_start = value(clip, "LoopStart").expect("LoopStart");
    let loop_end = value(clip, "LoopEnd").expect("LoopEnd");
    let looped = clip.contains("<LoopOn Value=\"true\"");
    // shortcut: looped clips repeat from LoopStart and ignore StartRelative; fine for these chord sets.
    let period = if looped {
        loop_end - loop_start
    } else {
        end - start
    };
    for key_track in clip.split("<KeyTrack ").skip(1) {
        // .als lists the note events before the MidiKey of their KeyTrack.
        let Some(pitch) = value(key_track, "MidiKey") else {
            continue;
        };
        for ev in key_track.split("<MidiNoteEvent ").skip(1) {
            let tag = &ev[..ev.find("/>").unwrap_or(ev.len())];
            if tag.contains("IsEnabled=\"false\"") {
                continue;
            }
            let (t, dur) = (
                num(tag, "Time=\"").unwrap(),
                num(tag, "Duration=\"").unwrap(),
            );
            let velocity = num(tag, "Velocity=\"").unwrap_or(100.0).clamp(1.0, 127.0) as u8;
            let mut k = 0.0;
            while start + k * period < end {
                let at = start + k * period + t - loop_start;
                if t >= loop_start && t < loop_start + period && at < end {
                    out.push(Note {
                        start: at,
                        end: (at + dur).min(end),
                        pitch: pitch as u8,
                        velocity,
                    });
                }
                k += 1.0;
            }
        }
    }
}

/// Every chord name that fits the pitches, lowest note as root first; other roots get a slash bass.
fn name_chord(pitches: &[u8]) -> Vec<String> {
    let Some(&bass) = pitches.iter().min() else {
        return Vec::new();
    };
    let mut pcs: Vec<u8> = pitches.iter().map(|p| p % 12).collect();
    pcs.sort_unstable();
    pcs.dedup();
    let mut by_pitch = pitches.to_vec();
    by_pitch.sort_unstable();
    let mut roots: Vec<u8> = Vec::new();
    for pc in by_pitch.iter().map(|p| p % 12) {
        if !roots.contains(&pc) {
            roots.push(pc);
        }
    }
    let mut names = Vec::new();
    for root in roots {
        let mut rel: Vec<u8> = pcs.iter().map(|pc| (pc + 12 - root) % 12).collect();
        rel.sort_unstable();
        // A missing fifth still names a chord of four or more notes.
        let mut with_fifth = rel.clone();
        if rel.len() >= 4 && !with_fifth.contains(&7) {
            with_fifth.push(7);
            with_fifth.sort_unstable();
        }
        if let Some((suffix, _)) = SHAPES
            .iter()
            .find(|(_, s)| **s == rel[..] || **s == with_fifth[..])
        {
            let name = format!("{}{suffix}", NAMES[root as usize]);
            names.push(if root == bass % 12 {
                name
            } else {
                format!("{name}/{}", NAMES[(bass % 12) as usize])
            });
        }
    }
    names
}

fn note_name(pitch: u8) -> String {
    format!(
        "{}{}",
        NAMES[(pitch % 12) as usize],
        i32::from(pitch) / 12 - 1
    )
}

/// Pitches sounding for at least a quarter beat inside [t0, t1).
fn sounding(notes: &[Note], t0: f64, t1: f64) -> Vec<u8> {
    let mut p: Vec<u8> = notes
        .iter()
        .filter(|n| n.end.min(t1) - n.start.max(t0) >= 0.25)
        .map(|n| n.pitch)
        .collect();
    p.sort_unstable();
    p.dedup();
    p
}

fn label(als: &str) {
    let (tempo, notes) = read_als(als);
    let last = notes.iter().map(|n| n.end).fold(0.0, f64::max);
    println!(
        "# {als} at {tempo} BPM. Columns: start beat, end beat, label, notes. Edit labels, then score."
    );
    let mut rows: Vec<(f64, f64, String, String)> = Vec::new();
    for h in 0..(last / HALF).ceil() as usize {
        let t0 = h as f64 * HALF;
        let pitches = sounding(&notes, t0, t0 + HALF);
        if pitches.is_empty() {
            continue;
        }
        let names = name_chord(&pitches);
        let name = if names.is_empty() {
            "?".to_string()
        } else {
            names.join(",")
        };
        let notes_text = pitches
            .iter()
            .map(|&p| note_name(p))
            .collect::<Vec<_>>()
            .join(" ");
        match rows.last_mut() {
            Some(r) if r.1 == t0 && r.2 == name && r.3 == notes_text => r.1 = t0 + HALF,
            _ => rows.push((t0, t0 + HALF, name, notes_text)),
        }
    }
    for (a, b, name, notes_text) in rows {
        println!("{a}\t{b}\t{name}\t{notes_text}");
    }
}

/// Mono render of the notes through a SoundFont's first preset.
fn render(notes: &[Note], tempo: f64, sf2: &str) -> Vec<f32> {
    let font = std::sync::Arc::new(
        rustysynth::SoundFont::new(&mut std::fs::File::open(sf2).expect("open sf2")).expect("sf2"),
    );
    let mut synth =
        rustysynth::Synthesizer::new(&font, &rustysynth::SynthesizerSettings::new(SR as i32))
            .expect("synth");
    let frame = |beat: f64| (beat * 60.0 / tempo * f64::from(SR)) as usize;
    // Note-offs sort before note-ons at the same frame so repeated notes retrigger.
    let mut events: Vec<(usize, bool, u8, u8)> = notes
        .iter()
        .flat_map(|n| {
            [
                (frame(n.start), true, n.pitch, n.velocity),
                (frame(n.end), false, n.pitch, 0),
            ]
        })
        .collect();
    events.sort_by_key(|e| (e.0, e.1));
    let total = events.last().map_or(0, |e| e.0) + 2 * SR as usize;
    let (mut left, mut right) = (vec![0.0; 64], vec![0.0; 64]);
    let mut out = Vec::with_capacity(total);
    let mut next = 0;
    while out.len() < total {
        while next < events.len() && events[next].0 <= out.len() {
            let (_, on, pitch, velocity) = events[next];
            if on {
                synth.note_on(0, pitch.into(), velocity.into());
            } else {
                synth.note_off(0, pitch.into());
            }
            next += 1;
        }
        synth.render(&mut left, &mut right);
        out.extend(left.iter().zip(&right).map(|(l, r)| (l + r) / 2.0));
    }
    out
}

fn btc_weights() -> Option<Vec<u8>> {
    let dev = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../target/btc/btc_large_voca.safetensors"
    );
    std::env::var("CHORD_VOICER_BTC")
        .ok()
        .into_iter()
        .chain([dev.to_string()])
        .find_map(|p| std::fs::read(p).ok())
}

/// Root and sorted pitch classes of a symbol; None for N or unparsable text.
fn shape(symbol: &str) -> Option<(u8, Vec<u8>)> {
    let c = parse(symbol).ok()?;
    let mut pcs: Vec<u8> = c
        .tones
        .iter()
        .map(|t| (c.root + t.semitones) % 12)
        .collect();
    pcs.sort_unstable();
    pcs.dedup();
    Some((c.root, pcs))
}

/// Third of a chord shape: Some(true) major, Some(false) minor, None for sus and others.
fn third(root: u8, pcs: &[u8]) -> Option<bool> {
    let has = |i: u8| pcs.contains(&((root + i) % 12));
    match (has(4), has(3)) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

type Shape = (u8, Vec<u8>);

#[derive(Default)]
struct Tally {
    cells: usize,
    root: usize,
    majmin_cells: usize,
    majmin: usize,
    exact: usize,
}

impl Tally {
    fn add(&mut self, want: &[Shape], got: Option<&Shape>) {
        self.cells += 1;
        let thirds: Vec<(u8, bool)> = want
            .iter()
            .filter_map(|w| third(w.0, &w.1).map(|t| (w.0, t)))
            .collect();
        self.majmin_cells += usize::from(!thirds.is_empty());
        let Some((root, pcs)) = got else {
            return;
        };
        self.root += usize::from(want.iter().any(|w| w.0 == *root));
        self.exact += usize::from(want.iter().any(|w| w.0 == *root && w.1 == *pcs));
        self.majmin += usize::from(
            thirds
                .iter()
                .any(|&(r, t)| r == *root && third(*root, pcs) == Some(t)),
        );
    }

    fn row(&self, model: &str) -> String {
        let pct = |a: usize, b: usize| {
            if b == 0 {
                "-".to_string()
            } else {
                format!("{:.1}%", 100.0 * a as f64 / b as f64)
            }
        };
        format!(
            "| {model} | {} | {} | {} | {} |",
            self.cells,
            pct(self.root, self.cells),
            pct(self.majmin, self.majmin_cells),
            pct(self.exact, self.cells)
        )
    }
}

/// Symbol of the segment with the most time inside [t0, t1) seconds.
fn pick(segs: &[tr::Segment], t0: f32, t1: f32) -> &str {
    segs.iter()
        .map(|s| (s.end.min(t1) - s.start.max(t0), s.symbol.as_str()))
        .filter(|s| s.0 > 0.0)
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map_or("N", |s| s.1)
}

fn score(als: &str, tsv: &str, sf2: &str) {
    let (tempo, notes) = read_als(als);
    let audio = render(&notes, tempo, sf2);
    let mut models = vec![("DSP", tr::analyze(&audio, SR))];
    match btc_weights() {
        Some(w) => models.push(("BTC", tr::analyze_btc(&audio, SR, &w).expect("BTC"))),
        None => eprintln!("BTC weights not found; scoring DSP only"),
    }
    let mut tallies: Vec<Tally> = models.iter().map(|_| Tally::default()).collect();
    let mut misses = Vec::new();
    let secs = |beat: f64| (beat * 60.0 / tempo) as f32;
    for line in std::fs::read_to_string(tsv).expect("read labels").lines() {
        let cols: Vec<&str> = line.split('\t').collect();
        if line.starts_with('#') || cols.len() < 3 || cols[2].trim() == "?" {
            continue;
        }
        let a: f64 = cols[0].parse().expect("start beat");
        let b: f64 = cols[1].parse().expect("end beat");
        let want: Vec<Shape> = cols[2]
            .split(',')
            .map(|s| shape(s.trim()).unwrap_or_else(|| panic!("bad label {s:?} in {line:?}")))
            .collect();
        let mut t = a;
        while t < b {
            let mut got_line = Vec::new();
            let mut miss = false;
            for ((_, segs), tally) in models.iter().zip(&mut tallies) {
                let got = pick(segs, secs(t), secs(t + HALF));
                let got_shape = shape(got);
                miss |= got_shape
                    .as_ref()
                    .is_none_or(|s| !want.iter().any(|w| w.0 == s.0));
                tally.add(&want, got_shape.as_ref());
                got_line.push(format!("{got:<8}"));
            }
            if miss {
                misses.push(format!("{t:>6}  {:<14}{}", cols[2], got_line.join("")));
            }
            t += HALF;
        }
    }
    println!(
        "{als} at {tempo} BPM, {:.0} s rendered",
        audio.len() as f64 / f64::from(SR)
    );
    println!("| Model | Cells | Root | Maj/min | Exact |\n| --- | --- | --- | --- | --- |");
    for ((model, _), tally) in models.iter().zip(&tallies) {
        println!("{}", tally.row(model));
    }
    let names: Vec<&str> = models.iter().map(|m| m.0).collect();
    println!("Root misses (beat, label, {}):", names.join(", "));
    misses.iter().for_each(|m| println!("{m}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_chords_from_pitches() {
        assert_eq!(name_chord(&[48, 64, 67]), ["C"]);
        assert_eq!(name_chord(&[52, 60, 67]), ["C/E"]);
        assert_eq!(name_chord(&[45, 60, 64, 67]), ["Am7", "C6/A"]);
        assert_eq!(name_chord(&[43, 59, 62, 65]), ["G7"]);
        assert_eq!(name_chord(&[48, 52, 58, 62]), ["C9"]);
        assert_eq!(name_chord(&[48, 53, 55]), ["Csus4", "Fsus2/C"]);
        assert!(name_chord(&[48, 49, 50]).is_empty());
        for (suffix, _) in SHAPES {
            let s = format!("C{suffix}");
            assert!(shape(&s).is_some(), "core cannot parse {s}");
        }
    }

    #[test]
    fn reads_looped_and_trimmed_clips() {
        let clip = r#"Id="1" Time="8"><CurrentStart Value="8" /><CurrentEnd Value="16" /><LoopStart Value="0" /><LoopEnd Value="4" /><LoopOn Value="true" />
            <KeyTrack Id="0"><MidiNoteEvent Time="1" Duration="1" Velocity="90" /><MidiNoteEvent Time="5" Duration="1" Velocity="90" /><MidiKey Value="60" /></KeyTrack>"#;
        let mut notes = Vec::new();
        read_clip(clip, &mut notes);
        let starts: Vec<f64> = notes.iter().map(|n| n.start).collect();
        assert_eq!(starts, [9.0, 13.0]);
        let unlooped = clip
            .replace("\"true\"", "\"false\"")
            .replace("LoopEnd Value=\"4\"", "LoopEnd Value=\"8\"");
        let mut trimmed = Vec::new();
        read_clip(&unlooped, &mut trimmed);
        let starts: Vec<f64> = trimmed.iter().map(|n| n.start).collect();
        assert_eq!(starts, [9.0, 13.0]);
    }
}
