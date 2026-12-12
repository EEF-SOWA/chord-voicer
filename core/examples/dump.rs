//! Prints the notes of a MIDI file, for checking exports by hand: cargo run -p chord_voicer_core --example dump -- file.mid
fn main() {
    let path = std::env::args().nth(1).expect("usage: dump <file.mid>");
    let bytes = std::fs::read(&path).expect("read file");
    let (notes, tempo) = chord_voicer_core::midi::import_smf(&bytes).expect("parse midi");
    println!("tempo {tempo:?}, {} notes", notes.len());
    for n in notes {
        println!(
            "pitch {} start {} len {} vel {}",
            n.pitch, n.start, n.len, n.velocity
        );
    }
}
