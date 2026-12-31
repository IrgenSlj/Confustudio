//! The keys that stay at the strip's right end: the master, and before it
//! the returns while the master's key has them open, and the key that groups
//! the picked tracks. A group's own key is the master's black one too.

use confu_session::Session;
use confu_song::{Chain, Project};
use confu_widgets::paint;
use confu_widgets::sort_few;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Layer, Rgba, Tokens};
use egui::epaint::{CornerRadius, StrokeKind};
use egui::{Color32, Id, Painter, Rect, Sense, Stroke, Ui, WidgetInfo, accesskit, vec2};

use super::draw::{self, INSET, INSET_BOTTOM, KEY, STRIPE, STRIPE_IN};
use super::{Rail, SPACE, Strip, VISIBLE, places};
use crate::action::{Action, StripKey};
use crate::asks;
use crate::asks::Asks;
use crate::trips::{self, Lamp};
use crate::{chains, keys};

/// The master's corners: its lower right one follows the well's.
const MASTER: CornerRadius = CornerRadius {
    se: draw::WELL.se - SPACE as u8,
    ..KEY
};
/// The bezel's shadow on the tracks under it.
const OVER: Layer = Layer {
    inset: false,
    offset: [-1.0, 1.0],
    blur: 9.0,
    spread: 1.0,
    colour: Rgba::hex(0x0000_0080),
};
/// How much of the light line's ink the bezel's edge catches: a dark panel
/// shows it by that.
const EDGE: f32 = 0.45;

/// The light line just inside the master's edge: this thick, this far in.
const LINE: f32 = 1.5;
const LINE_IN: f32 = 1.0;
/// Its side.
const BLACK: Rgba = Rgba::hex(0x0000_00ff);

/// The returns' sends, in order.
fn sends(project: &Project) -> Vec<usize> {
    let mut sends: Vec<usize> = (project.topology().returns.iter())
        .map(|r| r.send)
        .collect();
    sort_few(&mut sends);
    sends
}

/// What one of the rail's last places keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pin {
    /// The key that groups the picked tracks.
    Gather,
    /// A return, by its send.
    Return(usize),
    /// The master.
    Master,
}

/// What the rail's last places keep, the master the last, before it the
/// returns while they are `open`, and first of all the key that groups
/// while tracks are `picked`: at least one place stays for the tracks.
pub fn pinned(project: &Project, open: bool, picked: bool) -> Vec<Pin> {
    let sends = if open { sends(project) } else { Vec::new() };
    let gather = picked.then_some(Pin::Gather);
    let room = VISIBLE - 2 - usize::from(picked);
    (gather.into_iter())
        .chain(sends.into_iter().take(room).map(Pin::Return))
        .chain([Pin::Master])
        .collect()
}

