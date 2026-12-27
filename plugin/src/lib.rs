//! CHORDIA VST3: plays the edited note list as MIDI in sync with the host transport.
//!
//! The GUI thread owns the editor and publishes a tick-sorted event schedule through a triple
//! buffer; process() only reads it, so the audio thread never allocates or locks.

use chord_voicer_core::{
    PPQ, Project, midi,
    project::BAR,
    schedule::{self, Event},
};
use chord_voicer_ui::{Action, Editor};
use nice_plug::{
    context::gui::GuiContext,
    editor::dpi::LogicalSize,
    midi::{Channel, Key, VoiceID},
    params::persist::PersistentField,
    prelude::*,
};
use nice_plug_egui::{
    EguiEditor, EguiEditorState, EguiNiceSettings, NiceEguiApp, RepaintNotifier, create_egui_editor,
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
};

const WINDOW: LogicalSize<f32> = LogicalSize::new(1200.0, 760.0);
const RESIZE_HINT: ResizeHint =
    ResizeHint::resizable().with_min_logical_size(LogicalSize::new(800.0, 500.0));

#[derive(Clone, Default)]
pub struct Sched {
    pub events: Vec<Event>,
    /// Loop length in ticks, whole bars.
    pub end: u32,
}

impl Sched {
    pub fn from_project(p: &Project) -> Self {
        let end = p.end_tick().div_ceil(BAR).max(1) * BAR;
        Self {
            events: schedule::build_events(&p.notes),
            end,
        }
    }
}

#[derive(Params)]
struct VoicerParams {
    #[persist = "project"]
    project: ProjectField,
}

/// The persisted project. nice-plug's setState only deserializes and never calls activate(),
/// so a host state load republishes the schedule and flags the editor from here.
struct ProjectField {
    project: Mutex<Project>,
    shared: Arc<Shared>,
}

impl ProjectField {
    fn lock(&self) -> std::sync::LockResult<std::sync::MutexGuard<'_, Project>> {
        self.project.lock()
    }
}

