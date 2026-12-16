//! Desktop app shell: hosts the editor, runs its actions and keeps the audio player in sync.
use chord_voicer_core::{Project, midi};
use chord_voicer_transcribe as tr;
use chord_voicer_ui::{Action, Editor};

use crate::{audio::Player, files, song};

const MIDI_LABEL: &str = "MIDI";
const PROJECT_LABEL: &str = "Chord Voicer project";
const AUDIO_LABEL: &str = "Audio";
const SF2_LABEL: &str = "SoundFont";

/// Last loaded SoundFont, reloaded at startup.
#[cfg(not(target_arch = "wasm32"))]
fn saved_sf2() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        std::path::PathBuf::from(home).join("Library/Application Support/Chord Voicer/default.sf2"),
    )
}

type Analysis = Result<song::Analysis, String>;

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
    recording: Option<song::Recording>,
    /// Chord segments of the analyzed song, for Re-split chart.
    segments: Vec<tr::Segment>,
    /// Presets (bank, patch, name) of the loaded SoundFont; editor.sounds lists "Built-in" then these.
    presets: Vec<(i32, i32, String)>,
    /// Song analysis running on a worker thread (desktop).
    #[cfg(not(target_arch = "wasm32"))]
    job: Option<std::sync::mpsc::Receiver<Analysis>>,
    /// The analyzed song's file, saved with the project so Open brings back Original audio (desktop).
    #[cfg(not(target_arch = "wasm32"))]
    audio_path: Option<std::path::PathBuf>,
    /// The file the running analysis came from; it becomes audio_path when the analysis succeeds.
    #[cfg(not(target_arch = "wasm32"))]
    next_audio: Option<std::path::PathBuf>,
    /// A ?song=<id> load or a worker analysis is still pending (web).
    #[cfg(target_arch = "wasm32")]
    song_loading: bool,
    /// A Save to eefsowa.xyz is still pending (web).
    #[cfg(target_arch = "wasm32")]
    song_saving: bool,
    /// The eefsowa.xyz song this editor opened; Save stores the edit there (web).
    #[cfg(target_arch = "wasm32")]
    song_id: Option<u32>,
}

