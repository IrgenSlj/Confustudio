//! The way of the sound on the screen while the effects lie on the pads:
//! the track, each pedal of its chain, and where it goes, on one line in
//! the track's light. A tap on a pedal picks it.

use egui::{Align2, Color32, CornerRadius, FontId, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use egui::{WidgetInfo, pos2, vec2};

use super::effects::{Board, light};
use super::*;
use confu_session::Select;

/// The line of facts over it.
const HEAD: f32 = 20.0;
/// A pedal's picture: its most and least width, the height for its width,
/// and the least space between two.
const WIDE: [f32; 2] = [112.0, 40.0];
const TALL: f32 = 2.0 / 3.0;
const GAP: f32 = 22.0;
/// The boxes at the ends: their height, the room beside their words and
/// the most they take.
const END: f32 = 42.0;
const IN: f32 = 9.0;
const MOST: f32 = 110.0;
/// The line; the ring round the picked one and how far off it stands; the
/// name under a picture.
const LINE: f32 = 2.6;
const RING: f32 = 2.0;
const OFF: f32 = 3.5;
const NAME: f32 = 11.0;
const UNDER: f32 = 9.0;
/// How strong a pedal shows that is off.
const REST: f32 = 0.35;

/// Draws the way of `chain`'s sound in `room`.
pub fn show(ui: &mut Ui, room: Rect, (cx, chain): (&Cx, Chain), asks: &mut Asks) {
    let (session, tokens) = (cx.session, cx.tokens);
    let topology = session.project().topology();
    let c = &tokens.colours;
    let board = Board::of(session, chain);
    let pedals: Vec<_> = board.all().collect();
    let off = pedals.iter().filter(|pedal| pedal.bypass).count();
    let mut facts = vec![match pedals.len() {
        0 => Text::NoEffects.name().to_owned(),
        1 => Text::OneEffect.name().to_owned(),
        count => Text::EffectCount.with(count),
    }];
    if off > 0 {
        facts.push(Text::EffectsOff.with(off));
    }
    let (head, way) = room.split_top_bottom_at_y(room.top() + HEAD);
    crate::picture::fact(ui, head, "context", &facts, colour(c.led));

    let master = Text::Master.name().to_owned();
    let group = match chain {
        Chain::Voice(voice) => topology.voice(voice).and_then(|voice| voice.group),
        _ => None,
    };
    let to = match (chain, group.and_then(|group| topology.group(group))) {
        (Chain::Master, _) => Text::MasterOut.name().to_owned(),
        (_, Some(group)) => group.name.clone(),
        _ => master.clone(),
    };
    let from = match (chain, Focus::of(session)) {
        (Chain::Voice(_), Some(focus)) => focus.track.name.clone(),
        _ => chains::title(session, chain).unwrap_or(master),
    };
    let led = light(cx, chain);
    let (ink, y) = (colour(led), way.center().y - UNDER);
    let painter = ui.painter().clone();
    let words = |words: &str, size, wide: f32, ink: Color32| {
        let font = FontId::monospace(size);
        let mut job = egui::text::LayoutJob::simple_singleline(words.to_owned(), font, ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(wide);
        painter.layout_job(job)
    };
    // The boxes at the ends stand on the line's light.
    let black = colour(crate::seq::lit_ink(led, tokens));
    let ends = [from, to].map(|name| words(&name.to_uppercase(), 13.0, MOST - 2.0 * IN, black));
    let wide = ends.each_ref().map(|end| end.size().x + 2.0 * IN);
    let line = way.left() + wide[0]..=way.right() - wide[1];
    painter.hline(line.clone(), y, Stroke::new(LINE, ink));
    for (n, end) in ends.into_iter().enumerate() {
        let left = [way.left(), way.right() - wide[1]][n];
        let rect = Rect::from_min_size(pos2(left, y - END / 2.0), vec2(wide[n], END));
        painter.rect_filled(rect, corners(4, 12), ink);
        let at = Align2::CENTER_CENTER.align_size_within_rect(end.size(), rect);
        painter.galley(at.min, end, black);
    }

    // As many as have room, round the picked one.
    let all = *line.end() - *line.start();
    let fit = (((all - GAP) / (WIDE[1] + GAP)) as usize).max(1);
    let picked = board.picked.map(|pedal| pedal.id);
    let at = pedals.iter().position(|pedal| Some(pedal.id) == picked);
    let first = (at.unwrap_or(0).saturating_sub(fit / 2)).min(pedals.len().saturating_sub(fit));
    let shown = &pedals[first..pedals.len().min(first + fit)];
    let step = all / shown.len().max(1) as f32;
    let side = (step - GAP).clamp(WIDE[1], WIDE[0]);
    for (n, block) in shown.iter().enumerate() {
        let middle = pos2(line.start() + (n as f32 + 0.5) * step, y);
        let rect = Rect::from_center_size(middle, vec2(side, side * TALL));
        let reach = Rect::from_center_size(middle, vec2(step, tokens.sizes.touch_min.max(side)));
        let r = ui.interact(reach, Id::unique(("way", block.id)), Sense::click());
        let name = pedal::called(topology, block);
        let on = Some(block.id) == picked;
        let label = Text::PickSaid.with(&name);
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &label));
        let face = pedal::face(block.module);
        let body = match face.is_some_and(|face| face.dark) {
            _ if block.bypass => c.grey_600,
            true => c.grey_800,
            false => tokens.pedal.paper,
        };
        painter.rect_filled(rect, corners(4, 11), colour(c.screen));
        painter.rect_filled(rect, corners(4, 11), colour(body));
        if on {
            let line = Stroke::new(RING, ink);
            let kind = StrokeKind::Outside;
            painter.rect_stroke(rect.expand(OFF), corners(6, 14), line, kind);
        }
        if r.has_focus() {
            let line = Stroke::new(tokens.sizes.stroke_bold, colour(c.focus));
            painter.rect_stroke(rect.expand(OFF), corners(6, 14), line, StrokeKind::Outside);
        }
        let grey = colour(c.grey_400).gamma_multiply(if block.bypass { REST * 2.0 } else { 1.0 });
        let said = words(&name, NAME, step - 4.0, grey);
        let at = pos2(middle.x - said.size().x / 2.0, rect.bottom() + UNDER);
        painter.galley(at, said, grey);
        if r.clicked() {
            asks.actions.push(Action::Select(Select::Block(block.id)));
        }
    }
}

const fn corners(all: u8, fillet: u8) -> CornerRadius {
    CornerRadius {
        se: fillet,
        ..CornerRadius::same(all)
    }
}
