//! Note list -> tick-sorted event list shared by the app sequencer and the plugin. OWNER: audio agent.
use crate::project::Note;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event { pub tick: u32, pub pitch: u8, /** 0 = note off */ pub velocity: u8 }

/// Sorted by tick; at equal ticks note-offs come before note-ons.
pub fn build_events(notes: &[Note]) -> Vec<Event> { let _ = notes; todo!() }

/// Index range of events with from <= tick < to (binary search).
pub fn range(events: &[Event], from: u32, to: u32) -> std::ops::Range<usize> { let _ = (events, from, to); todo!() }
