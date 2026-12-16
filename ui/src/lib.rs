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
            self.toolbar(ui, &mut out);
            self.chart_rows(ui, &mut out);
            self.roll_tools(ui);
            self.chord_lane(ui, &mut out);
            let gap = ui.spacing().item_spacing.y;
            let roll_h = (ui.available_height() - roll::VEL_H - 2.0 * gap).max(120.0);
            self.roll_area(ui, &mut out, roll_h);
            self.velocity_lane(ui, &mut out);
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
