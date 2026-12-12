//! Note list -> tick-sorted event list shared by the app sequencer and the plugin. OWNER: audio agent.
use crate::project::Note;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub tick: u32,
    pub pitch: u8,
    /** 0 = note off */
    pub velocity: u8,
}

/// Sorted by tick; at equal ticks note-offs come before note-ons.
pub fn build_events(notes: &[Note]) -> Vec<Event> {
    let mut events = Vec::with_capacity(notes.len() * 2);
    for n in notes {
        events.push(Event {
            tick: n.start,
            pitch: n.pitch,
            velocity: n.velocity.max(1),
        });
        // A zero-length note would sort its off before its on and hang the voice.
        events.push(Event {
            tick: n.start + n.len.max(1),
            pitch: n.pitch,
            velocity: 0,
        });
    }
    events.sort_by_key(|e| (e.tick, e.velocity != 0));
    events
}

/// Index range of events with from <= tick < to (binary search).
pub fn range(events: &[Event], from: u32, to: u32) -> std::ops::Range<usize> {
    let lo = events.partition_point(|e| e.tick < from);
    let hi = events.partition_point(|e| e.tick < to);
    lo..hi.max(lo)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(pitch: u8, start: u32, len: u32) -> Note {
        Note {
            id: 0,
            pitch,
            start,
            len,
            velocity: 100,
            chord: None,
            bass: false,
        }
    }

    fn ev(tick: u32, pitch: u8, velocity: u8) -> Event {
        Event {
            tick,
            pitch,
            velocity,
        }
    }

    #[test]
    fn note_off_sorts_before_note_on_at_same_tick() {
        let events = build_events(&[note(64, 480, 240), note(60, 240, 240)]);
        assert_eq!(
            events,
            vec![
                ev(240, 60, 100),
                ev(480, 60, 0),
                ev(480, 64, 100),
                ev(720, 64, 0)
            ]
        );
    }

    #[test]
    fn zero_length_note_still_releases_after_it_starts() {
        let events = build_events(&[note(60, 0, 0)]);
        assert_eq!(events, vec![ev(0, 60, 100), ev(1, 60, 0)]);
    }

    #[test]
    fn range_is_half_open_and_empty_when_reversed() {
        // ticks: 0 on, 480 off, 480 on, 960 off
        let events = build_events(&[note(60, 0, 480), note(64, 480, 480)]);
        assert_eq!(range(&events, 0, 480), 0..1);
        assert_eq!(range(&events, 480, 961), 1..4);
        assert_eq!(range(&events, 961, 2000), 4..4);
        assert!(range(&events, 500, 400).is_empty());
    }
}