impl<'a> PersistentField<'a, Project> for ProjectField {
    fn set(&self, mut new_value: Project) {
        new_value.sanitize();
        self.shared.publish(&new_value);
        if let Ok(mut p) = self.project.lock() {
            *p = new_value;
        }
        self.shared.loaded.store(true, Relaxed);
    }
    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&Project) -> R,
    {
        f(&self.project.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// GUI-side state shared by the plugin (activate) and the editor.
struct Shared {
    input: Mutex<triple_buffer::Input<Sched>>,
    playhead: AtomicU32,
    playing: AtomicBool,
    /// Set when the host loads a state, so an open editor reloads it.
    loaded: AtomicBool,
}

impl Shared {
    fn publish(&self, p: &Project) {
        if let Ok(mut i) = self.input.lock() {
            i.write(Sched::from_project(p));
        }
    }
}

pub struct ChordVoicer {
    params: Arc<VoicerParams>,
    shared: Arc<Shared>,
    output: triple_buffer::Output<Sched>,
    editor_state: Arc<EguiEditorState>,
    repaint: RepaintNotifier,
    editor: Option<VoicerEditor>,
    sample_rate: f32,
    player: Player,
}

impl Default for ChordVoicer {
    fn default() -> Self {
        let project = Project::new();
        let (input, output) = triple_buffer::triple_buffer(&Sched::from_project(&project));
        let shared = Arc::new(Shared {
            input: Mutex::new(input),
            playhead: AtomicU32::new(0),
            playing: AtomicBool::new(false),
            loaded: AtomicBool::new(false),
        });
        let params = Arc::new(VoicerParams {
            project: ProjectField {
                project: Mutex::new(project.clone()),
                shared: shared.clone(),
            },
        });
        Self {
            params: params.clone(),
            shared: shared.clone(),
            output,
            editor_state: EguiEditorState::from_size(WINDOW, 1.0),
            repaint: RepaintNotifier::new(),
            editor: Some(VoicerEditor {
                params,
                shared,
                editor: Editor::new(project),
                last: None,
            }),
            sample_rate: 44100.0,
            player: Player::default(),
        }
    }
}

impl Plugin for ChordVoicer {
    const NAME: &'static str = "CHORDIA";
    const VENDOR: &'static str = "EON Audio";
    const URL: &'static str = "https://github.com/EEF-SOWA/chordia";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    // Live only routes MIDI out of instruments, so expose a silent stereo output.
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: None,
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];
    // Live 12 refuses an instrument without an event input bus; incoming notes are ignored.
    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    const MIDI_OUTPUT: MidiConfig = MidiConfig::Basic;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type Editor = EguiEditor<VoicerEditor>;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        let editor = self.editor.take()?;
        create_egui_editor(
            self.editor_state.clone(),
            self.repaint.clone(),
            EguiNiceSettings::new().with_resize_hint(RESIZE_HINT),
            editor,
        )
    }

    fn activate(
        &mut self,
        _layout: &AudioIOLayout,
        config: &BufferConfig,
        _context: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.sample_rate = config.sample_rate;
        // Runs after a state load, so the restored project reaches the audio thread here.
        if let Ok(p) = self.params.project.lock() {
            self.shared.publish(&p);
        }
        true
    }

    fn reset(&mut self) {
        self.player.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        for ch in buffer.as_slice() {
            ch.fill(0.0);
        }
        let changed = self.output.update();
        let t = context.transport();
        let (playing, pos_beats, tempo) = (t.playing, t.pos_beats, t.tempo);
        let block = Block {
            playing,
            pos_ticks: pos_beats.map(|b| b * PPQ as f64),
            ticks_per_sample: tempo.unwrap_or(120.0) / 60.0 * PPQ as f64 / self.sample_rate as f64,
            samples: buffer.samples() as u32,
            sched_changed: changed,
        };
        let sched = self.output.peek_output_buffer();
        let mut send = |timing: u32, pitch: u8, velocity: u8| {
            let key = Key::Number(pitch);
            let (voice_id, channel) = (VoiceID::Wildcard, Channel::Number(0));
            let _ = context.try_send_event(if velocity > 0 {
                NoteEvent::NoteOn {
                    timing,
                    voice_id,
                    channel,
                    key,
                    velocity: velocity as f32 / 127.0,
                }
            } else {
                NoteEvent::NoteOff {
                    timing,
                    voice_id,
                    channel,
                    key,
                    velocity: 0.0,
                }
            });
        };
        let head = self.player.process(sched, &block, &mut send);
        self.shared.playing.store(playing, Relaxed);
        if let Some(h) = head {
            self.shared.playhead.store(h, Relaxed);
        }
        ProcessStatus::Normal
    }
}

/// Transport snapshot for one block.
pub struct Block {
    pub playing: bool,
    pub pos_ticks: Option<f64>,
    pub ticks_per_sample: f64,
    pub samples: u32,
    pub sched_changed: bool,
}

/// Host position -> note events, looping the project. Pure so it can be tested without a host.
pub struct Player {
    active: [bool; 128],
    /// Tick where the next block should start if the transport runs on without a jump.
    expected: Option<f64>,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            active: [false; 128],
            expected: None,
        }
    }
}

impl Player {
    /// Keeps `active`: with no expected position the next block counts as a jump and releases
    /// every held note, since reset() itself cannot send events.
    pub fn reset(&mut self) {
        self.expected = None;
    }

    fn all_off(&mut self, timing: u32, send: &mut impl FnMut(u32, u8, u8)) {
        for (pitch, on) in self.active.iter_mut().enumerate() {
            if *on {
                send(timing, pitch as u8, 0);
                *on = false;
            }
        }
    }

