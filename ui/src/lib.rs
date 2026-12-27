//! egui editor shared by the desktop/web app and the plugin. OWNER: ui agent.
use std::collections::HashSet;

use chord_voicer_core::{
    History, Project,
    generate::{Key, Style},
    voicing::Voicing,
};

mod panels;
mod roll;
mod theme;

/// Requests the host (app or plugin) must carry out.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Play,
    Stop,
    ExportMidi,
    ImportMidi,
    Save,
    Open,
    /** notes changed; host should rebuild its schedule */
    NotesChanged,
    /// Sound these MIDI pitches briefly (chord preview); ignored while playing.
    Audition(Vec<u8>),
    /// Pick an audio file and transcribe its chords into the chart.
    ImportAudio,
    /// Download a song link and transcribe its chords into the chart.
    AnalyzeUrl(String),
    /// Pick an .sf2 file for playback.
    LoadSoundFont,
    /// Play with sound index (0 = built-in synth, n = SoundFont preset n-1).
    SetSound(usize),
    /// Re-split the analyzed song into the chart at the current tempo and Editor::downbeat.
    Resplit,
}

pub struct Editor {
    pub project: Project,
    pub history: History,
    /// Playhead tick set by the host each frame, None when stopped.
    pub playhead: Option<u32>,
    pub playing: bool,
    /// Host supports audio transcription; shows the Song row.
    pub song_import: bool,
    /// Original audio playback option, available after analysis.
    pub play_original: Option<bool>,
    /// Seconds into the analyzed song where bar 1 starts; None until a song is analyzed.
    pub downbeat: Option<f32>,
    /// Progress or error text of the last song analysis, set by the host.
    pub analysis_status: Option<String>,
    /// Playback sounds offered by the host ("Built-in" first); None hides the sound picker.
    pub sounds: Option<Vec<String>>,
    /// Index into sounds of the current one.
    pub sound: usize,
    url_buf: String,
    /// Recent Tap button times in seconds.
    taps: Vec<f64>,
    sel: HashSet<u64>,
    view: roll::View,
    chart_buf: String,
    chart_focused: bool,
    chart_errors: Vec<String>,
    bars: usize,
    seed: u64,
    /// Voicing options of the chord cell last clicked: slot index and options.
    alts: Option<(usize, Vec<Voicing>)>,
    /// Suggestions with the key, style and last chord they were made for.
    sugg: Option<(Key, Style, Option<String>, Vec<String>)>,
}

/// Editors shorter than this use lower control rows, so the roll keeps its share.
const COMPACT_BELOW: f32 = 640.0;

/// Splits the height below the chord lane into roll and velocity lane; the roll gets priority.
fn lane_heights(free: f32) -> (f32, f32) {
    let vel = if free < 300.0 { 40.0 } else { 64.0 };
    ((free - vel).max(96.0), vel)
}

impl Editor {
    pub fn new(project: Project) -> Self {
        Self {
            project,
            history: History::default(),
            playhead: None,
            playing: false,
            song_import: false,
            play_original: None,
            downbeat: None,
            analysis_status: None,
            sounds: None,
            sound: 0,
            url_buf: String::new(),
            taps: Vec::new(),
            sel: HashSet::new(),
            view: roll::View::default(),
            chart_buf: String::new(),
            chart_focused: false,
            chart_errors: Vec::new(),
            bars: 8,
            seed: 1,
            alts: None,
            sugg: None,
        }
    }

    /// Draw the whole editor into ui and return host actions.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Vec<Action> {
        theme::ensure(ui.ctx());
        let mut out = Vec::new();
        self.prune_selection();
        self.edit_keys(ui, &mut out);
        // The hosts hand over a bare root ui, so the editor paints its own background and margin.
        egui::Frame::central_panel(ui.style()).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            if ui.available_height() < COMPACT_BELOW {
                ui.spacing_mut().interact_size.y = 28.0;
                ui.spacing_mut().button_padding.x = 8.0;
            }
            self.toolbar(ui, &mut out);
            self.chart_rows(ui, &mut out);
            self.roll_tools(ui, &mut out);
            self.chord_lane(ui, &mut out);
            let free = ui.available_height() - ui.spacing().item_spacing.y;
            let (roll_h, vel_h) = lane_heights(free);
            self.roll_area(ui, &mut out, roll_h);
            self.velocity_lane(ui, &mut out, vel_h);
        });
        out
    }

    pub(crate) fn toggle_play(&mut self, out: &mut Vec<Action>) {
        self.playing = !self.playing;
        out.push(if self.playing {
            Action::Play
        } else {
            Action::Stop
        });
    }

    /// Undo or redo one step; the notes may change, so the host rebuilds its schedule.
    pub(crate) fn history_step(&mut self, redo: bool, out: &mut Vec<Action>) {
        let moved = if redo {
            self.history.redo(&mut self.project)
        } else {
            self.history.undo(&mut self.project)
        };
        if moved {
            self.chart_errors.clear();
            self.alts = None;
            out.push(Action::NotesChanged);
        }
    }

    /// Drop selected ids whose notes no longer exist (after undo, revoice or chart edits).
    fn prune_selection(&mut self) {
        if self.sel.is_empty() {
            return;
        }
        let ids: HashSet<u64> = self.project.notes.iter().map(|n| n.id).collect();
        self.sel.retain(|id| ids.contains(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roll_keeps_priority_over_the_velocity_lane() {
        assert_eq!(lane_heights(500.0), (436.0, 64.0));
        assert_eq!(lane_heights(200.0), (160.0, 40.0));
        assert_eq!(lane_heights(50.0), (96.0, 40.0));
    }

    /// Default app and plugin windows and the plugin's minimum size.
    #[test]
    fn editor_fits_its_windows() {
        for (w, h, app) in [
            (1280.0, 820.0, true),
            (1200.0, 760.0, false),
            (800.0, 500.0, false),
        ] {
            let mut editor = Editor::new(Project::new());
            editor.song_import = app;
            editor.sounds = app.then(|| vec!["Built-in".into()]);
            let ctx = egui::Context::default();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            for _ in 0..3 {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let mut used = egui::Rect::NOTHING;
                let out = ctx.run_ui(input, |ui| {
                    editor.show(ui);
                    used = ui.min_rect();
                });
                out.drop_without_applying_deltas();
                assert!(screen.expand(0.5).contains_rect(used), "{w}x{h}: {used:?}");
            }
        }
    }
}
