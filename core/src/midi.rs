//! Standard MIDI file export/import. OWNER: project agent.
use std::collections::{HashMap, HashSet, VecDeque};

use midly::num::{u4, u7, u15, u24, u28};
use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};

use crate::project::{Note, PPQ, Project};

/// SMF Type 1: tempo track, bass track, upper/other track. PPQ = 480.
pub fn export_smf(p: &Project) -> Vec<u8> {
    let end = p.end_tick();
    let us_per_quarter = (60_000_000.0 / p.tempo).round() as u32;
    let bass: Vec<&Note> = p.notes.iter().filter(|n| n.bass).collect();
    let chords: Vec<&Note> = p.notes.iter().filter(|n| !n.bass).collect();
    let tempo_track = vec![
        TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::TrackName(b"Tempo")),
        },
        TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::Tempo(u24::new(us_per_quarter))),
        },
        TrackEvent {
            delta: u28::new(end),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        },
    ];
    let mut smf = Smf::new(Header::new(
        Format::Parallel,
        Timing::Metrical(u15::new(PPQ as u16)),
    ));
    smf.tracks.push(tempo_track);
    smf.tracks.push(note_track(b"Bass", &bass, end));
    smf.tracks.push(note_track(b"Chords", &chords, end));
    let mut bytes = Vec::new();
    smf.write_std(&mut bytes)
        .expect("SMF write to Vec cannot fail");
    bytes
}

