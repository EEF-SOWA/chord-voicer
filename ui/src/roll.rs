//! Piano roll, chord lane and velocity lane. A tick maps to x as origin.x + tick * zoom / PPQ.
use std::collections::{HashMap, HashSet};

use chord_voicer_core::{
    Note, PPQ, Project, chord,
    project::BAR,
    voicing::{self, Voicing},
};
use egui::{
    Align2, Color32, FontId, Key, Painter, Pos2, Rect, Response, ScrollArea, Sense, Slider, Stroke,
    StrokeKind, Ui, Vec2, pos2,
    scroll_area::{ScrollBarVisibility, ScrollSource},
    vec2,
};

use crate::{
    Action, Editor,
    theme::{self, MUTED, TEXT},
};

/// Lowest and highest MIDI pitch on the roll.
const LOW: u8 = 24;
const HIGH: u8 = 96;
pub(crate) const VEL_H: f32 = 64.0;
const KEY_W: f32 = 48.0;
const LANE_H: f32 = 26.0;
/// Pixels from a note's right edge that start a resize.
const EDGE_PX: f32 = 6.0;
/// Pixels a velocity bar can be grabbed from.
const GRAB_PX: f32 = 5.0;

const BG: Color32 = Color32::from_rgb(19, 27, 44);
const BLACK_ROW: Color32 = Color32::from_rgb(14, 21, 36);
const GRID: Color32 = Color32::from_rgb(33, 43, 62);
const BAR_LINE: Color32 = Color32::from_rgb(64, 78, 104);
const LANE_BG: Color32 = theme::CARD;
const CELL: Color32 = Color32::from_rgb(46, 38, 92);
const CELL_HOVER: Color32 = Color32::from_rgb(70, 54, 140);
const KEY_WHITE: Color32 = Color32::from_rgb(203, 213, 225);
const KEY_BLACK: Color32 = Color32::from_rgb(30, 41, 59);
const KEY_LABEL: Color32 = Color32::from_rgb(51, 65, 85);
const PLAYHEAD: Color32 = theme::ACCENT;
const SELECT_EDGE: Color32 = theme::PRIMARY;

/// Piano roll view state. The drag holds the gesture started by the last press.
pub(crate) struct View {
    zoom: f32,
    row_h: f32,
    grid: u32,
    scroll: Vec2,
    drag: Drag,
    clip: Vec<Note>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            zoom: 120.0,
            row_h: 12.0,
            grid: PPQ / 4,
            scroll: vec2(0.0, (HIGH - 79) as f32 * 12.0),
            drag: Drag::None,
            clip: Vec::new(),
        }
    }
}

#[derive(Default)]
enum Drag {
    #[default]
    None,
    Select {
        from: Pos2,
        base: HashSet<u64>,
    },
    Move {
        from: Pos2,
        orig: HashMap<u64, Note>,
    },
    Resize {
        from: Pos2,
        orig: HashMap<u64, Note>,
    },
    Vel {
        ids: HashSet<u64>,
    },
}

#[derive(Clone, Copy)]
struct Geo {
    origin: Pos2,
    zoom: f32,
    row_h: f32,
}

impl Geo {
    fn x(&self, tick: u32) -> f32 {
        self.origin.x + tick as f32 * self.zoom / PPQ as f32
    }
    fn tick(&self, x: f32) -> f32 {
        (x - self.origin.x) * PPQ as f32 / self.zoom
    }
    fn y(&self, pitch: u8) -> f32 {
        self.origin.y + (HIGH as i32 - pitch as i32) as f32 * self.row_h
    }
    fn row(&self, y: f32) -> i32 {
        ((y - self.origin.y) / self.row_h).floor() as i32
    }
    fn pitch_at(&self, y: f32) -> u8 {
        (HIGH as i32 - self.row(y)).clamp(LOW as i32, HIGH as i32) as u8
    }
    fn note_rect(&self, n: &Note) -> Rect {
        let x0 = self.x(n.start);
        let x1 = self.x(n.start + n.len).max(x0 + 3.0);
        let y0 = self.y(n.pitch) + 0.5;
        Rect::from_min_max(pos2(x0, y0), pos2(x1, y0 + self.row_h - 1.0))
    }
}

/// Pitch name with C4 = 60.
pub(crate) fn note_name(p: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!("{}{}", NAMES[p as usize % 12], p as i32 / 12 - 1)
}

