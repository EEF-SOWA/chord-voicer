//! Small polyphonic preview synth (16 voices, saw/sine, ADSR, lowpass). OWNER: audio agent.

pub struct Synth { _p: () }

impl Synth {
    pub fn new(sample_rate: f32) -> Self { let _ = sample_rate; todo!() }
    pub fn note_on(&mut self, pitch: u8, velocity: u8) { let _ = (pitch, velocity); todo!() }
    pub fn note_off(&mut self, pitch: u8) { let _ = pitch; todo!() }
    pub fn all_off(&mut self) { todo!() }
    /// Adds mono output into out. No allocation.
    pub fn render(&mut self, out: &mut [f32]) { let _ = out; todo!() }
}
