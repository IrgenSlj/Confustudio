//! How the track strip draws: its well, its keys and the key that adds a
//! track, each also a control for keys and assistive tools.

use std::sync::Arc;

use confu_session::{Mutes, Select, Session};
use confu_song::{BlockId, Chain, Project, Track, TrackKind};
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Layer, Rgba, Tokens};
use confu_widgets::vector::Icons;
use egui::accesskit;
use egui::epaint::{CornerRadius, StrokeKind};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Color32, EventFilter, FontFamily, FontId, Galley, Id, Key, Modifiers, Painter, Rect, Sense,
    Stroke, Ui, WidgetInfo, pos2, vec2,
};

use super::{Place, Rail, SPACE, Strip, pinned, places};
use crate::action::{Action, StripKey};
use crate::asks;
use crate::asks::Asks;
use crate::chains;
use crate::keys;
use crate::look;
use crate::seq::light;
use crate::trips::{self, Lamp};
use crate::wheel;

/// The well's corners: the device's round one at the bottom right.
pub(super) const WELL: CornerRadius = CornerRadius {
    nw: 10,
    ne: 10,
    sw: 10,
    se: 26,
};
/// A key's corners.
pub(super) const KEY: CornerRadius = CornerRadius {
    nw: 8,
    ne: 8,
    sw: 8,
    se: 14,
};
/// Inside a key: across and at the top, then at the bottom.
pub(super) const INSET: f32 = 9.0;
pub(super) const INSET_BOTTOM: f32 = 8.0;
/// The track's light: a bar across the key's top this far in from its
/// sides and top, this tall, glowing this wide, wider on the current key.
pub(super) const STRIPE_IN: f32 = 6.0;
pub(super) const STRIPE: f32 = 8.0;
const STRIPE_CORNER: u8 = 4;
const GLOW: f32 = 8.0;
const GLOW_CURRENT: f32 = 12.0;
const GLOW_ALPHA: f32 = 0.6;
/// The kind icon's size, and its gap after the number.
const KIND: f32 = 12.0;
const KIND_GAP: f32 = 4.0;
/// A name takes two lines at most.
const NAME_ROWS: usize = 2;
/// A muted key's legend opacity: the key itself stays solid.
pub(super) const OFF: f32 = 0.45;
/// The add place's outline.
const ADD_LINE: f32 = 1.5;
/// A lifted key's ring in its light, and the focus ring and its gap.
const RING: f32 = 2.0;
const FOCUS: f32 = 2.0;
const FOCUS_GAP: f32 = 2.0;
/// The fault light's middle, from the key's top right.
const FAULT: egui::Vec2 = vec2(-13.0, 23.0);
/// A lifted key's shadow, under its own.
const LIFT: Layer = Layer {
    inset: false,
    offset: [0.0, 10.0],
    blur: 22.0,
    spread: -8.0,
    colour: Rgba {
        r: 0,
        g: 0,
        b: 0,
        a: 0x88,
    },
};

/// A track's key as it stands this frame.
struct Face<'a> {
    track: &'a Track,
    index: usize,
    current: bool,
    off: bool,
    lifted: bool,
    /// Picked for a group.
    picked: bool,
    /// Its light for broken sound.
    fault: Option<Lamp>,
}

