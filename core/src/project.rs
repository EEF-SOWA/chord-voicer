//! Project model: chord chart + concrete edited notes. OWNER: project agent.
use crate::{generate::{Key, Style}, voicing::{Preset, Voicing}};
use serde::{Deserialize, Serialize};

pub const PPQ: u32 = 480;
pub const BAR: u32 = PPQ * 4;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub id: u64,
    pub pitch: u8,
    pub start: u32,
    pub len: u32,
    pub velocity: u8,
    /// Index of the chart slot that generated it, None for hand-drawn or imported notes.
    pub chord: Option<usize>,
    pub bass: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChordSlot { pub symbol: String, pub start: u32, pub len: u32 }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub tempo: f32,
    pub key: Key,
    pub style: Style,
    pub preset: Preset,
    pub chart: Vec<ChordSlot>,
    pub notes: Vec<Note>,
    pub next_id: u64,
}

impl Default for Project { fn default() -> Self { Self::new() } }

impl Project {
    /// Demo chart "Dm9 | G7(b9) | Cmaj9/E | Cmaj9", voiced.
    pub fn new() -> Self { todo!() }
    /// Replace the chart from "|"-separated text, one bar per chord ("A B" inside a bar splits it). Notes untouched.
    /// Returns per-slot parse errors (None = ok).
    pub fn set_chart_text(&mut self, text: &str) -> Vec<Option<String>> { let _ = text; todo!() }
    pub fn chart_text(&self) -> String { todo!() }
    /// Replace generated notes of every slot with a freshly voiced progression; keeps hand-drawn notes.
    pub fn revoice_all(&mut self) { todo!() }
    /// Replace notes of one slot with the given voicing.
    pub fn apply_voicing(&mut self, slot: usize, v: &Voicing) { let _ = (slot, v); todo!() }
    /// Voicing currently in the notes of a slot, if any notes belong to it.
    pub fn current_voicing(&self, slot: usize) -> Option<Voicing> { let _ = slot; todo!() }
    pub fn alloc_id(&mut self) -> u64 { self.next_id += 1; self.next_id }
    pub fn end_tick(&self) -> u32 { todo!() }
    pub fn to_json(&self) -> String { serde_json::to_string_pretty(self).unwrap_or_default() }
    pub fn from_json(s: &str) -> Result<Self, String> { serde_json::from_str(s).map_err(|e| e.to_string()) }
}

/// Whole-project snapshot undo.
#[derive(Default, Clone)]
pub struct History { undo: Vec<Project>, redo: Vec<Project> }

impl History {
    /// Call before mutating.
    pub fn push(&mut self, before: &Project) { self.undo.push(before.clone()); self.redo.clear(); if self.undo.len() > 200 { self.undo.remove(0); } }
    pub fn undo(&mut self, p: &mut Project) -> bool { match self.undo.pop() { Some(prev) => { self.redo.push(std::mem::replace(p, prev)); true } None => false } }
    pub fn redo(&mut self, p: &mut Project) -> bool { match self.redo.pop() { Some(next) => { self.undo.push(std::mem::replace(p, next)); true } None => false } }
}
