//! Voicing candidates and whole-progression voice leading search. OWNER: harmony agent.
use crate::chord::{Chord, Role, Tone};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Preset {
    #[default]
    JazzRootless,
    JazzShell,
    JazzDrop2,
    PopClose,
    PopSpread,
    PopOpenTriad,
}

impl Preset {
    pub const ALL: [Preset; 6] = [
        Preset::JazzRootless,
        Preset::JazzShell,
        Preset::JazzDrop2,
        Preset::PopClose,
        Preset::PopSpread,
        Preset::PopOpenTriad,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Preset::JazzRootless => "Jazz rootless",
            Preset::JazzShell => "Jazz shell",
            Preset::JazzDrop2 => "Jazz drop 2",
            Preset::PopClose => "Pop close",
            Preset::PopSpread => "Pop spread",
            Preset::PopOpenTriad => "Pop open triad",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Voicing {
    /// Bass MIDI note (E1..G2 = 28..43).
    pub bass: u8,
    /// Upper voices, ascending MIDI notes within C3..C6 (48..84).
    pub upper: Vec<u8>,
}

impl Voicing {
    /// Next inversion of the upper voices: lowest goes up an octave (up) or highest down (down).
    /// None when that would leave the C3..C6 range.
    pub fn invert(&self, up: bool) -> Option<Voicing> {
        let mut upper = self.upper.clone();
        if up {
            let low = *upper.first()?;
            (low + 12 <= 84).then(|| upper[0] = low + 12)?;
        } else {
            let last = upper.len().checked_sub(1)?;
            (upper[last] >= 60).then(|| upper[last] -= 12)?;
        }
        upper.sort_unstable();
        Some(Voicing {
            bass: self.bass,
            upper,
        })
    }
}

const BASS_LOW: u8 = 28;
const BASS_HIGH: u8 = 43;
const UPPER_LOW: i32 = 48;
const UPPER_HIGH: i32 = 84;
/// Voices outside this range cost one per semitone.
const COMFORT_LOW: u8 = 55;
const COMFORT_HIGH: u8 = 79;
/// Close seconds below C3 sound muddy.
const MUD_BELOW: u8 = 52;
const MUD_PENALTY: f32 = 3.0;
/// Charged per voice added or removed between two voicings.
const VOICE_PENALTY: f32 = 3.0;
const TOP_WEIGHT: f32 = 0.5;

/// Lowest-total-cost voicing per chord for the whole progression (Viterbi).
pub fn voice_progression(chords: &[Chord], preset: Preset) -> Vec<Voicing> {
    let cands: Vec<Vec<Voicing>> = chords.iter().map(|c| candidates(c, preset)).collect();
    // cost[j]: cheapest path ending at candidate j of the current chord.
    let mut cost: Vec<f32> = Vec::new();
    // from[i][j]: candidate of chord i-1 before candidate j on that path.
    let mut from: Vec<Vec<usize>> = Vec::with_capacity(cands.len());
    for (i, cs) in cands.iter().enumerate() {
        let mut next = Vec::with_capacity(cs.len());
        let mut back = Vec::with_capacity(cs.len());
        for c in cs {
            let (prev, reach) = if i == 0 {
                (0, opening_cost(c))
            } else {
                best_prev(&cands[i - 1], &cost, c)
            };
            next.push(reach + local_cost(c));
            back.push(prev);
        }
        cost = next;
        from.push(back);
    }
    let Some(mut j) = (0..cost.len()).min_by(|&a, &b| cost[a].total_cmp(&cost[b])) else {
        return Vec::new();
    };
    let mut path = Vec::with_capacity(cands.len());
    for (i, cs) in cands.iter().enumerate().rev() {
        path.push(cs[j].clone());
        j = from[i][j];
    }
    path.reverse();
    path
}

/// Up to k alternative voicings for chord idx, ranked by cost against neighbours.
pub fn alternatives(
    chord: &Chord,
    preset: Preset,
    prev: Option<&Voicing>,
    next: Option<&Voicing>,
    k: usize,
) -> Vec<Voicing> {
    let mut scored: Vec<(f32, Voicing)> = candidates(chord, preset)
        .into_iter()
        .map(|c| {
            let mut cost = local_cost(&c);
            if let Some(p) = prev {
                cost += movement(p, &c);
            }
            if let Some(n) = next {
                cost += movement(&c, n);
            }
            (cost, c)
        })
        .collect();
    scored.sort_by(|a, b| a.0.total_cmp(&b.0));
    scored.into_iter().take(k).map(|(_, v)| v).collect()
}

/// Transition cost between two voicings (lower is smoother).
pub fn transition_cost(a: &Voicing, b: &Voicing) -> f32 {
    movement(a, b) + local_cost(b)
}

/// Spacing applied to a stack of pitch classes.
#[derive(Clone, Copy)]
enum Shape {
    Close,
    Drop2,
    Spread,
    Open,
}

/// Chord parts as pitch classes, for choosing what a preset voices.
struct Parts {
    root: u8,
    third: Option<u8>,
    fifth: Option<u8>,
    seventh: Option<u8>,
    tensions: Vec<u8>,
}

impl Parts {
    fn of(chord: &Chord) -> Self {
        let mut tensions: Vec<&Tone> = chord
            .tones
            .iter()
            .filter(|t| t.role == Role::Tension)
            .collect();
        tensions.sort_by_key(|t| (tension_rank(t.degree), t.degree));
        Parts {
            root: chord.root,
            third: part(chord, &[Role::Third, Role::Sus]),
            fifth: part(chord, &[Role::Fifth]),
            seventh: part(chord, &[Role::Seventh, Role::Sixth]),
            tensions: tensions
                .iter()
                .map(|t| (chord.root + t.semitones) % 12)
                .collect(),
        }
    }
}

fn part(chord: &Chord, roles: &[Role]) -> Option<u8> {
    chord
        .tones
        .iter()
        .find(|t| roles.contains(&t.role))
        .map(|t| (chord.root + t.semitones) % 12)
}

/// Ninths are the most telling tensions, so they come first.
fn tension_rank(degree: u8) -> u8 {
    match degree {
        9 => 0,
        13 => 1,
        11 => 2,
        _ => 3,
    }
}

/// Chord tones a preset voices: `core` is stacked by `shape`, and `top` tensions sit above that stack.
fn layout(chord: &Chord, preset: Preset) -> (Vec<u8>, Vec<u8>, Shape) {
    let p = Parts::of(chord);
    // A triad has no 7th, so the root takes the 7th slot.
    let seventh_slot = p.seventh.unwrap_or(p.root);
    match preset {
        Preset::JazzRootless => {
            // Every explicit tension stays; the 5th only fills a voicing below 4 notes.
            let mut notes: Vec<u8> = [p.third, Some(seventh_slot)]
                .into_iter()
                .flatten()
                .chain(p.tensions)
                .collect();
            if notes.len() < 4 {
                notes.extend(p.fifth);
            }
            (notes, Vec::new(), Shape::Close)
        }
        Preset::JazzShell => {
            let notes = [p.third, Some(seventh_slot)]
                .into_iter()
                .flatten()
                .chain(p.tensions.first().copied())
                .collect();
            (notes, Vec::new(), Shape::Close)
        }
        Preset::JazzDrop2 => {
            let top = p.seventh.or(p.tensions.first().copied());
            let notes = [Some(p.root), p.third, p.fifth, top]
                .into_iter()
                .flatten()
                .collect();
            (notes, Vec::new(), Shape::Drop2)
        }
        Preset::PopClose | Preset::PopSpread => {
            let notes = [Some(p.root), p.third, p.fifth, p.seventh]
                .into_iter()
                .flatten()
                .chain(p.tensions)
                .collect();
            let shape = if preset == Preset::PopClose {
                Shape::Close
            } else {
                Shape::Spread
            };
            (notes, Vec::new(), shape)
        }
        Preset::PopOpenTriad => {
            let triad = [Some(p.root), p.third, p.fifth]
                .into_iter()
                .flatten()
                .collect();
            (triad, p.tensions, Shape::Open)
        }
    }
}

/// Every distinct voicing of the chord in the preset spacing, for each bass octave.
fn candidates(chord: &Chord, preset: Preset) -> Vec<Voicing> {
    let (core, top, shape) = layout(chord, preset);
    let out = build(&core, &top, shape, chord.bass_pc());
    if !out.is_empty() {
        return out;
    }
    // A stack too wide for the register falls back to one close octave of every tone.
    let all: Vec<u8> = core.iter().chain(&top).copied().collect();
    build(&all, &[], Shape::Close, chord.bass_pc())
}

fn build(core: &[u8], top: &[u8], shape: Shape, bass_pc: u8) -> Vec<Voicing> {
    let mut core = core.to_vec();
    core.sort_unstable();
    core.dedup();
    let basses: Vec<u8> = (BASS_LOW..=BASS_HIGH)
        .filter(|m| m % 12 == bass_pc)
        .collect();
    let mut out: Vec<Voicing> = Vec::new();
    for r in 0..core.len() {
        let base = core[r];
        // Semitones above the r-th pitch class; r > 0 is an inversion.
        let mut stack: Vec<i32> = (0..core.len())
            .map(|i| rel(core[(r + i) % core.len()], base))
            .collect();
        shape_stack(&mut stack, shape);
        let mut tops: Vec<i32> = top
            .iter()
            .filter(|&&t| !core.contains(&t))
            .map(|&t| rel(t, base))
            .collect();
        tops.sort_unstable();
        tops.dedup();
        for mut t in tops {
            while t <= stack.last().copied().unwrap_or(0) {
                t += 12;
            }
            stack.push(t);
        }
        let (Some(&lo), Some(&hi)) = (stack.first(), stack.last()) else {
            continue;
        };
        for off in 36..=96i32 {
            // off is the MIDI note of stack zero, so it sits on the base pitch class.
            if off % 12 != i32::from(base) || off + lo < UPPER_LOW || off + hi > UPPER_HIGH {
                continue;
            }
            let upper: Vec<u8> = stack.iter().map(|t| (off + t) as u8).collect();
            for &bass in &basses {
                let v = Voicing {
                    bass,
                    upper: upper.clone(),
                };
                if !out.contains(&v) {
                    out.push(v);
                }
            }
        }
    }
    out
}

/// Semitones from base up to pc, 0..12.
fn rel(pc: u8, base: u8) -> i32 {
    i32::from((pc + 12 - base) % 12)
}

fn shape_stack(stack: &mut Vec<i32>, shape: Shape) {
    let n = stack.len();
    match shape {
        Shape::Close => {}
        Shape::Drop2 if n >= 3 => {
            let moved = stack.remove(n - 2) - 12;
            stack.push(moved);
        }
        Shape::Drop2 => {}
        Shape::Spread => stack.iter_mut().skip(1).step_by(2).for_each(|t| *t += 12),
        Shape::Open => {
            if let Some(t) = stack.get_mut(1) {
                *t += 12;
            }
        }
    }
    stack.sort_unstable();
}

/// Cost of one voicing alone: muddy seconds low in the register and voices outside the comfort range.
fn local_cost(v: &Voicing) -> f32 {
    let mud = v
        .upper
        .windows(2)
        .filter(|w| w[0] < MUD_BELOW && w[1].saturating_sub(w[0]) < 3)
        .count();
    let out_of_range: i32 = v
        .upper
        .iter()
        .map(|&n| {
            (i32::from(COMFORT_LOW) - i32::from(n))
                .max(i32::from(n) - i32::from(COMFORT_HIGH))
                .max(0)
        })
        .sum();
    mud as f32 * MUD_PENALTY + out_of_range as f32
}

/// The first chord puts its top voice near MIDI 67..=72.
fn opening_cost(v: &Voicing) -> f32 {
    let top = v.upper.last().map_or(67, |&n| i32::from(n));
    (67 - top).max(top - 72).max(0) as f32
}

fn voices(v: &Voicing) -> Vec<i32> {
    std::iter::once(v.bass)
        .chain(v.upper.iter().copied())
        .map(i32::from)
        .collect()
}

/// Voice leading cost from a to b, matching voices in sorted order.
fn movement(a: &Voicing, b: &Voicing) -> f32 {
    let (va, vb) = (voices(a), voices(b));
    let moved: i32 = va.iter().zip(&vb).map(|(x, y)| (x - y).abs()).sum();
    let changed = va.len().abs_diff(vb.len());
    let top_leap = (va.last().copied().unwrap_or(0) - vb.last().copied().unwrap_or(0)).abs();
    moved as f32 + VOICE_PENALTY * changed as f32 + TOP_WEIGHT * top_leap as f32
}

/// Cheapest predecessor of candidate c, as (index, total cost up to c).
fn best_prev(prev: &[Voicing], cost: &[f32], c: &Voicing) -> (usize, f32) {
    prev.iter()
        .zip(cost)
        .enumerate()
        .map(|(k, (p, &s))| (k, s + movement(p, c)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((0, f32::INFINITY))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chord::parse;

    fn chart(symbols: &[&str]) -> Vec<Chord> {
        symbols.iter().map(|s| parse(s).unwrap()).collect()
    }

    fn upper_movement(vs: &[Voicing]) -> i32 {
        vs.windows(2)
            .map(|w| {
                w[0].upper
                    .iter()
                    .zip(&w[1].upper)
                    .map(|(a, b)| (i32::from(*a) - i32::from(*b)).abs())
                    .sum::<i32>()
            })
            .sum()
    }

    #[test]
    fn invert_rotates_upper_voices() {
        let v = Voicing {
            bass: 36,
            upper: vec![52, 55, 59, 66],
        };
        assert_eq!(v.invert(true).unwrap().upper, vec![55, 59, 64, 66]);
        assert_eq!(v.invert(false).unwrap().upper, vec![52, 54, 55, 59]);
        let low = Voicing {
            bass: 36,
            upper: vec![48, 50],
        };
        assert!(low.invert(false).is_none());
    }

    #[test]
    fn rootless_keeps_each_chords_tensions() {
        let chords = chart(&["Dm9", "G7(b9)", "Cmaj9/E"]);
        let vs = voice_progression(&chords, Preset::JazzRootless);
        assert_eq!(vs.len(), 3);
        // Dm9 has E, G7(b9) has Ab, Cmaj9 has D.
        for (v, pc) in vs.iter().zip([4, 8, 2]) {
            assert!(v.upper.iter().any(|n| n % 12 == pc));
        }
        assert_eq!(vs[2].bass % 12, 4);
        for v in &vs {
            assert!(v.upper.windows(2).all(|w| w[0] < w[1]));
            assert!(
                v.upper
                    .iter()
                    .all(|&n| n > v.bass && (48..=84).contains(&n))
            );
            assert!((28..=43).contains(&v.bass));
        }
        assert!(upper_movement(&vs) <= 10);
    }

    #[test]
    fn rootless_keeps_every_explicit_tension() {
        // 9, #11 and 13 are all typed, so a 5-note voicing keeps them all.
        let v = &voice_progression(&chart(&["C13#11"]), Preset::JazzRootless)[0];
        for pc in [2, 6, 9] {
            assert!(v.upper.iter().any(|n| n % 12 == pc), "missing pc {pc}");
        }
    }

    #[test]
    fn open_triad_puts_tension_on_top() {
        let v = &voice_progression(&chart(&["C9"]), Preset::PopOpenTriad)[0];
        assert_eq!(v.upper.last().map(|n| n % 12), Some(2));
    }

    #[test]
    fn every_preset_voices_each_chord() {
        let chords = chart(&["Dm9", "G7(b9)", "Cmaj9/E", "Csus2"]);
        for preset in Preset::ALL {
            assert_eq!(
                voice_progression(&chords, preset).len(),
                4,
                "{}",
                preset.label()
            );
        }
        assert!(voice_progression(&[], Preset::PopClose).is_empty());
    }

    #[test]
    fn shell_is_third_seventh_and_top_tension() {
        let vs = voice_progression(&chart(&["Dm9", "G7(b9)", "Cmaj9/E"]), Preset::JazzShell);
        assert!(vs.iter().all(|v| (2..=3).contains(&v.upper.len())));
        assert_eq!(vs[0].upper.len(), 3);
    }

    #[test]
    fn alternatives_are_distinct_and_sorted_by_cost() {
        let chords = chart(&["Dm9", "G7(b9)"]);
        let first = voice_progression(&chords, Preset::JazzRootless)[0].clone();
        let alts = alternatives(&chords[1], Preset::JazzRootless, Some(&first), None, 4);
        assert_eq!(alts.len(), 4);
        let costs: Vec<f32> = alts.iter().map(|v| transition_cost(&first, v)).collect();
        assert!(costs.windows(2).all(|w| w[0] <= w[1]));
        assert!(alts.iter().enumerate().all(|(i, a)| !alts[..i].contains(a)));
    }

    #[test]
    fn staying_put_costs_nothing_and_labels_read_well() {
        let v = Voicing {
            bass: 40,
            upper: vec![60, 64, 67, 71],
        };
        assert_eq!(transition_cost(&v, &v), 0.0);
        assert_eq!(Preset::JazzDrop2.label(), "Jazz drop 2");
        assert_eq!(Preset::PopOpenTriad.label(), "Pop open triad");
    }
}