/// Lays the rail in `band`, the device drawn at `scale` pixels a point,
/// before anything on it draws: a newly current track comes into view and
/// the wheel slides the rail. `mixer` is where the mixer shows, if it
/// does.
pub fn lay(
    ui: &Ui,
    (band, scale): (Rect, f32),
    session: &Session,
    strip: &mut Strip,
    mixer: Option<Rect>,
) {
    let project = session.project();
    let current = match chains::current(session) {
        Some(Chain::Group(group)) => Some(group),
        _ => session.selection().track(),
    };
    let current = strip.stand(project, current);
    let rail = Rail {
        pinned: pinned(project, strip.open, !strip.picked.is_empty()).len(),
        ..Rail::of(band)
    };
    // The keys, and after them the key that adds a track.
    let keys = strip.places.len() + 1;
    strip.fit(rail, keys, current);
    // A lifted key keeps the rail where its finger has it; at either end
    // the wheel goes on.
    if strip.lifted().is_some() {
        return;
    }
    let mut wheel = |rect, id, any| {
        let r = ui.interact(rect, Id::unique(id), Sense::hover());
        let range = (strip.scroll, rail.reach(keys));
        strip.slide(wheel::slide(ui, &r, range, scale, any));
    };
    wheel(rail.view, "track rail", true);
    if let Some(rect) = mixer {
        wheel(rect, "mixer rail", false);
    }
}

/// Draws the strip where [`lay`] put it, lays its keys out for fingers and
/// keys, and collects what they ask for.
pub fn show(
    ui: &Ui,
    (session, tokens, icons): (&Session, &Tokens, &Icons),
    strip: &Strip,
    asks: &mut Asks,
) {
    let Some((rail, _)) = strip.shown else {
        return;
    };
    let c = &tokens.colours;
    paint::rounded_box(
        ui.painter(),
        rail.well,
        WELL,
        c.recess,
        &tokens.shadows.well,
    );
    let project = session.project();
    let tracks = project.tracks();
    // The track gives way to a mix in hand: one key is pressed at a time.
    let chosen = chains::current(session);
    let voice = matches!(chosen, Some(Chain::Voice(_)));
    let selected = session.selection().track().filter(|_| voice);
    let (scroll, view) = (strip.scroll, rail.tracks());
    let lifted = strip.lifted();
    let mutes = session.mutes();
    let painter = clip(ui, view);
    let up = |at: usize| lifted.as_ref().is_some_and(|l| l.from.contains(&at));
    let stands = |at: usize| {
        let by = match &lifted {
            Some(l) if up(at) => l.dx,
            Some(l) => rail.aside(at, &l.from, l.to),
            None => 0.0,
        };
        rail.key(at, scroll).translate(vec2(by, 0.0))
    };
    let frames = |over: bool| {
        for (_, span) in strip.groups.iter().filter(|(_, s)| up(s.start) == over) {
            // A track lifted out of it leaves it; one held over it stands in.
            let held = (span.clone().filter(|&at| over || !up(at))).map(stands);
            if let Some(held) = held.reduce(Rect::union) {
                frame(ui, (rail.well, view), held, KEY, tokens);
            }
        }
    };
    frames(false);
    // What is lifted draws last, over the others.
    let order = (0..strip.places.len()).filter(|&at| !up(at));
    let raised = (0..strip.places.len()).filter(|&at| up(at));
    let mut framed = lifted.is_none();
    for at in order.chain(raised) {
        if up(at) && !framed {
            frames(true);
            framed = true;
        }
        let rect = stands(at);
        let shows = rect.intersects(view);
        let index = match strip.places[at] {
            Place::Group(group, _) => {
                let on = chosen == Some(Chain::Group(group));
                let place = (rect, &painter, shows);
                group_key(
                    ui,
                    place,
                    (project, strip, group),
                    (on, mutes),
                    tokens,
                    asks,
                );
                if shows && !up(at) {
                    let zone = (
                        id(group).value(),
                        rect.intersect(view),
                        StripKey::Group(group, at),
                    );
                    asks.strip.push(zone);
                }
                continue;
            }
            Place::Track(_, index) => index,
        };
        let track = &tracks[index];
        let face = Face {
            track,
            index,
            current: Some(track.seq) == selected,
            off: mutes.silenced(track.seq),
            lifted: up(at),
            picked: strip.picked.contains(&track.seq),
            fault: strip.lamp(|chain| chain == Chain::Voice(track.target)),
        };
        let focused = control(ui, rect, &face, (&strip.places, strip.play), asks);
        if shows {
            draw(&painter, rect, &face, focused, (tokens, icons));
        }
        if shows && !up(at) {
            let zone = StripKey::Track(track.seq, at);
            asks.strip
                .push((id(track.seq).value(), rect.intersect(view), zone));
        }
    }
    let add = rail.key(strip.places.len(), scroll);
    if lifted.is_none() && add.intersects(view) {
        adder(ui, (add, view), &painter, (tokens, icons), asks);
    }
    pinned::show(ui, (session, tokens), (strip, rail), asks);
}

