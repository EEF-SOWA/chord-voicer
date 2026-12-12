//! Rule/Markov progression suggestion and generation. OWNER: project agent.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Style { #[default] Jazz, Pop }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key { pub tonic: u8, pub minor: bool }

impl Default for Key { fn default() -> Self { Key { tonic: 0, minor: false } } }

impl Key {
    pub fn label(self) -> String { todo!() }
}

/// Next-chord ideas after prev (or a starting chord when None): about 5 diatonic picks plus substitutes.
pub fn suggest_next(key: Key, style: Style, prev: Option<&str>) -> Vec<String> { let _ = (key, style, prev); todo!() }

/// Deterministic progression of bars chords for a seed, ending on a cadence.
pub fn generate(key: Key, style: Style, bars: usize, seed: u64) -> Vec<String> { let _ = (key, style, bars, seed); todo!() }
