//! Rule/Markov progression suggestion and generation. OWNER: project agent.
use serde::{Deserialize, Serialize};

use crate::chord::{Chord, Role, parse};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Style {
    #[default]
    Jazz,
    Pop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Key {
    pub tonic: u8,
    pub minor: bool,
}

impl Key {
    pub fn label(self) -> String {
        let mode = if self.minor { "minor" } else { "major" };
        format!("{} {mode}", spell(self.tonic, uses_flats(self)))
    }
}

/// Next-chord ideas after prev (or a starting chord when None): about 5 diatonic picks plus substitutes.
pub fn suggest_next(key: Key, style: Style, prev: Option<&str>) -> Vec<String> {
    let from = prev.and_then(|p| from_prev(key, p));
    let mut ranked = row(style, from).to_vec();
    ranked.sort_by_key(|r| std::cmp::Reverse(r.1));
    let mut picks: Vec<usize> = Vec::new();
    for (f, _) in ranked {
        if f < TT && !picks.contains(&f) {
            picks.push(f);
            if picks.len() == 5 {
                break;
            }
        }
    }
    let mut out: Vec<String> = picks.iter().map(|&f| symbol(key, style, f, None)).collect();
    if let Some(&top) = picks.first() {
        out.extend(substitutes(key, style, top));
    }
    out
}

/// Deterministic progression of bars chords for a seed, ending on a cadence.
pub fn generate(key: Key, style: Style, bars: usize, seed: u64) -> Vec<String> {
    let tail_all: &[usize] = match style {
        Style::Jazz => &[II, V, I],
        Style::Pop => &[V, I],
    };
    let keep = bars.min(tail_all.len());
    let tail = &tail_all[tail_all.len() - keep..];
    let walk = bars - keep;
    let mut rng = Rng(seed);
    let mut funcs = Vec::with_capacity(bars);
    let mut cur = I;
    for i in 0..walk {
        if i > 0 {
            cur = pick(&mut rng, row(style, Some(cur)));
        }
        funcs.push(cur);
    }
    funcs.extend_from_slice(tail);
    funcs
        .iter()
        .enumerate()
        .map(|(i, &f)| symbol(key, style, f, funcs.get(i + 1).copied()))
        .collect()
}

// Function indices: 0..7 are diatonic degrees, 7.. are chromatic dominants.
const I: usize = 0;
const II: usize = 1;
const III: usize = 2;
const IV: usize = 3;
const V: usize = 4;
const VI: usize = 5;
const TT: usize = 7; // bII7, tritone sub of V
const V_II: usize = 8;
const V_V: usize = 9;
const V_VI: usize = 10;
const V_IV: usize = 11;
const V_III: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Q {
    Maj,
    Min,
    HalfDim,
    Dom,
}

const MAJOR: [(u8, Q); 7] = [
    (0, Q::Maj),
    (2, Q::Min),
    (4, Q::Min),
    (5, Q::Maj),
    (7, Q::Dom),
    (9, Q::Min),
    (11, Q::HalfDim),
];
const MINOR: [(u8, Q); 7] = [
    (0, Q::Min),
    (2, Q::HalfDim),
    (3, Q::Maj),
    (5, Q::Min),
    (7, Q::Dom),
    (8, Q::Maj),
    (10, Q::Maj),
];
const CHROMATIC: [(u8, Q); 6] = [
    (1, Q::Dom),
    (9, Q::Dom),
    (2, Q::Dom),
    (4, Q::Dom),
    (0, Q::Dom),
    (11, Q::Dom),
];

type Row = &'static [(usize, u32)];

const JAZZ_START: Row = &[(I, 40), (VI, 20), (II, 15), (IV, 15), (V, 10)];
const POP_START: Row = &[(I, 45), (IV, 20), (V, 15), (VI, 15), (II, 5)];

const JAZZ: [Row; 7] = [
    &[
        (II, 25),
        (VI, 20),
        (IV, 20),
        (III, 10),
        (V, 10),
        (V_II, 8),
        (V_IV, 7),
        (V_III, 5),
    ],
    &[(V, 45), (TT, 10), (IV, 10), (VI, 10), (I, 10), (III, 5)],
    &[(VI, 30), (IV, 25), (II, 20), (I, 10), (V_VI, 10), (V, 5)],
    &[
        (II, 25),
        (V, 20),
        (VI, 15),
        (III, 10),
        (I, 10),
        (V_V, 5),
        (TT, 5),
    ],
    &[(I, 55), (VI, 15), (III, 10), (IV, 10), (II, 5)],
    &[(II, 30), (IV, 25), (V, 15), (III, 10), (I, 10), (V_V, 5)],
    &[(I, 50), (III, 25), (VI, 15), (V, 5), (IV, 5)],
];

const POP: [Row; 7] = [
    &[(IV, 25), (V, 25), (VI, 25), (III, 15), (II, 10)],
    &[(V, 45), (IV, 20), (I, 15), (VI, 15), (III, 5)],
    &[(VI, 35), (IV, 30), (I, 15), (V, 10), (II, 10)],
    &[(I, 35), (V, 25), (VI, 20), (II, 10), (III, 10)],
    &[(I, 50), (VI, 25), (IV, 15), (III, 5), (II, 5)],
    &[(IV, 35), (V, 20), (II, 20), (I, 15), (III, 10)],
    &[(I, 50), (III, 20), (VI, 15), (IV, 10), (V, 5)],
];

// Rows for chromatic dominants: they resolve to their target.
const RESOLVE: [Row; 6] = [
    &[(I, 70), (IV, 15), (VI, 15)],
    &[(II, 70), (VI, 15), (IV, 15)],
    &[(V, 70), (IV, 15), (II, 15)],
    &[(VI, 70), (IV, 15), (II, 15)],
    &[(IV, 70), (II, 15), (VI, 15)],
    &[(III, 70), (VI, 15), (II, 15)],
];

fn row(style: Style, from: Option<usize>) -> Row {
    match (style, from) {
        (Style::Jazz, None) => JAZZ_START,
        (Style::Pop, None) => POP_START,
        (_, Some(f)) if f >= TT => RESOLVE[f - TT],
        (Style::Jazz, Some(f)) => JAZZ[f],
        (Style::Pop, Some(f)) => POP[f],
    }
}

fn func(key: Key, f: usize) -> (u8, Q) {
    match f {
        0..=6 => {
            if key.minor {
                MINOR[f]
            } else {
                MAJOR[f]
            }
        }
        _ => CHROMATIC[f - TT],
    }
}

/// Exact (offset, quality) match first; a diatonic root-only match catches major triads like A in C (vi).
fn classify(key: Key, off: u8, q: Q) -> Option<usize> {
    (0..13)
        .find(|&f| func(key, f) == (off, q))
        .or_else(|| (0..7).find(|&f| func(key, f).0 == off))
}

// shortcut: quality from the third, fifth and seventh roles only; sus and extensions read as major
fn quality_of(c: &Chord) -> Q {
    let semis = |role: Role| {
        c.tones
            .iter()
            .find(|t| t.role == role)
            .map(|t| t.semitones % 12)
    };
    match semis(Role::Third) {
        Some(3) if semis(Role::Fifth) == Some(6) => Q::HalfDim,
        Some(3) => Q::Min,
        Some(4) if semis(Role::Seventh) == Some(10) => Q::Dom,
        _ => Q::Maj,
    }
}

fn from_prev(key: Key, prev: &str) -> Option<usize> {
    let c = parse(prev).ok()?;
    let off = (c.root + 12 - key.tonic % 12) % 12;
    classify(key, off, quality_of(&c))
}

fn substitutes(key: Key, style: Style, target: usize) -> Vec<String> {
    let t = func(key, target).0;
    match style {
        Style::Jazz => vec![
            // A tritone sub sits a half step above its target, a flat degree (bII7) in any key.
            format!("{}7", spell(key.tonic + t + 1, true)),
            format!("{}m7 {}7", root_name(key, t + 2), root_name(key, t + 7)),
        ],
        Style::Pop => vec![format!("{}sus4", root_name(key, 7))],
    }
}

fn symbol(key: Key, style: Style, f: usize, next: Option<usize>) -> String {
    let (off, q) = func(key, f);
    let next_minor = next.map(|n| matches!(func(key, n).1, Q::Min | Q::HalfDim));
    format!("{}{}", root_name(key, off), suffix(style, q, next_minor))
}

fn suffix(style: Style, q: Q, next_minor: Option<bool>) -> &'static str {
    match (style, q) {
        (Style::Jazz, Q::Maj) => "maj9",
        (Style::Jazz, Q::Min) => "m9",
        (Style::Jazz, Q::HalfDim) => "m7b5",
        (Style::Jazz, Q::Dom) => match next_minor {
            Some(true) => "7(b9)",
            Some(false) => "13",
            None => "7",
        },
        (Style::Pop, Q::Maj) => "add9",
        (Style::Pop, Q::Min) => "m",
        (Style::Pop, Q::HalfDim) => "m7b5",
        (Style::Pop, Q::Dom) => "",
    }
}

