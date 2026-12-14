//! CPU-only BTC-ISMIR19 inference and a direct, librosa-shaped CQT front end.
use crate::{Segment, audio};
use candle_core::{Device, Tensor};
use candle_nn::ops::softmax_last_dim;
use std::collections::HashMap;

const RATE: u32 = 22_050;
const HOP: usize = 2_048;
const FRAME: usize = 108;
const FEATURE: usize = 144;
const HIDDEN: usize = 128;
const HEADS: usize = 4;
const LAYERS: usize = 8;
const CHUNK_SAMPLES: usize = 220_500;
const MIN_N_FFT: usize = 4_096;

/// Transcribes samples with BTC's 170-class checkpoint stored as safetensors.
pub fn analyze_btc(samples: &[f32], sr: u32, weights: &[u8]) -> Result<Vec<Segment>, String> {
    if samples.is_empty() {
        return Ok(Vec::new());
    }
    if sr == 0 {
        return Err("sample rate must be non-zero".into());
    }
    let x = audio::resample(samples, sr, RATE);
    if x.is_empty() {
        return Ok(Vec::new());
    }
    let device = Device::Cpu;
    let tensors = candle_core::safetensors::load_buffer(weights, &device)
        .map_err(|e| format!("invalid BTC safetensors: {e}"))?;
    let mean = tensor_vector(&tensors, "mean")?;
    let std = tensor_vector(&tensors, "std")?;
    if ![1, FEATURE].contains(&mean.len()) || ![1, FEATURE].contains(&std.len()) {
        return Err(format!("BTC mean/std must each have 1 or {FEATURE} values"));
    }
    if std.iter().any(|v| *v == 0.0) {
        return Err("BTC checkpoint std contains zero".into());
    }

    let mut features = features_at_rate(&x);
    for frame in &mut features {
        for i in 0..FEATURE {
            frame[i] = (frame[i] - mean[if mean.len() == 1 { 0 } else { i }])
                / std[if std.len() == 1 { 0 } else { i }];
        }
    }
    let ids = run_chunks(&features, |batch| model(batch, &tensors))?;
    let time_unit = 10.0 / FRAME as f32;
    let symbols: Vec<String> = ids.into_iter().map(chord_symbol).collect();
    let mut segments: Vec<Segment> = Vec::new();
    for (i, symbol) in symbols.iter().enumerate() {
        if let Some(last) = segments.last_mut() {
            if last.symbol == *symbol {
                last.end = (i + 1) as f32 * time_unit;
                continue;
            }
        }
        segments.push(Segment {
            start: i as f32 * time_unit,
            end: (i + 1) as f32 * time_unit,
            symbol: symbol.clone(),
        });
    }
    Ok(segments)
}

/// BTC's input before normalization: log |CQT| frames of samples at sr, 10 s chunks computed apart as BTC does.
pub fn btc_features(samples: &[f32], sr: u32) -> Vec<[f32; FEATURE]> {
    features_at_rate(&audio::resample(samples, sr, RATE))
}

fn features_at_rate(x: &[f32]) -> Vec<[f32; FEATURE]> {
    x.chunks(CHUNK_SAMPLES).flat_map(cqt).collect()
}

/// Writes BTC's legacy PyTorch checkpoint (btc_model_large_voca.pt) to out as the safetensors file analyze_btc reads.
pub fn convert_btc_checkpoint(pt: &[u8], out: &std::path::Path) -> Result<usize, String> {
    let mut tensors = HashMap::new();
    for (name, t) in crate::btc_pickle::load_legacy(pt)? {
        let tensor = Tensor::from_vec(t.values, t.shape, &Device::Cpu).map_err(|e| e.to_string())?;
        tensors.insert(name, tensor);
    }
    if !tensors.contains_key("mean") || !tensors.contains_key("std") {
        return Err("checkpoint must contain mean and std tensors".into());
    }
    candle_core::safetensors::save(&tensors, out).map_err(|e| e.to_string())?;
    Ok(tensors.len())
}