/// Paints the black frame that holds a group's keys or strips, `held`, cut
/// where the rail's `view` ends in the well `well`.
pub(crate) fn frame(
    ui: &Ui,
    (well, view): (Rect, Rect),
    held: Rect,
    inner: CornerRadius,
    tokens: &Tokens,
) {
    if !held.intersects(view) {
        return;
    }
    let well = well.with_max_x(view.right() + SPACE);
    let ends = CornerRadius {
        ne: inner.ne + SPACE as u8,
        se: inner.se + SPACE as u8,
        ..inner
    };
    pinned::bezel(ui, well, (held, inner), ends, tokens);
}

/// The key of `group`, before its tracks: how many it holds, its name, and
/// open while its tracks show.
fn group_key(
    ui: &Ui,
    (rect, painter, shows): (Rect, &Painter, bool),
    (project, strip, group): (&Project, &Strip, BlockId),
    (on, mutes): (bool, &Mutes),
    tokens: &Tokens,
    asks: &mut Asks,
) {
    let Some(named) = project.topology().group(group) else {
        return;
    };
    let open = !strip.folded.contains(&group);
    let count = places::members(project, group).count();
    let off = places::members(project, group).all(|t| mutes.silenced(t.seq));
    let name = Text::GroupOf.with(&named.name);
    // A folded group's key stands for its tracks' too.
    let lamp = strip.lamp(|chain| match chain {
        Chain::Voice(id) => {
            !open && (project.topology().voice(id)).is_some_and(|v| v.group == Some(group))
        }
        chain => chain == Chain::Group(group),
    });
    let key = (StripKey::Group(group, 0), &*name, Some(Text::GroupOf));
    let focused = pinned::control(ui, (rect, id(group)), key, (on, Some(open), lamp), asks);
    if focused {
        walk(ui, id(group), (&strip.places, strip.play), asks);
    }
    if shows {
        let top = if open {
            Text::GroupShort.name().to_owned()
        } else {
            Text::GroupHides.with(count)
        };
        let words = (&*top, &*named.name.to_uppercase());
        let ink = if off { OFF } else { 1.0 };
        pinned::black(painter, (rect, KEY), words, (on, focused, ink), tokens);
        fault(painter, rect, lamp, tokens);
    }
}

/// The key after the tracks: a press opens the machine picker.
fn adder(
    ui: &Ui,
    (rect, view): (Rect, Rect),
    painter: &Painter,
    look: (&Tokens, &Icons),
    asks: &mut Asks,
) {
    let (tokens, icons) = look;
    let c = &tokens.colours;
    // No key: the key's outline in the add line, and a plus.
    let line = Stroke::new(ADD_LINE, colour(c.add_line));
    painter.rect_stroke(rect, KEY, line, StrokeKind::Inside);
    let side = rect.width().min(rect.height()) * 0.4;
    let glyph = Rect::from_center_size(rect.center(), vec2(side, side));
    icons.plus.paint(painter, glyph, colour(c.add_line));
    let r = ui.interact(
        rect.intersect(view),
        Id::unique("add track"),
        Sense::click(),
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, Text::AddTrack.name()));
    if r.has_focus() {
        let ring = Stroke::new(FOCUS, colour(c.focus));
        painter.rect_stroke(rect.expand(FOCUS_GAP), KEY, ring, StrokeKind::Outside);
    }
    if crate::asks::pressed(ui, &r) {
        asks.actions.push(Action::Pick);
    }
}

