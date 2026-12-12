//! Harmony engine, project model, MIDI I/O and preview synth shared by the app, web and plugin.
pub mod chord;
pub mod generate;
pub mod midi;
pub mod project;
pub mod schedule;
pub mod synth;
pub mod voicing;

pub use chord::{Chord, ParseError, parse};
pub use generate::{Key, Style};
pub use project::{ChordSlot, History, Note, PPQ, Project};
pub use voicing::{Preset, Voicing};