fn tensor_vector(tensors: &HashMap<String, Tensor>, name: &str) -> Result<Vec<f32>, String> {
    tensors
        .get(name)
        .ok_or_else(|| format!("BTC checkpoint is missing {name}"))?
        .flatten_all()
        .and_then(|t| t.to_vec1::<f32>())
        .map_err(|e| format!("cannot read BTC {name}: {e}"))
}

fn cqt(samples: &[f32]) -> Vec<[f32; FEATURE]> {
    let filters = cqt_filters();
    let mut frames = Vec::with_capacity(samples.len() / HOP + 1);
    for frame_idx in 0..=samples.len() / HOP {
        let center = (frame_idx * HOP) as isize;
        let mut row = [0.0f32; FEATURE];
        for (bin, filter) in filters.iter().enumerate() {
            let mut re = 0.0f32;
            let mut im = 0.0f32;
            for &(offset, re_k, im_k) in &filter.kernel {
                let sample_i = center + offset;
                if sample_i < 0 {
                    continue;
                }
                let Some(&sample) = samples.get(sample_i as usize) else {
                    continue;
                };
                re += sample * re_k;
                im += sample * im_k;
            }
            // Librosa scales full CQT by sqrt(length), pseudo-CQT by sqrt(n_fft); BTC then takes log(abs + 1e-6).
            row[bin] = ((re * re + im * im).sqrt() * filter.scale + 1e-6).ln();
        }
        frames.push(row);
    }
    frames
}

struct CqtFilter {
    kernel: Vec<(isize, f32, f32)>,
    scale: f32,
}

fn cqt_filters() -> Vec<CqtFilter> {
    let fmin = 32.703_195_662_574_83;
    let ratio = 2.0f64.powf(1.0 / 24.0);
    // librosa >= 0.9 (what groove-agent-x runs): Q = filter_scale / alpha, alpha = (r^2 - 1) / (r^2 + 1), r = 2^(1/bpo).
    let q = (ratio * ratio + 1.0) / (ratio * ratio - 1.0);
    let freqs: Vec<f64> = (0..FEATURE)
        .map(|bin| fmin * 2.0f64.powf(bin as f64 / 24.0))
        .collect();
    let lengths: Vec<f64> = freqs.iter().map(|f| q * RATE as f64 / f).collect();
    // librosa.cqt (unlike hybrid_cqt) uses full filters for every bin.
    let pseudo = 0;
    let n_full = FEATURE - pseudo;
    (0..FEATURE)
        .map(|bin| {
            let freq = freqs[bin];
            let length = lengths[bin];
            let n_fft = if bin >= n_full {
                MIN_N_FFT
            } else {
                let octave = (n_full - 1 - bin) / 24;
                let low = n_full.saturating_sub((octave + 1) * 24);
                let high = n_full - octave * 24;
                let max_len = lengths[low..high].iter().copied().fold(0.0, f64::max);
                ((max_len.ceil() as usize).next_power_of_two()).max(MIN_N_FFT)
            };
            let lo = (-(length / 2.0)).floor() as isize;
            let hi = (length / 2.0).floor() as isize;
            let n = (hi - lo) as usize;
            let window_n = n;
            let window_sum: f64 = (0..window_n)
                .map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / window_n as f64).cos())
                .sum();
            let pad_left = (n_fft - n) / 2;
            let mut kernel = Vec::with_capacity(n);
            for j in 0..n {
                let window = if j >= window_n {
                    0.0
                } else {
                    0.5 - 0.5 * (std::f64::consts::TAU * j as f64 / window_n as f64).cos()
                };
                let phase = std::f64::consts::TAU * freq * (lo + j as isize) as f64 / RATE as f64;
                let norm = if window_sum > 0.0 {
                    window / window_sum
                } else {
                    0.0
                };
                let fft_i = pad_left + j;
                // librosa computes the CQT response with an stft using window="ones".
                let outer = 1.0;
                let offset = fft_i as isize - (n_fft / 2) as isize;
                kernel.push((
                    offset,
                    (norm * outer * phase.cos()) as f32,
                    (norm * outer * phase.sin()) as f32,
                ));
            }
            CqtFilter {
                kernel,
                scale: (if bin >= n_full {
                    length / (n_fft as f64).sqrt()
                } else {
                    length.sqrt()
                }) as f32,
            }
        })
        .collect()
}