/// The key of the track or the group `key`.
pub(crate) fn id(key: BlockId) -> Id {
    Id::unique(("track key", key))
}

/// The key as a control for keys and assistive tools, read as a button
/// named by its track. Arrows move focus. In Select they also select the
/// track. Enter or Space selects or plays it according to the tab.
fn control(
    ui: &Ui,
    rect: Rect,
    face: &Face<'_>,
    (places, play): (&[Place], bool),
    asks: &mut Asks,
) -> bool {
    let seq = face.track.seq;
    let r = ui.interact(rect, id(seq), Sense::focusable_noninteractive());
    let r = if play {
        r
    } else {
        asks::tip(r, Text::TrackKey)
    };
    let name = &face.track.name;
    r.widget_info(|| {
        let mut info = WidgetInfo::labeled(egui::Role::Button, true, name);
        info.selected = (!play).then_some(face.current);
        info
    });
    ui.ctx().accesskit_node_builder(r.id, |node| {
        if let Some(said) = trips::said(face.fault) {
            node.set_description(said);
        } else if face.picked {
            node.set_description(Text::Picked.name());
        } else if face.off {
            node.set_description(Text::Muted.name());
        }
        node.add_action(accesskit::Action::Click);
    });
    let clicks = ui.input(|i| i.num_accesskit_action_requests(r.id, accesskit::Action::Click));
    let focused = r.has_focus();
    let presses = if focused {
        walk(ui, r.id, (places, play), asks);
        ui.input_mut(keys::presses)
    } else {
        0
    };
    if clicks + presses > 0 {
        asks.actions.push(if play {
            Action::TapTrack(seq, None)
        } else {
            Action::Select(Select::Track(seq))
        });
    }
    focused
}

/// The arrows on the focused key `from` step the focus along the rail; in
/// Select they take in hand what they reach.
fn walk(ui: &Ui, from: Id, (places, play): (&[Place], bool), asks: &mut Asks) {
    let filter = EventFilter {
        horizontal_arrows: true,
        ..EventFilter::default()
    };
    ui.memory_mut(|m| m.set_focus_lock_filter(from, filter));
    let step = ui.input_mut(|i| {
        let mut n = |key| keys::take(i, Modifiers::NONE, key) as isize;
        n(Key::ArrowRight) - n(Key::ArrowLeft)
    });
    let at = places.iter().position(|p| id(p.id()) == from);
    let next = (at.filter(|_| step != 0)).and_then(|at| places.get(at.checked_add_signed(step)?));
    let Some(&next) = next else {
        return;
    };
    if !play {
        asks.actions.push(Action::Select(match next {
            Place::Track(seq, _) => Select::Track(seq),
            Place::Group(strip, _) => Select::Block(strip),
        }));
    }
    ui.memory_mut(|m| m.request_focus(id(next.id())));
}

