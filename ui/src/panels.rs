//! Toolbar, chord chart rows and status line.
use chord_voicer_core::{
    Note,
    generate::{self, Key, Style},
    voicing::Preset,
};
use egui::{Button, ComboBox, DragValue, Frame, RichText, TextEdit, Ui};

use crate::{
    Action, Editor, roll,
    theme::{self, ERROR, MUTED},
};

fn style_label(s: Style) -> &'static str {
    match s {
        Style::Jazz => "Jazz",
        Style::Pop => "Pop",
    }
}

/// Muted row title in a fixed-width column, so the rows of the song card line up.
fn row_label(ui: &mut Ui, text: &str) {
    let h = ui.spacing().interact_size.y;
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(egui::vec2(64.0, h), layout, |ui| {
        ui.set_min_width(64.0);
        ui.label(RichText::new(text).color(MUTED));
    });
}

impl Editor {
    pub(crate) fn toolbar(&mut self, ui: &mut Ui, out: &mut Vec<Action>) {
        ui.horizontal_wrapped(|ui| {
            let (play, text, fill) = if self.playing {
                ("Stop", theme::TEXT, theme::SURFACE_HOVER)
            } else {
                ("Play", theme::ON_ACCENT, theme::ACCENT)
            };
            let play = Button::new(RichText::new(play).strong().color(text))
                .fill(fill)
                .min_size(egui::vec2(76.0, 0.0));
            if ui.add(play).on_hover_text("Space").clicked() {
                self.toggle_play(out);
            }

            let mut tempo = self.project.tempo;
            let r = ui.add(
                DragValue::new(&mut tempo)
                    .range(20.0..=300.0)
                    .speed(0.5)
                    .suffix(" BPM"),
            );
            if r.drag_started() || (r.changed() && !r.dragged()) {
                self.history.push(&self.project);
            }
            if r.changed() {
                self.project.tempo = tempo;
                out.push(Action::NotesChanged);
            }
            ui.separator();

            let mut key = None;
            ComboBox::from_id_salt("key")
                .width(84.0)
                .selected_text(self.project.key.label())
                .show_ui(ui, |ui| {
                    for tonic in 0..12 {
                        for minor in [false, true] {
                            let k = Key { tonic, minor };
                            if ui
                                .selectable_label(self.project.key == k, k.label())
                                .clicked()
                            {
                                key = Some(k);
                            }
                        }
                    }
                })
                .response
                .on_hover_text("Key");
            if let Some(k) = key {
                self.history.push(&self.project);
                self.project.key = k;
            }

            let mut preset = None;
            ComboBox::from_id_salt("preset")
                .selected_text(self.project.preset.label())
                .show_ui(ui, |ui| {
                    for p in Preset::ALL {
                        if ui
                            .selectable_label(self.project.preset == p, p.label())
                            .clicked()
                        {
                            preset = Some(p);
                        }
                    }
                })
                .response
                .on_hover_text("Voicing preset");
            if let Some(p) = preset {
                self.history.push(&self.project);
                self.project.preset = p;
            }

            if ui
                .button("Revoice all")
                .on_hover_text("Voice every chord again with the preset")
                .clicked()
            {
                self.history.push(&self.project);
                self.project.revoice_all();
                out.push(Action::NotesChanged);
            }
            ui.separator();
            if ui.button("Open").clicked() {
                out.push(Action::Open);
            }
            if ui.button("Save").clicked() {
                out.push(Action::Save);
            }
            if ui.button("Import MIDI").clicked() {
                out.push(Action::ImportMidi);
            }
            if ui.button("Export MIDI").clicked() {
                out.push(Action::ExportMidi);
            }

            if let Some(sounds) = &self.sounds {
                ui.separator();
                let mut chosen = None;
                ComboBox::from_id_salt("sound")
                    .selected_text(sounds.get(self.sound).map_or("Sound", String::as_str))
                    .show_ui(ui, |ui| {
                        for (i, name) in sounds.iter().enumerate() {
                            if ui.selectable_label(self.sound == i, name).clicked() {
                                chosen = Some(i);
                            }
                        }
                    })
                    .response
                    .on_hover_text("Playback sound");
                if let Some(i) = chosen {
                    out.push(Action::SetSound(i));
                }
                if ui.button("Load SF2").clicked() {
                    out.push(Action::LoadSoundFont);
                }
            }
        });
    }

