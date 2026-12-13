//! Converts BTC's legacy PyTorch checkpoint to a CPU-readable safetensors file.
use candle_core::{Device, Tensor};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, env, path::Path};
#[path = "../src/btc_pickle.rs"]
mod btc_pickle;

use btc_pickle::load_legacy;

const EXPECTED_SHA256: &str = "1673d23f8f9a55ae7f9e8b80a51da616debb22675b8d8b67ea6ce0ef37b0ab51";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() != 2 {
        return Err("usage: btc_convert <in.pt> <out.safetensors>".into());
    }
    let input = std::fs::read(&args[0])?;
    let hash = format!("{:x}", Sha256::digest(&input));
    println!("checkpoint sha256: {hash} (expected {EXPECTED_SHA256}; upstream commit 2682317b)");
    let loaded = load_legacy(&input).map_err(std::io::Error::other)?;
    let count = loaded.len();
    let mut tensors = HashMap::<String, Tensor>::with_capacity(count);
    for (name, tensor) in loaded {
        tensors.insert(
            name,
            Tensor::from_vec(tensor.values, tensor.shape, &Device::Cpu)?,
        );
    }
    if !tensors.contains_key("mean") || !tensors.contains_key("std") {
        return Err("checkpoint must contain mean and std tensors".into());
    }
    let output = Path::new(&args[1]);
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    candle_core::safetensors::save(&tensors, output)?;
    println!("wrote {} tensors to {}", tensors.len(), output.display());
    Ok(())
}