/// Paints a key: its well-lit face, the level light, the number and kind,
/// the name.
fn draw(painter: &Painter, rect: Rect, face: &Face<'_>, focused: bool, look: (&Tokens, &Icons)) {
    let (tokens, icons) = look;
    let c = &tokens.colours;
    let [_, led] = light(face.track, tokens);
    let own = led;
    // The pads' own material, raised; the current key is pressed in and
    // turned about: its body in the track's colour, its light white. A
    // muted key keeps its body and shadow; its light goes out and its
    // legend fades.
    let fade = if face.off { OFF } else { 1.0 };
    let (fill, ink, led) = material(led, face.current, tokens);
    let ink = colour(ink).gamma_multiply(fade);
    let raised = &tokens.shadows.raise;
    let stands = if face.current {
        &tokens.shadows.press
    } else {
        raised
    };
    let (slot, rect) = (rect, paint::face_in(rect, stands, raised));
    let mut shadow = stands.to_vec();
    if face.lifted {
        shadow.insert(0, LIFT);
    }
    paint::rounded_box(painter, rect, KEY, fill, &shadow);
    if face.lifted || face.picked {
        let ring = Stroke::new(RING, colour(own));
        painter.rect_stroke(rect, KEY, ring, StrokeKind::Outside);
    }
    if focused {
        ring(painter, (slot, KEY), tokens);
    }
    let inner = Rect::from_min_max(
        rect.min + vec2(INSET, INSET),
        rect.max - vec2(INSET, INSET_BOTTOM),
    );
    let light = match (face.off, face.current) {
        (true, _) => (c.grey_300, None),
        (false, current) => (led, Some(current)),
    };
    stripe(painter, rect, light);
    // The name sits on the bottom; the number and kind halfway between the
    // light and where a name of two lines would start, so every key's
    // number lines up.
    let foot = name(
        painter,
        inner,
        &face.track.name.to_uppercase(),
        (ink, tokens),
    );
    let middle = (rect.top() + STRIPE_IN + STRIPE + foot) / 2.0;
    let number = number(painter, &format!("{:02}", face.index + 1), (ink, tokens));
    let at = pos2(inner.left(), middle - number.size().y / 2.0);
    let right = at.x + number.size().x;
    painter.galley(at, number, ink);
    let icon = match face.track.kind {
        TrackKind::Drum { .. } | TrackKind::Kit => &icons.drum,
        TrackKind::Melodic { .. } => &icons.melodic,
    };
    let kind = Rect::from_center_size(
        pos2(right + KIND_GAP + KIND / 2.0, middle),
        vec2(KIND, KIND),
    );
    icon.paint(painter, kind, ink);
    fault(painter, rect, face.fault, tokens);
}

/// The little light for broken sound on the key at `rect`, if it has one:
/// at its right, under the track's light.
pub(super) fn fault(painter: &Painter, rect: Rect, lamp: Option<Lamp>, tokens: &Tokens) {
    if let Some(lamp) = lamp {
        lamp.paint(painter, rect.right_top() + FAULT, tokens);
    }
}

/// A key's body, legend and light, for a track or a return lit in `led`:
/// in hand, the two colours change places.
pub(super) fn material(led: Rgba, current: bool, tokens: &Tokens) -> (Rgba, Rgba, Rgba) {
    let c = &tokens.colours;
    if current {
        let ink = tokens.palette[look::ink(&tokens.palette, led)];
        (led, ink, c.milk_50)
    } else {
        (c.pad, c.pad_ink, led)
    }
}

/// Paints the keys in `view`, with room for a ring round them.
pub(super) fn clip(ui: &Ui, view: Rect) -> Painter {
    let shown = view.expand(RING + FOCUS_GAP);
    ui.painter().with_clip_rect(shown.intersect(ui.clip_rect()))
}

/// The ring round a focused key in `slot`, rounded with its `corners`.
pub(super) fn ring(painter: &Painter, (slot, corners): (Rect, CornerRadius), tokens: &Tokens) {
    let wider = |r: u8| r + FOCUS_GAP as u8;
    let around = CornerRadius {
        nw: wider(corners.nw),
        ne: wider(corners.ne),
        sw: wider(corners.sw),
        se: wider(corners.se),
    };
    let ring = Stroke::new(FOCUS, colour(tokens.colours.focus));
    painter.rect_stroke(slot.expand(FOCUS_GAP), around, ring, StrokeKind::Outside);
}

/// The light across a key's top; it glows unless it is out, wider on the
/// current key.
pub(super) fn stripe(painter: &Painter, rect: Rect, (lamp, current): (Rgba, Option<bool>)) {
    let stripe = Rect::from_min_max(
        rect.min + vec2(STRIPE_IN, STRIPE_IN),
        pos2(rect.right() - STRIPE_IN, rect.top() + STRIPE_IN + STRIPE),
    );
    let halo = current.map(|current| Layer {
        inset: false,
        offset: [0.0, 0.0],
        blur: if current { GLOW_CURRENT } else { GLOW },
        spread: 0.0,
        colour: Rgba {
            a: (GLOW_ALPHA * 255.0) as u8,
            ..lamp
        },
    });
    let corners = CornerRadius::same(STRIPE_CORNER);
    paint::rounded_box(painter, stripe, corners, lamp, halo.as_slice());
}

