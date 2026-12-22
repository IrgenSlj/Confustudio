//! The echo's keys, on a sunk plate over its foot: its mode, and one key a
//! playback head. The last head on stays on.

use confu_modules::echo::HEAD_SETS;
use confu_song::Block;
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::Rgba;
use egui::accesskit::Role;
use egui::{
    Align2, Color32, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};

use super::{DECAL, LEGEND_TYPE, decal, font, print_ink};
use crate::app::Action;
use crate::control::Param;
use crate::mode::Cx;
use crate::view::{Asks, pressed};

/// The plate: its left, top, width and height, and its inset.
const PLATE: [f32; 4] = [14.5, 268.5, 253.5, 94.0];
const INSET: f32 = 8.0;
/// A row's height, the gap between two and between its keys.
const ROW: f32 = 36.0;
const ROW_GAP: f32 = 6.0;
const KEY_GAP: f32 = 4.0;
/// From the plate's inset to the first key, past the row's name.
const NAME: f32 = 58.0;
const TYPE: f32 = 12.0;

/// Draws the keys of `block`, an echo with its top left at `at`; those
/// that are on are lit in `light`.
pub fn show(
    ui: &mut Ui,
    (at, u, clip): (Pos2, f32, Rect),
    (cx, block, name): (&Cx, &Block, &str),
    light: Rgba,
    asks: &mut Asks,
) {
    let (project, tokens) = (cx.session.project(), cx.tokens);
    let of = |id| Param::of(project, block.id, id);
    let (Some(mode), Some(heads)) = (of("mode"), of("heads")) else {
        return;
    };
    let plate = Rect::from_min_size(
        at + vec2(PLATE[0], PLATE[1]) * u,
        vec2(PLATE[2], PLATE[3]) * u,
    );
    if !plate.intersects(clip) {
        return;
    }
    let painter = ui.painter_at(clip);
    let corner = round(tokens.sizes.radius_sm * u).into();
    let sunk = &tokens.shadows.well;
    paint::rounded_box(&painter, plate, corner, tokens.colours.grey_400, sunk);

    let picked = mode.value(project).round() as usize;
    let set = HEAD_SETS[(heads.value(project).round() as usize).min(HEAD_SETS.len() - 1)];
    let modes = (mode.descriptor.labels.iter().enumerate()).map(|(n, words)| Key {
        words: (*words).to_owned(),
        label: (*words).to_owned(),
        on: n == picked,
        edit: (n != picked).then(|| mode.set(n as f64)),
    });
    let playing = (0..3).map(|head| {
        let next = set ^ (1 << head);
        Key {
            words: format!("{}", head + 1),
            label: Text::Head.with(head + 1),
            on: set & (1 << head) != 0,
            edit: (HEAD_SETS.iter().position(|&s| s == next)).map(|n| heads.set(n as f64)),
        }
    });
    let rows = [
        (
            (Role::RadioGroup, egui::Role::RadioButton),
            (mode.descriptor.name, Text::ModeOf.with(name)),
            modes.collect::<Vec<_>>(),
        ),
        (
            (Role::Group, egui::Role::CheckBox),
            (Text::Heads.name(), Text::HeadsOf.with(name)),
            playing.collect(),
        ),
    ];
    for (n, ((group, role), (words, label), keys)) in rows.into_iter().enumerate() {
        let top = plate.top() + (INSET + n as f32 * (ROW + ROW_GAP)) * u;
        let row = Rect::from_min_max(
            pos2(plate.left() + INSET * u, top),
            pos2(plate.right() - INSET * u, top + ROW * u),
        );
        let shown = row.intersect(clip);
        if !shown.is_positive() {
            continue;
        }
        crate::sliders::node(ui, shown, &label, (group, &label));
        let name_at = pos2(row.left(), row.center().y - DECAL / 2.0 * u);
        let size = (u, LEGEND_TYPE, DECAL);
        decal(&painter, (name_at, words.to_uppercase()), size, tokens);
        let from = row.left() + NAME * u;
        let width = (row.right() - from + KEY_GAP * u) / keys.len() as f32;
        for (k, key) in keys.into_iter().enumerate() {
            let left = from + k as f32 * width;
            let rect = Rect::from_min_max(
                pos2(left, row.top()),
                pos2(left + width - KEY_GAP * u, row.bottom()),
            );
            let hit = rect.intersect(clip);
            if !hit.is_positive() {
                continue;
            }
            let r = ui.interact(
                hit,
                Id::unique(("echo key", block.id, n, k)),
                Sense::click(),
            );
            r.widget_info(|| WidgetInfo::selected(role, true, key.on, &key.label));
            let corner = round(tokens.sizes.radius_sm * u);
            let (fill, ink, edge) = if key.on {
                let ink = colour(crate::side::ink(light, tokens));
                (colour(light), ink, Color32::TRANSPARENT)
            } else {
                let ink = colour(print_ink(tokens));
                (Color32::TRANSPARENT, ink, ink.gamma_multiply(0.3))
            };
            let edge = Stroke::new(u, edge);
            painter.rect(rect, corner, fill, edge, StrokeKind::Inside);
            let centre = rect.center();
            painter.text(
                centre,
                Align2::CENTER_CENTER,
                key.words,
                font(TYPE * u),
                ink,
            );
            if pressed(ui, &r) {
                asks.actions.extend(key.edit.map(Action::Edit));
            }
            if r.has_focus() {
                let focus = Stroke::new(tokens.sizes.stroke_bold, colour(tokens.colours.focus_led));
                painter.rect_stroke(rect, corner, focus, StrokeKind::Outside);
            }
        }
    }
}

/// One key: what is printed on it, what it is called, whether it is on
/// and the edit a press makes, if it makes one.
struct Key {
    words: String,
    label: String,
    on: bool,
    edit: Option<confu_song::Command>,
}
