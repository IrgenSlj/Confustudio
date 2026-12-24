//! The settings' colours.

use super::*;
use crate::look::{self, GROUPS};
use egui::Vec2;

/// The gap between palette tiles, in pixels.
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

/// The least width of a console's key and of a group's, in pixels: the
/// longest name of each has room.
const CONSOLE: f32 = 84.0;
const NAMED: f32 = 97.0;

/// How many of `count` keys at least `least` wide stand in a row `width`
/// wide.
fn abreast(width: f32, (count, least): (usize, f32), (gap, point): (f32, f32)) -> usize {
    let fit = ((width + gap) / (least * point + gap)) as usize;
    count.min(fit.max(1))
}

/// How tall the colours are across `width` in a set of so many `consoles`,
/// with row keys `row` tall and `gap` apart.
pub(super) fn tall((width, consoles): (f32, usize), (row, gap): (f32, f32), point: f32) -> f32 {
    let (columns, tile) = tiles(width, point);
    let rows = |count: usize, least| count.div_ceil(abreast(width, (count, least), (gap, point)));
    let small = (rows(consoles + 1, CONSOLE) + rows(GROUPS.len(), NAMED)) as f32;
    let palette = (PALETTE.len() / columns) as f32 * (tile.y + TILE_GAP * point);
    row + gap + small * (GROUP * point + gap) + palette
}

/// The theme and Reset to theme, then whose colours show, all the
/// consoles' or one's, then the colour groups as keys, each over a bar of
/// its colour, the chosen one down; under them the palette, each tile with
/// a dot of the ink it wears and the chosen group's colour ringed.
pub(super) fn colours(
    ui: &Ui,
    body: Rect,
    device: &Device<'_>,
    (keys, (chosen, of)): (&Keys<'_>, (usize, Option<u8>)),
    actions: &mut Vec<Action>,
) {
    let tokens = keys.tokens;
    let (c, s) = (&tokens.colours, &tokens.sizes);
    // Whose colours they are: a console's, while the set has it.
    let set = device.set;
    let of = of.filter(|&tab| set.row().any(|t| t == tab));
    let key = of.map(|tab| set.key_at(tab));
    let look = of.map_or_else(|| device.looks.all.clone(), |tab| device.looks.of(set, tab));
    let worn = &look.tokens.colours;
    let px = |v: f32| v * keys.point;
    let (row, gap) = (px(s.touch_min), px(s.space_3));
    // So many small keys in a row, and how wide each is.
    let fit = |count: usize, least| {
        let across = abreast(body.width(), (count, least), (gap, keys.point));
        let wide = (body.width() - (across as f32 - 1.0) * gap) / across as f32;
        (across, wide)
    };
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
        actions.push(Action::Settings(device.settings.plain(key.as_deref())));
    }
    let page = |group, of| Action::Sheet(Some(Sheet::Settings(Page::Colours { group, of })));
    let (across, wide) = fit(set.row().count() + 1, CONSOLE);
    let from = pos2(body.left(), first.bottom() + gap);
    let mut bottom = from.y;
    for (i, to) in [None].into_iter().chain(set.row().map(Some)).enumerate() {
        let at = vec2((i % across) as f32, (i / across) as f32);
        let at = from + at * vec2(wide + gap, px(GROUP) + gap);
        let rect = Rect::from_min_size(at, vec2(wide, px(GROUP)));
        bottom = rect.bottom();
        let on = to == of;
        let clicked = if let Some(tab) = to {
            keys.named(ui, rect, (&set.name_at(tab), None), Some(on))
                .clicked()
        } else {
            keys.keyed(ui, rect, (Text::AllConsoles, None), Some(on))
                .clicked()
        };
        if clicked {
            // The bench is no console's own.
            actions.push(page(if to.is_some() { chosen.max(1) } else { chosen }, to));
        }
    }
    let from = pos2(body.left(), bottom + gap);
    let (columns, wide) = fit(GROUPS.len(), NAMED);
    let groups = GROUPS.iter().enumerate().skip(usize::from(of.is_some()));
    for (place, (i, group)) in groups.enumerate() {
        let (column, line) = ((place % columns) as f32, (place / columns) as f32);
        let at = from + vec2(column * (wide + gap), line * (px(GROUP) + gap));
        let rect = Rect::from_min_size(at, vec2(wide, px(GROUP)));
        bottom = rect.bottom();
        if keys
            .keyed(ui, rect, (group.text, None), Some(i == chosen))
            .clicked()
        {
            actions.push(page(i, of));
        }
        let bar = Rect::from_min_max(
            pos2(rect.left() + gap, rect.bottom() - px(BAR[0])),
            pos2(rect.right() - gap, rect.bottom() - px(BAR[1])),
        );
        let corners = CornerRadius::same(round(px(s.radius_sm)));
        ui.painter()
            .rect_filled(bar, corners, colour((group.of)(worn)));
    }
    let group = &GROUPS[chosen.min(GROUPS.len() - 1)];
    let now = (group.of)(worn);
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
            let next = device.settings.recoloured(key.as_deref(), group.id, name);
            actions.push(Action::Settings(next));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a phone, a tablet and a computer, each group's name stays inside
    /// its key, with room at both ends.
    #[test]
    fn every_colour_group_is_named_inside_its_key() {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::fonts::fonts());
        let tokens = Tokens::built_in(STAGE).unwrap();
        let gap = tokens.sizes.space_3;
        let font = FontId::new(tokens.styles.label_11.size, FontFamily::Proportional);
        let mut most = (0.0_f32, "");
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            for group in &GROUPS {
                let name = group.text.name().to_uppercase();
                let ink = colour(tokens.colours.ink);
                let words = ui.painter().layout_no_wrap(name, font.clone(), ink);
                if words.size().x > most.0 {
                    most = (words.size().x, group.text.name());
                }
            }
        });
        out.textures_delta.clear();
        assert!(most.0 > 0.0);
        for width in 280..700 {
            let width = width as f32;
            let across = abreast(width, (GROUPS.len(), NAMED), (gap, 1.0)) as f32;
            let wide = (width - (across - 1.0) * gap) / across;
            let room = wide - most.0;
            assert!(room >= 6.0, "{}: {room} px over at {width}", most.1);
        }
    }
}
