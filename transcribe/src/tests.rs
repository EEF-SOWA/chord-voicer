//! Synthetic-audio accuracy, chart text, Viterbi, WAV decode and tempo checks.
use super::*;
use chord_voicer_core::{parse, synth::Synth};
use std::f32::consts::TAU;

const SR: u32 = 44_100;
const SECS: f32 = 2.0;

/// Plays each chord for SECS with the core preview synth: root in octave 4, optional bass note an octave below.
pub(crate) fn render(progression: &[&str], bass: bool) -> Vec<f32> {
    let mut synth = Synth::new(SR as f32);
    let mut out = Vec::new();
    for sym in progression {
        let chord = parse(sym).unwrap();
        let root = 60 + chord.root;
        let mut pitches: Vec<u8> = chord.tones.iter().map(|t| root + t.semitones).collect();
        if bass {
            pitches.push(root - 24);
        }
        pitches.iter().for_each(|&p| synth.note_on(p, 90));
        let mut block = vec![0.0; (SECS * SR as f32) as usize];
        synth.render(&mut block);
        pitches.iter().for_each(|&p| synth.note_off(p));
        out.extend(block);
    }
    out
}

/// Share of 50 ms probes where the segment at that time has the rendered symbol.
fn accuracy(segs: &[Segment], prog: &[&str]) -> f32 {
    let probes = (prog.len() as f32 * SECS / 0.05) as usize;
    let hits = (0..probes)
        .filter(|&i| {
            let t = (i as f32 + 0.5) * 0.05;
            let want = prog[(t / SECS) as usize];
            let got = segs
                .iter()
                .find(|s| s.start <= t && t < s.end)
                .map_or("", |s| s.symbol.as_str());
            got == want
        })
        .count();
    hits as f32 / probes as f32
}

pub(crate) struct AccuracyMetrics {
    pub root: f32,
    pub quality: f32,
    pub missing: f32,
}

pub(crate) fn accuracy_metrics(
    segs: &[Segment],
    prog: &[&str],
    seconds_per_chord: f32,
) -> AccuracyMetrics {
    let total = prog.len() as f32 * seconds_per_chord;
    let mut root_seconds = 0.0;
    let mut quality_seconds = 0.0;
    let mut covered_seconds = 0.0;
    for (i, expected) in prog.iter().enumerate() {
        let start = i as f32 * seconds_per_chord;
        let end = start + seconds_per_chord;
        let (want_root, want_quality) = parse_test_chord(expected).expect("known reference chord");
        let mut cursor = start;
        for segment in segs {
            let lo = segment.start.max(start).max(cursor);
            let hi = segment.end.min(end);
            if hi <= lo {
                continue;
            }
            let duration = hi - lo;
            covered_seconds += duration;
            if let Some((root, quality)) = parse_test_chord(&segment.symbol) {
                if root == want_root {
                    root_seconds += duration;
                }
                if root == want_root && quality == want_quality {
                    quality_seconds += duration;
                }
            }
            cursor = hi;
        }
    }
    AccuracyMetrics {
        root: root_seconds / total,
        quality: quality_seconds / total,
        missing: (total - covered_seconds).max(0.0),
    }
}

fn parse_test_chord(symbol: &str) -> Option<(u8, &'static str)> {
    const ROOTS: [(&str, u8); 14] = [
        ("C#", 1),
        ("Db", 1),
        ("Eb", 3),
        ("F#", 6),
        ("Gb", 6),
        ("Ab", 8),
        ("Bb", 10),
        ("C", 0),
        ("D", 2),
        ("E", 4),
        ("F", 5),
        ("G", 7),
        ("A", 9),
        ("B", 11),
    ];
    let (root, suffix) = ROOTS
        .iter()
        .find_map(|(name, value)| symbol.strip_prefix(name).map(|s| (*value, s)))?;
    let quality = match suffix {
        "" => "maj",
        "m" => "min",
        "7" => "dom7",
        "maj7" => "maj7",
        "m7" => "min7",
        "dim" | "dim7" => "dim",
        "m7b5" => "hdim",
        "aug" => "aug",
        "sus2" | "sus4" => "sus",
        _ => "other",
    };
    Some((root, quality))
}

#[test]
fn accuracy_metrics_weight_roots_qualities_and_missing_spans() {
    let segs = [seg(0.0, 1.0, "C")];
    let metrics = accuracy_metrics(&segs, &["C", "G7"], 1.0);
    assert_eq!(metrics.root, 0.5);
    assert_eq!(metrics.quality, 0.5);
    assert_eq!(metrics.missing, 1.0);
    assert_eq!(parse_test_chord("Cm7b5"), Some((0, "hdim")));
    assert_eq!(parse_test_chord("F#sus4"), Some((6, "sus")));
}

#[test]
fn recovers_rendered_progressions() {
    let cases: [(&[&str], bool); 4] = [
        (&["C", "Am", "F", "G7"], false),
        (&["C", "Am", "F", "G7"], true),
        (&["Dm7", "G7", "Cmaj7", "Cmaj7"], false),
        (&["Dm7", "G7", "Cmaj7", "Cmaj7"], true),
    ];
    for (prog, bass) in cases {
        let segs = analyze(&render(prog, bass), SR);
        let acc = accuracy(&segs, prog);
        eprintln!("{prog:?} bass={bass} accuracy={acc:.3}");
        assert!(
            acc >= 0.9,
            "{prog:?} bass={bass}: accuracy {acc:.3}\n{segs:?}"
        );
    }
}

