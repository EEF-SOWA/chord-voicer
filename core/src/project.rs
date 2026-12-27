//! Project model: chord chart + concrete edited notes. OWNER: project agent.
use crate::{
    chord::{Chord, parse},
    generate::{Key, Style},
    voicing::{Preset, Voicing, alternatives, voice_progression},
};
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
pub struct ChordSlot {
    pub symbol: String,
    pub start: u32,
    pub len: u32,
}

/// Largest start or length a loaded project keeps, about 8700 bars.
pub const MAX_TICK: u32 = 1 << 24;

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

impl Default for Project {
    fn default() -> Self {
        Self::new()
    }
}

impl Project {
    /// Demo chart "Dm9 | G7(b9) | Cmaj9/E | Cmaj9", voiced.
    pub fn new() -> Self {
        let mut p = Project {
            version: 1,
            tempo: 100.0,
            key: Key::default(),
            style: Style::Jazz,
            preset: Preset::JazzRootless,
            chart: Vec::new(),
            notes: Vec::new(),
            next_id: 0,
        };
        p.set_chart_text("Dm9 | G7(b9) | Cmaj9/E | Cmaj9");
        p.revoice_all();
        p
    }
    /// Replace the chart from "|"-separated text, one bar per chord ("A B" inside a bar splits it). Notes untouched.
    /// Returns per-slot parse errors (None = ok).
    pub fn set_chart_text(&mut self, text: &str) -> Vec<Option<String>> {
        self.chart = layout(text)
            .into_iter()
            .map(|(symbol, start, len)| ChordSlot { symbol, start, len })
            .collect();
        self.prune_notes();
        self.chart
            .iter()
            .map(|s| parse(&s.symbol).err().map(|e| e.0))
            .collect()
    }
    pub fn chart_text(&self) -> String {
        let mut out = String::new();
        let mut last_bar = None;
        for s in &self.chart {
            let bar = s.start / BAR;
            match last_bar {
                None => {}
                Some(b) if b == bar => out.push(' '),
                Some(_) => out.push_str(" | "),
            }
            out.push_str(&s.symbol);
            last_bar = Some(bar);
        }
        out
    }
    /// Replace generated notes of every slot with a freshly voiced progression; keeps hand-drawn notes.
    pub fn revoice_all(&mut self) {
        let (slots, chords): (Vec<usize>, Vec<Chord>) = self
            .chart
            .iter()
            .enumerate()
            .filter_map(|(i, s)| parse(&s.symbol).ok().map(|c| (i, c)))
            .unzip();
        let voicings = voice_progression(&chords, self.preset);
        // Invalid slots get no generated notes, so every generated note goes.
        self.notes.retain(|n| n.chord.is_none());
        for (slot, v) in slots.into_iter().zip(&voicings) {
            self.push_voicing(slot, v);
        }
    }
    /// Replace notes of one slot with the given voicing.
    pub fn apply_voicing(&mut self, slot: usize, v: &Voicing) {
        if slot >= self.chart.len() {
            return;
        }
        self.notes.retain(|n| n.chord != Some(slot));
        self.push_voicing(slot, v);
    }
    /// Change one slot's chord (e.g. to a slash inversion) and voice it smoothly against its neighbours.
    pub fn set_slot_symbol(&mut self, slot: usize, symbol: &str) -> Result<(), String> {
        let chord = parse(symbol).map_err(|e| e.0)?;
        let Some(s) = self.chart.get_mut(slot) else {
            return Err(format!("no chord slot {slot}"));
        };
        s.symbol = symbol.trim().to_string();
        let prev = slot.checked_sub(1).and_then(|j| self.current_voicing(j));
        let next = self.current_voicing(slot + 1);
        let best = alternatives(&chord, self.preset, prev.as_ref(), next.as_ref(), 1);
        match best.first() {
            Some(v) => self.apply_voicing(slot, v),
            None => self.notes.retain(|n| n.chord != Some(slot)),
        }
        Ok(())
    }
    /// Voicing currently in the notes of a slot, if any notes belong to it.
    pub fn current_voicing(&self, slot: usize) -> Option<Voicing> {
        let notes: Vec<&Note> = self
            .notes
            .iter()
            .filter(|n| n.chord == Some(slot))
            .collect();
        let bass_at = notes.iter().position(|n| n.bass).or_else(|| {
            notes
                .iter()
                .enumerate()
                .min_by_key(|(_, n)| n.pitch)
                .map(|(i, _)| i)
        })?;
        let mut upper: Vec<u8> = notes
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != bass_at)
            .map(|(_, n)| n.pitch)
            .collect();
        upper.sort_unstable();
        Some(Voicing {
            bass: notes[bass_at].pitch,
            upper,
        })
    }
    pub fn alloc_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }
    pub fn end_tick(&self) -> u32 {
        let chart = self
            .chart
            .iter()
            .map(|s| s.start + s.len)
            .max()
            .unwrap_or(0);
        let notes = self
            .notes
            .iter()
            .map(|n| n.start + n.len)
            .max()
            .unwrap_or(0);
        chart.max(notes)
    }
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
    pub fn from_json(s: &str) -> Result<Self, String> {
        let mut p: Self = serde_json::from_str(s).map_err(|e| e.to_string())?;
        p.sanitize();
        Ok(p)
    }

    /// Clamps a project read from a file or host state into the ranges the editor and players
    /// assume: MIDI pitch and velocity, and ticks far enough below u32::MAX that sums cannot overflow.
    pub fn sanitize(&mut self) {
        for n in &mut self.notes {
            n.pitch = n.pitch.min(127);
            n.velocity = n.velocity.min(127);
            n.start = n.start.min(MAX_TICK);
            n.len = n.len.min(MAX_TICK);
        }
        for s in &mut self.chart {
            s.start = s.start.min(MAX_TICK);
            s.len = s.len.min(MAX_TICK);
        }
    }

    fn push_voicing(&mut self, slot: usize, v: &Voicing) {
        let (start, len) = (self.chart[slot].start, self.chart[slot].len);
        let id = self.alloc_id();
        self.notes.push(Note {
            id,
            pitch: v.bass,
            start,
            len,
            velocity: 90,
            chord: Some(slot),
            bass: true,
        });
        for &pitch in &v.upper {
            let id = self.alloc_id();
            self.notes.push(Note {
                id,
                pitch,
                start,
                len,
                velocity: 80,
                chord: Some(slot),
                bass: false,
            });
        }
    }
    /// Drops generated notes whose chart slot no longer exists.
    fn prune_notes(&mut self) {
        let slots = self.chart.len();
        self.notes.retain(|n| n.chord.is_none_or(|i| i < slots));
    }
}

