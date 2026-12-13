//! Decoding with symphonia and resampling to the analysis rate.
use std::f64::consts::PI;
use std::io::Cursor;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

/// Analysis sample rate in Hz.
pub const RATE: u32 = 22_050;

/// Decodes the first audio track to mono. ext is a format hint such as "mp3".
pub fn decode(bytes: &[u8], ext: Option<&str>) -> Result<(Vec<f32>, u32), String> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes.to_vec())), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = ext {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| format!("unsupported audio: {e}"))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or("no audio track")?;
    let id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or("no audio codec")?;
    let mut dec = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| format!("unsupported codec: {e}"))?;
    let mut mono = Vec::new();
    let mut inter: Vec<f32> = Vec::new();
    let mut rate = 0u32;
    while let Some(packet) = format.next_packet().map_err(|e| e.to_string())? {
        if packet.track_id != id {
            continue;
        }
        let buf = match dec.decode(&packet) {
            Ok(buf) => buf,
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(e.to_string()),
        };
        let ch = buf.spec().channels().count().max(1);
        rate = buf.spec().rate();
        buf.copy_to_vec_interleaved(&mut inter);
        mono.extend(inter.chunks(ch).map(|f| f.iter().sum::<f32>() / ch as f32));
    }
    if mono.is_empty() {
        return Err("no decodable audio".into());
    }
    Ok((mono, rate))
}

/// Windowed-sinc resampling. The cutoff follows the lower rate, so downsampling does not alias.
pub fn resample(x: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to {
        return x.to_vec();
    }
    const PHASES: usize = 256;
    let ratio = to as f64 / from as f64;
    let scale = ratio.min(1.0);
    let fc = 0.45 * scale; // cutoff in cycles per input sample
    let half = (16.0 / scale).ceil() as isize; // taps on each side, in input samples
    let taps = 2 * half as usize;
    // kernel[q] holds the weights for a fractional position of q / PHASES past an input sample.
    let kernel: Vec<Vec<f64>> = (0..PHASES)
        .map(|q| {
            let frac = q as f64 / PHASES as f64;
            (0..taps)
                .map(|t| {
                    let d = (t as isize - half + 1) as f64 - frac;
                    if d.abs() >= half as f64 {
                        return 0.0;
                    }
                    let win = 0.5 + 0.5 * (PI * d / half as f64).cos();
                    2.0 * fc * sinc(2.0 * fc * d) * win
                })
                .collect()
        })
        .collect();
    let n_out = (x.len() as f64 * ratio).ceil() as usize;
    (0..n_out)
        .map(|j| {
            let c = j as f64 / ratio;
            let mut i0 = c.floor() as isize;
            let mut q = ((c - i0 as f64) * PHASES as f64).round() as usize;
            if q == PHASES {
                q = 0;
                i0 += 1;
            }
            let (mut acc, mut wsum) = (0.0f64, 0.0f64);
            for (t, &w) in kernel[q].iter().enumerate() {
                let k = i0 - half + 1 + t as isize;
                if k >= 0 && (k as usize) < x.len() {
                    acc += x[k as usize] as f64 * w;
                    wsum += w;
                }
            }
            if wsum != 0.0 {
                (acc / wsum) as f32
            } else {
                0.0
            }
        })
        .collect()
}

fn sinc(v: f64) -> f64 {
    if v == 0.0 {
        1.0
    } else {
        (PI * v).sin() / (PI * v)
    }
}
