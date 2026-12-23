//! The settings' colours.

use super::*;
use crate::look::{self, GROUPS};
use egui::Vec2;

/// The colour groups' keys a row, and the gap between palette tiles, in
/// pixels.
const GROUP_COLUMNS: f32 = 3.0;
const TILE_GAP: f32 = 4.0;
/// The ink dot in a palette tile's corner, and its inset.
const INK_DOT: f32 = 6.0;

/// The least width of a tile for the palette to lie in half as many rows,
/// a tile's most height, and the groups' keys' height, in pixels.
const TILE: f32 = 23.0;
const TILE_TALL: f32 = 30.0;
const GROUP: f32 = 36.0;
/// From a group's foot to its colour's bar, top and bottom.
const BAR: [f32; 2] = [8.0, 4.0];

/// The palette across `width`: its columns and a tile's size.
fn tiles(width: f32, point: f32) -> (usize, Vec2) {
    let wide = |columns: f32| (width + TILE_GAP * point) / columns - TILE_GAP * point;
    let (columns, wide) = if wide(16.0) >= TILE * point {
        (16, wide(16.0))
    } else {
        (8, wide(8.0))
    };
    (columns, vec2(wide, wide.min(TILE_TALL * point)))
}

/// How tall the colours are across `width`, with row keys `row` tall and
/// `gap` apart.
pub(super) fn tall(width: f32, (row, gap): (f32, f32), point: f32) -> f32 {
    let (columns, tile) = tiles(width, point);
    let groups = (GROUPS.len() as f32 / GROUP_COLUMNS).ceil() * (GROUP * point + gap);
    row + gap + groups + (PALETTE.len() / columns) as f32 * (tile.y + TILE_GAP * point)
}

/// The theme and Reset to theme, then the colour groups as keys, each over
/// a bar of its colour, the chosen one down; under them the palette, each
/// tile with a dot of the ink it wears and the chosen group's colour
/// ringed.
pub(super) fn colours(
    ui: &Ui,
    body: Rect,
    device: &Device<'_>,
    (keys, chosen): (&Keys<'_>, usize),
    actions: &mut Vec<Action>,
) {
    let tokens = keys.tokens;
    let (c, s) = (&tokens.colours, &tokens.sizes);
    let px = |v: f32| v * keys.point;
    let (row, gap) = (px(s.touch_min), px(s.space_3));
    let wide = (body.width() - (GROUP_COLUMNS - 1.0) * gap) / GROUP_COLUMNS;
    let columns = GROUP_COLUMNS as usize;
    let named = if tokens.theme == STAGE {
        Text::ThemeStage
    } else {
        Text::ThemeStudio
    };
    let first = body.with_max_y(body.top() + row);
    let half = (body.width() - gap) / 2.0;
    let theme = first.with_max_x(first.left() + half);
    if keys.choice(ui, theme, Text::Theme, named).clicked() {
        actions.push(Action::Look);
    }
    let reset = first.with_min_x(first.right() - half);
    if keys.key(ui, reset, Text::ResetColours, None).clicked() {
        actions.push(Action::Settings(Settings {
            colours: Default::default(),
            ..device.settings.clone()
        }));
    }
    let from = pos2(body.left(), first.bottom() + gap);
    let mut bottom = from.y;
    for (i, group) in GROUPS.iter().enumerate() {
        let (column, line) = ((i % columns) as f32, (i / columns) as f32);
        let at = from + vec2(column * (wide + gap), line * (px(GROUP) + gap));
        let rect = Rect::from_min_size(at, vec2(wide, px(GROUP)));
        bottom = rect.bottom();
        if keys
            .keyed(ui, rect, (group.text, None), Some(i == chosen))
            .clicked()
        {
            actions.push(Action::Sheet(Some(Sheet::Settings(Page::Colours {
                group: i,
            }))));
        }
        let bar = Rect::from_min_max(
            pos2(rect.left() + gap, rect.bottom() - px(BAR[0])),
            pos2(rect.right() - gap, rect.bottom() - px(BAR[1])),
        );
        let corners = CornerRadius::same(round(px(s.radius_sm)));
        ui.painter()
            .rect_filled(bar, corners, colour((group.of)(c)));
    }
    let group = &GROUPS[chosen.min(GROUPS.len() - 1)];
    let now = (group.of)(c);
    let (across, tile) = tiles(body.width(), keys.point);
    let step = tile + Vec2::splat(px(TILE_GAP));
    let top = bottom + gap;
    let corners = CornerRadius::same(round(px(s.radius_sm)));
    let outline = Stroke::new(px(1.0), colour(c.ink).gamma_multiply(MUTED / 4.0));
    for (i, name) in PALETTE.iter().enumerate() {
        let at = pos2(
            body.left() + (i % across) as f32 * step.x,
            top + (i / across) as f32 * step.y,
        );
        let rect = Rect::from_min_size(at, tile);
        let fill = tokens.palette[i];
        let r = ui.interact(rect, ui.make_persistent_id(("palette", i)), Sense::click());
        let label = name.trim_start_matches("pal-").replace('-', " ");
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, fill == now, &label));
        let r = r.on_hover_text(&label);
        let painter = ui.painter();
        painter.rect_filled(rect, corners, colour(fill));
        painter.rect_stroke(rect, corners, outline, StrokeKind::Inside);
        let ink = tokens.palette[look::ink(&tokens.palette, fill)];
        let dot = rect.right_bottom() - vec2(1.0, 1.0) * px(INK_DOT + TILE_GAP / 2.0);
        painter.circle_filled(dot, px(INK_DOT / 2.0), colour(ink));
        if fill == now || r.has_focus() {
            let ring = Stroke::new(px(ON_RING), colour(c.focus));
            painter.rect_stroke(rect, corners, ring, StrokeKind::Outside);
        }
        if r.clicked() {
            let mut picks = device.settings.colours.clone();
            picks.insert(group.id.to_owned(), (*name).to_owned());
            actions.push(Action::Settings(Settings {
                colours: picks,
                ..device.settings.clone()
            }));
        }
    }
}
