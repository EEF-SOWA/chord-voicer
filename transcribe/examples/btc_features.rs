//! Dumps BTC's log-CQT input as little-endian f32 rows of 144, to compare with librosa.
//! cargo run --release -p chord_voicer_transcribe --features btc --example btc_features -- <in.f32 at 22050 Hz | audio file> <out.f32>
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, out] = args.as_slice() else {
        panic!("usage: btc_features <in.f32 | audio file> <out.f32>");
    };
    let bytes = std::fs::read(input).expect("read input");
    let (x, sr) = if input.ends_with(".f32") {
        let x = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        (x, 22_050)
    } else {
        let ext = input.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
        chord_voicer_transcribe::decode(&bytes, ext.as_deref()).expect("decode")
    };
    let rows = chord_voicer_transcribe::btc_features(&x, sr);
    let flat: Vec<u8> = rows
        .iter()
        .flatten()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    std::fs::write(out, flat).expect("write features");
    eprintln!("{} frames", rows.len());
}
