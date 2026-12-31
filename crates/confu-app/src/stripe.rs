//! The stripe over a pedal: the grip that moves it along the chain, its
//! presets, its place, and the key that takes it off. The limiter the master
//! ends on and the pedal of a return stay where they are, so they have their
//! presets alone.

use confu_song::{Block, Chain, Command, Project, TopologyEdit};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::accesskit::Role;
use egui::{Align2, FontId, Id, Rect, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};

use crate::action::Action;
use crate::asks::{Asks, pressed};
use crate::chooser::{Chooser, Form};
use crate::fittings::knob::ring;
use crate::mode::Cx;
use crate::order;
use crate::pedal;

/// How tall it is, in rack units: a finger's.
pub(crate) const TALL: f32 = 44.0;
/// Its grip, the place's number and the key that removes the pedal.
const GRIP: f32 = 30.0;
const PLACE: f32 = 34.0;
const REMOVE: f32 = 28.0;
const GAP: f32 = 6.0;

/// Where a pedal stands.
#[derive(Clone, Copy)]
pub(crate) enum Stands<'a> {
    /// At `at` in `chain`, whose pedals lie in `slots`, stripes and all.
    In {
        chain: Chain,
        at: usize,
        slots: &'a [Rect],
    },
    /// Where nothing moves it or takes it off; the words say why, if any.
    Fixed(Option<Text>),
}

/// The stripe of `block` in `rect`, clipped to `clip`; `u` points a unit.
pub(crate) fn show(
    ui: &mut Ui,
    (rect, clip, u): (Rect, Rect, f32),
    (cx, block, stands): (&Cx<'_>, &Block, Stands<'_>),
    chooser: &mut Chooser,
    asks: &mut Asks,
) {
    if !rect.intersects(clip) {
        return;
    }
    let (project, tokens) = (cx.session.project(), cx.tokens);
    let name = pedal::called(project.topology(), block);
    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(rect));
    ui.shrink_clip_rect(clip);
    let mut row = rect;
    if !chooser.names(block.id) {
        match stands {
            Stands::In { chain, at, slots } => {
                if slots.len() > 1 {
                    let grip = row.with_max_x(row.left() + GRIP * u);
                    moves(
                        ui,
                        (grip, clip),
                        (cx, &name),
                        (chain, at, slots, block),
                        asks,
                    );
                    row.min.x = grip.right() + GAP * u;
                }
                let key = row.with_min_x(row.right() - REMOVE * u);
                removes(ui, (key, u), (cx, &name, block), asks);
                let place = key.translate(vec2(-PLACE * u, 0.0)).with_max_x(key.left());
                let words = format!("#{}", at + 1);
                says(ui, place, (&words, &Text::PedalPlace.with(at + 1)), cx);
                row.max.x = place.left() - GAP * u;
            }
            Stands::Fixed(Some(why)) => {
                let place = row.with_min_x(row.right() - 2.0 * PLACE * u);
                says(ui, place, (why.name(), why.name()), cx);
                row.max.x = place.left() - GAP * u;
            }
            Stands::Fixed(None) => {}
        }
    }
    if has_sound(project, block) {
        let room = ui.ctx().content_rect();
        let of = (project, block, &*name);
        let look = (cx.settings, tokens);
        chooser.show(ui, (row, room, Form::Name), of, look, asks);
    }
}

/// Whether `block` has a sound to keep under a name: a module this app knows.
fn has_sound(project: &Project, block: &Block) -> bool {
    (project.block_descriptor(block.id)).is_some_and(|module| !module.params.is_empty())
}

/// The grip in `rect` that moves a pedal along its chain.
fn moves(
    ui: &mut Ui,
    place: (Rect, Rect),
    (cx, name): (&Cx<'_>, &str),
    (chain, at, slots, block): (Chain, usize, &[Rect], &Block),
    asks: &mut Asks,
) {
    let id = format!("pedal {}", block.id);
    let words = Text::MovePedal.with(name);
    let look = (&*words, colour(cx.tokens.colours.ink));
    if let Some(index) = order::grip(ui, place, (&id, at, slots), look, cx.tokens) {
        let block = block.id;
        let edit = TopologyEdit::MoveBlock {
            block,
            chain,
            index,
        };
        asks.actions.push(Action::Edit(Command::Topology(edit)));
    }
}

/// The key in `rect` that takes `block` off its chain.
fn removes(
    ui: &Ui,
    (rect, u): (Rect, f32),
    (cx, name, block): (&Cx<'_>, &str, &Block),
    asks: &mut Asks,
) {
    let c = &cx.tokens.colours;
    // As wide as a finger, past the stripe's end.
    let hit = rect.with_max_x(rect.left() + TALL * u);
    let r = ui.interact(
        hit.intersect(ui.clip_rect()),
        Id::unique(("remove pedal", block.id)),
        Sense::click(),
    );
    let label = Text::RemoveSaid.with(name);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    let at = rect.center();
    let painter = ui.painter();
    painter.circle_filled(at, REMOVE / 2.0 * u, colour(c.raised));
    let (arm, ink) = (4.0 * u, Stroke::new(2.0 * u, colour(c.ink)));
    painter.line_segment([at - vec2(arm, arm), at + vec2(arm, arm)], ink);
    painter.line_segment([at - vec2(arm, -arm), at + vec2(arm, -arm)], ink);
    ring(ui, &r, cx.tokens);
    if pressed(ui, &r) {
        let edit = TopologyEdit::RemoveBlock(block.id);
        asks.actions.push(Action::Edit(Command::Topology(edit)));
    }
}

/// `shown` in `rect`, which reads out as `said`.
fn says(ui: &mut Ui, rect: Rect, (shown, said): (&str, &str), cx: &Cx<'_>) {
    crate::node::node(ui, rect, shown, (Role::Label, said));
    ui.painter().text(
        pos2(rect.center().x, rect.center().y),
        Align2::CENTER_CENTER,
        shown,
        FontId::monospace(cx.tokens.styles.ui_13.size),
        colour(cx.tokens.colours.ink_muted),
    );
}
