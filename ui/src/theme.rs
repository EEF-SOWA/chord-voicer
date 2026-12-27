//! Dark studio theme: slate surfaces, violet for selection and focus, green for transport, amber for bass.
use egui::{Color32, CornerRadius, Stroke, TextStyle};

pub(crate) const BG: Color32 = Color32::from_rgb(15, 23, 42);
pub(crate) const CARD: Color32 = Color32::from_rgb(25, 33, 52);
const SURFACE: Color32 = Color32::from_rgb(30, 41, 59);
pub(crate) const SURFACE_HOVER: Color32 = Color32::from_rgb(51, 65, 85);
const FIELD: Color32 = Color32::from_rgb(11, 18, 34);
const BORDER: Color32 = Color32::from_rgb(45, 55, 75);
/// Outline of controls, at least 3:1 on the panels.
const EDGE: Color32 = Color32::from_rgb(98, 112, 136);
pub(crate) const TEXT: Color32 = Color32::from_rgb(226, 232, 240);
pub(crate) const MUTED: Color32 = Color32::from_rgb(148, 163, 184);
pub(crate) const PRIMARY: Color32 = Color32::from_rgb(139, 92, 246);
const PRIMARY_DEEP: Color32 = Color32::from_rgb(124, 58, 237);
pub(crate) const ACCENT: Color32 = Color32::from_rgb(34, 197, 94);
pub(crate) const ON_ACCENT: Color32 = Color32::from_rgb(15, 23, 42);
pub(crate) const BASS: Color32 = Color32::from_rgb(245, 158, 11);
pub(crate) const ERROR: Color32 = Color32::from_rgb(248, 113, 113);
/// Chord lane cells and the voiced notes under each symbol.
pub(crate) const CELL: Color32 = Color32::from_rgb(46, 38, 92);
pub(crate) const CELL_HOVER: Color32 = Color32::from_rgb(70, 54, 140);
pub(crate) const CELL_NOTES: Color32 = Color32::from_rgb(196, 190, 226);

/// Applies the theme once per egui context; the host may follow the OS light/dark setting, so both get it.
pub(crate) fn ensure(ctx: &egui::Context) {
    let id = egui::Id::unique("chord_voicer_theme");
    if ctx.data(|d| d.get_temp::<bool>(id).is_some()) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(id, true));
    ctx.all_styles_mut(|style| {
        for (text, size) in [
            (TextStyle::Small, 11.0),
            (TextStyle::Body, 13.0),
            (TextStyle::Button, 13.0),
            (TextStyle::Monospace, 13.0),
            (TextStyle::Heading, 16.0),
        ] {
            if let Some(font) = style.text_styles.get_mut(&text) {
                font.size = size;
            }
        }
        let s = &mut style.spacing;
        s.item_spacing = egui::vec2(8.0, 8.0);
        s.button_padding = egui::vec2(12.0, 4.0);
        s.interact_size.y = 32.0;
        // The fade would tint the piano keys and the notes at the roll's edges.
        s.scroll.fade.strength = 0.0;

        let mut v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_corner_radius = CornerRadius::same(8);
        v.menu_corner_radius = CornerRadius::same(8);
        v.extreme_bg_color = FIELD;
        v.faint_bg_color = CARD;
        v.error_fg_color = ERROR;
        v.hyperlink_color = PRIMARY;
        v.slider_trailing_fill = true;
        v.selection.bg_fill = PRIMARY_DEEP;
        v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(221, 214, 254));
        let radius = CornerRadius::same(4);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = CARD;
        w.noninteractive.weak_bg_fill = CARD;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.noninteractive.corner_radius = radius;
        for (state, fill, edge, text) in [
            (&mut w.inactive, SURFACE, EDGE, TEXT),
            (&mut w.hovered, SURFACE_HOVER, MUTED, Color32::WHITE),
            (&mut w.active, SURFACE_HOVER, PRIMARY, Color32::WHITE),
            (&mut w.open, SURFACE_HOVER, PRIMARY, Color32::WHITE),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, edge);
            state.fg_stroke = Stroke::new(1.0, text);
            state.corner_radius = radius;
            state.expansion = 0.0;
        }
        style.visuals = v;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG contrast ratio of two opaque colors.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let luminance = |c: Color32| {
            let [r, g, b, _] = egui::Rgba::from(c).to_array();
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        let (a, b) = (luminance(a), luminance(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn text_and_control_edges_are_legible() {
        for (text, bg) in [
            (TEXT, SURFACE),
            (TEXT, SURFACE_HOVER),
            (TEXT, CELL),
            (TEXT, CELL_HOVER),
            (MUTED, BG),
            (MUTED, CARD),
            (CELL_NOTES, CELL),
            (CELL_NOTES, CELL_HOVER),
            (ERROR, CARD),
            (ON_ACCENT, ACCENT),
            (Color32::WHITE, PRIMARY_DEEP),
        ] {
            assert!(contrast(text, bg) >= 4.5, "{text:?} on {bg:?}");
        }
        for (edge, bg) in [(EDGE, BG), (EDGE, CARD), (PRIMARY, BG), (PRIMARY, CARD)] {
            assert!(contrast(edge, bg) >= 3.0, "{edge:?} on {bg:?}");
        }
    }
}