/// One track of note events; note-offs come before note-ons at the same tick.
fn note_track(name: &'static [u8], notes: &[&Note], end: u32) -> Vec<TrackEvent<'static>> {
    // shortcut: zero-length notes export as 1 tick and velocity 0 becomes 1, since a velocity-0 note-on reads back as note-off
    let mut events: Vec<(u32, bool, u8, u8)> = Vec::new();
    for n in notes {
        let pitch = n.pitch.min(127);
        events.push((n.start, true, pitch, n.velocity.clamp(1, 127)));
        events.push((n.start + n.len.max(1), false, pitch, 0));
    }
    events.sort_by_key(|e| (e.0, e.1, e.2));
    let mut track = vec![TrackEvent {
        delta: u28::new(0),
        kind: TrackEventKind::Meta(MetaMessage::TrackName(name)),
    }];
    let mut last = 0;
    for (tick, on, pitch, vel) in events {
        let message = if on {
            MidiMessage::NoteOn {
                key: u7::new(pitch),
                vel: u7::new(vel),
            }
        } else {
            MidiMessage::NoteOff {
                key: u7::new(pitch),
                vel: u7::new(0),
            }
        };
        track.push(TrackEvent {
            delta: u28::new(tick - last),
            kind: TrackEventKind::Midi {
                channel: u4::new(0),
                message,
            },
        });
        last = tick;
    }
    track.push(TrackEvent {
        delta: u28::new(end.saturating_sub(last)),
        kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
    });
    track
}

/// Notes (all tracks merged, chord = None) and tempo if present.
pub fn import_smf(bytes: &[u8]) -> Result<(Vec<Note>, Option<f32>), String> {
    let smf = Smf::parse(bytes).map_err(|e| e.to_string())?;
    let ppq = match smf.header.timing {
        Timing::Metrical(t) => u64::from(t.as_int()),
        // shortcut: SMPTE timecode files are rejected, frame-to-tick conversion is not needed yet
        Timing::Timecode(..) => return Err("SMPTE timecode files are not supported".into()),
    };
    if ppq == 0 {
        return Err("MIDI PPQ is zero".into());
    }

    // (tick, is_on, channel, key, velocity) across every track
    let mut events: Vec<(u64, bool, u8, u8, u8)> = Vec::new();
    let mut tempo: Option<(u64, f32)> = None;
    for track in &smf.tracks {
        let mut tick = 0u64;
        for ev in track {
            tick += u64::from(ev.delta.as_int());
            match ev.kind {
                TrackEventKind::Meta(MetaMessage::Tempo(us)) => {
                    if tempo.is_none_or(|(t, _)| tick < t) {
                        // Same range as the tempo field; a 0 us tempo would otherwise be infinite.
                        tempo =
                            Some((tick, (60_000_000.0 / us.as_int() as f32).clamp(20.0, 300.0)));
                    }
                }
                TrackEventKind::Midi {
                    channel,
                    message: MidiMessage::NoteOn { key, vel },
                } => {
                    events.push((
                        tick,
                        vel.as_int() > 0,
                        channel.as_int(),
                        key.as_int(),
                        vel.as_int(),
                    ));
                }
                TrackEventKind::Midi {
                    channel,
                    message: MidiMessage::NoteOff { key, .. },
                } => {
                    events.push((tick, false, channel.as_int(), key.as_int(), 0));
                }
                _ => {}
            }
        }
    }

    events.sort_by_key(|e| (e.0, e.1));
    let end_tick = events.last().map_or(0, |e| e.0);
    let mut open: HashMap<(u8, u8), VecDeque<(u64, u8)>> = HashMap::new();
    // (key, start, end, velocity) in file ticks
    let mut spans: Vec<(u8, u64, u64, u8)> = Vec::new();
    // Offs sort before ons at a tick, so an off with nothing open may end a zero-length note.
    let mut early_offs: HashSet<(u64, u8, u8)> = HashSet::new();
    for (tick, on, ch, key, vel) in events {
        if on {
            if !early_offs.remove(&(tick, ch, key)) {
                open.entry((ch, key)).or_default().push_back((tick, vel));
            }
        } else if let Some((start, vel)) = open.get_mut(&(ch, key)).and_then(|q| q.pop_front()) {
            spans.push((key, start, tick, vel));
        } else {
            early_offs.insert((tick, ch, key));
        }
    }
    // shortcut: notes still open at the end of the file close at the last event
    for ((_, key), q) in open {
        for (start, vel) in q {
            spans.push((key, start, end_tick, vel));
        }
    }

    let scale = |t: u64| (t * u64::from(PPQ) / ppq) as u32;
    let mut notes: Vec<Note> = spans
        .into_iter()
        .map(|(pitch, start, end, velocity)| {
            let start = scale(start);
            Note {
                id: 0,
                pitch,
                start,
                len: scale(end) - start,
                velocity,
                chord: None,
                bass: false,
            }
        })
        .collect();
    notes.sort_by_key(|n| (n.start, n.pitch));
    for (i, n) in notes.iter_mut().enumerate() {
        n.id = i as u64 + 1;
    }
    Ok((notes, tempo.map(|(_, bpm)| bpm)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generate::{Key, Style};
    use crate::voicing::Preset;

    fn note(pitch: u8, start: u32, len: u32, velocity: u8, bass: bool) -> Note {
        Note {
            id: 0,
            pitch,
            start,
            len,
            velocity,
            chord: None,
            bass,
        }
    }

    fn fingerprint(notes: &[Note]) -> Vec<(u8, u32, u32, u8)> {
        let mut v: Vec<_> = notes
            .iter()
            .map(|n| (n.pitch, n.start, n.len, n.velocity))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn round_trip_keeps_notes_and_tempo() {
        let p = Project {
            version: 1,
            tempo: 120.0,
            key: Key::default(),
            style: Style::Jazz,
            preset: Preset::JazzRootless,
            chart: vec![],
            notes: vec![
                note(36, 0, 1920, 90, true),
                note(60, 0, 480, 80, false),
                note(60, 480, 480, 80, false),
                note(64, 480, 960, 80, false),
            ],
            next_id: 4,
        };
        let (notes, tempo) = import_smf(&export_smf(&p)).unwrap();
        assert_eq!(tempo, Some(120.0));
        assert_eq!(fingerprint(&notes), fingerprint(&p.notes));
    }

    #[test]
    fn import_drops_zero_length_notes_and_clamps_tempo() {
        let midi = |delta: u32, message| TrackEvent {
            delta: u28::new(delta),
            kind: TrackEventKind::Midi {
                channel: u4::new(0),
                message,
            },
        };
        let on = |key: u8| MidiMessage::NoteOn {
            key: u7::new(key),
            vel: u7::new(80),
        };
        let off = |key: u8| MidiMessage::NoteOff {
            key: u7::new(key),
            vel: u7::new(0),
        };
        let mut smf = Smf::new(Header::new(
            Format::SingleTrack,
            Timing::Metrical(u15::new(480)),
        ));
        smf.tracks.push(vec![
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::Tempo(u24::new(0))),
            },
            midi(0, on(60)),
            midi(0, off(60)),
            midi(480, on(64)),
            midi(480, off(64)),
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
            },
        ]);
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();
        let (notes, tempo) = import_smf(&bytes).unwrap();
        assert_eq!(tempo, Some(300.0));
        assert_eq!(fingerprint(&notes), vec![(64, 480, 480, 80)]);
    }

    #[test]
    fn import_rescales_ticks_to_480_ppq() {
        let mut smf = Smf::new(Header::new(
            Format::Parallel,
            Timing::Metrical(u15::new(96)),
        ));
        smf.tracks.push(vec![
            TrackEvent {
                delta: u28::new(96),
                kind: TrackEventKind::Midi {
                    channel: u4::new(0),
                    message: MidiMessage::NoteOn {
                        key: u7::new(60),
                        vel: u7::new(70),
                    },
                },
            },
            TrackEvent {
                delta: u28::new(96),
                kind: TrackEventKind::Midi {
                    channel: u4::new(0),
                    message: MidiMessage::NoteOff {
                        key: u7::new(60),
                        vel: u7::new(0),
                    },
                },
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
            },
        ]);
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();
        let (notes, tempo) = import_smf(&bytes).unwrap();
        assert_eq!(tempo, None);
        assert_eq!(fingerprint(&notes), vec![(60, 480, 480, 70)]);
    }
}