/// Writes `name` along the bottom of `inner`, and returns where a name of
/// two lines would start.
pub(super) fn name(
    painter: &Painter,
    inner: Rect,
    name: &str,
    (ink, tokens): (Color32, &Tokens),
) -> f32 {
    let label = &tokens.styles.label_11;
    let line = label.size * label.leading;
    let job = LayoutJob {
        wrap: TextWrapping {
            max_width: inner.width(),
            max_rows: NAME_ROWS,
            break_anywhere: false,
            overflow_character: None,
        },
        ..LayoutJob::single_section(
            name.to_owned(),
            TextFormat {
                font_id: FontId::new(label.size, FontFamily::Proportional),
                extra_letter_spacing: label.tracking * label.size,
                line_height: Some(line),
                color: ink,
                ..TextFormat::default()
            },
        )
    };
    let name = painter.layout_job(job);
    let at = pos2(inner.left(), inner.bottom() - name.size().y);
    painter.galley(at, name, ink);
    inner.bottom() - NAME_ROWS as f32 * line
}

/// A key's number, laid out in the values' face.
pub(super) fn number(
    painter: &Painter,
    number: &str,
    (ink, tokens): (Color32, &Tokens),
) -> Arc<Galley> {
    let font = FontId::new(tokens.styles.value_11.size, FontFamily::Monospace);
    painter.layout_no_wrap(number.to_owned(), font, ink)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_muted_key_keeps_its_body_and_fades_its_legend() {
        let project = confu_song::Project::legacy_factory();
        let track = &project.tracks()[0];
        let tokens = Tokens::built_in("studio").expect("a built-in theme");
        let icons = Icons::built_in().expect("the built-in icons read");
        let c = &tokens.colours;
        let paint = |off| {
            let ctx = egui::Context::default();
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let face = Face {
                    track,
                    index: 0,
                    current: false,
                    off,
                    lifted: false,
                    picked: false,
                    fault: None,
                };
                let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(80.0, 72.0));
                draw(ui.painter(), rect, &face, false, (&tokens, &icons));
            });
            output.textures_delta.clear();
            let shapes = output.shapes.into_iter().map(|s| s.shape);
            let body = shapes
                .clone()
                .any(|s| matches!(s, egui::Shape::Rect(r) if r.fill == colour(c.pad)));
            let inks: Vec<u8> = (shapes.filter_map(|s| match s {
                egui::Shape::Text(t) => Some(t.galley.job.sections[0].format.color.a()),
                _ => None,
            }))
            .collect();
            (body, inks)
        };
        let (body, inks) = paint(false);
        assert!(body && inks.iter().all(|&a| a == 255), "{inks:?}");
        let (body, inks) = paint(true);
        assert!(body, "the key stays solid");
        assert!(
            !inks.is_empty() && inks.iter().all(|&a| a < 255),
            "{inks:?}"
        );
    }

    /// The key in hand turns its colours about: its body wears the track's,
    /// its light goes white, and its legend still reads.
    #[test]
    fn the_key_in_hand_swaps_its_body_and_its_light() {
        for theme in ["studio", "stage"] {
            let tokens = Tokens::built_in(theme).expect("a built-in theme");
            let c = &tokens.colours;
            for led in [c.track_drums_led, c.track_bass_led, c.track_lead_led, c.led] {
                assert_eq!(material(led, false, &tokens), (c.pad, c.pad_ink, led));
                let (body, ink, light) = material(led, true, &tokens);
                assert_eq!((body, light), (led, c.milk_50));
                assert!(ink.contrast(body) >= 4.5, "{theme}: {led:?}");
            }
        }
    }
}
