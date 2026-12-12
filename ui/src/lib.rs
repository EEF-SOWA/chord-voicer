//! egui editor shared by the desktop/web app and the plugin. OWNER: ui agent.
use chord_voicer_core::{History, Project};

/// Requests the host (app or plugin) must carry out.
#[derive(Clone, Debug, PartialEq)]
pub enum Action { Play, Stop, ExportMidi, ImportMidi, Save, Open, /** notes changed; host should rebuild its schedule */ NotesChanged }

pub struct Editor {
    pub project: Project,
    pub history: History,
    /// Playhead tick set by the host each frame, None when stopped.
    pub playhead: Option<u32>,
    pub playing: bool,
}

impl Editor {
    pub fn new(project: Project) -> Self { Self { project, history: History::default(), playhead: None, playing: false } }
    /// Draw the whole editor into ui and return host actions.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Vec<Action> { let _ = ui; todo!() }
}
