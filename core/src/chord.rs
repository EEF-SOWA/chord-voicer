//! Chord symbol parser. OWNER: harmony agent.

#[derive(Clone, Debug, PartialEq)]
pub struct Chord {
    pub symbol: String,
    /// Root pitch class 0..12 (C=0).
    pub root: u8,
    /// Slash bass pitch class, if any.
    pub bass: Option<u8>,
    /// Chord tones as semitones above the root with role info; implementation-defined detail.
    pub tones: Vec<Tone>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role { Root, Third, Fifth, Seventh, Sixth, Sus, Tension }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tone {
    pub semitones: u8,
    /// Scale degree 1..13 used for spelling (e.g. b9 = degree 9, semitones 1).
    pub degree: u8,
    pub role: Role,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError(pub String);

pub fn parse(symbol: &str) -> Result<Chord, ParseError> {
    let _ = symbol;
    todo!()
}

impl Chord {
    /// Correctly spelled note names, root first (e.g. G7(b9) -> G B D F Ab).
    pub fn note_names(&self) -> Vec<String> { todo!() }
    /// Lowest note pitch class: slash bass or root.
    pub fn bass_pc(&self) -> u8 { self.bass.unwrap_or(self.root) }
}
