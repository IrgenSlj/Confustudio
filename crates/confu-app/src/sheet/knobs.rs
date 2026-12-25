//! Swap knobs: the places a cap is worn, and under them every cap, the
//! knob's own first. A press puts one on.

use super::*;
use crate::caps::{Cap, Place};

/// Caps in a row, and from how wide a sheet one more.
const COLS: usize = 3;
const WIDE: f32 = 480.0;
/// Its picture's height and its radius, as shares of its cell's width; and
/// its name's height.
const PICTURE: f32 = 0.7;
const RADIUS: f32 = 0.25;
const NAME: f32 = 20.0;
/// How far round the caps stand here.
const TRAVEL: f32 = 0.65;

pub(super) fn knobs(
    ui: &mut Ui,
    body: Rect,
    device: &Device<'_>,
    (keys, place): (&Keys<'_>, Place),
    actions: &mut Vec<Action>,
) {
    let s = &keys.tokens.sizes;
    let px = |v: f32| v * keys.point;
    let (row, gap) = (px(s.touch_min), px(s.space_3));
    let (console, rest) = Place::ALL.split_at(3);
    for (i, places) in [console, rest].into_iter().enumerate() {
        let wide = (body.width() + gap) / places.len() as f32;
        for (k, &to) in places.iter().enumerate() {
            let at = body.min + vec2(k as f32 * wide, i as f32 * (row + gap));
            let rect = Rect::from_min_size(at, vec2(wide - gap, row));
            let on = Some(to == place);
            if keys.named(ui, rect, (to.text().name(), None), on).clicked() {
                actions.push(Action::Sheet(Some(Sheet::Knobs(to))));
            }
        }
    }
    let body = body.with_min_y(body.top() + 2.0 * (row + gap));
    let chosen = &device.settings.caps[place as usize];
    let caps: Vec<Option<&Cap>> = core::iter::once(None)
        .chain(device.caps.0.iter().map(|cap| Some(&**cap)))
        .collect();
    let cols = COLS + usize::from(body.width() > px(WIDE));
    let wide = (body.width() + gap) / cols as f32 - gap;
    let cell = vec2(wide, wide * PICTURE + px(NAME));
    let tall = caps.len().div_ceil(cols) as f32 * (cell.y + gap) - gap;
    settings::scrolled(ui, body, keys, tall, &mut |ui, first| {
        for (i, cap) in caps.iter().enumerate() {
            let at = vec2((i % cols) as f32, (i / cols) as f32) * (cell + vec2(gap, gap));
            let rect = Rect::from_min_size(first + at, cell);
            let id = cap.map_or("", |cap| &cap.id);
            if one(ui, rect, keys, *cap, id == chosen) {
                let mut next = device.settings.clone();
                id.clone_into(&mut next.caps[place as usize]);
                actions.push(Action::Settings(next));
            }
        }
    });
}

/// One cap to press, ringed while it is `on`; whether it was.
fn one(ui: &Ui, rect: Rect, keys: &Keys<'_>, cap: Option<&Cap>, on: bool) -> bool {
    let (c, s) = (&keys.tokens.colours, &keys.tokens.sizes);
    let px = |v: f32| v * keys.point;
    let name = cap.map_or(Text::OwnCap.name(), |cap| &cap.name);
    let r = ui.interact(rect, ui.make_persistent_id(name), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
    in_sight(&r);
    let painter = ui.painter();
    let corner = round(px(s.radius_edge));
    if on {
        painter.rect_filled(rect, corner, colour(c.raised));
    }
    if on || r.has_focus() {
        let ring = Stroke::new(px(ON_RING), colour(c.focus));
        painter.rect_stroke(rect, corner, ring, StrokeKind::Outside);
    }
    let at = pos2(rect.center().x, rect.top() + rect.width() * PICTURE / 2.0);
    let radius = rect.width() * RADIUS;
    match cap {
        Some(cap) => cap.paint(painter, (at, radius), TRAVEL),
        None => {
            let angle = crate::pedal::SWEEP * (2.0 * TRAVEL - 1.0);
            let way = vec2(angle.sin(), -angle.cos()) * radius;
            let line = Stroke::new(px(s.stroke), colour(c.ink_muted));
            painter.circle(at, radius, colour(c.raised), line);
            let line = Stroke::new(px(3.0), colour(c.ink));
            painter.line_segment([at + way * 0.3, at + way * 0.85], line);
        }
    }
    let size = px(keys.tokens.styles.label_11.size);
    let font = FontId::new(size, FontFamily::Proportional);
    let mut job = LayoutJob::simple_singleline(name.to_owned(), font, colour(c.ink));
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let words = painter.layout_job(job);
    let left = rect.center().x - words.size().x / 2.0;
    painter.galley(pos2(left, rect.bottom() - px(NAME)), words, colour(c.ink));
    r.clicked()
}