#[test]
fn chart_from_rendered_audio() {
    let segs = analyze(&render(&["C", "Am", "F", "G7"], true), SR);
    assert_eq!(to_chart(&segs, 120.0, 0.0), "C | Am | F | G7");
}

fn seg(start: f32, end: f32, symbol: &str) -> Segment {
    Segment {
        start,
        end,
        symbol: symbol.into(),
    }
}

#[test]
fn chart_splits_bars_into_halves() {
    // 100 bpm: a 4/4 bar is 2.4 s and a half bar is 1.2 s.
    let segs = [
        seg(0.0, 2.4, "Dm7"),
        seg(2.4, 4.8, "G7"),
        seg(4.8, 6.0, "Cmaj7"),
        seg(6.0, 7.2, "A7"),
        seg(7.2, 9.6, "Cmaj7"),
    ];
    assert_eq!(to_chart(&segs, 100.0, 0.0), "Dm7 | G7 | Cmaj7 A7 | Cmaj7");
}

#[test]
fn chart_uses_majority_and_fills_n_with_previous_chord() {
    let segs = [
        seg(0.0, 0.5, "C"),
        seg(0.5, 1.2, "Am"),
        seg(1.2, 2.4, "N"),
        seg(2.4, 4.8, "F"),
    ];
    assert_eq!(to_chart(&segs, 100.0, 0.0), "Am | F");
}

#[test]
fn chart_respects_offset() {
    let segs = [seg(0.0, 1.0, "C"), seg(1.0, 2.4, "G")];
    assert_eq!(to_chart(&segs, 100.0, 0.0), "C G");
    assert_eq!(to_chart(&segs, 100.0, 0.5), "G");
}

#[test]
fn viterbi_ignores_one_frame_glitch() {
    // State 0 for frames 0..10, state 1 for 10..20, with a strong one-frame glitch at frame 5.
    let emit: Vec<Vec<f32>> = (0..20)
        .map(|t| {
            let truth = usize::from(t >= 10);
            let mut e = vec![0.0, 0.0];
            e[truth] = 1.0;
            if t == 5 {
                e = vec![0.0, 1.5];
            }
            e
        })
        .collect();
    let path = hmm::viterbi(&emit, 3.0);
    assert_eq!(path[..10], [0; 10]);
    assert_eq!(path[10..], [1; 10]);
}

#[test]
fn viterbi_switches_when_gain_beats_switch_cost() {
    // Switching at frame 5 gains 5 and costs 3, so it wins. Switching at frame 2 would gain 2 and lose.
    let emit: Vec<Vec<f32>> = (0..10)
        .map(|t| {
            if t < 5 {
                vec![0.0, 1.0]
            } else {
                vec![1.0, 0.0]
            }
        })
        .collect();
    assert_eq!(hmm::viterbi(&emit, 3.0), [1, 1, 1, 1, 1, 0, 0, 0, 0, 0]);
    let late: Vec<Vec<f32>> = (0..10)
        .map(|t| {
            if t < 2 {
                vec![0.0, 1.0]
            } else {
                vec![1.0, 0.0]
            }
        })
        .collect();
    assert_eq!(hmm::viterbi(&late, 3.0), [0; 10]);
}

fn wav_bytes(samples: &[i16], rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut b = Vec::new();
    b.extend(b"RIFF");
    b.extend((36 + data_len).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes()); // PCM
    b.extend(1u16.to_le_bytes()); // mono
    b.extend(rate.to_le_bytes());
    b.extend((rate * 2).to_le_bytes());
    b.extend(2u16.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend(data_len.to_le_bytes());
    for s in samples {
        b.extend(s.to_le_bytes());
    }
    b
}

#[test]
fn decodes_wav() {
    let pcm: Vec<i16> = (0..100)
        .map(|i| if i % 2 == 0 { 16384 } else { -16384 })
        .collect();
    let (x, rate) = decode(&wav_bytes(&pcm, 22_050), Some("wav")).unwrap();
    assert_eq!(rate, 22_050);
    assert_eq!(x.len(), 100);
    assert!((x[0] - 0.5).abs() < 1e-3);
    assert!((x[1] + 0.5).abs() < 1e-3);
}

#[test]
fn finds_click_track_tempo_and_downbeat() {
    // 120 bpm clicks from 0.25 s, accented on every bar.
    let sr = 22_050;
    let mut x = vec![0.0f32; 10 * sr];
    for k in 0..19 {
        let t0 = 0.25 + k as f32 * 0.5;
        let amp = if k % 4 == 0 { 1.0 } else { 0.5 };
        let i0 = (t0 * sr as f32) as usize;
        for n in 0..2205 {
            let t = n as f32 / sr as f32;
            x[i0 + n] += amp * (TAU * 1000.0 * t).sin() * (-t / 0.005).exp();
        }
    }
    let (bpm, downbeat) = estimate_beats(&x, sr as u32);
    assert!((bpm - 120.0).abs() < 2.0, "bpm {bpm}");
    assert!((downbeat - 0.25).abs() < 0.05, "downbeat {downbeat}");
}
