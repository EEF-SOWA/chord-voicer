//! Desktop audio output: plays the project's note events through the preview synth on a cpal stream.
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chord_voicer_core::{
    PPQ, Project,
    schedule::{self, Event},
    synth::Synth,
};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

/// Frames rendered per step; note events fire at the start of each step.
const SUB_BLOCK: usize = 64;

pub struct PlayerState {
    events: Vec<Event>,
    pos_ticks: f64,
    playing: bool,
    tempo: f32,
    loop_end_tick: u32,
    sample_rate: f32,
    synth: Synth,
    scratch: [f32; SUB_BLOCK],
    /// Frames left of a chord preview; its notes are released at 0.
    audition_left: usize,
}

impl PlayerState {
    /// Fires the events inside the next frames, then moves the playhead and loops at the end.
    fn advance(&mut self, frames: usize) {
        let ticks_per_frame = self.tempo as f64 / 60.0 * PPQ as f64 / self.sample_rate as f64;
        let from = self.pos_ticks;
        let to = from + frames as f64 * ticks_per_frame;
        let range = schedule::range(&self.events, from as u32, to as u32);
        for ev in &self.events[range] {
            if ev.velocity > 0 {
                self.synth.note_on(ev.pitch, ev.velocity);
            } else {
                self.synth.note_off(ev.pitch);
            }
        }
        self.pos_ticks = to;
        if to >= self.loop_end_tick as f64 {
            self.pos_ticks = 0.0;
            self.synth.all_off();
        }
    }

    fn fill(&mut self, data: &mut [f32], channels: usize) {
        for block in data.chunks_mut(channels * SUB_BLOCK) {
            let frames = block.len() / channels;
            if self.playing {
                self.advance(frames);
            } else if self.audition_left > 0 {
                self.audition_left = self.audition_left.saturating_sub(frames);
                if self.audition_left == 0 {
                    self.synth.all_off();
                }
            }
            // Keeps rendering while stopped so released notes finish their tail.
            let scratch = &mut self.scratch[..frames];
            scratch.fill(0.0);
            self.synth.render(scratch);
            for (frame, sample) in block.chunks_mut(channels).zip(scratch.iter()) {
                frame.fill(*sample);
            }
        }
    }
}

pub struct Player {
    state: Arc<Mutex<PlayerState>>,
    _stream: cpal::Stream,
}

impl Player {
    pub fn new() -> Result<Self, String> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("no audio output device")?;
        let supported = device.default_output_config().map_err(|e| e.to_string())?;
        if supported.sample_format() != cpal::SampleFormat::F32 {
            return Err(format!(
                "unsupported output format {}",
                supported.sample_format()
            ));
        }
        let config = supported.config();
        let channels = (config.channels as usize).max(1);
        let sample_rate = config.sample_rate as f32;
        let state = Arc::new(Mutex::new(PlayerState {
            events: Vec::new(),
            pos_ticks: 0.0,
            playing: false,
            tempo: 120.0,
            loop_end_tick: 0,
            sample_rate,
            synth: Synth::new(sample_rate),
            scratch: [0.0; SUB_BLOCK],
            audition_left: 0,
        }));
        let audio_state = Arc::clone(&state);
        let stream = device
            .build_output_stream::<f32, _, _>(
                config,
                move |data: &mut [f32], _: &cpal::OutputCallbackInfo| match audio_state.try_lock() {
                    // Never wait for the UI thread here; a busy lock costs one silent block.
                    Ok(mut s) => s.fill(data, channels),
                    Err(_) => data.fill(0.0),
                },
                |err| eprintln!("audio stream error: {err}"),
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self {
            state,
            _stream: stream,
        })
    }

    fn lock(&self) -> MutexGuard<'_, PlayerState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn play(&self) {
        self.lock().playing = true;
    }

    /// Stops and rewinds to the start.
    pub fn stop(&self) {
        let mut s = self.lock();
        s.playing = false;
        s.pos_ticks = 0.0;
        s.synth.all_off();
    }

    pub fn playing(&self) -> bool {
        self.lock().playing
    }

    /// Sounds a chord for about a second unless the sequence is playing.
    pub fn audition(&self, pitches: &[u8]) {
        let mut s = self.lock();
        if s.playing {
            return;
        }
        s.synth.all_off();
        for &p in pitches {
            s.synth.note_on(p, 90);
        }
        s.audition_left = (s.sample_rate * 1.2) as usize;
    }

    pub fn playhead(&self) -> Option<u32> {
        let s = self.lock();
        s.playing.then_some(s.pos_ticks as u32)
    }

    /// Rebuilds events and tempo from the project; call after every note or tempo edit.
    pub fn load(&self, project: &Project) {
        // Built before locking so the audio thread waits only for the swap.
        let events = schedule::build_events(&project.notes);
        let mut s = self.lock();
        s.events = events;
        s.tempo = project.tempo;
        s.loop_end_tick = project.end_tick();
        // A note removed while sounding would otherwise hang.
        s.synth.all_off();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playhead_wraps_to_start_at_loop_end() {
        let mut s = PlayerState {
            events: Vec::new(),
            pos_ticks: 0.0,
            playing: true,
            tempo: 120.0,
            loop_end_tick: 480,
            sample_rate: 48_000.0,
            synth: Synth::new(48_000.0),
            scratch: [0.0; SUB_BLOCK],
            audition_left: 0,
        };
        // 120 BPM at 48 kHz is 0.02 ticks per frame.
        s.advance(12_000);
        assert!((s.pos_ticks - 240.0).abs() < 1e-6);
        s.advance(12_100);
        assert_eq!(s.pos_ticks, 0.0);
    }
}