/// Draws the pinned keys on `rail` and lays them out for fingers and keys.
pub(super) fn show(
    ui: &Ui,
    (session, tokens): (&Session, &Tokens),
    (strip, rail): (&Strip, Rail),
    asks: &mut Asks,
) {
    let project = session.project();
    let chosen = chains::current(session);
    let pins = pinned(project, strip.open, !strip.picked.is_empty());
    let painter = draw::clip(ui, rail.view);
    if pins.len() > 1 {
        let first = rail.key(VISIBLE - pins.len(), 0.0);
        let held = first.union(rail.key(VISIBLE - 1, 0.0));
        bezel(ui, rail.well, (held, MASTER), draw::WELL, tokens);
    }
    for (pin, place) in pins.into_iter().zip(VISIBLE - rail.pinned..) {
        let rect = rail.key(place, 0.0);
        let on = match pin {
            Pin::Gather => false,
            Pin::Return(send) => chosen == Some(Chain::Return(send)),
            Pin::Master => chosen == Some(Chain::Master),
        };
        let (key, id, name, tip) = match pin {
            Pin::Gather => {
                let (id, text) = (Id::unique("group key"), Text::GroupTracks);
                (StripKey::Gather, id, text.name().to_owned(), Some(text))
            }
            Pin::Return(send) => {
                let pedal = (project.topology().return_on(send)).and_then(|r| r.effects.first());
                let name = format!("{}, {}", chains::letter(send), chains::name(send, pedal));
                let id = Id::unique(("return key", send));
                (StripKey::Return(send), id, Text::SlReturn.with(name), None)
            }
            Pin::Master => {
                let name = Text::MasterKey.name().to_owned();
                (
                    StripKey::Master,
                    Id::unique("master key"),
                    name,
                    Some(Text::MasterKey),
                )
            }
        };
        asks.strip.push((id.value(), rect, key));
        let returns = pin == Pin::Master && !project.topology().returns.is_empty();
        let opens = returns.then_some(strip.open);
        // The master's key stands for the returns while they are shut.
        let lamp = strip.lamp(|chain| match (pin, chain) {
            (Pin::Return(send), chain) => chain == Chain::Return(send),
            (Pin::Master, Chain::Return(_)) => !strip.open,
            (Pin::Master, chain) => chain == Chain::Master,
            (Pin::Gather, _) => false,
        });
        let focused = control(ui, (rect, id), (key, &name, tip), (on, opens, lamp), asks);
        match pin {
            Pin::Gather => {
                let words = ("+", &*Text::GroupKey.name().to_uppercase());
                let ink = if places::room(project) {
                    1.0
                } else {
                    draw::OFF
                };
                black(&painter, (rect, KEY), words, (on, focused, ink), tokens);
            }
            Pin::Return(send) => back(&painter, rect, (send, project), (on, focused), tokens),
            Pin::Master => {
                let words = (Text::MasterChip.name(), Text::MainChip.name());
                black(&painter, (rect, MASTER), words, (on, focused, 1.0), tokens);
            }
        }
        draw::fault(&painter, rect, lamp, tokens);
    }
}

/// A mix's key for keys and assistive tools: `on` while it is in hand, and
/// open or shut where a second press does that, and its light for broken
/// sound. Whether it has the focus.
pub(super) fn control(
    ui: &Ui,
    (rect, id): (Rect, Id),
    (key, name, tip): (StripKey, &str, Option<Text>),
    (on, open, lamp): (bool, Option<bool>, Option<Lamp>),
    asks: &mut Asks,
) -> bool {
    let r = ui.interact(rect, id, Sense::focusable_noninteractive());
    let r = match tip {
        Some(tip) => asks::tip(r, tip),
        None => r,
    };
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, name));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.add_action(accesskit::Action::Click);
        if let Some(open) = open {
            node.set_expanded(open);
        }
        if let Some(said) = trips::said(lamp) {
            node.set_description(said);
        }
    });
    let asked = ui.input(|i| i.num_accesskit_action_requests(r.id, accesskit::Action::Click));
    let focused = r.has_focus();
    let typed = if focused {
        ui.input_mut(keys::presses)
    } else {
        0
    };
    let action = Action::MixKey(key);
    (asks.actions).extend(core::iter::repeat_n(action, asked + typed));
    focused
}

/// Paints the black bezel that holds the open returns and the master as one
/// group, round what `held` and its corners span in the well `well`: a layer
/// over the tracks, with a floor of its own, as wide as the gap it fills.
pub(crate) fn bezel(
    ui: &Ui,
    well: Rect,
    (held, inner): (Rect, CornerRadius),
    ends: CornerRadius,
    tokens: &Tokens,
) {
    let c = &tokens.colours;
    let painter = ui.painter().with_clip_rect(well.intersect(ui.clip_rect()));
    let wider = |r: u8| r + SPACE as u8;
    let corners = CornerRadius {
        nw: wider(inner.nw),
        sw: wider(inner.sw),
        ..ends
    };
    let around = held.expand(SPACE);
    let ink = c.chip_dark_ring;
    let edge = Layer {
        inset: true,
        offset: [0.0, 0.0],
        blur: 0.0,
        spread: 1.0,
        colour: Rgba {
            a: (EDGE * 255.0) as u8,
            ..ink
        },
    };
    paint::rounded_box(&painter, around, corners, c.chip_dark, &[edge, OVER]);
    painter.rect_filled(held, inner, colour(c.recess));
}

