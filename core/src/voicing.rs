//! Voicing candidates and whole-progression voice leading search. OWNER: harmony agent.
use crate::chord::Chord;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Preset { #[default] JazzRootless, JazzShell, JazzDrop2, PopClose, PopSpread, PopOpenTriad }

impl Preset {
    pub const ALL: [Preset; 6] = [Preset::JazzRootless, Preset::JazzShell, Preset::JazzDrop2, Preset::PopClose, Preset::PopSpread, Preset::PopOpenTriad];
    pub fn label(self) -> &'static str { todo!() }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Voicing {
    /// Bass MIDI note (E1..G2 = 28..43).
    pub bass: u8,
    /// Upper voices, ascending MIDI notes within C3..C6 (48..84).
    pub upper: Vec<u8>,
}

/// Lowest-total-cost voicing per chord for the whole progression (Viterbi).
pub fn voice_progression(chords: &[Chord], preset: Preset) -> Vec<Voicing> { let _ = (chords, preset); todo!() }

/// Up to k alternative voicings for chord idx, ranked by cost against neighbours.
pub fn alternatives(chord: &Chord, preset: Preset, prev: Option<&Voicing>, next: Option<&Voicing>, k: usize) -> Vec<Voicing> { let _ = (chord, preset, prev, next, k); todo!() }

/// Transition cost between two voicings (lower is smoother).
pub fn transition_cost(a: &Voicing, b: &Voicing) -> f32 { let _ = (a, b); todo!() }
