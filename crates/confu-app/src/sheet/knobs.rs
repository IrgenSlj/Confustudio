//! Swap knobs: the places a cap is worn, and under them every cap, the
//! knob's own first. A press puts one on. At its foot the person brings in a
//! cap of their own, and hands on or deletes the one worn there.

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
    (keys, place, asks): (&Keys<'_>, Place, bool),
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
                actions.push(Action::Sheet(Some(Sheet::Knobs(to, false))));
            }
        }
    }
    let chosen = &device.settings.caps[place as usize];
    let foot = body.with_min_y(body.bottom() - row);
    let own = device
        .caps
        .0
        .iter()
        .find(|cap| cap.id == *chosen && cap.own > 0);
    yours(
        ui,
        foot,
        (keys, place, asks),
        own.map(|cap| &**cap),
        actions,
    );
    let body = body
        .with_min_y(body.top() + 2.0 * (row + gap))
        .with_max_y(foot.top() - gap);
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

/// The foot's keys: a cap of the person's own comes in, and `own`, the one
/// worn at `place`, goes out to others or, once they confirm it, for good.
fn yours(
    ui: &Ui,
    rect: Rect,
    (keys, place, asks): (&Keys<'_>, Place, bool),
    own: Option<&Cap>,
    actions: &mut Vec<Action>,
) {
    let ask = |asks| Action::Sheet(Some(Sheet::Knobs(place, asks)));
    let Some(cap) = own else {
        if keys.key(ui, rect, Text::ImportCap, None).clicked() {
            actions.push(Action::Page(Ask::ImportCap));
        }
        return;
    };
    let gap = keys.tokens.sizes.space_3 * keys.point;
    let wide = (rect.width() + gap) / 3.0;
    if asks {
        // Room for the cap's name beside the words.
        let no = rect.with_min_x(rect.right() - wide + gap);
        let yes = rect.with_max_x(no.left() - gap);
        let named = (Text::ConfirmDelete, Some(&*cap.name));
        if keys.keyed(ui, yes, named, None).clicked() {
            actions.extend([Action::Page(Ask::DeleteCap(cap.own)), ask(false)]);
        }
        if keys.key(ui, no, Text::Cancel, None).clicked() {
            actions.push(ask(false));
        }
        return;
    }
    let does = [
        (Text::ImportCap, Action::Page(Ask::ImportCap)),
        (Text::ShareCap, Action::Page(Ask::ShareCap(cap.own))),
        (Text::DeleteCap, ask(true)),
    ];
    for (i, (text, action)) in does.into_iter().enumerate() {
        let at = rect.min + vec2(i as f32 * wide, 0.0);
        let rect = Rect::from_min_size(at, vec2(wide - gap, rect.height()));
        if keys.key(ui, rect, text, None).clicked() {
            actions.push(action);
        }
    }
}

/// One cap to press, ringed while it is `on`; whether it was.
fn one(ui: &Ui, rect: Rect, keys: &Keys<'_>, cap: Option<&Cap>, on: bool) -> bool {
    let (c, s) = (&keys.tokens.colours, &keys.tokens.sizes);
    let px = |v: f32| v * keys.point;
    let name = cap.map_or(Text::OwnCap.name(), |cap| &cap.name);
    let r = ui.interact(
        rect,
        ui.make_persistent_id(cap.map_or("", |cap| &cap.id)),
        Sense::click(),
    );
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
            let angle = crate::fittings::knob::SWEEP * (2.0 * TRAVEL - 1.0);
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