/// Paints a black key with its line, the master's or a group's: its words,
/// the upper small, their ink `lit` in part, and its `corners`.
pub(super) fn black(
    painter: &Painter,
    (rect, corners): (Rect, CornerRadius),
    words: (&str, &str),
    (on, focused, lit): (bool, bool, f32),
    tokens: &Tokens,
) {
    let c = &tokens.colours;
    let (stands, rect) = stand(painter, (rect, corners), (on, focused), tokens);
    // Its side is its own black: the tracks' keys have a light one.
    let dark: Vec<Layer> = (stands.iter().filter(|_| !on))
        .filter(|layer| !layer.inset)
        .map(|layer| match layer.blur {
            0.0 => Layer {
                colour: BLACK,
                ..*layer
            },
            _ => *layer,
        })
        .collect();
    paint::rounded_box(painter, rect, corners, c.chip_dark, &dark);
    let ink = c.chip_dark_ring;
    // In hand, its line wears the mix's light.
    let line = Stroke::new(LINE, colour(if on { c.led } else { ink }));
    let inside = |r: u8| r - LINE_IN as u8;
    let corners = CornerRadius {
        nw: inside(corners.nw),
        ne: inside(corners.ne),
        sw: inside(corners.sw),
        se: inside(corners.se),
    };
    painter.rect_stroke(rect.shrink(LINE_IN), corners, line, StrokeKind::Inside);
    words_on(
        painter,
        within(rect),
        words,
        (colour(ink).gamma_multiply(lit), tokens),
    );
}

/// Paints the key of the return on `send`: the tracks' own material under
/// the mix's light.
fn back(
    painter: &Painter,
    rect: Rect,
    (send, project): (usize, &Project),
    (on, focused): (bool, bool),
    tokens: &Tokens,
) {
    let c = &tokens.colours;
    let (stands, rect) = stand(painter, (rect, KEY), (on, focused), tokens);
    let (fill, ink, light) = draw::material(c.led, on, tokens);
    paint::rounded_box(painter, rect, KEY, fill, stands);
    draw::stripe(painter, rect, (light, Some(on)));
    let pedal = (project.topology().return_on(send)).and_then(|r| r.effects.first());
    let number = Text::ReturnShort.with(chains::letter(send));
    let under = within(rect).with_min_y(rect.top() + STRIPE_IN + STRIPE);
    let name = chains::name(send, pedal).to_uppercase();
    words_on(painter, under, (&number, &name), (colour(ink), tokens));
}

/// How a key in `slot` stands, pressed in while it is `on`: its shadows and
/// its face, with the ring round it while it has the focus.
fn stand<'a>(
    painter: &Painter,
    (slot, corners): (Rect, CornerRadius),
    (on, focused): (bool, bool),
    tokens: &'a Tokens,
) -> (&'a [Layer], Rect) {
    let raised = &tokens.shadows.raise;
    let stands = if on { &tokens.shadows.press } else { raised };
    if focused {
        draw::ring(painter, (slot, corners), tokens);
    }
    (stands, paint::face_in(slot, stands, raised))
}

/// Where a key's words lie in its face.
fn within(rect: Rect) -> Rect {
    Rect::from_min_max(
        rect.min + vec2(INSET, INSET),
        rect.max - vec2(INSET, INSET_BOTTOM),
    )
}

/// The key's two lines: what it is, and its name at the bottom.
fn words_on(
    painter: &Painter,
    inner: Rect,
    (top, name): (&str, &str),
    (ink, tokens): (Color32, &Tokens),
) {
    let foot = draw::name(painter, inner, name, (ink, tokens));
    let number = draw::number(painter, top, (ink, tokens));
    let middle = (inner.top() + foot) / 2.0;
    let at = egui::pos2(inner.left(), middle - number.size().y / 2.0);
    painter.galley(at, number, ink);
}
