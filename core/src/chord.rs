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
pub enum Role {
    Root,
    Third,
    Fifth,
    Seventh,
    Sixth,
    Sus,
    Tension,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tone {
    pub semitones: u8,
    /// Scale degree 1..13 used for spelling (e.g. b9 = degree 9, semitones 1).
    pub degree: u8,
    pub role: Role,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError(pub String);

/// (degree, semitones, role) of one chord tone.
type Set = (u8, u8, Role);

const LETTERS: &str = "CDEFGAB";
/// Pitch class of each letter in LETTERS.
const NATURAL: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];

const MINOR: &[Set] = &[(3, 3, Role::Third)];
const DIM: &[Set] = &[(3, 3, Role::Third), (5, 6, Role::Fifth)];
const DIM7: &[Set] = &[
    (3, 3, Role::Third),
    (5, 6, Role::Fifth),
    (7, 9, Role::Seventh),
];
const HALF_DIM: &[Set] = &[
    (3, 3, Role::Third),
    (5, 6, Role::Fifth),
    (7, 10, Role::Seventh),
];
const AUG: &[Set] = &[(5, 8, Role::Fifth)];
const AUG7: &[Set] = &[(5, 8, Role::Fifth), (7, 10, Role::Seventh)];
const MIN_MAJ7: &[Set] = &[(3, 3, Role::Third), (7, 11, Role::Seventh)];
const MAJ7: &[Set] = &[(7, 11, Role::Seventh)];
const DOM7: &[Set] = &[(7, 10, Role::Seventh)];
const SIX: &[Set] = &[(6, 9, Role::Sixth)];
const SIX_NINE: &[Set] = &[(6, 9, Role::Sixth), (9, 2, Role::Tension)];
const NINE: &[Set] = &[(9, 2, Role::Tension)];
const ELEVEN: &[Set] = &[(9, 2, Role::Tension), (11, 5, Role::Tension)];
const THIRTEEN: &[Set] = &[(9, 2, Role::Tension), (13, 9, Role::Tension)];

/// How one chord part changes the tones.
#[derive(Clone, Copy)]
enum Op {
    Set(&'static [Set]),
    /// An extension, which implies a 7th when the chord has none.
    Ext(&'static [Set]),
    Omit(u8),
    /// Replaces the third with a sus tone.
    Sus(u8, u8),
    /// Makes an implied 7th major.
    Major,
}

/// Chord parts, with longer spellings first where one is a prefix of another.
const PARTS: &[(&str, Op)] = &[
    ("omit3", Op::Omit(3)),
    ("no3", Op::Omit(3)),
    ("omit5", Op::Omit(5)),
    ("no5", Op::Omit(5)),
    ("mMaj7", Op::Set(MIN_MAJ7)),
    ("maj7", Op::Set(MAJ7)),
    ("M7", Op::Set(MAJ7)),
    ("Δ7", Op::Set(MAJ7)),
    ("^7", Op::Set(MAJ7)),
    ("maj", Op::Major),
    ("M", Op::Major),
    ("Δ", Op::Major),
    ("^", Op::Major),
    ("min", Op::Set(MINOR)),
    ("m", Op::Set(MINOR)),
    ("-", Op::Set(MINOR)),
    ("dim7", Op::Set(DIM7)),
    ("o7", Op::Set(DIM7)),
    ("°7", Op::Set(DIM7)),
    ("dim", Op::Set(DIM)),
    ("o", Op::Set(DIM)),
    ("°", Op::Set(DIM)),
    ("aug7", Op::Set(AUG7)),
    ("+7", Op::Set(AUG7)),
    ("aug", Op::Set(AUG)),
    ("+", Op::Set(AUG)),
    ("ø7", Op::Set(HALF_DIM)),
    ("ø", Op::Set(HALF_DIM)),
    ("sus2", Op::Sus(2, 2)),
    ("sus4", Op::Sus(4, 5)),
    ("sus", Op::Sus(4, 5)),
    ("add9", Op::Set(NINE)),
    ("add11", Op::Set(&[(11, 5, Role::Tension)])),
    ("add2", Op::Set(&[(2, 2, Role::Tension)])),
    ("add13", Op::Set(&[(13, 9, Role::Tension)])),
    ("add4", Op::Set(&[(11, 5, Role::Tension)])),
    // "add" before an altered tension ("add#11", "add b9") adds just that tone.
    ("add", Op::Set(&[])),
    ("69", Op::Set(SIX_NINE)),
    ("6/9", Op::Set(SIX_NINE)),
    ("6", Op::Set(SIX)),
    ("13", Op::Ext(THIRTEEN)),
    ("11", Op::Ext(ELEVEN)),
    ("9", Op::Ext(NINE)),
    ("7", Op::Set(DOM7)),
    ("b5", Op::Set(&[(5, 6, Role::Fifth)])),
    ("#5", Op::Set(&[(5, 8, Role::Fifth)])),
    ("b9", Op::Set(&[(9, 1, Role::Tension)])),
    ("#9", Op::Set(&[(9, 3, Role::Tension)])),
    ("#11", Op::Set(&[(11, 6, Role::Tension)])),
    ("b13", Op::Set(&[(13, 8, Role::Tension)])),
];

pub fn parse(symbol: &str) -> Result<Chord, ParseError> {
    let text = symbol.trim();
    let (_, root, used) =
        note_name(text).ok_or_else(|| ParseError(format!("invalid chord root in {text:?}")))?;
    let rest = &text[used..];
    // Text after a slash is a bass only when it is a whole note name, so "C6/9" stays a 6/9 chord.
    let (body, bass) = match rest.rfind('/') {
        Some(i) => match note_name(&rest[i + 1..]) {
            Some((_, pc, len)) if len == rest.len() - i - 1 => (&rest[..i], Some(pc)),
            _ => (rest, None),
        },
        None => (rest, None),
    };
    let mut spec = Spec::new();
    parse_body(&mut spec, body)?;
    if spec.extended && !spec.tones.iter().any(|t| t.degree == 7) {
        spec.set(7, if spec.maj { 11 } else { 10 }, Role::Seventh);
    }
    spec.tones.sort_by_key(|t| t.degree);
    Ok(Chord {
        symbol: text.to_string(),
        root,
        bass,
        tones: spec.tones,
    })
}

/// Tones keyed by degree while a symbol is read; a later part replaces the tone at its degree.
struct Spec {
    tones: Vec<Tone>,
    /// A major quality was named, so an implied 7th is major.
    maj: bool,
    /// An extension (9, 11, 13) was named, so a missing 7th is implied.
    extended: bool,
}

impl Spec {
    fn new() -> Self {
        let tones = vec![
            Tone {
                semitones: 0,
                degree: 1,
                role: Role::Root,
            },
            Tone {
                semitones: 4,
                degree: 3,
                role: Role::Third,
            },
            Tone {
                semitones: 7,
                degree: 5,
                role: Role::Fifth,
            },
        ];
        Spec {
            tones,
            maj: false,
            extended: false,
        }
    }

    fn set(&mut self, degree: u8, semitones: u8, role: Role) {
        self.tones.retain(|t| t.degree != degree);
        self.tones.push(Tone {
            semitones,
            degree,
            role,
        });
    }

    fn apply(&mut self, op: Op) {
        match op {
            Op::Set(list) => list.iter().for_each(|&(d, s, r)| self.set(d, s, r)),
            Op::Ext(list) => {
                self.extended = true;
                list.iter().for_each(|&(d, s, r)| self.set(d, s, r));
            }
            Op::Omit(d) => self.tones.retain(|t| t.degree != d),
            Op::Sus(d, s) => {
                self.tones.retain(|t| t.degree != 3);
                self.set(d, s, Role::Sus);
            }
            Op::Major => self.maj = true,
        }
    }
}

fn parse_body(spec: &mut Spec, mut rest: &str) -> Result<(), ParseError> {
    loop {
        rest = rest.trim_start_matches([' ', '(', ')', ',']);
        if rest.is_empty() {
            return Ok(());
        }
        let &(text, op) = PARTS
            .iter()
            .find(|(text, _)| rest.starts_with(*text))
            .ok_or_else(|| ParseError(format!("unknown chord part {rest:?}")))?;
        spec.apply(op);
        rest = &rest[text.len()..];
    }
}

/// Note name at the start of s: letter index (C=0..B=6), pitch class, bytes used.
fn note_name(s: &str) -> Option<(usize, u8, usize)> {
    let letter = LETTERS.find(s.chars().next()?)?;
    let (acc, used) = match s.as_bytes().get(1) {
        Some(b'#') => (1, 2),
        Some(b'b') => (-1, 2),
        _ => (0, 1),
    };
    let pc = (i32::from(NATURAL[letter]) + acc).rem_euclid(12) as u8;
    Some((letter, pc, used))
}

impl Chord {
    /// Correctly spelled note names, root first (e.g. G7(b9) -> G B D F Ab).
    pub fn note_names(&self) -> Vec<String> {
        let root_letter = note_name(self.symbol.trim()).map_or(0, |(letter, _, _)| letter);
        self.tones
            .iter()
            .map(|t| {
                let letter = (root_letter + usize::from(t.degree) - 1) % 7;
                let target = (i32::from(self.root) + i32::from(t.semitones)).rem_euclid(12);
                let diff = (target - i32::from(NATURAL[letter])).rem_euclid(12);
                let diff = if diff > 6 { diff - 12 } else { diff };
                let acc = if diff >= 0 {
                    "#".repeat(diff as usize)
                } else {
                    "b".repeat((-diff) as usize)
                };
                format!("{}{acc}", char::from(LETTERS.as_bytes()[letter]))
            })
            .collect()
    }
    /// Name with octave for a MIDI note, spelled like the chord (G7(b9): 68 -> Ab4); C4 = 60.
    pub fn spell_pitch(&self, midi: u8) -> String {
        let pc = midi % 12;
        let names = self.note_names();
        let from_tones = self
            .tones
            .iter()
            .zip(&names)
            .find(|(t, _)| (self.root + t.semitones) % 12 == pc)
            .map(|(_, n)| n.clone());
        let from_slash = self
            .symbol
            .rsplit_once('/')
            .filter(|_| self.bass == Some(pc))
            .map(|(_, b)| b.trim().to_string());
        let name = from_tones.or(from_slash).unwrap_or_else(|| {
            [
                "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
            ][pc as usize]
                .to_string()
        });
        // Cb and B# sit across the octave line from their pitch.
        let octave = i32::from(midi / 12) - 1 + i32::from(name.starts_with("Cb"))
            - i32::from(name.starts_with("B#"));
        format!("{name}{octave}")
    }
    /// Lowest note pitch class: slash bass or root.
    pub fn bass_pc(&self) -> u8 {
        self.bass.unwrap_or(self.root)
    }
    /// Symbol without its slash bass ("Cmaj7/E" -> "Cmaj7").
    pub fn base_symbol(&self) -> &str {
        let s = self.symbol.trim();
        match (self.bass, s.rfind('/')) {
            (Some(_), Some(i)) => &s[..i],
            _ => s,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spelled(symbol: &str) -> Vec<String> {
        parse(symbol).unwrap().note_names()
    }

    #[test]
    fn spells_tones_by_degree() {
        assert_eq!(spelled("Dm9"), ["D", "F", "A", "C", "E"]);
        assert_eq!(spelled("G7(b9)"), ["G", "B", "D", "F", "Ab"]);
        assert_eq!(spelled("G7b9"), ["G", "B", "D", "F", "Ab"]);
        assert_eq!(spelled("C13#11"), ["C", "E", "G", "Bb", "D", "F#", "A"]);
        assert_eq!(spelled("C7#9b13"), ["C", "E", "G", "Bb", "D#", "Ab"]);
        assert_eq!(spelled("Bbmaj7#11/D"), ["Bb", "D", "F", "A", "E"]);
        for s in ["Cmaj7add#11", "Cmaj7 add #11", "Cmaj7(#11)", "CM7#11"] {
            assert_eq!(spelled(s), ["C", "E", "G", "B", "F#"], "{s}");
        }
        assert_eq!(spelled("Cadd13"), ["C", "E", "G", "A"]);
        assert_eq!(spelled("G7addb9"), ["G", "B", "D", "F", "Ab"]);
        assert_eq!(spelled("F#m7b5"), ["F#", "A", "C", "E"]);
        assert_eq!(spelled("F#ø"), ["F#", "A", "C", "E"]);
        assert_eq!(spelled("Cadd9"), ["C", "E", "G", "D"]);
        assert_eq!(spelled("C7sus4"), ["C", "F", "G", "Bb"]);
        assert_eq!(spelled("C6/9"), ["C", "E", "G", "A", "D"]);
        assert_eq!(spelled("  Eb "), ["Eb", "G", "Bb"]);
    }

    #[test]
    fn reads_slash_bass_and_implied_sevenths() {
        let chord = parse("Cmaj9/E").unwrap();
        assert_eq!(chord.note_names(), ["C", "E", "G", "B", "D"]);
        assert_eq!(chord.bass_pc(), 4);
        assert_eq!(parse("Dm9").unwrap().bass_pc(), 2);
        assert_eq!(parse("C/Bb").unwrap().bass_pc(), 10);
    }

    #[test]
    fn rejects_bad_symbols() {
        assert!(parse("H7").is_err());
        assert!(parse("Cxyz").is_err());
        assert!(parse("").is_err());
    }
}

#[cfg(test)]
mod spell_pitch_tests {
    use super::*;

    #[test]
    fn spells_by_chord_context() {
        let g = parse("G7(b9)").unwrap();
        assert_eq!(g.spell_pitch(68), "Ab4");
        assert_eq!(g.spell_pitch(43), "G2");
        let c = parse("Cmaj9/E").unwrap();
        assert_eq!(c.spell_pitch(40), "E2");
        assert_eq!(parse("C13#11").unwrap().spell_pitch(66), "F#4");
        assert_eq!(parse("Bb/Ab").unwrap().spell_pitch(44), "Ab2");
    }
}