/// Bars split on "|"; the symbols of a bar share its ticks evenly.
fn layout(text: &str) -> Vec<(String, u32, u32)> {
    let mut slots = Vec::new();
    let bars = text.split('|').map(str::trim).filter(|b| !b.is_empty());
    for (bar, body) in bars.enumerate() {
        let symbols: Vec<&str> = body.split_whitespace().collect();
        let n = symbols.len() as u32;
        let bar_start = bar as u32 * BAR;
        for (j, symbol) in symbols.iter().enumerate() {
            let j = j as u32;
            let start = bar_start + BAR * j / n;
            let end = bar_start + BAR * (j + 1) / n;
            slots.push((symbol.to_string(), start, end - start));
        }
    }
    slots
}

/// Whole-project snapshot undo.
#[derive(Default, Clone)]
pub struct History {
    undo: Vec<Project>,
    redo: Vec<Project>,
}

impl History {
    /// Call before mutating.
    pub fn push(&mut self, before: &Project) {
        self.undo.push(before.clone());
        self.redo.clear();
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo(&mut self, p: &mut Project) -> bool {
        match self.undo.pop() {
            Some(prev) => {
                self.redo.push(std::mem::replace(p, prev));
                true
            }
            None => false,
        }
    }
    pub fn redo(&mut self, p: &mut Project) -> bool {
        match self.redo.pop() {
            Some(next) => {
                self.undo.push(std::mem::replace(p, next));
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: u64, pitch: u8, start: u32, chord: Option<usize>, bass: bool) -> Note {
        Note {
            id,
            pitch,
            start,
            len: BAR,
            velocity: 80,
            chord,
            bass,
        }
    }

    fn chart(text: &str) -> Vec<ChordSlot> {
        layout(text)
            .into_iter()
            .map(|(symbol, start, len)| ChordSlot { symbol, start, len })
            .collect()
    }

    fn project(chart: Vec<ChordSlot>, notes: Vec<Note>) -> Project {
        Project {
            version: 1,
            tempo: 100.0,
            key: Key::default(),
            style: Style::Jazz,
            preset: Preset::JazzRootless,
            chart,
            notes,
            next_id: 100,
        }
    }

    #[test]
    fn layout_splits_a_bar_evenly() {
        assert_eq!(
            layout("A B | C"),
            vec![
                ("A".to_string(), 0, BAR / 2),
                ("B".to_string(), BAR / 2, BAR / 2),
                ("C".to_string(), BAR, BAR)
            ]
        );
        assert_eq!(layout(" | A |  "), vec![("A".to_string(), 0, BAR)]);
    }

    #[test]
    fn set_slot_symbol_revoices_with_the_slash_bass() {
        let mut p = Project::new();
        p.set_slot_symbol(1, "G7(b9)/B").unwrap();
        assert_eq!(p.chart[1].symbol, "G7(b9)/B");
        assert_eq!(p.current_voicing(1).unwrap().bass % 12, 11);
        assert!(p.set_slot_symbol(1, "Hmaj").is_err());
        assert_eq!(p.chart[1].symbol, "G7(b9)/B");
    }

    #[test]
    fn chart_text_round_trips_bars() {
        let text = "Dm9 | G7(b9) A | Cmaj9";
        assert_eq!(project(chart(text), vec![]).chart_text(), text);
    }

    #[test]
    fn prune_drops_notes_of_removed_slots() {
        let mut p = project(
            chart("C | G | Am"),
            vec![
                note(1, 36, 0, Some(0), true),
                note(2, 60, 2 * BAR, Some(2), false),
                note(3, 64, 0, None, false),
            ],
        );
        p.chart.truncate(2);
        p.prune_notes();
        assert_eq!(p.notes.iter().map(|n| n.id).collect::<Vec<_>>(), vec![1, 3]);
    }

    #[test]
    fn from_json_clamps_out_of_range_values() {
        let mut p = project(chart("C"), vec![]);
        p.notes.push(Note {
            id: 1,
            pitch: 200,
            start: u32::MAX,
            len: u32::MAX,
            velocity: 255,
            chord: None,
            bass: false,
        });
        let p = Project::from_json(&p.to_json()).unwrap();
        let n = &p.notes[0];
        assert_eq!(
            (n.pitch, n.velocity, n.start, n.len),
            (127, 127, MAX_TICK, MAX_TICK)
        );
        assert_eq!(p.end_tick(), 2 * MAX_TICK);
    }

    #[test]
    fn end_tick_covers_chart_and_notes() {
        let mut p = project(chart("C | G"), vec![]);
        assert_eq!(p.end_tick(), 2 * BAR);
        p.notes.push(Note {
            id: 1,
            pitch: 60,
            start: 3 * BAR,
            len: 10,
            velocity: 80,
            chord: None,
            bass: false,
        });
        assert_eq!(p.end_tick(), 3 * BAR + 10);
    }

    #[test]
    fn apply_voicing_replaces_only_its_slot() {
        let mut p = project(chart("C | G"), vec![note(1, 70, 0, None, false)]);
        let v = Voicing {
            bass: 36,
            upper: vec![55, 60, 64],
        };
        p.apply_voicing(0, &v);
        p.apply_voicing(0, &v);
        p.apply_voicing(5, &v);
        assert_eq!(p.notes.len(), 1 + 4);
        assert_eq!(p.current_voicing(0), Some(v));
        assert_eq!(p.current_voicing(1), None);
        assert!(p.notes.iter().any(|n| n.id == 1));
    }

    // needs harmony lane: parse and voice_progression are still stubs
    #[test]
    fn new_demo_is_voiced() {
        let p = Project::new();
        assert_eq!(p.chart_text(), "Dm9 | G7(b9) | Cmaj9/E | Cmaj9");
        assert_eq!(p.end_tick(), 4 * BAR);
        assert!(p.notes.iter().any(|n| n.bass && n.chord == Some(0)));
    }

    // needs harmony lane
    #[test]
    fn set_chart_text_reports_each_slot() {
        let mut p = project(vec![], vec![]);
        let errs = p.set_chart_text("Dm9 | Xq9 G7");
        assert_eq!(errs.len(), 3);
        assert!(errs[0].is_none());
        assert!(errs[1].is_some());
        assert_eq!(p.chart[1].symbol, "Xq9");
        assert_eq!(p.chart[2].start, BAR + BAR / 2);
    }

    // needs harmony lane
    #[test]
    fn revoice_keeps_hand_drawn_notes() {
        let mut p = project(chart("Dm9 | Xq9"), vec![note(1, 72, 0, None, false)]);
        p.revoice_all();
        assert!(p.notes.iter().any(|n| n.id == 1));
        assert!(p.notes.iter().any(|n| n.chord == Some(0) && n.bass));
        assert!(p.notes.iter().all(|n| n.chord != Some(1)));
    }
}
