//! Log-frequency chroma from an STFT, kept separate for treble and bass.
use crate::audio::RATE;
use rustfft::{FftPlanner, num_complex::Complex};
use std::f32::consts::TAU;
use std::ops::RangeInclusive;

/// Analysis window and hop in samples at RATE.
pub const WIN: usize = 4096;
pub const HOP: usize = 2048;
/// Log compression strength: a 0.01 amplitude maps to about ln 2.
const GAMMA: f32 = 100.0;
/// MIDI range of the log spectrum, and the pitches that feed each chroma.
const LO: u8 = 28;
const HI: u8 = 90;
const TREBLE: RangeInclusive<u8> = 48..=84;
const BASS: RangeInclusive<u8> = 28..=50;

/// Chroma of one frame. Treble is L2 normalized, bass sums to 1.
pub struct Frame {
    pub treble: [f32; 12],
    pub bass: [f32; 12],
    /// Frame energy, used to detect silence.
    pub loud: f32,
}

/// Calls each(frame index, magnitudes) for every Hann-windowed frame centred on index * hop.
/// Magnitudes are scaled so a unit sine peaks near 1.0.
pub fn stft(x: &[f32], win: usize, hop: usize, mut each: impl FnMut(usize, &[f32])) {
    let fft = FftPlanner::<f32>::new().plan_fft_forward(win);
    let hann: Vec<f32> = (0..win)
        .map(|n| 0.5 - 0.5 * (TAU * n as f32 / win as f32).cos())
        .collect();
    let scale = 4.0 / win as f32;
    let mut buf = vec![Complex::new(0.0, 0.0); win];
    let mut mags = vec![0.0; win / 2 + 1];
    for i in 0..x.len() / hop + 1 {
        let start = (i * hop) as isize - (win / 2) as isize;
        for (n, (b, w)) in buf.iter_mut().zip(&hann).enumerate() {
            let idx = start + n as isize;
            let s = if idx >= 0 {
                x.get(idx as usize).copied().unwrap_or(0.0)
            } else {
                0.0
            };
            *b = Complex::new(s * w, 0.0);
        }
        fft.process(&mut buf);
        for (m, c) in mags.iter_mut().zip(&buf) {
            *m = c.norm() * scale;
        }
        each(i, &mags);
    }
}

pub fn features(x: &[f32]) -> Vec<Frame> {
    let grid = grid(tuning(x));
    let n = grid.len();
    let mut semi = vec![0.0f32; n];
    let mut sorted = vec![0.0f32; n];
    let mut frames = Vec::new();
    stft(x, WIN, HOP, |_, mags| {
        for (s, &(i, t, _)) in semi.iter_mut().zip(&grid) {
            let a = mags[i] * (1.0 - t) + mags[i + 1] * t;
            *s = (1.0 + GAMMA * a).ln();
        }
        // The median is the noise floor. A local mean would pull chord tones down when they sit close together.
        sorted.copy_from_slice(&semi);
        sorted.sort_by(f32::total_cmp);
        let floor = sorted[n / 2];
        let mut f = Frame {
            treble: [0.0; 12],
            bass: [0.0; 12],
            loud: mags.iter().map(|m| m * m).sum(),
        };
        for (j, &(_, _, p)) in grid.iter().enumerate() {
            let w = (semi[j] - floor).max(0.0);
            if TREBLE.contains(&p) {
                f.treble[p as usize % 12] += w;
            }
            if BASS.contains(&p) {
                f.bass[p as usize % 12] += w;
            }
        }
        frames.push(f);
    });
    for f in &mut frames {
        let norm = f.treble.iter().map(|v| v * v).sum::<f32>().sqrt();
        if norm > 0.0 {
            f.treble.iter_mut().for_each(|v| *v /= norm);
        }
        let sum: f32 = f.bass.iter().sum();
        if sum > 0.0 {
            f.bass.iter_mut().for_each(|v| *v /= sum);
        }
    }
    frames
}

/// Global tuning offset in semitones: where the partials sit against equal temperament.
fn tuning(x: &[f32]) -> f32 {
    let mut hist = [0.0f32; 12];
    stft(x, WIN, HOP, |_, mags| {
        for (k, &m) in mags.iter().enumerate().skip(1) {
            let f = k as f32 * RATE as f32 / WIN as f32;
            if (110.0..2000.0).contains(&f) {
                let s = 12.0 * (f / 440.0).log2();
                let bin = ((s - s.round()) * 12.0).round() as i32;
                hist[bin.rem_euclid(12) as usize] += m;
            }
        }
    });
    let best = hist
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map_or(0, |(i, _)| i);
    let steps = if best > 6 {
        best as f32 - 12.0
    } else {
        best as f32
    };
    steps / 12.0
}

/// (bin below, fraction toward the next bin, MIDI pitch) for each pitch in LO..=HI.
fn grid(tuning: f32) -> Vec<(usize, f32, u8)> {
    (LO..=HI)
        .map(|p| {
            let f = 440.0 * ((p as f32 - 69.0 + tuning) / 12.0).exp2();
            let k = f * WIN as f32 / RATE as f32;
            let i = k.floor() as usize;
            (i, k - i as f32, p)
        })
        .collect()
}
