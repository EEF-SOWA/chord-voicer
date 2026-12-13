//! cargo run -p chord_voicer_app --example sf2_probe -- a.sf2 [b.sf2 ...]: presets, load time and peak level of a C major chord.
use std::sync::Arc;

use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};

fn main() {
    for path in std::env::args().skip(1) {
        let t = std::time::Instant::now();
        let bytes = std::fs::read(&path).expect("read sf2");
        let font = match SoundFont::new(&mut &bytes[..]) {
            Ok(f) => Arc::new(f),
            Err(e) => {
                println!("FAIL {path}: {e:?}");
                continue;
            }
        };
        let names: Vec<String> = font
            .get_presets()
            .iter()
            .map(|p| {
                format!(
                    "{}:{} {}",
                    p.get_bank_number(),
                    p.get_patch_number(),
                    p.get_name()
                )
            })
            .collect();
        let mut synth = Synthesizer::new(&font, &SynthesizerSettings::new(48_000)).expect("synth");
        for k in [48, 60, 64, 67] {
            synth.note_on(0, k, 100);
        }
        let (mut l, mut r) = (vec![0.0; 48_000], vec![0.0; 48_000]);
        synth.render(&mut l, &mut r);
        let peak = l.iter().chain(&r).fold(0.0f32, |m, x| m.max(x.abs()));
        println!(
            "OK {:.1}s peak={peak:.3} presets={} [{}] {path}",
            t.elapsed().as_secs_f32(),
            names.len(),
            names.iter().take(4).cloned().collect::<Vec<_>>().join(", ")
        );
    }
}
