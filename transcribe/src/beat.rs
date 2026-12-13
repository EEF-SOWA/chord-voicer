//! Tempo and first downbeat from an onset envelope. Best effort, no beat tracking.
use crate::{audio, chroma};

const WIN: usize = 1024;
const HOP: usize = 128;
/// Onset envelope frames per second.
const FPS: f32 = audio::RATE as f32 / HOP as f32;
const GAMMA: f32 = 100.0;

pub fn estimate_beats(samples: &[f32], sr: u32) -> (f32, f32) {
    let x = audio::resample(samples, sr, audio::RATE);
    let env = onset_envelope(&x);
    // 60..200 bpm is a beat period of 0.3..1.0 s.
    let (lo, hi) = ((FPS * 0.3) as usize, FPS as usize);
    if env.len() <= hi {
        return (120.0, 0.0);
    }
    let mut best = (f32::MIN, 120.0);
    for lag in lo..=hi {
        let r =
            env.iter().zip(&env[lag..]).map(|(a, b)| a * b).sum::<f32>() / (env.len() - lag) as f32;
        let bpm = 60.0 * FPS / lag as f32;
        // Mild preference for 120 bpm, which picks the beat over its double or half.
        let prior = (-0.5 * (bpm / 120.0).log2().powi(2)).exp();
        if r * prior > best.0 {
            best = (r * prior, bpm);
        }
    }
    let bpm = best.1;
    let period = 60.0 * FPS / bpm;
    // Sum of onsets on a grid that starts at first frame and steps by step frames.
    let grid_sum = |first: f32, step: f32| -> f32 {
        (0..)
            .map(|m| (first + m as f32 * step).round() as usize)
            .take_while(|&i| i < env.len())
            .map(|i| env[i])
            .sum()
    };
    let beat = (0..period.ceil() as usize)
        .max_by(|&a, &b| grid_sum(a as f32, period).total_cmp(&grid_sum(b as f32, period)))
        .unwrap_or(0) as f32;
    let bar = (0..4)
        .max_by(|&a, &b| {
            grid_sum(beat + a as f32 * period, 4.0 * period)
                .total_cmp(&grid_sum(beat + b as f32 * period, 4.0 * period))
        })
        .unwrap_or(0) as f32;
    (bpm, (beat + bar * period) * HOP as f32 / audio::RATE as f32)
}

/// Spectral flux of log magnitudes, mean removed.
fn onset_envelope(x: &[f32]) -> Vec<f32> {
    let mut prev = vec![0.0f32; WIN / 2 + 1];
    let mut env = Vec::new();
    chroma::stft(x, WIN, HOP, |_, mags| {
        let mut flux = 0.0;
        for (p, &m) in prev.iter_mut().zip(mags) {
            let l = (1.0 + GAMMA * m).ln();
            flux += (l - *p).max(0.0);
            *p = l;
        }
        env.push(flux);
    });
    let mean = env.iter().sum::<f32>() / env.len().max(1) as f32;
    env.iter_mut().for_each(|v| *v -= mean);
    env
}
