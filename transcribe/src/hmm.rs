//! Chord states, per-frame scores and Viterbi tracking.
use crate::chroma::Frame;

pub const NAMES: [&str; 12] = [
    "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
];
/// Suffix and chord tones as semitones above the root.
pub const QUALITIES: [(&str, &[u8]); 10] = [
    ("", &[0, 4, 7]),
    ("m", &[0, 3, 7]),
    ("7", &[0, 4, 7, 10]),
    ("maj7", &[0, 4, 7, 11]),
    ("m7", &[0, 3, 7, 10]),
    ("m7b5", &[0, 3, 6, 10]),
    ("dim", &[0, 3, 6]),
    ("dim7", &[0, 3, 6, 9]),
    ("sus4", &[0, 5, 7]),
    ("aug", &[0, 4, 8]),
];
/// State index of "N" (no chord). Chord states are root * 10 + quality.
pub const N_CHORD: usize = 120;
const N_STATES: usize = 121;
const BASS_WEIGHT: f32 = 0.5;
/// Frames quieter than this share of the loudest frame count as silence.
const SILENCE: f32 = 1e-4;
/// Cost of changing chord, in score units.
pub const SWITCH: f32 = 3.0;

pub fn symbol(state: usize) -> String {
    if state == N_CHORD {
        return "N".into();
    }
    format!("{}{}", NAMES[state / 10], QUALITIES[state % 10].0)
}

/// Score of every state for every frame. Silence scores N; loud frames score chords.
pub fn emissions(frames: &[Frame]) -> Vec<Vec<f32>> {
    let peak = frames.iter().map(|f| f.loud).fold(0.0, f32::max);
    frames
        .iter()
        .map(|f| {
            let mut e = vec![0.0; N_STATES];
            if f.loud > SILENCE * peak {
                e[N_CHORD] = -1.0;
                for root in 0..12 {
                    for (q, (_, tones)) in QUALITIES.iter().enumerate() {
                        let dot: f32 = tones
                            .iter()
                            .map(|&t| f.treble[(root + t as usize) % 12])
                            .sum();
                        e[root * 10 + q] =
                            dot / (tones.len() as f32).sqrt() + BASS_WEIGHT * f.bass[root];
                    }
                }
            } else {
                e[N_CHORD] = 1.0;
            }
            e
        })
        .collect()
}

/// Best state path. Keeping a state is free; each change of state costs switch.
pub fn viterbi(emit: &[Vec<f32>], switch: f32) -> Vec<usize> {
    let Some(first) = emit.first() else {
        return Vec::new();
    };
    let n = first.len();
    let mut score = first.clone();
    // back[t - 1][s]: the state at frame t - 1 that leads to state s at frame t.
    let mut back: Vec<Vec<u8>> = Vec::with_capacity(emit.len());
    for e in &emit[1..] {
        let best = argmax(&score);
        let jump = score[best] - switch;
        let mut from = vec![0u8; n];
        let mut next = vec![0.0; n];
        for s in 0..n {
            let (p, v) = if score[s] >= jump {
                (s, score[s])
            } else {
                (best, jump)
            };
            from[s] = p as u8;
            next[s] = v + e[s];
        }
        back.push(from);
        score = next;
    }
    let mut path = vec![0; emit.len()];
    let mut s = argmax(&score);
    for t in (0..emit.len()).rev() {
        path[t] = s;
        if t > 0 {
            s = back[t - 1][s] as usize;
        }
    }
    path
}

fn argmax(v: &[f32]) -> usize {
    v.iter()
        .enumerate()
        .fold(
            (0, f32::MIN),
            |best, (i, &x)| if x > best.1 { (i, x) } else { best },
        )
        .0
}
