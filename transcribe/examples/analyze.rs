//! cargo run --release -p chord_voicer_transcribe --example analyze -- song.flac
fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("usage: analyze <audio file>");
    let bytes = std::fs::read(&path).expect("read audio");
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    let t = std::time::Instant::now();
    let (x, sr) = chord_voicer_transcribe::decode(&bytes, ext.as_deref()).expect("decode");
    let (bpm, offset) = chord_voicer_transcribe::estimate_beats(&x, sr);
    let segs = chord_voicer_transcribe::analyze(&x, sr);
    println!(
        "{:.1} s audio, {bpm:.1} bpm, downbeat {offset:.2} s, {:?}",
        x.len() as f32 / sr as f32,
        t.elapsed()
    );
    for s in segs.iter().take(40) {
        println!("{:7.2} {:7.2} {}", s.start, s.end, s.symbol);
    }
    println!("{}", chord_voicer_transcribe::to_chart(&segs, bpm, offset));
}