fn is_black(p: u8) -> bool {
    matches!(p % 12, 1 | 3 | 6 | 8 | 10)
}

fn snap_label(grid: u32) -> &'static str {
    match grid {
        g if g == PPQ => "1/4",
        g if g == PPQ / 2 => "1/8",
        g if g == PPQ / 8 => "1/32",
        _ => "1/16",
    }
}

/// Round a tick to the nearest grid line.
fn snap(tick: f32, grid: u32) -> u32 {
    (tick / grid as f32).round().max(0.0) as u32 * grid
}

/// Whole-grid shift for a raw tick distance.
fn snap_delta(raw: f32, grid: u32) -> i64 {
    (raw / grid as f32).round() as i64 * grid as i64
}

/// Velocity for a point on a bar that spans span px up from bottom.
fn velocity_at(y: f32, bottom: f32, span: f32) -> u8 {
    ((bottom - y) / span * 127.0).round().clamp(1.0, 127.0) as u8
}

/// True when every pitch stays on the roll after moving by by semitones.
fn can_shift(pitches: impl IntoIterator<Item = u8>, by: i32) -> bool {
    pitches
        .into_iter()
        .all(|p| (LOW as i32..=HIGH as i32).contains(&(p as i32 + by)))
}

fn ids_in_rect(notes: &[Note], geo: &Geo, sel: Rect) -> Vec<u64> {
    notes
        .iter()
        .filter(|n| geo.note_rect(n).intersects(sel))
        .map(|n| n.id)
        .collect()
}

fn note_color(n: &Note) -> Color32 {
    let base = if n.bass { theme::BASS } else { theme::PRIMARY };
    let (r, g, b) = (base.r() as f32, base.g() as f32, base.b() as f32);
    let k = 0.45 + 0.55 * n.velocity as f32 / 127.0;
    Color32::from_rgb((r * k) as u8, (g * k) as u8, (b * k) as u8)
}

fn voicing_text(v: &Voicing, symbol: &str) -> String {
    let name = |p: u8| chord::parse(symbol).map_or_else(|_| note_name(p), |c| c.spell_pitch(p));
    let upper: Vec<String> = v.upper.iter().map(|&p| name(p)).collect();
    format!("{} | {}", name(v.bass), upper.join(" "))
}

fn audition_pitches(v: &Voicing) -> Vec<u8> {
    std::iter::once(v.bass)
        .chain(v.upper.iter().copied())
        .collect()
}

fn alternatives_for(project: &Project, i: usize) -> Vec<Voicing> {
    let Some(slot) = project.chart.get(i) else {
        return Vec::new();
    };
    let Ok(chord) = chord::parse(&slot.symbol) else {
        return Vec::new();
    };
    let prev = i.checked_sub(1).and_then(|j| project.current_voicing(j));
    let next = if i + 1 < project.chart.len() {
        project.current_voicing(i + 1)
    } else {
        None
    };
    voicing::alternatives(&chord, project.preset, prev.as_ref(), next.as_ref(), 8)
}

fn paint_keys(p: &Painter, keys: Rect, geo: &Geo) {
    for pitch in LOW..=HIGH {
        let r = Rect::from_min_size(pos2(keys.min.x, geo.y(pitch)), vec2(KEY_W, geo.row_h));
        p.rect_filled(
            r,
            0.0,
            if is_black(pitch) {
                KEY_BLACK
            } else {
                KEY_WHITE
            },
        );
        if pitch % 12 == 0 {
            let label = format!("C{}", pitch as i32 / 12 - 1);
            p.text(
                r.right_center() - vec2(4.0, 0.0),
                Align2::RIGHT_CENTER,
                label,
                FontId::proportional(10.0),
                KEY_LABEL,
            );
        }
    }
    p.line_segment(
        [keys.right_top(), keys.right_bottom()],
        Stroke::new(1.0, GRID),
    );
}