    pub(crate) fn chart_rows(&mut self, ui: &mut Ui, out: &mut Vec<Action>) {
        if !self.chart_focused {
            let text = self.project.chart_text();
            if text != self.chart_buf {
                self.chart_buf = text;
                self.chart_errors.clear();
            }
        }
        Frame::new()
            .fill(theme::CARD)
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.song_row(ui, out);
                self.chart_row(ui, out);
                self.ideas_row(ui, out);
            });
    }

    fn song_row(&mut self, ui: &mut Ui, out: &mut Vec<Action>) {
        if self.song_import {
            ui.horizontal_wrapped(|ui| {
                row_label(ui, "Song");
                if ui.button("Analyze audio file").clicked() {
                    out.push(Action::ImportAudio);
                }
                ui.add(
                    TextEdit::singleline(&mut self.url_buf)
                        .min_size(egui::vec2(0.0, ui.spacing().interact_size.y))
                        .align(egui::Align2::LEFT_CENTER)
                        .hint_text("or paste a link (YouTube, mp3 ...)")
                        .desired_width(280.0),
                );
                let url = self.url_buf.trim();
                if ui
                    .add_enabled(!url.is_empty(), Button::new("Analyze link"))
                    .clicked()
                {
                    out.push(Action::AnalyzeUrl(url.to_string()));
                }
                if let Some(original) = &mut self.play_original {
                    ui.separator();
                    ui.add_enabled(
                        !self.playing,
                        egui::Checkbox::new(original, "Original audio"),
                    );
                }
                if let Some(downbeat) = &mut self.downbeat {
                    ui.add(
                        DragValue::new(downbeat)
                            .range(0.0..=600.0)
                            .speed(0.005)
                            .fixed_decimals(3)
                            .prefix("Bar 1 at ")
                            .suffix(" s"),
                    )
                    .on_hover_text("Where bar 1 starts in the song; apply with Re-split chart");
                    if ui
                        .button("Tap")
                        .on_hover_text("Tap along with the beat to set the BPM")
                        .clicked()
                    {
                        let now = ui.input(|i| i.time);
                        self.tap(now, out);
                    }
                    if ui
                        .button("Re-split chart")
                        .on_hover_text("Rebuild the chart from the analysis at this BPM and bar 1")
                        .clicked()
                    {
                        out.push(Action::Resplit);
                    }
                }
                if let Some(status) = &self.analysis_status {
                    let color = if status.contains("failed") {
                        ERROR
                    } else {
                        MUTED
                    };
                    ui.label(RichText::new(status).color(color));
                }
            });
        }
    }

    fn chart_row(&mut self, ui: &mut Ui, out: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            row_label(ui, "Chart");
            let r = ui.add(
                TextEdit::singleline(&mut self.chart_buf)
                    .min_size(egui::vec2(0.0, ui.spacing().interact_size.y))
                    .align(egui::Align2::LEFT_CENTER)
                    .hint_text("Dm9 | G7 | Cmaj9, then Enter")
                    .desired_width(f32::INFINITY),
            );
            self.chart_focused = r.has_focus();
            if r.lost_focus() && self.chart_buf != self.project.chart_text() {
                let text = self.chart_buf.clone();
                self.commit_chart(&text, out);
            }
        });
        for e in &self.chart_errors {
            ui.horizontal(|ui| {
                row_label(ui, "");
                ui.label(RichText::new(e).color(ERROR));
            });
        }
    }

    /// Generate a whole chart, or add one suggested chord at the end.
    fn ideas_row(&mut self, ui: &mut Ui, out: &mut Vec<Action>) {
        let list = self.suggestions();
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            row_label(ui, "Generate");
            let mut style = None;
            ComboBox::from_id_salt("style")
                .width(72.0)
                .selected_text(style_label(self.project.style))
                .show_ui(ui, |ui| {
                    for s in [Style::Jazz, Style::Pop] {
                        if ui
                            .selectable_label(self.project.style == s, style_label(s))
                            .clicked()
                        {
                            style = Some(s);
                        }
                    }
                })
                .response
                .on_hover_text("Style for Generate and Add next");
            if let Some(s) = style {
                self.history.push(&self.project);
                self.project.style = s;
            }
            ui.add(DragValue::new(&mut self.bars).range(1..=32).suffix(" bars"));
            ui.add(
                DragValue::new(&mut self.seed)
                    .range(0..=9999)
                    .prefix("seed "),
            );
            if ui.button("Generate").clicked() {
                let text =
                    generate::generate(self.project.key, self.project.style, self.bars, self.seed)
                        .join(" | ");
                self.commit_chart(&text, out);
            }
            ui.separator();
            ui.label(RichText::new("Add next").color(MUTED));
            for sym in &list {
                let chip = Button::new(format!("+ {sym}")).corner_radius(16);
                if ui.add(chip).clicked() {
                    picked = Some(sym.clone());
                }
            }
        });
        if let Some(sym) = picked {
            let base = self.project.chart_text();
            let text = if base.trim().is_empty() {
                sym
            } else {
                format!("{base} | {sym}")
            };
            self.commit_chart(&text, out);
        }
    }

    /// Suggestions for the next bar, recomputed only when key, style or the last chord change.
    fn suggestions(&mut self) -> Vec<String> {
        let last = self.project.chart.last().map(|s| s.symbol.clone());
        let (key, style) = (self.project.key, self.project.style);
        let fresh =
            matches!(&self.sugg, Some((k, s, l, _)) if *k == key && *s == style && *l == last);
        if !fresh {
            let list = generate::suggest_next(key, style, last.as_deref());
            self.sugg = Some((key, style, last, list));
        }
        self.sugg.as_ref().map(|s| s.3.clone()).unwrap_or_default()
    }

    /// Apply chart text the same way for typed text, generated text and suggestion clicks.
    fn commit_chart(&mut self, text: &str, out: &mut Vec<Action>) {
        self.history.push(&self.project);
        let errors = self.project.set_chart_text(text);
        self.chart_errors = errors
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                let symbol = self.project.chart.get(i).map_or("?", |s| s.symbol.as_str());
                e.as_ref().map(|m| format!("{symbol}: {m}"))
            })
            .collect();
        self.project.revoice_all();
        self.chart_buf = self.project.chart_text();
        out.push(Action::NotesChanged);
    }

    /// Replace chart and tempo with a transcribed song in one undo step; host rebuilds its schedule after.
    pub fn load_analysis(&mut self, chart: &str, tempo: f32) {
        self.commit_chart(chart, &mut Vec::new());
        self.project.tempo = tempo;
    }

    /// Sets the tempo from the taps of the current run; a pause over 2 s starts a new run.
    fn tap(&mut self, now: f64, out: &mut Vec<Action>) {
        if self.taps.last().is_some_and(|&t| now - t > 2.0) {
            self.taps.clear();
        }
        self.taps.push(now);
        if self.taps.len() > 8 {
            self.taps.remove(0);
        }
        if let Some(bpm) = tap_bpm(&self.taps) {
            if self.taps.len() == 2 {
                self.history.push(&self.project);
            }
            self.project.tempo = bpm;
            out.push(Action::NotesChanged);
        }
    }

    /// Undo and redo buttons, disabled while there is nothing to step to.
    pub(crate) fn history_buttons(&mut self, ui: &mut Ui, out: &mut Vec<Action>) {
        for (label, redo, on, keys) in [
            ("Undo", false, self.history.can_undo(), "Cmd/Ctrl+Z"),
            ("Redo", true, self.history.can_redo(), "Shift+Cmd/Ctrl+Z"),
        ] {
            if ui
                .add_enabled(on, Button::new(label))
                .on_hover_text(keys)
                .clicked()
            {
                self.history_step(redo, out);
            }
        }
    }

    /// The selection, or a hint while nothing is selected.
    pub(crate) fn selection_text(&self) -> String {
        let sel: Vec<&Note> = self
            .project
            .notes
            .iter()
            .filter(|n| self.sel.contains(&n.id))
            .collect();
        match sel.as_slice() {
            [] => "Click a chord for voicings, drag to select".into(),
            [n] => format!("{}, velocity {}", roll::note_name(n.pitch), n.velocity),
            _ => format!("{} notes selected", sel.len()),
        }
    }
}

/// Average BPM of tap times in seconds, rounded to 0.1 and clamped to the tempo field's range.
fn tap_bpm(taps: &[f64]) -> Option<f32> {
    let (first, last) = (taps.first()?, taps.last()?);
    if taps.len() < 2 || last <= first {
        return None;
    }
    let bpm = 60.0 * (taps.len() - 1) as f64 / (last - first);
    Some(((bpm * 10.0).round() / 10.0).clamp(20.0, 300.0) as f32)
}

#[cfg(test)]
mod tests {
    use super::tap_bpm;

    #[test]
    fn tap_bpm_averages_intervals() {
        assert_eq!(tap_bpm(&[1.0]), None);
        assert_eq!(tap_bpm(&[0.0, 0.5, 1.0, 1.5]), Some(120.0));
        assert_eq!(tap_bpm(&[0.0, 0.48, 1.02, 1.5]), Some(120.0));
        assert_eq!(tap_bpm(&[0.0, 10.0]), Some(20.0));
    }
}