impl App {
    pub fn new() -> Self {
        // Browsers only allow audio after a user gesture, so the web player starts on the first Play.
        let player = if cfg!(target_arch = "wasm32") {
            None
        } else {
            start_player()
        };
        let mut editor = Editor::new(Project::new());
        editor.song_import = true;
        let app = Self {
            editor,
            player,
            recording: None,
            segments: Vec::new(),
            presets: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            job: None,
            #[cfg(not(target_arch = "wasm32"))]
            audio_path: None,
            #[cfg(not(target_arch = "wasm32"))]
            next_audio: None,
            #[cfg(target_arch = "wasm32")]
            song_loading: false,
            #[cfg(target_arch = "wasm32")]
            song_saving: false,
            #[cfg(target_arch = "wasm32")]
            song_id: None,
        };
        let mut app = app;
        app.load_player();
        app.editor.sounds = Some(vec!["Built-in".into()]);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(bytes) = saved_sf2().and_then(|p| std::fs::read(p).ok()) {
            app.load_sf2(&bytes, false);
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(id) = files::song_param() {
            files::fetch_song(id);
            app.song_id = Some(id);
            app.song_loading = true;
            app.editor.analysis_status = Some("Loading the song from eefsowa.xyz...".into());
        }
        app
    }

    fn load_sf2(&mut self, bytes: &[u8], remember: bool) {
        #[cfg(target_arch = "wasm32")]
        let _ = remember;
        let Some(player) = &self.player else {
            self.editor.analysis_status = Some("No audio device for SoundFont playback".into());
            return;
        };
        match player.load_sf2(bytes) {
            Ok(presets) => {
                let mut sounds = vec!["Built-in".to_string()];
                sounds.extend(presets.iter().map(|p| p.2.clone()));
                self.editor.sounds = Some(sounds);
                self.editor.sound = usize::from(!presets.is_empty());
                self.presets = presets;
                #[cfg(not(target_arch = "wasm32"))]
                if remember && let Some(path) = saved_sf2() {
                    let _ = path.parent().map(std::fs::create_dir_all);
                    if let Err(err) = std::fs::write(&path, bytes) {
                        eprintln!("remember soundfont: {err}");
                    }
                }
            }
            Err(err) => self.editor.analysis_status = Some(format!("SoundFont failed: {err}")),
        }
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
                    if let Some(recording) = self.recording.take() {
                        player.set_recording(Some(recording));
                    }
                    player.play(self.editor.play_original == Some(true));
                }
            }
            Action::Stop => {
                if let Some(player) = &self.player {
                    player.stop();
                }
            }
            Action::NotesChanged => self.load_player(),
            Action::Audition(pitches) => {
                if self.player.is_none() && cfg!(target_arch = "wasm32") {
                    self.player = start_player();
                    self.load_player();
                }
                if let Some(player) = &self.player {
                    player.audition(&pitches);
                }
            }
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
                #[cfg(target_arch = "wasm32")]
                if let Some(id) = self.song_id {
                    files::post_song(
                        id,
                        song::gax_save_body(&self.editor.project, self.editor.downbeat),
                    );
                    self.song_saving = true;
                    self.editor.analysis_status = Some("Saving to eefsowa.xyz...".into());
                    return;
                }
                #[cfg(not(target_arch = "wasm32"))]
                let json = match &self.audio_path {
                    Some(path) => song::with_song(
                        &self.editor.project,
                        path,
                        self.editor.downbeat,
                        &self.segments,
                    ),
                    None => json,
                };
                files::save("chord-voicer.json", PROJECT_LABEL, "json", json.as_bytes());
            }
            Action::Open => self.open_project(),
            Action::ImportAudio => {
                #[cfg(not(target_arch = "wasm32"))]
                if self.job.is_none()
                    && let Some(path) = files::pick(AUDIO_LABEL, song::AUDIO_EXTS)
                {
                    match std::fs::read(&path) {
                        Ok(bytes) => {
                            self.next_audio = Some(path);
                            self.analyze_bytes(bytes);
                        }
                        Err(err) => {
                            self.editor.analysis_status =
                                Some(format!("Open {}: {err}", path.display()));
                        }
                    }
                }
                #[cfg(target_arch = "wasm32")]
                if let Some(bytes) = files::open(AUDIO_LABEL, song::AUDIO_EXTS) {
                    self.analyze_bytes(bytes);
                }
            }
            Action::AnalyzeUrl(url) => self.analyze_url(url),
            Action::LoadSoundFont => {
                if let Some(bytes) = files::open(SF2_LABEL, &["sf2"]) {
                    self.load_sf2(&bytes, true);
                }
            }
            Action::SetSound(i) => {
                if let Some(player) = &self.player {
                    match i.checked_sub(1).and_then(|j| self.presets.get(j)) {
                        Some(&(bank, patch, _)) => player.set_preset(bank, patch),
                        None => player.use_builtin(),
                    }
                    self.editor.sound = i;
                }
            }
            Action::Resplit => self.resplit(),
        }
    }

    /// Rebuilds the chart from the analysis at the current tempo and downbeat and moves the original audio to match.
    fn resplit(&mut self) {
        let Some(downbeat) = self.editor.downbeat else {
            return;
        };
        let bpm = self.editor.project.tempo;
        let chart = tr::to_chart(&self.segments, bpm, downbeat);
        if chart.trim().is_empty() {
            self.editor.analysis_status = Some("Bar 1 is after the end of the song".into());
            return;
        }
        self.editor.load_analysis(&chart, bpm);
        if let Some(recording) = &mut self.recording {
            recording.downbeat = downbeat;
        }
        if let Some(player) = &self.player {
            player.set_downbeat(downbeat);
        }
        self.set_song_status("re-split");
        self.load_player();
    }

    fn set_song_status(&mut self, detail: &str) {
        self.editor.analysis_status = Some(format!(
            "{} bars at {:.1} BPM ({detail})",
            self.editor.project.end_tick() / chord_voicer_core::project::BAR,
            self.editor.project.tempo
        ));
    }

    /// Chart, tempo and bar 1 from the site's chord analysis; the original audio follows separately.
    #[cfg(target_arch = "wasm32")]
    fn load_song_chords(&mut self, chords: song::GaxChords) {
        self.clear_recording();
        let chart = tr::to_chart(&chords.segments, chords.bpm, chords.bar1);
        self.editor.load_analysis(&chart, chords.bpm);
        self.editor.history = Default::default();
        self.editor.downbeat = Some(chords.bar1);
        self.segments = chords.segments;
        self.set_song_status("eefsowa.xyz, loading audio");
        self.load_player();
    }

    #[cfg(target_arch = "wasm32")]
    fn poll_song(&mut self, ctx: &egui::Context) {
        if let Some((meta, samples)) = files::take_analyzed() {
            self.song_loading = false;
            self.finish_analysis(song::from_worker(&meta, samples));
        }
        for (label, got) in files::take_fetched() {
            let result = got.and_then(|bytes| match label {
                "chords" => song::gax_chords(&bytes).map(|c| self.load_song_chords(c)),
                "saved" if bytes.is_empty() => Ok(()),
                "saved" => song::gax_saved(&bytes).map(|(project, bar1)| {
                    self.editor.project = project;
                    self.editor.downbeat = bar1.or(self.editor.downbeat);
                    self.set_song_status("eefsowa.xyz, saved edit, loading audio");
                    self.load_player();
                }),
                "posted" => {
                    self.song_saving = false;
                    self.editor.analysis_status = Some("Saved to eefsowa.xyz".into());
                    Ok(())
                }
                _ => {
                    self.song_loading = false;
                    let (samples, rate) = tr::decode(&bytes, Some("m4a"))?;
                    self.recording = Some(song::Recording {
                        samples,
                        rate,
                        downbeat: self.editor.downbeat.unwrap_or(0.0),
                    });
                    self.editor.play_original = Some(false);
                    self.set_song_status("eefsowa.xyz");
                    Ok(())
                }
            });
            if let Err(err) = result {
                if label == "posted" {
                    self.song_saving = false;
                } else {
                    if label == "saved" {
                        // The saved edit could not be read, so Save downloads a file instead of overwriting it.
                        self.song_id = None;
                    }
                    self.song_loading = false;
                }
                self.editor.analysis_status = Some(format!("eefsowa.xyz {label} failed: {err}"));
            }
        }
        if self.song_loading || self.song_saving {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn analyze_bytes(&mut self, bytes: Vec<u8>) {
        self.spawn_job(move || song::analyze(&bytes, None));
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn analyze_url(&mut self, url: String) {
        if self.job.is_none() {
            self.next_audio = None;
        }
        self.spawn_job(move || {
            let (bytes, ext) = song::fetch(&url)?;
            song::analyze(&bytes, ext.as_deref())
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn spawn_job(&mut self, work: impl FnOnce() -> Analysis + Send + 'static) {
        if self.job.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(work());
        });
        self.job = Some(rx);
        self.editor.analysis_status = Some("Analyzing...".into());
    }

    /// Analyzes in a web worker so the page keeps drawing; without the worker it falls back to the UI thread.
    #[cfg(target_arch = "wasm32")]
    fn analyze_bytes(&mut self, bytes: Vec<u8>) {
        if files::analyze_in_worker(&bytes).is_ok() {
            self.song_loading = true;
            self.editor.analysis_status = Some("Analyzing...".into());
            return;
        }
        let result = song::analyze(&bytes, None);
        self.finish_analysis(result);
    }

    #[cfg(target_arch = "wasm32")]
    fn analyze_url(&mut self, _url: String) {
        self.editor.analysis_status = Some(
            "Links need the desktop app; download the audio and use Analyze audio file".into(),
        );
    }

    fn finish_analysis(&mut self, result: Analysis) {
        match result {
            Ok(song::Analysis {
                chart,
                bpm,
                model,
                segments,
                recording,
            }) => {
                self.clear_recording();
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.audio_path = self.next_audio.take();
                }
                self.editor.load_analysis(&chart, bpm);
                // undo past a new song would pair its audio with the old chart
                self.editor.history = Default::default();
                self.editor.downbeat = Some(recording.downbeat);
                self.recording = Some(recording);
                self.segments = segments;
                self.editor.play_original = Some(false);
                self.set_song_status(model);
                self.load_player();
            }
            Err(err) => self.editor.analysis_status = Some(format!("Analysis failed: {err}")),
        }
    }

    fn clear_recording(&mut self) {
        self.recording = None;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.audio_path = None;
        }
        self.segments.clear();
        self.editor.downbeat = None;
        self.editor.play_original = None;
        if let Some(player) = &self.player {
            player.stop();
            player.set_recording(None);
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
        self.clear_recording();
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
        let text = std::str::from_utf8(bytes).map_err(|e| e.to_string());
        let loaded = text.clone().and_then(Project::from_json);
        match loaded {
            Ok(project) => {
                self.clear_recording();
                self.editor.history.push(&self.editor.project);
                self.editor.project = project;
                self.load_player();
                #[cfg(not(target_arch = "wasm32"))]
                if let Some((path, bar1, segments)) = text.ok().and_then(song::song_of) {
                    self.reopen_song(path, bar1, segments);
                }
            }
            Err(err) => eprintln!("open project: {err}"),
        }
    }

    /// Decodes the song a saved project points to, so Original audio and Re-split work again.
    #[cfg(not(target_arch = "wasm32"))]
    fn reopen_song(
        &mut self,
        path: std::path::PathBuf,
        bar1: Option<f32>,
        segments: Vec<tr::Segment>,
    ) {
        let decoded = std::fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| tr::decode(&bytes, None));
        match decoded {
            Ok((samples, rate)) => {
                let downbeat = bar1.unwrap_or(0.0);
                self.recording = Some(song::Recording {
                    samples,
                    rate,
                    downbeat,
                });
                self.segments = segments;
                self.editor.downbeat = Some(downbeat);
                self.editor.play_original = Some(false);
                self.audio_path = Some(path);
                self.set_song_status("reopened");
            }
            Err(err) => {
                self.editor.analysis_status =
                    Some(format!("Original audio {}: {err}", path.display()));
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        #[cfg(target_arch = "wasm32")]
        self.poll_song(ui.ctx());
        #[cfg(target_arch = "wasm32")]
        if let Some((label, bytes)) = files::take_picked() {
            if label == MIDI_LABEL {
                self.import_midi_bytes(&bytes);
            } else if label == AUDIO_LABEL {
                self.analyze_bytes(bytes);
            } else if label == SF2_LABEL {
                self.load_sf2(&bytes, false);
            } else {
                self.open_project_bytes(&bytes);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(rx) = &self.job {
            match rx.try_recv() {
                Ok(result) => {
                    self.job = None;
                    self.finish_analysis(result);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ui
                    .ctx()
                    .request_repaint_after(std::time::Duration::from_millis(200)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.job = None;
                    self.editor.analysis_status = Some("Analysis failed".into());
                }
            }
        }
        if let Some(player) = &self.player {
            self.editor.playing = player.playing();
            self.editor.playhead = player.playhead();
        }
        for action in self.editor.show(ui) {
            self.handle(action);
        }
        if self
            .player
            .as_ref()
            .is_some_and(|player| self.editor.playing || player.playing())
        {
            ui.ctx().request_repaint();
        }
    }
}
