//! Desktop audio output: plays the project's note events through the preview synth on a cpal stream.
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chord_voicer_core::{
    PPQ, Project,
    schedule::{self, Event},
    synth::Synth,
};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};

use crate::song::Recording;

/// Frames rendered per step; note events fire at the start of each step.
const SUB_BLOCK: usize = 64;

/// Sound source: the built-in preview synth or a loaded SoundFont.
#[allow(clippy::large_enum_variant)] // one Voice per player, so the size gap costs nothing
enum Voice {
    Builtin(Synth),
    Sf2(Box<Synthesizer>),
}

impl Voice {
    fn note_on(&mut self, pitch: u8, velocity: u8) {
        match self {
            Voice::Builtin(s) => s.note_on(pitch, velocity),
            Voice::Sf2(s) => s.note_on(0, pitch.into(), velocity.into()),
        }
    }
    fn note_off(&mut self, pitch: u8) {
        match self {
            Voice::Builtin(s) => s.note_off(pitch),
            Voice::Sf2(s) => s.note_off(0, pitch.into()),
        }
    }
    fn all_off(&mut self) {
        match self {
            Voice::Builtin(s) => s.all_off(),
            Voice::Sf2(s) => s.note_off_all(false),
        }
    }
    /// Renders one stereo block into left/right (both cleared first).
    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        match self {
            Voice::Builtin(s) => {
                s.render(left);
                right.copy_from_slice(left);
            }
            Voice::Sf2(s) => s.render(left, right),
        }
    }
}