fn run_chunks(
    features: &[[f32; FEATURE]],
    mut infer: impl FnMut(&[[f32; FEATURE]]) -> Result<Vec<usize>, String>,
) -> Result<Vec<usize>, String> {
    let pad = FRAME - features.len() % FRAME;
    let mut padded = features.to_vec();
    padded.resize(features.len() + pad, [0.0; FEATURE]);
    let mut ids = Vec::with_capacity(features.len());
    for (start, batch) in padded.chunks_exact(FRAME).enumerate() {
        let predictions = infer(batch)?;
        if predictions.len() != FRAME {
            return Err("BTC model returned a chunk with an invalid frame count".into());
        }
        let valid = features.len().saturating_sub(start * FRAME).min(FRAME);
        ids.extend_from_slice(&predictions[..valid]);
    }
    Ok(ids)
}

fn model(
    features: &[[f32; FEATURE]],
    weights: &HashMap<String, Tensor>,
) -> Result<Vec<usize>, String> {
    let device = Device::Cpu;
    let input: Vec<f32> = features.iter().flat_map(|f| f.iter().copied()).collect();
    let x = Tensor::from_vec(input, (1, FRAME, FEATURE), &device).map_err(|e| e.to_string())?;
    let mut y = linear(&x, weights, "self_attn_layers.embedding_proj", false)?;
    let timing = timing_signal(&device)?;
    y = y.broadcast_add(&timing).map_err(|e| e.to_string())?;

    for layer in 0..LAYERS {
        let base = format!("self_attn_layers.self_attn_layers.{layer}");
        let forward = attention_block(&y, weights, &format!("{base}.attn_block"), false)?;
        let backward = attention_block(&y, weights, &format!("{base}.backward_attn_block"), true)?;
        let joined = Tensor::cat(&[forward, backward], 2).map_err(|e| e.to_string())?;
        y = linear(&joined, weights, &format!("{base}.linear"), true)?;
    }
    y = layer_norm(&y, weights, "self_attn_layers.layer_norm")?;
    let logits = linear(&y, weights, "output_layer.output_projection", true)?;
    let rows = logits.to_vec3::<f32>().map_err(|e| e.to_string())?;
    Ok(rows[0]
        .iter()
        .map(|row| {
            row.iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map_or(169, |(i, _)| i)
        })
        .collect())
}

