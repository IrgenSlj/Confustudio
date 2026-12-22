//! How the track strip draws: its well, its keys and the key that adds a
//! track, each also a control for keys and assistive tools.

use std::sync::Arc;

use confu_session::{Select, Session};
use confu_song::{BlockId, Chain, Command, TopologyEdit, Track, TrackKind};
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

use super::{Key as Place, Rail, Strip, pinned};
use crate::app::Action;
use crate::chains;
use crate::keys;
use crate::look;
use crate::seq::light;
use crate::view::{self, Asks};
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
const OFF: f32 = 0.45;
/// The add place's outline.
const ADD_LINE: f32 = 1.5;
/// A lifted key's ring in its light, and the focus ring and its gap.
const RING: f32 = 2.0;
const FOCUS: f32 = 2.0;
const FOCUS_GAP: f32 = 2.0;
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
    let rail = Rail {
        pinned: pinned(session.project(), strip.open).len(),
        ..Rail::of(band)
    };
    let tracks = session.project().tracks();
    let selected = session.selection().track();
    let current = (tracks.iter())
        .position(|t| Some(t.seq) == selected)
        .map(|i| (tracks[i].seq, i));
    // The keys, and after them the key that adds a track.
    let keys = tracks.len() + 1;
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
    let tracks = session.project().tracks();
    // The track gives way to a mix in hand: one key is pressed at a time.
    let voice = matches!(chains::current(session), Some(Chain::Voice(_)));
    let selected = session.selection().track().filter(|_| voice);
    let (scroll, view) = (strip.scroll, rail.tracks());
    let lifted = strip.lifted();
    let mutes = session.mutes();
    let painter = clip(ui, view);
    let mut on_top = None;
    for (index, track) in tracks.iter().enumerate() {
        let face = Face {
            track,
            index,
            current: Some(track.seq) == selected,
            off: mutes.silenced(track.seq),
            lifted: lifted.is_some_and(|l| l.track == track.seq),
        };
        let key = rail.key(index, scroll);
        let rect = match lifted {
            Some(l) if face.lifted => key.translate(vec2(l.dx, 0.0)),
            Some(l) => key.translate(vec2(rail.aside(index, l.from, l.to), 0.0)),
            None => key,
        };
        let focused = control(ui, rect, &face, (tracks, strip.play), asks);
        if face.lifted {
            on_top = Some((rect, face, focused));
            continue;
        }
        if rect.intersects(view) {
            draw(&painter, rect, &face, focused, (tokens, icons));
            let owner = id(track.seq).value();
            asks.strip
                .push((owner, rect.intersect(view), Place::Track(track.seq, index)));
        }
    }
    let add = rail.key(tracks.len(), scroll);
    if lifted.is_none() && add.intersects(view) {
        adder(ui, (add, view), &painter, (tokens, icons), asks);
    }
    if let Some((rect, face, focused)) = on_top {
        draw(&painter, rect, &face, focused, (tokens, icons));
    }
    pinned::show(ui, (session, tokens), (strip, rail), asks);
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
    if crate::view::pressed(ui, &r) {
        asks.actions.push(Action::Pick);
    }
}

/// The key of the track whose sequencer is `seq`.
pub(crate) fn id(seq: BlockId) -> Id {
    Id::unique(("track key", seq))
}

/// The key as a control for keys and assistive tools, read as a button
/// named by its track. Arrows move focus. In Select they also select the
/// track. Enter or Space selects or plays it according to the tab.
fn control(
    ui: &Ui,
    rect: Rect,
    face: &Face<'_>,
    (tracks, play): (&[Track], bool),
    asks: &mut Asks,
) -> bool {
    let seq = face.track.seq;
    let r = ui.interact(rect, id(seq), Sense::focusable_noninteractive());
    let r = if play {
        r
    } else {
        view::tip(r, Text::TrackKey)
    };
    let name = &face.track.name;
    r.widget_info(|| {
        let mut info = WidgetInfo::labeled(egui::Role::Button, true, name);
        info.selected = (!play).then_some(face.current);
        info
    });
    ui.ctx().accesskit_node_builder(r.id, |node| {
        if face.off {
            node.set_description(Text::Muted.name());
        }
        node.add_action(accesskit::Action::Click);
    });
    let clicks = ui.input(|i| i.num_accesskit_action_requests(r.id, accesskit::Action::Click));
    let focused = r.has_focus();
    let (step, presses) = if focused {
        let filter = EventFilter {
            horizontal_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, filter));
        ui.input_mut(|i| {
            let mut n = |key| i64::try_from(keys::take(i, Modifiers::NONE, key)).unwrap_or(0);
            let step = n(Key::ArrowRight) - n(Key::ArrowLeft);
            (step, keys::presses(i))
        })
    } else {
        (0, 0)
    };
    if clicks + presses > 0 {
        asks.actions.push(if play {
            Action::TapTrack(seq)
        } else {
            Action::Select(Select::Track(seq))
        });
    }
    let beside = usize::try_from(face.index as i64 + step).ok();
    if let Some(next) = beside.and_then(|i| tracks.get(i)).filter(|_| step != 0) {
        if !play {
            asks.actions.push(Action::Select(Select::Track(next.seq)));
        }
        ui.memory_mut(|m| m.request_focus(id(next.seq)));
    }
    focused
}

/// Moves the track whose sequencer is `track` to `to`, one undo step.
pub fn move_to(track: BlockId, to: usize) -> Action {
    Action::Edit(Command::Topology(TopologyEdit::MoveTrack {
        track,
        index: to,
    }))
}

/// Paints a key: its well-lit face, the level light, the number and kind,
/// the name.
fn draw(painter: &Painter, rect: Rect, face: &Face<'_>, focused: bool, look: (&Tokens, &Icons)) {
    let (tokens, icons) = look;
    let c = &tokens.colours;
    let [_, led] = light(face.track, c);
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
    if face.lifted {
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
        TrackKind::Drum { .. } => &icons.drum,
        TrackKind::Melodic { .. } => &icons.melodic,
    };
    let kind = Rect::from_center_size(
        pos2(right + KIND_GAP + KIND / 2.0, middle),
        vec2(KIND, KIND),
    );
    icon.paint(painter, kind, ink);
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