pub struct PlayerState {
    events: Vec<Event>,
    recording: Option<Recording>,
    original_frame: Option<f64>,
    pos_ticks: f64,
    playing: bool,
    tempo: f32,
    loop_end_tick: u32,
    sample_rate: f32,
    synth: Voice,
    left: [f32; SUB_BLOCK],
    right: [f32; SUB_BLOCK],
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
        // With the original playing, the song clock owns the playhead; a wrap here would replay
        // bar 1 until mix_original moved it back past the end.
        if to >= self.loop_end_tick as f64 && self.original_frame.is_none() {
            self.pos_ticks = 0.0;
            self.synth.all_off();
        }
    }

    /// Adds the original recording on top of the chord notes and moves the playhead to the song time.
    fn mix_original(&mut self, data: &mut [f32], channels: usize, mut pos: f64) {
        // Silence instead of a panic if the recording is removed mid-playback.
        let Some(recording) = self.recording.as_ref() else {
            self.rewind();
            return;
        };
        let step = f64::from(recording.rate) / f64::from(self.sample_rate);
        for frame in data.chunks_exact_mut(channels) {
            let index = pos as usize;
            let sample = recording.samples.get(index).map_or(0.0, |&a| {
                let b = recording.samples.get(index + 1).copied().unwrap_or(a);
                a + (b - a) * pos.fract() as f32
            });
            for out in frame.iter_mut() {
                *out = (*out + sample).clamp(-1.0, 1.0);
            }
            pos += step;
        }
        if pos >= recording.samples.len() as f64 {
            self.rewind();
            return;
        }
        // Derived from the audio position so a tempo change mid-play cannot drift from the song.
        let seconds = pos / f64::from(recording.rate) - f64::from(recording.downbeat);
        self.original_frame = Some(pos);
        self.pos_ticks = seconds * f64::from(self.tempo) / 60.0 * f64::from(PPQ);
    }

    fn rewind(&mut self) {
        self.playing = false;
        self.pos_ticks = 0.0;
        self.original_frame = None;
        self.audition_left = 0;
        self.synth.all_off();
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
            let (left, right) = (&mut self.left[..frames], &mut self.right[..frames]);
            self.synth.render(left, right);
            for (i, frame) in block.chunks_mut(channels).enumerate() {
                if channels == 1 {
                    frame[0] = 0.5 * (left[i] + right[i]);
                } else {
                    frame.fill(left[i]);
                    frame[1] = right[i];
                }
            }
        }
        if let Some(pos) = self.original_frame {
            self.mix_original(data, channels, pos);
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
            recording: None,
            original_frame: None,
            pos_ticks: 0.0,
            playing: false,
            tempo: 120.0,
            loop_end_tick: 0,
            sample_rate,
            synth: Voice::Builtin(Synth::new(sample_rate)),
            left: [0.0; SUB_BLOCK],
            right: [0.0; SUB_BLOCK],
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

    pub fn play(&self, original: bool) {
        let mut s = self.lock();
        s.rewind();
        if original {
            s.original_frame = s
                .recording
                .as_ref()
                .map(|recording| f64::from(recording.downbeat) * f64::from(recording.rate));
        }
        s.playing = true;
    }

    /// Recordings above the output rate are resampled here, since mix_original's linear interpolation would alias them.
    pub fn set_recording(&self, mut recording: Option<Recording>) {
        let out_rate = self.lock().sample_rate as u32;
        if let Some(r) = recording.as_mut().filter(|r| r.rate > out_rate) {
            r.samples = chord_voicer_transcribe::resample(&r.samples, r.rate, out_rate);
            r.rate = out_rate;
        }
        let old = std::mem::replace(&mut self.lock().recording, recording);
        drop(old);
    }

    /// Moves bar 1 of the recording; takes effect on the next Play.
    pub fn set_downbeat(&self, downbeat: f32) {
        if let Some(recording) = &mut self.lock().recording {
            recording.downbeat = downbeat;
        }
    }

    /// Stops and rewinds to the start.
    pub fn stop(&self) {
        self.lock().rewind();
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

    /// Plays through this SoundFont (first preset unless one is chosen with set_preset); returns its preset names.
    pub fn load_sf2(&self, bytes: &[u8]) -> Result<Vec<(i32, i32, String)>, String> {
        let font = Arc::new(SoundFont::new(&mut &bytes[..]).map_err(|e| format!("{e:?}"))?);
        let mut presets: Vec<(i32, i32, String)> = font
            .get_presets()
            .iter()
            .map(|p| {
                (
                    p.get_bank_number(),
                    p.get_patch_number(),
                    p.get_name().to_string(),
                )
            })
            .collect();
        presets.sort();
        // Built before locking: parsing and voice setup must not stall the audio thread.
        let sample_rate = self.lock().sample_rate as i32;
        let mut synth = Synthesizer::new(&font, &SynthesizerSettings::new(sample_rate))
            .map_err(|e| format!("{e:?}"))?;
        if let Some(&(bank, patch, _)) = presets.first() {
            select(&mut synth, bank, patch);
        }
        // The old voice is dropped after unlocking so freeing its samples never blocks audio.
        let old = std::mem::replace(&mut self.lock().synth, Voice::Sf2(Box::new(synth)));
        drop(old);
        Ok(presets)
    }

    pub fn set_preset(&self, bank: i32, patch: i32) {
        let mut s = self.lock();
        s.synth.all_off();
        if let Voice::Sf2(synth) = &mut s.synth {
            select(synth, bank, patch);
        }
    }

    /// Back to the built-in synth.
    pub fn use_builtin(&self) {
        let sample_rate = self.lock().sample_rate;
        // The SoundFont is freed after unlocking so a large one never blocks audio.
        let old = std::mem::replace(
            &mut self.lock().synth,
            Voice::Builtin(Synth::new(sample_rate)),
        );
        drop(old);
    }
}

/// Bank select + program change on channel 0.
fn select(synth: &mut Synthesizer, bank: i32, patch: i32) {
    synth.process_midi_message(0, 0xB0, 0x00, bank);
    synth.process_midi_message(0, 0xC0, patch, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_audio_starts_at_downbeat_and_stops_at_eof() {
        let mut s = state();
        s.sample_rate = 8.0;
        s.recording = Some(Recording {
            samples: vec![0.0, 0.25, 0.5, 1.0],
            rate: 4,
            downbeat: 0.5,
        });
        let recording = s.recording.as_ref().unwrap();
        s.original_frame = Some(f64::from(recording.downbeat) * f64::from(recording.rate));
        let mut block = [0.0; 4];
        s.fill(&mut block, 2);
        assert_eq!(block, [0.5, 0.5, 0.75, 0.75]);
        assert_eq!(s.pos_ticks, 240.0);

        let mut tail = [0.0; 3];
        s.fill(&mut tail, 1);
        assert_eq!(tail, [1.0, 1.0, 0.0]);
        assert!(!s.playing);
        assert_eq!(s.pos_ticks, 0.0);
        assert_eq!(s.original_frame, None);
    }

    #[test]
    fn missing_recording_stops_original_playback() {
        let mut s = state();
        s.original_frame = Some(0.0);
        let mut block = [0.5; 4];
        s.fill(&mut block, 2);
        assert!(!s.playing);
        assert_eq!(s.original_frame, None);
    }

    #[test]
    fn tempo_change_keeps_playhead_on_song_time() {
        let mut s = state();
        s.sample_rate = 8.0;
        s.recording = Some(Recording {
            samples: vec![0.0; 16],
            rate: 8,
            downbeat: 0.0,
        });
        s.original_frame = Some(0.0);
        s.fill(&mut [0.0; 4], 1);
        s.tempo = 60.0;
        s.fill(&mut [0.0; 4], 1);
        // One second of audio at 60 BPM is one beat.
        assert_eq!(s.pos_ticks, 480.0);
    }

    #[test]
    fn playhead_wraps_to_start_at_loop_end() {
        let mut s = state();
        // 120 BPM at 48 kHz is 0.02 ticks per frame.
        s.advance(12_000);
        assert!((s.pos_ticks - 240.0).abs() < 1e-6);
        s.advance(12_100);
        assert_eq!(s.pos_ticks, 0.0);
    }

    #[test]
    fn original_playback_runs_past_loop_end_without_wrapping() {
        let mut s = state();
        s.original_frame = Some(0.0);
        s.pos_ticks = 470.0;
        s.advance(1_000);
        assert!((s.pos_ticks - 490.0).abs() < 1e-6);
    }

    fn state() -> PlayerState {
        PlayerState {
            events: Vec::new(),
            recording: None,
            original_frame: None,
            pos_ticks: 0.0,
            playing: true,
            tempo: 120.0,
            loop_end_tick: 480,
            sample_rate: 48_000.0,
            synth: Voice::Builtin(Synth::new(48_000.0)),
            left: [0.0; SUB_BLOCK],
            right: [0.0; SUB_BLOCK],
            audition_left: 0,
        }
    }
}
