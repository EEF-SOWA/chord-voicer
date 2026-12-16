//! Chord transcription from audio: decode, chroma, chord HMM and chart text.
//! Pure Rust with no threads or files in the library, so it also builds for wasm32.
mod audio;
mod beat;
#[cfg(feature = "btc")]
mod btc;
#[cfg(feature = "btc")]
mod btc_pickle;
mod chroma;
mod hmm;
#[cfg(test)]
mod tests;

pub use audio::{decode, resample};
pub use beat::estimate_beats;
#[cfg(feature = "btc")]
pub use btc::{analyze_btc, btc_features, convert_btc_checkpoint};

/// One chord, or "N" for no chord, between two times in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub start: f32,
    pub end: f32,
    pub symbol: String,
}

/// Chord segments for mono samples at sr. Segments tile the whole input.
pub fn analyze(samples: &[f32], sr: u32) -> Vec<Segment> {
    let x = audio::resample(samples, sr, audio::RATE);
    if x.is_empty() {
        return Vec::new();
    }
    let frames = chroma::features(&x);
    let path = hmm::viterbi(&hmm::emissions(&frames), hmm::SWITCH);
    let rate = audio::RATE as f32;
    // Frame i covers the time from the midpoint before it to the midpoint after it.
    let edge = |i: usize| ((i * chroma::HOP) as f32 - chroma::HOP as f32 / 2.0).max(0.0) / rate;
    let dur = x.len() as f32 / rate;
    let mut segs = Vec::new();
    let mut i = 0;
    while i < path.len() {
        let mut j = i + 1;
        while j < path.len() && path[j] == path[i] {
            j += 1;
        }
        let end = if j == path.len() { dur } else { edge(j) };
        segs.push(Segment {
            start: edge(i),
            end,
            symbol: hmm::symbol(path[i]),
        });
        i = j;
    }
    segs
}

/// Chord chart in 4/4 bars with a half-bar grid, starting at offset seconds.
/// Each half bar takes the chord with the most time in it. N takes the previous chord.
pub fn to_chart(segs: &[Segment], bpm: f32, offset: f32) -> String {
    if bpm.is_nan() || bpm <= 0.0 {
        return String::new();
    }
    let half = 120.0 / bpm; // two beats
    let end = segs.iter().map(|s| s.end).fold(offset, f32::max);
    let n_halves = ((end - offset) / half).ceil() as usize;
    let mut halves: Vec<String> = Vec::with_capacity(n_halves);
    for h in 0..n_halves {
        let t0 = offset + h as f32 * half;
        let t1 = t0 + half;
        let mut votes: Vec<(&str, f32)> = Vec::new();
        for s in segs {
            let overlap = s.end.min(t1) - s.start.max(t0);
            if overlap <= 0.0 {
                continue;
            }
            match votes.iter_mut().find(|v| v.0 == s.symbol) {
                Some(v) => v.1 += overlap,
                None => votes.push((s.symbol.as_str(), overlap)),
            }
        }
        let winner = votes.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|v| v.0);
        let chord = match winner {
            Some(w) if w != "N" => w.to_string(),
            _ => halves.last().cloned().unwrap_or_else(|| "N".into()),
        };
        halves.push(chord);
    }
    halves
        .chunks(2)
        .map(|bar| match bar {
            [a, b] if a != b => format!("{a} {b}"),
            [a, _] | [a] => a.clone(),
            _ => unreachable!(),
        })
        .collect::<Vec<_>>()
        .join(" | ")
}