    /// Returns the playhead tick within the loop when playing.
    pub fn process(
        &mut self,
        sched: &Sched,
        b: &Block,
        send: &mut impl FnMut(u32, u8, u8),
    ) -> Option<u32> {
        let (true, Some(start)) = (b.playing, b.pos_ticks) else {
            self.all_off(0, send);
            self.expected = None;
            return None;
        };
        // Seek, host loop or a new schedule: release everything so no note can hang.
        let jumped = self.expected.is_none_or(|e| (e - start).abs() > 1.0);
        if jumped || b.sched_changed {
            self.all_off(0, send);
        }
        // Cover ticks from where the last block ended: host positions jitter by fractions of a tick,
        // so starting at the host position could play a boundary event twice or not at all.
        // Timing still follows the host position, so the two clocks cannot drift apart.
        let begin = match self.expected {
            Some(e) if !jumped => e,
            _ => start,
        };
        let block_end = start + b.ticks_per_sample * b.samples as f64;
        self.expected = Some(block_end);
        // Count-in before tick 0 plays nothing; the song starts at the sample where it crosses 0.
        let begin = begin.max(0.0);
        let end = sched.end.max(1) as f64;
        let mut from = begin % end;
        // Ticks from the block start; slightly negative when the last block ended before it.
        let mut offset = begin - start;
        let mut remaining = block_end - begin;
        // At most two passes per block unless the loop is shorter than a block.
        for _ in 0..8 {
            if remaining <= 0.0 {
                break;
            }
            let span = remaining.min(end - from);
            // Note-offs sit at the loop end tick. Include it when the pass reaches the end, since a
            // block that ends exactly there never wraps and so never sends the wrap's all-off.
            let hi = if from + span >= end {
                sched.end + 1
            } else {
                (from + span).ceil() as u32
            };
            let lo = from.ceil() as u32;
            // On a jump, start mid-note is skipped: only onsets inside the block play.
            for ev in &sched.events[schedule::range(&sched.events, lo, hi)] {
                let timing = ((offset + (ev.tick as f64 - from)) / b.ticks_per_sample) as u32;
                let timing = timing.min(b.samples.saturating_sub(1));
                let i = (ev.pitch & 127) as usize;
                if ev.velocity == 0 {
                    if self.active[i] {
                        send(timing, ev.pitch, 0);
                        self.active[i] = false;
                    }
                } else {
                    if self.active[i] {
                        send(timing, ev.pitch, 0);
                    }
                    send(timing, ev.pitch, ev.velocity);
                    self.active[i] = true;
                }
            }
            remaining -= span;
            offset += span;
            if remaining > 0.0 {
                let timing =
                    ((offset / b.ticks_per_sample) as u32).min(b.samples.saturating_sub(1));
                self.all_off(timing, send);
            }
            from = 0.0;
        }
        Some((start.max(0.0) % end) as u32)
    }
}

impl Vst3Plugin for ChordVoicer {
    const VST3_CLASS_ID: [u8; 16] = *b"EonChordVoicer01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Tools];
}

nice_export_vst3!(ChordVoicer);

pub struct VoicerEditor {
    params: Arc<VoicerParams>,
    shared: Arc<Shared>,
    editor: Editor,
    last: Option<Project>,
}

impl NiceEguiApp for VoicerEditor {
    fn build(
        &mut self,
        _egui_ctx: egui::Context,
        _gui: GuiContext,
        _frame: &mut nice_plug_egui::Frame,
    ) -> Result<(), nice_plug_egui::baseview::HandlerError> {
        // The host may have loaded a different state while the window was closed.
        self.shared.loaded.store(false, Relaxed);
        if let Ok(p) = self.params.project.lock()
            && self.last.as_ref() != Some(&*p)
        {
            self.editor = Editor::new(p.clone());
            self.last = Some(p.clone());
        }
        Ok(())
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut nice_plug_egui::Frame) {
        // The host loaded a state while the window was open: show it instead of the old edit.
        if self.shared.loaded.swap(false, Relaxed)
            && let Ok(p) = self.params.project.lock()
        {
            self.editor = Editor::new(p.clone());
            self.last = Some(p.clone());
        }
        let playing = self.shared.playing.load(Relaxed);
        self.editor.playing = playing;
        self.editor.playhead = playing.then(|| self.shared.playhead.load(Relaxed));
        for action in self.editor.show(ui) {
            match action {
                Action::ExportMidi => {
                    save_file("MIDI", "mid", &midi::export_smf(&self.editor.project))
                }
                Action::Save => save_file(
                    "CHORDIA project",
                    "json",
                    self.editor.project.to_json().as_bytes(),
                ),
                Action::ImportMidi => {
                    if let Some(bytes) = open_file("MIDI", &["mid", "midi"])
                        && let Ok((notes, tempo)) = midi::import_smf(&bytes)
                    {
                        self.editor.history.push(&self.editor.project);
                        let p = &mut self.editor.project;
                        p.chart.clear();
                        p.notes = notes;
                        p.next_id = p.notes.iter().map(|n| n.id).max().unwrap_or(0);
                        if let Some(t) = tempo {
                            p.tempo = t;
                        }
                    }
                }
                Action::Open => {
                    if let Some(p) = open_file("CHORDIA project", &["json"])
                        .and_then(|b| Project::from_json(&String::from_utf8_lossy(&b)).ok())
                    {
                        self.editor.history.push(&self.editor.project);
                        self.editor.project = p;
                    }
                }
                // Transport belongs to the host; schedule sync happens below for every change.
                Action::Play
                | Action::Stop
                | Action::NotesChanged
                | Action::Audition(_)
                | Action::ImportAudio
                | Action::AnalyzeUrl(_)
                | Action::LoadSoundFont
                | Action::SetSound(_)
                | Action::Resplit => {}
            }
        }
        if self.last.as_ref() != Some(&self.editor.project) {
            if let Ok(mut p) = self.params.project.lock() {
                *p = self.editor.project.clone();
            }
            self.shared.publish(&self.editor.project);
            self.last = Some(self.editor.project.clone());
        }
        if playing {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
        }
    }
}