impl Editor {
    /// Snap, zoom and row height controls above the roll, with the selection on the right.
    pub(crate) fn roll_tools(&mut self, ui: &mut Ui) {
        let status = self.selection_text();
        let view = &mut self.view;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Snap").color(MUTED));
            egui::ComboBox::from_id_salt("snap")
                .width(64.0)
                .selected_text(snap_label(view.grid))
                .show_ui(ui, |ui| {
                    for (grid, label) in [
                        (PPQ, "1/4"),
                        (PPQ / 2, "1/8"),
                        (PPQ / 4, "1/16"),
                        (PPQ / 8, "1/32"),
                    ] {
                        ui.selectable_value(&mut view.grid, grid, label);
                    }
                });
            ui.label(egui::RichText::new("Zoom").color(MUTED));
            ui.add(Slider::new(&mut view.zoom, 20.0..=400.0).show_value(false));
            ui.label(egui::RichText::new("Rows").color(MUTED));
            ui.add(Slider::new(&mut view.row_h, 6.0..=24.0).show_value(false));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(status).color(MUTED));
            });
        });
    }

    pub(crate) fn roll_area(&mut self, ui: &mut Ui, out: &mut Vec<Action>, height: f32) {
        let (zoom, row_h) = (self.view.zoom, self.view.row_h);
        let width = self.content_width(ui);
        let content_h = (HIGH - LOW + 1) as f32 * row_h;
        let scroll = self.view.scroll;
        ScrollArea::both()
            .id_salt("roll")
            .scroll_offset(scroll)
            .max_height(height)
            .auto_shrink([false, false])
            .show_viewport(ui, |ui, vp| {
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(width, content_h), Sense::click_and_drag());
                self.view.scroll = vp.min.to_vec2();
                let geo = Geo {
                    origin: rect.min + vec2(KEY_W, 0.0),
                    zoom,
                    row_h,
                };
                let keys = Rect::from_min_size(
                    pos2(rect.min.x + vp.min.x, rect.min.y),
                    vec2(KEY_W, content_h),
                );
                let painter = ui.painter_at(rect);
                self.paint_roll(&painter, &geo, rect, vp);
                self.roll_input(ui, &resp, &geo, keys, out);
                if let (Drag::Select { from, .. }, Some(cur)) =
                    (&self.view.drag, resp.interact_pointer_pos())
                {
                    let r = Rect::from_two_pos(*from, cur);
                    painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(120, 180, 255, 40));
                    painter.rect_stroke(r, 0.0, Stroke::new(1.0, SELECT_EDGE), StrokeKind::Inside);
                }
                paint_keys(&painter, keys, &geo);
            });
    }

    pub(crate) fn chord_lane(&mut self, ui: &mut Ui, out: &mut Vec<Action>) {
        let (zoom, row_h) = (self.view.zoom, self.view.row_h);
        let width = self.content_width(ui);
        let scroll_x = self.view.scroll.x;
        let mut chosen: Option<(usize, Voicing)> = None;
        let mut new_symbol: Option<(usize, String)> = None;
        ScrollArea::horizontal()
            .id_salt("chords")
            .scroll_source(ScrollSource::NONE)
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .horizontal_scroll_offset(scroll_x)
            .show(ui, |ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(width, LANE_H), Sense::hover());
                let geo = Geo {
                    origin: rect.min + vec2(KEY_W, 0.0),
                    zoom,
                    row_h,
                };
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 0.0, LANE_BG);
                painter.text(
                    pos2(rect.min.x + scroll_x + 6.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    "Chord",
                    FontId::proportional(11.0),
                    MUTED,
                );
                let cells: Vec<(usize, Rect, String)> = self
                    .project
                    .chart
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        let x0 = geo.x(s.start);
                        let x1 = geo.x(s.start + s.len);
                        (
                            i,
                            Rect::from_min_max(
                                pos2(x0 + 1.0, rect.min.y + 2.0),
                                pos2(x1 - 1.0, rect.max.y - 2.0),
                            ),
                            s.symbol.clone(),
                        )
                    })
                    .collect();
                for (i, cell, symbol) in cells {
                    let resp = ui.interact(cell, ui.scope_id().with(("chord", i)), Sense::click());
                    painter.rect_filled(cell, 3.0, if resp.hovered() { CELL_HOVER } else { CELL });
                    painter.text(
                        cell.left_center() + vec2(6.0, 0.0),
                        Align2::LEFT_CENTER,
                        symbol,
                        FontId::proportional(12.0),
                        TEXT,
                    );
                    if resp.clicked() {
                        let alts = alternatives_for(&self.project, i);
                        self.alts = Some((i, alts));
                        if let Some(v) = self.project.current_voicing(i) {
                            out.push(Action::Audition(audition_pitches(&v)));
                        }
                    }
                    let _ = egui::Popup::from_toggle_button_response(&resp).show(|ui| {
                        if let Ok(c) = chord::parse(&self.project.chart[i].symbol) {
                            ui.label("Bass (inversion)");
                            ui.horizontal(|ui| {
                                for (t, name) in c.tones.iter().zip(c.note_names()) {
                                    if t.degree > 7 {
                                        continue;
                                    }
                                    let on = c.bass_pc() == (c.root + t.semitones) % 12;
                                    if ui.selectable_label(on, &name).clicked() && !on {
                                        let base = c.base_symbol();
                                        new_symbol = Some((
                                            i,
                                            if t.degree == 1 {
                                                base.to_string()
                                            } else {
                                                format!("{base}/{name}")
                                            },
                                        ));
                                    }
                                }
                            });
                        }
                        if let Some(v) = self.project.current_voicing(i) {
                            ui.horizontal(|ui| {
                                ui.label("Upper");
                                let down = v.invert(false);
                                if ui
                                    .add_enabled(down.is_some(), egui::Button::new("Invert down"))
                                    .clicked()
                                {
                                    chosen = down.map(|d| (i, d));
                                }
                                let up = v.invert(true);
                                if ui
                                    .add_enabled(up.is_some(), egui::Button::new("Invert up"))
                                    .clicked()
                                {
                                    chosen = up.map(|u| (i, u));
                                }
                            });
                        }
                        ui.separator();
                        ui.label("Voicings");
                        if let Some((j, alts)) = &self.alts
                            && *j == i
                        {
                            for v in alts {
                                if ui
                                    .button(voicing_text(v, &self.project.chart[i].symbol))
                                    .clicked()
                                {
                                    chosen = Some((i, v.clone()));
                                    ui.close();
                                }
                            }
                        }
                    });
                }
            });
        if let Some((i, v)) = chosen {
            self.history.push(&self.project);
            self.project.apply_voicing(i, &v);
            out.push(Action::NotesChanged);
            out.push(Action::Audition(audition_pitches(&v)));
        }
        if let Some((i, symbol)) = new_symbol {
            self.history.push(&self.project);
            if self.project.set_slot_symbol(i, &symbol).is_ok() {
                self.alts = Some((i, alternatives_for(&self.project, i)));
                out.push(Action::NotesChanged);
                if let Some(v) = self.project.current_voicing(i) {
                    out.push(Action::Audition(audition_pitches(&v)));
                }
            }
        }
    }

    pub(crate) fn velocity_lane(&mut self, ui: &mut Ui, out: &mut Vec<Action>) {
        let (zoom, row_h) = (self.view.zoom, self.view.row_h);
        let width = self.content_width(ui);
        let scroll_x = self.view.scroll.x;
        ScrollArea::horizontal()
            .id_salt("velocity")
            .scroll_source(ScrollSource::NONE)
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .horizontal_scroll_offset(scroll_x)
            .show(ui, |ui| {
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(width, VEL_H), Sense::click_and_drag());
                let geo = Geo {
                    origin: rect.min + vec2(KEY_W, 0.0),
                    zoom,
                    row_h,
                };
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 0.0, LANE_BG);
                painter.text(
                    pos2(rect.min.x + scroll_x + 6.0, rect.min.y + 4.0),
                    Align2::LEFT_TOP,
                    "Vel",
                    FontId::proportional(11.0),
                    MUTED,
                );
                let bottom = rect.max.y - 3.0;
                let (sel, rest): (Vec<_>, Vec<_>) = self
                    .project
                    .notes
                    .iter()
                    .partition(|n| self.sel.contains(&n.id));
                for n in rest.into_iter().chain(sel) {
                    let x = geo.x(n.start);
                    let h = (VEL_H - 6.0) * n.velocity as f32 / 127.0;
                    let color = if self.sel.contains(&n.id) {
                        Color32::WHITE
                    } else {
                        note_color(n)
                    };
                    painter.rect_filled(
                        Rect::from_min_max(pos2(x - 2.0, bottom - h), pos2(x + 2.0, bottom)),
                        1.0,
                        color,
                    );
                }
                self.velocity_input(ui, &resp, &geo, bottom, out);
            });
    }

    /// Keyboard edits, active when no text field has focus.
    pub(crate) fn edit_keys(&mut self, ui: &Ui, out: &mut Vec<Action>) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let pressed = |k: Key| ui.input(|i| i.key_pressed(k));
        let (shift, cmd) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
        if pressed(Key::Space) {
            self.toggle_play(out);
        }
        if cmd && pressed(Key::Z) {
            self.history_step(shift, out);
        }
        if cmd && pressed(Key::Y) {
            self.history_step(true, out);
        }
        if cmd && pressed(Key::A) {
            self.sel = self.project.notes.iter().map(|n| n.id).collect();
        }
        if cmd && pressed(Key::C) {
            self.copy_selection();
        }
        if cmd && pressed(Key::V) {
            self.paste(out);
        }
        if pressed(Key::Delete) || pressed(Key::Backspace) {
            self.delete_selection(out);
        }
        if pressed(Key::ArrowUp) {
            self.transpose(if shift { 12 } else { 1 }, out);
        }
        if pressed(Key::ArrowDown) {
            self.transpose(if shift { -12 } else { -1 }, out);
        }
    }

    fn content_width(&self, ui: &Ui) -> f32 {
        let end = self.project.end_tick().max(BAR * 4) + BAR;
        (KEY_W + end as f32 * self.view.zoom / PPQ as f32 + 200.0).max(ui.available_width())
    }

    fn paint_roll(&self, p: &Painter, geo: &Geo, rect: Rect, vp: Rect) {
        p.rect_filled(rect, 0.0, BG);
        for pitch in LOW..=HIGH {
            let y = geo.y(pitch);
            if is_black(pitch) {
                p.rect_filled(
                    Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), geo.row_h)),
                    0.0,
                    BLACK_ROW,
                );
            }
            if pitch % 12 == 0 {
                p.line_segment(
                    [pos2(rect.min.x, y), pos2(rect.max.x, y)],
                    Stroke::new(1.0, GRID),
                );
            }
        }
        let (left, right) = (rect.min.x + vp.min.x, rect.min.x + vp.max.x);
        let first = (geo.tick(left) / PPQ as f32).floor().max(0.0) as u32;
        let last = (geo.tick(right) / PPQ as f32).ceil().max(0.0) as u32;
        for beat in first..=last {
            let x = geo.x(beat * PPQ);
            let stroke = if beat % 4 == 0 { BAR_LINE } else { GRID };
            p.line_segment(
                [pos2(x, rect.min.y), pos2(x, rect.max.y)],
                Stroke::new(1.0, stroke),
            );
        }
        for n in &self.project.notes {
            let r = geo.note_rect(n);
            if r.max.x < left || r.min.x > right {
                continue;
            }
            p.rect_filled(r, 2.0, note_color(n));
            if self.sel.contains(&n.id) {
                p.rect_stroke(r, 2.0, Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
            }
        }
        if let Some(t) = self.playhead {
            let x = geo.x(t);
            p.line_segment(
                [pos2(x, rect.min.y), pos2(x, rect.max.y)],
                Stroke::new(1.5, PLAYHEAD),
            );
        }
    }

    fn roll_input(
        &mut self,
        ui: &Ui,
        resp: &Response,
        geo: &Geo,
        keys: Rect,
        out: &mut Vec<Action>,
    ) {
        let shift = ui.input(|i| i.modifiers.shift);
        if resp.drag_started()
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
            && !keys.contains(from)
        {
            self.begin_drag(from, shift, geo);
        }
        if resp.dragged()
            && let Some(cur) = resp.interact_pointer_pos()
        {
            self.update_drag(cur, geo);
        }
        if resp.drag_stopped() {
            if matches!(self.view.drag, Drag::Move { .. } | Drag::Resize { .. }) {
                out.push(Action::NotesChanged);
            }
            self.view.drag = Drag::None;
        }
        let Some(p) = resp.interact_pointer_pos().filter(|p| !keys.contains(*p)) else {
            return;
        };
        if resp.clicked() {
            self.click_at(p, shift, geo);
        }
        if resp.double_clicked() && self.note_at(p, geo).is_none() {
            self.draw_note(p, geo, out);
        }
    }

    fn velocity_input(
        &mut self,
        ui: &Ui,
        resp: &Response,
        geo: &Geo,
        bottom: f32,
        out: &mut Vec<Action>,
    ) {
        if resp.drag_started()
            && let Some(from) = ui.input(|i| i.pointer.press_origin())
        {
            let hit = self
                .project
                .notes
                .iter()
                .map(|n| ((geo.x(n.start) - from.x).abs(), n.id))
                .filter(|(d, _)| *d <= GRAB_PX)
                // Chord notes share one x; the selected note wins so stacked bars stay editable.
                .map(|(d, id)| (d + if self.sel.contains(&id) { 0.0 } else { GRAB_PX }, id))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, id)| id);
            if let Some(id) = hit {
                let ids = if self.sel.contains(&id) {
                    self.sel.clone()
                } else {
                    HashSet::from([id])
                };
                self.history.push(&self.project);
                self.view.drag = Drag::Vel { ids };
            }
        }
        if let (Drag::Vel { ids }, Some(cur)) = (&self.view.drag, resp.interact_pointer_pos()) {
            let v = velocity_at(cur.y, bottom, VEL_H - 6.0);
            for n in self
                .project
                .notes
                .iter_mut()
                .filter(|n| ids.contains(&n.id))
            {
                n.velocity = v;
            }
        }
        if resp.drag_stopped() {
            if matches!(self.view.drag, Drag::Vel { .. }) {
                out.push(Action::NotesChanged);
            }
            self.view.drag = Drag::None;
        }
    }

    fn note_at(&self, p: Pos2, geo: &Geo) -> Option<usize> {
        self.project
            .notes
            .iter()
            .rposition(|n| geo.note_rect(n).contains(p))
    }

    fn begin_drag(&mut self, from: Pos2, shift: bool, geo: &Geo) {
        let Some(i) = self.note_at(from, geo) else {
            if !shift {
                self.sel.clear();
            }
            self.view.drag = Drag::Select {
                from,
                base: self.sel.clone(),
            };
            return;
        };
        let id = self.project.notes[i].id;
        if !self.sel.contains(&id) {
            if !shift {
                self.sel.clear();
            }
            self.sel.insert(id);
        }
        let edge = from.x >= geo.note_rect(&self.project.notes[i]).max.x - EDGE_PX;
        let orig: HashMap<u64, Note> = self
            .project
            .notes
            .iter()
            .filter(|n| self.sel.contains(&n.id))
            .map(|n| (n.id, n.clone()))
            .collect();
        self.history.push(&self.project);
        self.view.drag = if edge {
            Drag::Resize { from, orig }
        } else {
            Drag::Move { from, orig }
        };
    }

    fn update_drag(&mut self, cur: Pos2, geo: &Geo) {
        let grid = self.view.grid;
        match &self.view.drag {
            Drag::Select { from, base } => {
                let mut sel = base.clone();
                sel.extend(ids_in_rect(
                    &self.project.notes,
                    geo,
                    Rect::from_two_pos(*from, cur),
                ));
                self.sel = sel;
            }
            Drag::Move { from, orig } => {
                let dt = snap_delta(geo.tick(cur.x) - geo.tick(from.x), grid);
                let dp = -(geo.row(cur.y) - geo.row(from.y));
                let (lo, hi) = orig.values().fold((i32::MAX, i32::MIN), |(lo, hi), n| {
                    (lo.min(n.pitch as i32), hi.max(n.pitch as i32))
                });
                let dp = dp.max(LOW as i32 - lo).min(HIGH as i32 - hi);
                for n in &mut self.project.notes {
                    if let Some(o) = orig.get(&n.id) {
                        n.start = (o.start as i64 + dt).max(0) as u32;
                        n.pitch = (o.pitch as i32 + dp) as u8;
                    }
                }
            }
            Drag::Resize { from, orig } => {
                let dt = snap_delta(geo.tick(cur.x) - geo.tick(from.x), grid);
                for n in &mut self.project.notes {
                    if let Some(o) = orig.get(&n.id) {
                        n.len = (o.len as i64 + dt).max(grid as i64) as u32;
                    }
                }
            }
            Drag::None | Drag::Vel { .. } => {}
        }
    }

    fn click_at(&mut self, p: Pos2, shift: bool, geo: &Geo) {
        match self.note_at(p, geo) {
            Some(i) => {
                let id = self.project.notes[i].id;
                if !shift {
                    self.sel = HashSet::from([id]);
                } else if !self.sel.remove(&id) {
                    self.sel.insert(id);
                }
            }
            None => {
                if !shift {
                    self.sel.clear();
                }
            }
        }
    }

    fn draw_note(&mut self, p: Pos2, geo: &Geo, out: &mut Vec<Action>) {
        self.history.push(&self.project);
        let grid = self.view.grid;
        let start = snap(geo.tick(p.x), grid);
        let pitch = geo.pitch_at(p.y);
        let id = self.project.alloc_id();
        self.project.notes.push(Note {
            id,
            pitch,
            start,
            len: grid,
            velocity: 90,
            chord: None,
            bass: false,
        });
        self.sel = HashSet::from([id]);
        out.push(Action::NotesChanged);
    }

    fn copy_selection(&mut self) {
        let mut notes: Vec<Note> = self
            .project
            .notes
            .iter()
            .filter(|n| self.sel.contains(&n.id))
            .cloned()
            .collect();
        let Some(base) = notes.iter().map(|n| n.start).min() else {
            return;
        };
        for n in &mut notes {
            n.start -= base;
        }
        self.view.clip = notes;
    }

    /// Pastes at the playhead, or right after the last selected note.
    fn paste(&mut self, out: &mut Vec<Action>) {
        if self.view.clip.is_empty() {
            return;
        }
        let at = self.playhead.unwrap_or_else(|| {
            self.project
                .notes
                .iter()
                .filter(|n| self.sel.contains(&n.id))
                .map(|n| n.start + n.len)
                .max()
                .unwrap_or(0)
        });
        self.history.push(&self.project);
        self.sel.clear();
        for c in &self.view.clip {
            let id = self.project.alloc_id();
            self.project.notes.push(Note {
                id,
                start: at + c.start,
                chord: None,
                ..c.clone()
            });
            self.sel.insert(id);
        }
        out.push(Action::NotesChanged);
    }

    fn delete_selection(&mut self, out: &mut Vec<Action>) {
        if self.sel.is_empty() {
            return;
        }
        self.history.push(&self.project);
        let sel = std::mem::take(&mut self.sel);
        self.project.notes.retain(|n| !sel.contains(&n.id));
        out.push(Action::NotesChanged);
    }

    fn transpose(&mut self, by: i32, out: &mut Vec<Action>) {
        let sel = &self.sel;
        if sel.is_empty()
            || !can_shift(
                self.project
                    .notes
                    .iter()
                    .filter(|n| sel.contains(&n.id))
                    .map(|n| n.pitch),
                by,
            )
        {
            return;
        }
        self.history.push(&self.project);
        for n in self
            .project
            .notes
            .iter_mut()
            .filter(|n| sel.contains(&n.id))
        {
            n.pitch = (n.pitch as i32 + by) as u8;
        }
        out.push(Action::NotesChanged);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: u64, pitch: u8, start: u32, len: u32) -> Note {
        Note {
            id,
            pitch,
            start,
            len,
            velocity: 90,
            chord: None,
            bass: false,
        }
    }

    fn geo() -> Geo {
        Geo {
            origin: pos2(100.0, 50.0),
            zoom: 120.0,
            row_h: 12.0,
        }
    }

    #[test]
    fn snap_rounds_to_nearest_grid_line() {
        assert_eq!(snap(250.0, 240), 240);
        assert_eq!(snap(-30.0, 240), 0);
        assert_eq!(snap_delta(-130.0, 240), -240);
    }

    #[test]
    fn tick_and_pitch_round_trip() {
        let g = geo();
        assert_eq!(g.x(PPQ), 220.0);
        assert!((g.tick(220.0) - PPQ as f32).abs() < 1e-3);
        assert_eq!(g.pitch_at(g.y(60) + 1.0), 60);
    }

    #[test]
    fn pitch_names_use_c4_is_60() {
        assert_eq!(note_name(60), "C4");
        assert_eq!(note_name(28), "E1");
    }

    #[test]
    fn rect_select_hits_only_overlapping_notes() {
        let notes = [note(1, 60, 0, PPQ), note(2, 64, 4 * PPQ, PPQ)];
        let sel = Rect::from_two_pos(pos2(90.0, 470.0), pos2(150.0, 500.0));
        assert_eq!(ids_in_rect(&notes, &geo(), sel), vec![1]);
    }

    #[test]
    fn velocity_bar_clamps_to_midi_range() {
        assert_eq!(velocity_at(100.0, 100.0, 58.0), 1);
        assert_eq!(velocity_at(0.0, 100.0, 58.0), 127);
        assert_eq!(velocity_at(71.0, 100.0, 58.0), 64);
    }

    #[test]
    fn transpose_stays_in_roll_range() {
        assert!(can_shift([24, 60], 0));
        assert!(!can_shift([24, 60], -1));
        assert!(can_shift([60], 36));
        assert!(!can_shift([60], 37));
    }
}
