//! Desktop app shell: hosts the editor, runs its actions and keeps the audio player in sync.
use chord_voicer_core::{Project, midi};
use chord_voicer_ui::{Action, Editor};

use crate::{audio::Player, files};

const MIDI_LABEL: &str = "MIDI";
const PROJECT_LABEL: &str = "Chord Voicer project";

fn start_player() -> Option<Player> {
    match Player::new() {
        Ok(player) => Some(player),
        Err(err) => {
            eprintln!("audio disabled: {err}");
            None
        }
    }
}

pub struct App {
    editor: Editor,
    /// None when there is no audio device; the editor still works without sound.
    player: Option<Player>,
}

impl App {
    pub fn new() -> Self {
        // Browsers only allow audio after a user gesture, so the web player starts on the first Play.
        let player = if cfg!(target_arch = "wasm32") {
            None
        } else {
            start_player()
        };
        let app = Self {
            editor: Editor::new(Project::new()),
            player,
        };
        app.load_player();
        app
    }

    fn load_player(&self) {
        if let Some(player) = &self.player {
            player.load(&self.editor.project);
        }
    }

    fn handle(&mut self, action: Action) {
        match action {
            Action::Play => {
                if self.player.is_none() && cfg!(target_arch = "wasm32") {
                    self.player = start_player();
                    self.load_player();
                }
                if let Some(player) = &self.player {
                    player.play();
                }
            }
            Action::Stop => {
                if let Some(player) = &self.player {
                    player.stop();
                }
            }
            Action::NotesChanged => self.load_player(),
            Action::ExportMidi => {
                files::save(
                    "chord-voicer.mid",
                    MIDI_LABEL,
                    "mid",
                    &midi::export_smf(&self.editor.project),
                );
            }
            Action::ImportMidi => self.import_midi(),
            Action::Save => {
                let json = self.editor.project.to_json();
                files::save("chord-voicer.json", PROJECT_LABEL, "json", json.as_bytes());
            }
            Action::Open => self.open_project(),
        }
    }

    fn import_midi(&mut self) {
        if let Some(bytes) = files::open(MIDI_LABEL, &["mid", "midi"]) {
            self.import_midi_bytes(&bytes);
        }
    }

    fn import_midi_bytes(&mut self, bytes: &[u8]) {
        let (mut notes, tempo) = match midi::import_smf(bytes) {
            Ok(imported) => imported,
            Err(err) => {
                eprintln!("import midi: {err}");
                return;
            }
        };
        self.editor.history.push(&self.editor.project);
        let project = &mut self.editor.project;
        for note in &mut notes {
            note.id = project.alloc_id();
        }
        project.notes = notes;
        if let Some(tempo) = tempo {
            project.tempo = tempo;
        }
        project.chart.clear();
        self.load_player();
    }

    fn open_project(&mut self) {
        if let Some(bytes) = files::open(PROJECT_LABEL, &["json"]) {
            self.open_project_bytes(&bytes);
        }
    }

    fn open_project_bytes(&mut self, bytes: &[u8]) {
        let loaded = std::str::from_utf8(bytes)
            .map_err(|e| e.to_string())
            .and_then(Project::from_json);
        match loaded {
            Ok(project) => {
                self.editor.history.push(&self.editor.project);
                self.editor.project = project;
                self.load_player();
            }
            Err(err) => eprintln!("open project: {err}"),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        #[cfg(target_arch = "wasm32")]
        if let Some((label, bytes)) = files::take_picked() {
            if label == MIDI_LABEL {
                self.import_midi_bytes(&bytes);
            } else {
                self.open_project_bytes(&bytes);
            }
        }
        if let Some(player) = &self.player {
            self.editor.playing = player.playing();
            self.editor.playhead = player.playhead();
        }
        for action in self.editor.show(ui) {
            self.handle(action);
        }
        if self.player.as_ref().is_some_and(|player| player.playing()) {
            ui.ctx().request_repaint();
        }
    }
}