fn attention_block(
    x: &Tensor,
    weights: &HashMap<String, Tensor>,
    base: &str,
    reverse: bool,
) -> Result<Tensor, String> {
    let norm = layer_norm(x, weights, &format!("{base}.layer_norm_mha"))?;
    let attn_base = format!("{base}.multi_head_attention");
    let q = linear(&norm, weights, &format!("{attn_base}.query_linear"), false)?;
    let k = linear(&norm, weights, &format!("{attn_base}.key_linear"), false)?;
    let v = linear(&norm, weights, &format!("{attn_base}.value_linear"), false)?;
    let q = q
        .reshape((1, FRAME, HEADS, HIDDEN / HEADS))
        .and_then(|t| t.transpose(1, 2))
        .map_err(|e| e.to_string())?;
    let k = k
        .reshape((1, FRAME, HEADS, HIDDEN / HEADS))
        .and_then(|t| t.transpose(1, 2))
        .and_then(|t| t.transpose(2, 3))
        .map_err(|e| e.to_string())?;
    let v = v
        .reshape((1, FRAME, HEADS, HIDDEN / HEADS))
        .and_then(|t| t.transpose(1, 2))
        .map_err(|e| e.to_string())?;
    let scale = ((HIDDEN / HEADS) as f64).sqrt().recip();
    let logits = q
        .broadcast_matmul(&k)
        .and_then(|t| t.affine(scale, 0.0))
        .map_err(|e| e.to_string())?;
    let mask: Vec<f32> = (0..FRAME)
        .flat_map(|i| {
            (0..FRAME).map(move |j| {
                let blocked = if reverse { j < i } else { j > i };
                if blocked { f32::NEG_INFINITY } else { 0.0 }
            })
        })
        .collect();
    let mask =
        Tensor::from_vec(mask, (1, 1, FRAME, FRAME), &Device::Cpu).map_err(|e| e.to_string())?;
    let probs = softmax_last_dim(&logits.broadcast_add(&mask).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let context = probs
        .broadcast_matmul(&v)
        .and_then(|t| t.transpose(1, 2))
        .and_then(|t| t.contiguous())
        .and_then(|t| t.reshape((1, FRAME, HIDDEN)))
        .map_err(|e| e.to_string())?;
    let attn = linear(
        &context,
        weights,
        &format!("{attn_base}.output_linear"),
        false,
    )?;
    let x = x.broadcast_add(&attn).map_err(|e| e.to_string())?;
    let norm = layer_norm(&x, weights, &format!("{base}.layer_norm_ffn"))?;
    let conv_base = format!("{base}.positionwise_convolution.layers");
    let ff = conv_relu(&norm, weights, &format!("{conv_base}.0.conv"))?;
    let ff = conv_relu(&ff, weights, &format!("{conv_base}.1.conv"))?;
    x.broadcast_add(&ff).map_err(|e| e.to_string())
}

fn linear(
    x: &Tensor,
    weights: &HashMap<String, Tensor>,
    base: &str,
    bias: bool,
) -> Result<Tensor, String> {
    let weight = weights
        .get(&format!("{base}.weight"))
        .ok_or_else(|| format!("BTC checkpoint is missing {base}.weight"))?;
    let y = x
        .broadcast_matmul(&weight.t().map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if bias {
        let b = weights
            .get(&format!("{base}.bias"))
            .ok_or_else(|| format!("BTC checkpoint is missing {base}.bias"))?;
        y.broadcast_add(b).map_err(|e| e.to_string())
    } else {
        Ok(y)
    }
}

fn conv_relu(x: &Tensor, weights: &HashMap<String, Tensor>, base: &str) -> Result<Tensor, String> {
    let input = x.transpose(1, 2).map_err(|e| e.to_string())?;
    let kernel = weights
        .get(&format!("{base}.weight"))
        .ok_or_else(|| format!("BTC checkpoint is missing {base}.weight"))?;
    let bias = weights
        .get(&format!("{base}.bias"))
        .ok_or_else(|| format!("BTC checkpoint is missing {base}.bias"))?;
    let y = input
        .conv1d(kernel, 1, 1, 1, 1)
        .and_then(|t| t.broadcast_add(&bias.reshape((1, HIDDEN, 1))?))
        .and_then(|t| t.relu())
        .and_then(|t| t.transpose(1, 2))
        .map_err(|e| e.to_string())?;
    Ok(y)
}

fn layer_norm(x: &Tensor, weights: &HashMap<String, Tensor>, base: &str) -> Result<Tensor, String> {
    let mean = x.mean_keepdim(2).map_err(|e| e.to_string())?;
    let std = x
        .var_keepdim(2)
        .and_then(|v| v.sqrt())
        .and_then(|v| v.affine(1.0, 1e-6))
        .map_err(|e| e.to_string())?;
    let gamma = weights
        .get(&format!("{base}.gamma"))
        .ok_or_else(|| format!("BTC checkpoint is missing {base}.gamma"))?;
    let beta = weights
        .get(&format!("{base}.beta"))
        .ok_or_else(|| format!("BTC checkpoint is missing {base}.beta"))?;
    x.broadcast_sub(&mean)
        .and_then(|v| v.broadcast_div(&std))
        .and_then(|v| v.broadcast_mul(gamma))
        .and_then(|v| v.broadcast_add(beta))
        .map_err(|e| e.to_string())
}

fn timing_signal(device: &Device) -> Result<Tensor, String> {
    let timescales = HIDDEN / 2;
    let log_increment = (1.0e4f64).ln() / (timescales - 1) as f64;
    let mut values = vec![0.0f32; FRAME * HIDDEN];
    for position in 0..FRAME {
        for i in 0..timescales {
            let scale = (-log_increment * i as f64).exp();
            values[position * HIDDEN + i] = (position as f64 * scale).sin() as f32;
            values[position * HIDDEN + timescales + i] = (position as f64 * scale).cos() as f32;
        }
    }
    Tensor::from_vec(values, (1, FRAME, HIDDEN), device).map_err(|e| e.to_string())
}

fn chord_symbol(class: usize) -> String {
    if class >= 168 {
        return "N".into();
    }
    const ROOTS: [&str; 12] = [
        "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
    ];
    const SUFFIXES: [&str; 14] = [
        "m", "", "dim", "aug", "m6", "6", "m7", "mMaj7", "maj7", "7", "dim7", "m7b5", "sus2",
        "sus4",
    ];
    format!("{}{}", ROOTS[class / 14], SUFFIXES[class % 14])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    #[test]
    fn cqt_440hz_peak_is_a4_bin() {
        let sr = RATE as f32;
        let x: Vec<f32> = (0..RATE as usize * 2)
            .map(|i| (TAU * 440.0 * i as f32 / sr).sin())
            .collect();
        let frame = cqt(&x)[10];
        let peak = frame
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0;
        assert_eq!(peak, 90, "A4 bin in C1 + 144 bins at 24 bins/octave");
    }

    #[test]
    fn frame_padding_is_removed_around_108_boundaries() {
        for n in [107, 108, 109, 215, 216, 217] {
            let features = vec![[1.0; FEATURE]; n];
            let mut seen = Vec::new();
            let output = run_chunks(&features, |chunk| {
                assert_eq!(chunk.len(), FRAME);
                seen.push(chunk.to_vec());
                Ok(vec![0; FRAME])
            })
            .unwrap();
            assert_eq!(output.len(), n, "input frames={n}");
            assert_eq!(
                seen.iter().map(Vec::len).sum::<usize>(),
                ((n / FRAME) + 1) * FRAME
            );
            assert_eq!(
                seen.last()
                    .unwrap()
                    .iter()
                    .filter(|f| **f == [0.0; FEATURE])
                    .count(),
                FRAME - n % FRAME
            );
        }
    }

    #[test]
    fn btc_and_dsp_smoke_on_same_synth_audio() {
        use crate::tests::{accuracy_metrics, render};
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("target/btc/btc_large_voca.safetensors");
        let Ok(weights) = std::fs::read(&path) else {
            eprintln!(
                "BTC smoke skipped: {} is absent; run btc_convert first",
                path.display()
            );
            return;
        };
        let progression = ["C", "Am", "F", "G7"];
        let samples = render(&progression, false);
        let dsp = crate::analyze(&samples, 44_100);
        let btc = analyze_btc(&samples, 44_100, &weights).unwrap();
        let dsp_metrics = accuracy_metrics(&dsp, &progression, 2.0);
        let btc_metrics = accuracy_metrics(&btc, &progression, 2.0);
        eprintln!(
            "duration-weighted synth smoke, bass=false, 2 s/chord; mapping: major→maj, m→min, 7→dom7, maj7→maj7, m7→min7, dim/dim7→dim, m7b5→hdim, aug→aug, sus2/sus4→sus; other qualities miss"
        );
        eprintln!(
            "DSP root={:.3} root+quality={:.3} missing={:.3}s; segments={dsp:?}",
            dsp_metrics.root, dsp_metrics.quality, dsp_metrics.missing
        );
        eprintln!(
            "BTC root={:.3} root+quality={:.3} missing={:.3}s; segments={btc:?}",
            btc_metrics.root, btc_metrics.quality, btc_metrics.missing
        );
        assert!(!btc.is_empty());
        assert_eq!(btc.first().unwrap().start, 0.0);
        assert!(btc.last().unwrap().end >= progression.len() as f32 * 2.0);
    }

    #[test]
    fn maps_upstream_vocabulary_indices() {
        assert_eq!(chord_symbol(0), "Cm");
        assert_eq!(chord_symbol(1), "C");
        assert_eq!(chord_symbol(14 + 1), "Db");
        assert_eq!(chord_symbol(6 * 14 + 1), "Gb");
        assert_eq!(chord_symbol(10 * 14 + 1), "Bb");
        assert_eq!(chord_symbol(3 * 14 + 9), "Eb7");
        assert_eq!(chord_symbol(168), "N");
        assert_eq!(chord_symbol(169), "N");
    }
}
