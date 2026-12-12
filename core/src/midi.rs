//! Standard MIDI file export/import. OWNER: project agent.
use crate::project::{Note, Project};

/// SMF Type 1: tempo track, bass track, upper/other track. PPQ = 480.
pub fn export_smf(p: &Project) -> Vec<u8> { let _ = p; todo!() }

/// Notes (all tracks merged, chord = None) and tempo if present.
pub fn import_smf(bytes: &[u8]) -> Result<(Vec<Note>, Option<f32>), String> { let _ = bytes; todo!() }
