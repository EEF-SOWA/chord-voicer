//! cargo run --release -p chord_voicer_transcribe --example analyze -- song.flac
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (weights, path): (Option<Vec<u8>>, String) =
        if args.first().is_some_and(|arg| arg == "--btc") {
            #[cfg(feature = "btc")]
            {
                if args.len() != 3 {
                    panic!("usage: analyze --btc <weights.safetensors> <audio file>");
                }
                (
                    Some(std::fs::read(&args[1]).expect("read BTC weights")),
                    args[2].clone(),
                )
            }
            #[cfg(not(feature = "btc"))]
            panic!("BTC support requires --features btc");
        } else {
            if args.len() != 1 {
                panic!("usage: analyze [--btc <weights.safetensors>] <audio file>");
            }
            (None, args[0].clone())
        };
    #[cfg(not(feature = "btc"))]
    let _ = weights;
    let bytes = std::fs::read(&path).expect("read audio");
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    let t = std::time::Instant::now();
    // .f32 is raw mono little-endian at 22050 Hz, e.g. from ffmpeg -ac 1 -ar 22050 -f f32le.
    let (x, sr) = if ext.as_deref() == Some("f32") {
        let x = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        (x, 22_050)
    } else {
        chord_voicer_transcribe::decode(&bytes, ext.as_deref()).expect("decode")
    };
    let (bpm, offset) = chord_voicer_transcribe::estimate_beats(&x, sr);
    #[cfg(feature = "btc")]
    let segs = match weights.as_deref() {
        Some(weights) => {
            chord_voicer_transcribe::analyze_btc(&x, sr, weights).expect("BTC analysis")
        }
        None => chord_voicer_transcribe::analyze(&x, sr),
    };
    #[cfg(not(feature = "btc"))]
    let segs = chord_voicer_transcribe::analyze(&x, sr);
    println!(
        "{:.1} s audio, {bpm:.1} bpm, downbeat {offset:.2} s, {:?}",
        x.len() as f32 / sr as f32,
        t.elapsed()
    );
    for s in &segs {
        println!("{:7.2} {:7.2} {}", s.start, s.end, s.symbol);
    }
    println!("{}", chord_voicer_transcribe::to_chart(&segs, bpm, offset));
}
