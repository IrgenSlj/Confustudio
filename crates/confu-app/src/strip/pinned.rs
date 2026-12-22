//! The keys that stay at the strip's right end: the master, and before it
//! the returns while the master's key has them open.

use confu_session::Session;
use confu_song::{Chain, Project};
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::{Layer, Rgba, Tokens};
use egui::epaint::{CornerRadius, StrokeKind};
use egui::{Id, Painter, Rect, Sense, Stroke, Ui, WidgetInfo, accesskit, vec2};

use super::draw::{self, INSET, INSET_BOTTOM, KEY, STRIPE, STRIPE_IN};
use super::{Key, Rail, SPACE, Strip, VISIBLE};
use crate::app::Action;
use crate::view::{self, Asks};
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
    sends.sort_unstable();
    sends
}

/// What the rail's last places keep, the master the last, and the returns
/// before it while they are `open`: at least one place stays for the
/// tracks.
pub fn pinned(project: &Project, open: bool) -> Vec<Chain> {
    let sends = if open { sends(project) } else { Vec::new() };
    (sends.into_iter().take(VISIBLE - 2))
        .map(Chain::Return)
        .chain([Chain::Master])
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
    let chains = pinned(project, strip.open);
    let painter = draw::clip(ui, rail.view);
    if strip.open && chains.len() > 1 {
        let first = rail.key(VISIBLE - chains.len(), 0.0);
        let held = first.union(rail.key(VISIBLE - 1, 0.0));
        bezel(ui, rail.well, (held, MASTER), draw::WELL, tokens);
    }
    for (chain, place) in chains.into_iter().zip(VISIBLE - rail.pinned..) {
        let rect = rail.key(place, 0.0);
        let on = chosen == Some(chain);
        let (key, id, name, tip) = match chain {
            Chain::Return(send) => {
                let pedal = (project.topology().return_on(send)).and_then(|r| r.effects.first());
                let name = format!("{}, {}", chains::letter(send), chains::name(send, pedal));
                let id = Id::unique(("return key", send));
                (Key::Return(send), id, Text::SlReturn.with(name), None)
            }
            _ => {
                let name = Text::MasterKey.name().to_owned();
                (
                    Key::Master,
                    Id::unique("master key"),
                    name,
                    Some(Text::MasterKey),
                )
            }
        };
        asks.strip.push((id.value(), rect, key));
        let r = ui.interact(rect, id, Sense::focusable_noninteractive());
        let r = match tip {
            Some(tip) => view::tip(r, tip),
            None => r,
        };
        r.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, &name));
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.add_action(accesskit::Action::Click);
            if key == Key::Master && !project.topology().returns.is_empty() {
                node.set_expanded(strip.open);
            }
        });
        let asked = ui.input(|i| i.num_accesskit_action_requests(r.id, accesskit::Action::Click));
        let typed = if r.has_focus() {
            ui.input_mut(keys::presses)
        } else {
            0
        };
        let action = Action::MixKey(key);
        (asks.actions).extend(core::iter::repeat_n(action, asked + typed));
        face(
            &painter,
            rect,
            (chain, project),
            (on, r.has_focus()),
            tokens,
        );
    }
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

/// Paints the key of `chain`: the master black with its line, a return in
/// the tracks' own material under the mix's light.
fn face(
    painter: &Painter,
    rect: Rect,
    (chain, project): (Chain, &Project),
    (on, focused): (bool, bool),
    tokens: &Tokens,
) {
    let c = &tokens.colours;
    let raised = &tokens.shadows.raise;
    let stands = if on { &tokens.shadows.press } else { raised };
    let (slot, rect) = (rect, paint::face_in(rect, stands, raised));
    if focused {
        let corners = if chain == Chain::Master { MASTER } else { KEY };
        draw::ring(painter, (slot, corners), tokens);
    }
    let inner = Rect::from_min_max(
        rect.min + vec2(INSET, INSET),
        rect.max - vec2(INSET, INSET_BOTTOM),
    );
    let Chain::Return(send) = chain else {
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
        paint::rounded_box(painter, rect, MASTER, c.chip_dark, &dark);
        let ink = c.chip_dark_ring;
        // In hand, its line wears the mix's light.
        let line = Stroke::new(LINE, colour(if on { c.led } else { ink }));
        let inside = |r: u8| r - LINE_IN as u8;
        let corners = CornerRadius {
            nw: inside(MASTER.nw),
            ne: inside(MASTER.ne),
            sw: inside(MASTER.sw),
            se: inside(MASTER.se),
        };
        painter.rect_stroke(rect.shrink(LINE_IN), corners, line, StrokeKind::Inside);
        let words = (Text::MasterChip.name(), Text::MainChip.name());
        words_on(painter, inner, words, (ink, tokens));
        return;
    };
    let (fill, ink, light) = draw::material(c.led, on, tokens);
    paint::rounded_box(painter, rect, KEY, fill, stands);
    draw::stripe(painter, rect, (light, Some(on)));
    let pedal = (project.topology().return_on(send)).and_then(|r| r.effects.first());
    let number = Text::ReturnShort.with(chains::letter(send));
    let under = inner.with_min_y(rect.top() + STRIPE_IN + STRIPE);
    let name = chains::name(send, pedal).to_uppercase();
    words_on(painter, under, (&number, &name), (ink, tokens));
}

/// The key's two lines: what it is, and its name at the bottom.
fn words_on(
    painter: &Painter,
    inner: Rect,
    (top, name): (&str, &str),
    (ink, tokens): (Rgba, &Tokens),
) {
    let ink = colour(ink);
    let foot = draw::name(painter, inner, name, (ink, tokens));
    let number = draw::number(painter, top, (ink, tokens));
    let middle = (inner.top() + foot) / 2.0;
    let at = egui::pos2(inner.left(), middle - number.size().y / 2.0);
    painter.galley(at, number, ink);
}
