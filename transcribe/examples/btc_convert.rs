//! Converts BTC's legacy PyTorch checkpoint to a CPU-readable safetensors file.
use sha2::{Digest, Sha256};
use std::{env, path::Path};

const EXPECTED_SHA256: &str = "1673d23f8f9a55ae7f9e8b80a51da616debb22675b8d8b67ea6ce0ef37b0ab51";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() != 2 {
        return Err("usage: btc_convert <in.pt> <out.safetensors>".into());
    }
    let input = std::fs::read(&args[0])?;
    let hash = format!("{:x}", Sha256::digest(&input));
    println!("checkpoint sha256: {hash} (expected {EXPECTED_SHA256}; upstream commit 2682317b)");
    let output = Path::new(&args[1]);
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let count = chord_voicer_transcribe::convert_btc_checkpoint(&input, output)?;
    println!("wrote {count} tensors to {}", output.display());
    Ok(())
}