fn root_name(key: Key, off: u8) -> &'static str {
    spell(key.tonic + off, uses_flats(key))
}

const SHARPS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
const FLATS: [&str; 12] = [
    "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
];

fn spell(pc: u8, flats: bool) -> &'static str {
    let names = if flats { FLATS } else { SHARPS };
    names[usize::from(pc % 12)]
}

fn uses_flats(key: Key) -> bool {
    let t = key.tonic % 12;
    if key.minor {
        [0, 2, 3, 5, 7, 8, 10].contains(&t)
    } else {
        [1, 3, 5, 8, 10].contains(&t)
    }
}

fn pick(rng: &mut Rng, options: Row) -> usize {
    let total: u64 = options.iter().map(|&(_, w)| u64::from(w)).sum();
    let mut r = rng.next_u64() % total;
    for &(f, w) in options {
        if r < u64::from(w) {
            return f;
        }
        r -= u64::from(w);
    }
    options[0].0
}

/// splitmix64: small and deterministic, no dependency.
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C_MAJ: Key = Key {
        tonic: 0,
        minor: false,
    };

    fn tail(v: &[String], n: usize) -> Vec<&str> {
        v[v.len() - n..].iter().map(String::as_str).collect()
    }

    #[test]
    fn labels_follow_key_spelling() {
        assert_eq!(
            Key {
                tonic: 0,
                minor: false
            }
            .label(),
            "C major"
        );
        assert_eq!(
            Key {
                tonic: 9,
                minor: true
            }
            .label(),
            "A minor"
        );
        assert_eq!(
            Key {
                tonic: 10,
                minor: false
            }
            .label(),
            "Bb major"
        );
        assert_eq!(
            Key {
                tonic: 3,
                minor: false
            }
            .label(),
            "Eb major"
        );
        assert_eq!(
            Key {
                tonic: 1,
                minor: true
            }
            .label(),
            "C# minor"
        );
    }

    #[test]
    fn same_seed_same_progression() {
        let a = generate(C_MAJ, Style::Jazz, 8, 7);
        assert_eq!(a, generate(C_MAJ, Style::Jazz, 8, 7));
        assert_eq!(a.len(), 8);
        let distinct: std::collections::HashSet<Vec<String>> = (0..16)
            .map(|s| generate(C_MAJ, Style::Jazz, 8, s))
            .collect();
        assert!(distinct.len() > 1);
    }

    #[test]
    fn jazz_ends_ii_v_i_in_key() {
        assert_eq!(
            tail(&generate(C_MAJ, Style::Jazz, 8, 3), 3),
            ["Dm9", "G13", "Cmaj9"]
        );
        assert_eq!(
            tail(
                &generate(
                    Key {
                        tonic: 10,
                        minor: false
                    },
                    Style::Jazz,
                    4,
                    9
                ),
                3
            ),
            ["Cm9", "F13", "Bbmaj9"]
        );
    }

    #[test]
    fn pop_ends_v_i_and_short_bars_keep_the_cadence() {
        assert_eq!(tail(&generate(C_MAJ, Style::Pop, 8, 3), 2), ["G", "Cadd9"]);
        assert_eq!(generate(C_MAJ, Style::Jazz, 1, 0), ["Cmaj9"]);
        assert!(generate(C_MAJ, Style::Pop, 0, 0).is_empty());
    }

    #[test]
    fn classify_maps_offset_and_quality() {
        assert_eq!(classify(C_MAJ, 0, Q::Maj), Some(I));
        assert_eq!(classify(C_MAJ, 7, Q::Dom), Some(V));
        assert_eq!(classify(C_MAJ, 1, Q::Dom), Some(TT));
        assert_eq!(classify(C_MAJ, 0, Q::Dom), Some(V_IV));
        assert_eq!(classify(C_MAJ, 11, Q::Dom), Some(V_III));
        assert_eq!(classify(C_MAJ, 9, Q::Maj), Some(VI));
        assert_eq!(classify(C_MAJ, 1, Q::Maj), None);
    }

    #[test]
    fn start_suggestions_are_spelled_in_key() {
        let s = suggest_next(
            Key {
                tonic: 10,
                minor: false,
            },
            Style::Jazz,
            None,
        );
        for want in ["Bbmaj9", "Gm9", "Cm9", "Ebmaj9", "F7", "B7", "Cm7 F7"] {
            assert!(s.iter().any(|x| x == want), "missing {want} in {s:?}");
        }
        assert!(s.iter().all(|x| !x.contains('#')));
    }

    #[test]
    fn pop_suggestions_include_sus_sub() {
        let s = suggest_next(C_MAJ, Style::Pop, None);
        assert_eq!(s.first().map(String::as_str), Some("Cadd9"));
        assert!(s.iter().any(|x| x == "Gsus4"));
    }

    // needs harmony lane: parse is still a stub
    #[test]
    fn previous_chord_sets_the_next_picks() {
        assert_eq!(suggest_next(C_MAJ, Style::Jazz, Some("G7"))[0], "Cmaj9");
    }
}

#[cfg(test)]
mod spelling_tests {
    use super::*;

    #[test]
    fn tritone_sub_is_spelled_flat() {
        let s = suggest_next(Key::default(), Style::Jazz, Some("A7"));
        assert!(s.iter().any(|c| c == "Eb7"), "{s:?}");
        assert!(!s.iter().any(|c| c.contains('#')), "{s:?}");
    }
}
