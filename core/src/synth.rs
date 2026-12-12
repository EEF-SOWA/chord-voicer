//! Small polyphonic preview synth (16 voices, saw/sine, ADSR, lowpass). OWNER: audio agent.

use std::f32::consts::TAU;

const VOICES: usize = 16;
const ATTACK_S: f32 = 0.005;
const DECAY_S: f32 = 0.2;
const SUSTAIN: f32 = 0.6;
const RELEASE_S: f32 = 0.25;
const VOICE_GAIN: f32 = 0.12;
const CUTOFF_HZ: f32 = 2500.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

#[derive(Clone, Copy)]
struct Voice {
    pitch: u8,
    stage: Stage,
    /// Note-on serial, so the smallest value is the oldest voice.
    age: u64,
    level: f32,
    gain: f32,
    phase: f32,
    sine_phase: f32,
    inc: f32,
}

const IDLE: Voice = Voice {
    pitch: 0,
    stage: Stage::Idle,
    age: 0,
    level: 0.0,
    gain: 0.0,
    phase: 0.0,
    sine_phase: 0.0,
    inc: 0.0,
};

impl Voice {
    fn is_held(&self) -> bool {
        matches!(self.stage, Stage::Attack | Stage::Decay | Stage::Sustain)
    }
}

pub struct Synth {
    sample_rate: f32,
    voices: [Voice; VOICES],
    serial: u64,
    attack_step: f32,
    decay_step: f32,
    release_step: f32,
    lp_coef: f32,
    lp_state: f32,
}

impl Synth {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            voices: [IDLE; VOICES],
            serial: 0,
            attack_step: 1.0 / (ATTACK_S * sample_rate),
            decay_step: (1.0 - SUSTAIN) / (DECAY_S * sample_rate),
            release_step: 1.0 / (RELEASE_S * sample_rate),
            lp_coef: 1.0 - (-TAU * CUTOFF_HZ / sample_rate).exp(),
            lp_state: 0.0,
        }
    }

    pub fn note_on(&mut self, pitch: u8, velocity: u8) {
        self.serial += 1;
        // A stolen voice keeps its level, so the swap does not click.
        let idx = self
            .voices
            .iter()
            .position(|v| v.stage == Stage::Idle)
            .or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| v.age)
                    .map(|(i, _)| i)
            })
            .unwrap_or(0);
        let v = &mut self.voices[idx];
        v.pitch = pitch;
        v.stage = Stage::Attack;
        v.age = self.serial;
        v.gain = VOICE_GAIN * velocity.max(1) as f32 / 127.0;
        v.inc = 440.0 * ((pitch as f32 - 69.0) / 12.0).exp2() / self.sample_rate;
    }

    pub fn note_off(&mut self, pitch: u8) {
        // Release the oldest held voice of this pitch so overlapping notes end in order.
        let oldest = self
            .voices
            .iter()
            .enumerate()
            .filter(|(_, v)| v.pitch == pitch && v.is_held())
            .min_by_key(|(_, v)| v.age)
            .map(|(i, _)| i);
        if let Some(i) = oldest {
            self.voices[i].stage = Stage::Release;
        }
    }

    pub fn all_off(&mut self) {
        for v in self.voices.iter_mut().filter(|v| v.is_held()) {
            v.stage = Stage::Release;
        }
    }

    /// Adds mono output into out. No allocation.
    pub fn render(&mut self, out: &mut [f32]) {
        for sample in out.iter_mut() {
            let mut mix = 0.0;
            for v in self.voices.iter_mut() {
                match v.stage {
                    Stage::Idle => continue,
                    Stage::Attack => {
                        v.level += self.attack_step;
                        if v.level >= 1.0 {
                            v.level = 1.0;
                            v.stage = Stage::Decay;
                        }
                    }
                    Stage::Decay => {
                        v.level -= self.decay_step;
                        if v.level <= SUSTAIN {
                            v.level = SUSTAIN;
                            v.stage = Stage::Sustain;
                        }
                    }
                    Stage::Sustain => {}
                    Stage::Release => {
                        v.level -= self.release_step;
                        if v.level <= 0.0 {
                            v.level = 0.0;
                            v.stage = Stage::Idle;
                        }
                    }
                }
                let saw = 2.0 * v.phase - 1.0 - poly_blep(v.phase, v.inc);
                let sine = (TAU * v.sine_phase).sin();
                v.phase = (v.phase + v.inc).fract();
                v.sine_phase = (v.sine_phase + v.inc).fract();
                mix += 0.5 * (saw + sine) * v.level * v.gain;
            }
            self.lp_state += self.lp_coef * (mix - self.lp_state);
            // A decaying filter state would turn into slow denormal floats.
            if self.lp_state.abs() < 1e-20 {
                self.lp_state = 0.0;
            }
            *sample += self.lp_state;
        }
    }
}

/// Smooths the saw's wrap-around jump so high notes do not alias.
fn poly_blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let x = t / dt;
        2.0 * x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + 2.0 * x + 1.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn render_secs(s: &mut Synth, secs: f32) -> Vec<f32> {
        let mut out = vec![0.0; (SR * secs) as usize];
        s.render(&mut out);
        out
    }

    #[test]
    fn note_on_produces_sound() {
        let mut s = Synth::new(SR);
        s.note_on(60, 100);
        let out = render_secs(&mut s, 0.05);
        assert!(out.iter().any(|x| x.abs() > 1e-3));
    }

    #[test]
    fn note_off_decays_to_silence_after_release() {
        let mut s = Synth::new(SR);
        s.note_on(60, 100);
        render_secs(&mut s, 0.5);
        s.note_off(60);
        // Release is 0.25 s; the last 0.05 s of a 0.3 s tail must be exact silence.
        let tail = render_secs(&mut s, 0.3);
        assert!(tail[tail.len() - 2400..].iter().all(|x| *x == 0.0));
        assert!(s.voices.iter().all(|v| v.stage == Stage::Idle));
    }

    #[test]
    fn full_bank_steals_the_oldest_voice() {
        let mut s = Synth::new(SR);
        for p in 60..76 {
            s.note_on(p, 100);
        }
        s.note_on(90, 100);
        assert!(!s.voices.iter().any(|v| v.pitch == 60));
        assert!(
            s.voices
                .iter()
                .any(|v| v.pitch == 90 && v.stage == Stage::Attack)
        );
    }

    #[test]
    fn output_stays_finite_under_heavy_stealing() {
        let mut s = Synth::new(SR);
        for p in 36..60 {
            s.note_on(p, 127);
        }
        let mut out = render_secs(&mut s, 0.5);
        for p in 36..60 {
            s.note_off(p);
        }
        out.extend(render_secs(&mut s, 1.0));
        assert!(out.iter().all(|x| x.is_finite()));
    }
}