fn save_file(name: &str, ext: &str, bytes: &[u8]) {
    if let Some(path) = rfd::FileDialog::new()
        .add_filter(name, &[ext])
        .set_file_name(format!("chordia.{ext}"))
        .save_file()
    {
        let _ = std::fs::write(path, bytes);
    }
}

fn open_file(name: &str, exts: &[&str]) -> Option<Vec<u8>> {
    rfd::FileDialog::new()
        .add_filter(name, exts)
        .pick_file()
        .and_then(|p| std::fs::read(p).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sched() -> Sched {
        // One bar loop: note 60 on 0..480, note 60 again 480..960 (repeated pitch).
        let ev = |tick, velocity| Event {
            tick,
            pitch: 60,
            velocity,
        };
        Sched {
            events: vec![ev(0, 90), ev(480, 0), ev(480, 90), ev(960, 0)],
            end: BAR,
        }
    }

    fn run(
        p: &mut Player,
        s: &Sched,
        start: f64,
        tps: f64,
        n: u32,
        playing: bool,
    ) -> Vec<(u32, u8, u8)> {
        let mut out = vec![];
        let b = Block {
            playing,
            pos_ticks: Some(start),
            ticks_per_sample: tps,
            samples: n,
            sched_changed: false,
        };
        p.process(s, &b, &mut |t, k, v| out.push((t, k, v)));
        out
    }

    #[test]
    fn repeated_pitch_sends_off_before_on() {
        let (mut p, s) = (Player::default(), sched());
        let out = run(&mut p, &s, 0.0, 1.0, 600, true);
        assert_eq!(out, vec![(0, 60, 90), (480, 60, 0), (480, 60, 90)]);
    }

    #[test]
    fn stop_and_seek_release_held_notes() {
        let (mut p, s) = (Player::default(), sched());
        run(&mut p, &s, 0.0, 1.0, 100, true);
        assert_eq!(run(&mut p, &s, 100.0, 1.0, 100, false), vec![(0, 60, 0)]);
        run(&mut p, &s, 0.0, 1.0, 100, true);
        // Jump to tick 1500: held note released, nothing new starts there.
        assert_eq!(run(&mut p, &s, 1500.0, 1.0, 100, true), vec![(0, 60, 0)]);
    }

    #[test]
    fn loop_wrap_releases_and_restarts() {
        let (mut p, s) = (Player::default(), sched());
        run(&mut p, &s, 1800.0, 1.0, 1, true);
        let out = run(&mut p, &s, 1801.0, 1.0, 200, true);
        // Wrap at sample 119: loop start retriggers the first note.
        assert_eq!(out, vec![(119, 60, 90)]);
        assert!(p.active[60]);
    }

    #[test]
    fn host_state_load_reaches_audio_thread_and_editor() {
        let mut plugin = ChordVoicer::default();
        plugin.output.update();
        let mut p = Project::new();
        p.notes.truncate(1);
        let want = Sched::from_project(&p).events;
        PersistentField::set(&plugin.params.project, p);
        assert!(plugin.output.update());
        assert_eq!(plugin.output.peek_output_buffer().events, want);
        assert!(plugin.shared.loaded.load(Relaxed));
    }

    #[test]
    fn sub_tick_host_jitter_neither_repeats_nor_drops_events() {
        let s = sched();
        // Block ends past tick 480; the host then reports a start just before it.
        let mut p = Player::default();
        run(&mut p, &s, 0.0, 0.5, 961, true);
        assert!(run(&mut p, &s, 479.9, 0.5, 100, true).is_empty());
        // Block ends before tick 480; the host then reports a start just after it.
        let mut p = Player::default();
        run(&mut p, &s, 0.0, 0.5, 959, true);
        let out = run(&mut p, &s, 480.2, 0.5, 100, true);
        assert_eq!(out, vec![(0, 60, 0), (0, 60, 90)]);
    }

    #[test]
    fn timing_follows_host_clock_without_drift() {
        // Host clock runs 0.1% fast against the sample count; events must stay on the host grid.
        let (mut p, s) = (Player::default(), sched());
        let mut pos = 0.0;
        let mut hits = vec![];
        for _ in 0..2000 {
            // Note-offs count too: a false jump would release held notes off the grid.
            for (t, _, _) in run(&mut p, &s, pos, 1.0, 64, true) {
                hits.push(pos + t as f64);
            }
            pos += 64.0 * 1.001;
        }
        assert!(hits.len() > 100);
        for h in hits {
            let off = h % 480.0;
            assert!(off.min(480.0 - off) < 2.0, "event at {h} drifted {off}");
        }
    }

    #[test]
    fn block_ending_on_loop_end_releases_last_notes() {
        let ev = |tick, pitch, velocity| Event {
            tick,
            pitch,
            velocity,
        };
        let s = Sched {
            events: vec![
                ev(0, 64, 90),
                ev(960, 64, 0),
                ev(960, 60, 90),
                ev(1920, 60, 0),
            ],
            end: BAR,
        };
        let mut p = Player::default();
        run(&mut p, &s, 0.0, 1.0, 960, true);
        assert_eq!(
            run(&mut p, &s, 960.0, 1.0, 960, true),
            vec![(0, 64, 0), (0, 60, 90), (959, 60, 0)]
        );
        assert_eq!(run(&mut p, &s, 1920.0, 1.0, 960, true), vec![(0, 64, 90)]);
    }

    #[test]
    fn reset_releases_held_notes_on_next_block() {
        let (mut p, s) = (Player::default(), sched());
        run(&mut p, &s, 0.0, 1.0, 100, true);
        p.reset();
        assert_eq!(run(&mut p, &s, 100.0, 1.0, 100, true), vec![(0, 60, 0)]);
    }

    #[test]
    fn count_in_waits_for_tick_zero() {
        let (mut p, s) = (Player::default(), sched());
        for start in [-300.0, -200.0, -100.0] {
            assert!(run(&mut p, &s, start, 1.0, 100, true).is_empty());
        }
        assert!(run(&mut p, &s, -50.0, 1.0, 100, false).is_empty());
        let mut p = Player::default();
        run(&mut p, &s, -150.0, 1.0, 100, true);
        assert_eq!(run(&mut p, &s, -50.0, 1.0, 100, true), vec![(50, 60, 90)]);
    }

    #[test]
    fn no_hanging_notes_over_many_blocks() {
        let (mut p, s) = (Player::default(), sched());
        let mut on = 0i32;
        let mut pos = 0.0;
        for _ in 0..500 {
            for (_, _, v) in run(&mut p, &s, pos, 0.37, 64, true) {
                on += if v > 0 { 1 } else { -1 };
            }
            pos += 0.37 * 64.0;
        }
        for (_, _, v) in run(&mut p, &s, pos, 0.37, 64, false) {
            on += if v > 0 { 1 } else { -1 };
        }
        assert_eq!(on, 0);
    }
}
