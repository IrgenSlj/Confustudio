//! The pedalboard's keys, as the first version had them in the effects
//! rack: a Remove key over each pedal, and under the last one the Add
//! effect key, which opens the effect picker above it. The picker is two
//! columns of pedal cards at the first version's sizes, each with its
//! print's plate, its name and what it does, one of each effect a chain
//! does not already have. A choice puts the pedal at the chain's end, as
//! one undo step; the groove plays on through every edit.

use std::sync::Arc;

use confu_sdk::Family;
use confu_session::Select;
use confu_song::{Block, Chain, Command, Project, TopologyEdit, descriptor};
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::Tokens;
use confu_widgets::vector::Icons;
use egui::accesskit::Role;
use egui::epaint::StrokeKind;
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align2, Color32, Galley, Id, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, WidgetInfo, pos2,
    vec2,
};

use crate::app::Action;
use crate::chains;
use crate::pedal::{self, Face, font, print_ink, ring};
use crate::view::{Asks, pressed};

/// A card, the gap between the two columns and between rows.
const CARD: [f32; 2] = [136.0, 133.5];
const GAP: f32 = pedal::WIDTH - 2.0 * CARD[0];
const ROW_GAP: f32 = 10.5;
/// The print's plate on a card: its inset and size.
const INSET: f32 = 7.0;
const ART: [f32; 2] = [CARD[0] - 2.0 * INSET, 81.5];
/// The name's and the kind's tops, and their type sizes; a kind of more
/// letters than a line holds takes another, and its row grows by as much.
const NAME_Y: f32 = 93.5;
const KIND_Y: f32 = 113.0;
const NAME_TYPE: f32 = 13.0;
const KIND_TYPE: f32 = 11.0;
const KIND_LINE: f32 = 11.5;
const KIND_LETTERS: usize = 14;
/// The Add effect key's height, its plus's size and the gap under it.
const ADD: f32 = 96.0;
const PLUS: f32 = 40.0;
const PLUS_GAP: f32 = 8.0;
/// The picker's gap above the Add effect key.
const ABOVE_ADD: f32 = 12.0;
/// A Remove key's size, its row over a pedal, and the area a finger hits.
pub const HEAD: f32 = 36.0;
const REMOVE: f32 = 28.0;
const HIT: f32 = 44.0;

/// The pedalboard's keys, and whether its picker is open.
#[derive(Default)]
pub struct Board {
    open: bool,
}

impl Board {
    /// Whether the picker is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the picker.
    pub fn open(&mut self) {
        self.open = true;
    }

    /// Shuts the picker.
    pub fn close(&mut self) {
        self.open = false;
    }

    /// How tall the picker and the Add effect key are for `chain`.
    pub fn height(&self, chain: &[Block]) -> f32 {
        let picker = match self.open {
            true => {
                rows(&available(chain))
                    .iter()
                    .map(|r| r + ROW_GAP)
                    .sum::<f32>()
                    - ROW_GAP
                    + ABOVE_ADD
            }
            false => 0.0,
        };
        picker + ADD
    }

    /// The Remove key over `block`'s pedal, whose top left is `at`, `u`
    /// points a unit, clipped to `clip`.
    pub fn remove(
        &self,
        ui: &Ui,
        (at, u, clip): (Pos2, f32, Rect),
        block: &Block,
        tokens: &Tokens,
        asks: &mut Asks,
    ) {
        let p = &tokens.pedal;
        let name = descriptor(block.module).map_or(block.module, |d| d.name);
        let key = Rect::from_min_size(
            at + vec2(pedal::WIDTH - REMOVE, -(HEAD + REMOVE) / 2.0) * u,
            vec2(REMOVE, REMOVE) * u,
        );
        let painter = ui.painter_at(clip);
        let shade = key.translate(vec2(0.0, 2.0 * u));
        painter.circle_filled(shade.center(), REMOVE / 2.0 * u, colour(p.decal_shade));
        painter.circle_filled(key.center(), REMOVE / 2.0 * u, colour(p.decal));
        let ink = Stroke::new(2.0 * u, colour(print_ink(tokens)));
        let arm = 4.0 * u;
        let c = key.center();
        painter.line_segment([c + vec2(-arm, -arm), c + vec2(arm, arm)], ink);
        painter.line_segment([c + vec2(arm, -arm), c + vec2(-arm, arm)], ink);
        let hit = Rect::from_center_size(key.center(), vec2(HIT, HIT) * u).intersect(clip);
        if !hit.is_positive() {
            return;
        }
        let r = ui.interact(hit, Id::unique(("remove pedal", block.id)), Sense::click());
        let label = Text::RemoveSaid.with(name);
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        ring(ui, &r, tokens);
        if pressed(ui, &r) {
            let edit = TopologyEdit::RemoveBlock(block.id);
            asks.actions.push(Action::Edit(Command::Topology(edit)));
        }
    }

    /// The picker, if open, then the Add effect key, from `at`, `u`
    /// points a unit, clipped to `clip`, for `chain` (its pedals `on`).
    pub fn show(
        &mut self,
        ui: &mut Ui,
        (at, u, clip): (Pos2, f32, Rect),
        (project, chain, on): (&Project, Chain, &[Block]),
        (tokens, icons): (&Tokens, &Icons),
        asks: &mut Asks,
    ) {
        let place = |x: f32, y: f32| at + vec2(x, y) * u;
        let mut top = 0.0;
        if self.open {
            let faces = available(on);
            let tall = rows(&faces);
            let mut chose = None;
            for (pair, height) in faces.chunks(2).zip(tall) {
                for (column, face) in pair.iter().enumerate() {
                    let left = column as f32 * (CARD[0] + GAP);
                    let card = Rect::from_min_size(place(left, top), vec2(CARD[0], height) * u);
                    if self.card(ui, (card, clip, u), face, tokens) {
                        chose = Some(face.module);
                    }
                }
                top += height + ROW_GAP;
            }
            top += ABOVE_ADD - ROW_GAP;
            let group = Rect::from_min_max(at, place(pedal::WIDTH, top));
            crate::sliders::node(
                ui,
                group.intersect(clip),
                "available pedals",
                (Role::Group, Text::AvailablePedals.name()),
            );
            if let Some(module) = chose {
                match chain {
                    Chain::Return(send) => {
                        asks.actions.extend(fit_return(project, (send, on), module));
                    }
                    _ => {
                        let added = add(project, chain, on, module);
                        asks.actions.extend(added.map(Action::Edit));
                    }
                }
                self.open = false;
            }
        }
        let key = Rect::from_min_size(place(0.0, top), vec2(pedal::WIDTH, ADD) * u);
        let words = match (self.open, chain) {
            (true, _) => Text::CloseEffectList,
            (false, Chain::Return(_)) if on.is_empty() => Text::ChoosePedal,
            (false, Chain::Return(_)) => Text::SwapPedal,
            (false, _) => Text::AddEffect,
        };
        if self.add_key(ui, (key, clip, u), words, (tokens, icons)) {
            self.open = !self.open;
        }
    }

    /// A pedal card: its print's plate, its name and what it does.
    /// Whether it was pressed.
    fn card(
        &self,
        ui: &Ui,
        (rect, clip, u): (Rect, Rect, f32),
        face: &Face,
        tokens: &Tokens,
    ) -> bool {
        let c = &tokens.colours;
        let painter = ui.painter_at(clip);
        let edge = Stroke::new(u, colour(tokens.pedal.chrome_edge));
        let corners = egui::CornerRadius {
            se: round(14.0 * u),
            ..egui::CornerRadius::same(round(6.0 * u))
        };
        painter.rect(rect, corners, colour(c.raised), edge, StrokeKind::Inside);
        let print = match face.dark {
            true => c.ink_800,
            false => tokens.pedal.paper,
        };
        let art = Rect::from_min_size(rect.min + vec2(INSET, INSET) * u, vec2(ART[0], ART[1]) * u);
        painter.rect_filled(art, round(4.0 * u), colour(c.well));
        painter.rect_filled(art.shrink(2.0 * u), round(2.0 * u), colour(print));
        let name = descriptor(face.module).map_or(face.module, |d| d.name);
        let [title, does] = words(&painter, face, u, [c.ink, c.ink_muted].map(colour));
        painter.galley(rect.min + vec2(INSET, NAME_Y) * u, title, colour(c.ink));
        painter.galley(rect.min + vec2(INSET, KIND_Y) * u, does, colour(c.ink));
        let shown = rect.intersect(clip);
        if !shown.is_positive() {
            return false;
        }
        let r = ui.interact(
            shown,
            Id::unique(("pedal card", face.module)),
            Sense::click(),
        );
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
        ring(ui, &r, tokens);
        pressed(ui, &r)
    }

    /// The Add effect key: a dashed slot with a plus and its words.
    /// Whether it was pressed.
    fn add_key(
        &self,
        ui: &Ui,
        (rect, clip, u): (Rect, Rect, f32),
        words: Text,
        (tokens, icons): (&Tokens, &Icons),
    ) -> bool {
        let c = &tokens.colours;
        let painter = ui.painter_at(clip);
        let dash = Stroke::new(2.0 * u, colour(tokens.pedal.dash));
        let edge = rect.shrink(u);
        let path = [
            edge.left_top(),
            edge.right_top(),
            edge.right_bottom(),
            edge.left_bottom(),
            edge.left_top(),
        ];
        painter.extend(Shape::dashed_line(&path, dash, 6.0 * u, 4.0 * u));
        let words_tall = NAME_TYPE * 1.2;
        let first = (ADD - PLUS - PLUS_GAP - words_tall) / 2.0;
        let plus = Rect::from_center_size(
            pos2(rect.center().x, rect.top() + (first + PLUS / 2.0) * u),
            vec2(PLUS, PLUS) * u,
        );
        painter.circle_filled(plus.center(), PLUS / 2.0 * u, colour(c.raised));
        let glyph = Rect::from_center_size(plus.center(), vec2(18.0, 18.0) * u);
        let icon = match self.open {
            true => &icons.close,
            false => &icons.plus,
        };
        icon.paint(&painter, glyph, colour(c.ink));
        let label = pos2(rect.center().x, plus.bottom() + PLUS_GAP * u);
        let name = words.name();
        painter.text(
            label,
            Align2::CENTER_TOP,
            name.to_uppercase(),
            font(NAME_TYPE * u),
            colour(c.ink),
        );
        let shown = rect.intersect(clip);
        if !shown.is_positive() {
            return false;
        }
        let r = ui.interact(shown, Id::unique("add effect"), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
        ring(ui, &r, tokens);
        pressed(ui, &r)
    }
}

/// The effects a chain with `on` can take, in the first version's order:
/// the house space pedals, performance, tone, dynamics, then colour; one
/// of each, since a second copy only doubles a pass.
fn available(on: &[Block]) -> Vec<&'static Face> {
    (pedal::FACES.iter())
        .filter(|f| descriptor(f.module).is_some_and(|d| d.block.family == Family::Effect))
        .filter(|f| on.iter().all(|b| b.module != f.module))
        .collect()
}

/// A card's kind, broken onto a second line at the last space a line
/// holds, as the first version's type broke it.
fn kind(face: &Face) -> String {
    let words = face.kind.name().to_uppercase();
    let head = words.get(..=KIND_LETTERS).unwrap_or(&words);
    match head.rfind(' ') {
        Some(i) if words.len() > KIND_LETTERS => {
            format!("{}\n{}", &words[..i], &words[i + 1..])
        }
        _ => words,
    }
}

/// What a card says, whole: its name, in smaller type when it is long, and
/// its kind.
fn words(painter: &Painter, face: &Face, u: f32, inks: [Color32; 2]) -> [Arc<Galley>; 2] {
    let name = descriptor(face.module).map_or(face.module, |d| d.name);
    let name = name.to_uppercase();
    let look = (font(NAME_TYPE * u), inks[0]);
    let format = TextFormat {
        line_height: Some(KIND_LINE * u),
        ..TextFormat::simple(font(KIND_TYPE * u), inks[1])
    };
    [
        paint::fitted(painter, name, look, ART[0] * u),
        painter.layout_job(LayoutJob::single_section(kind(face), format)),
    ]
}

/// Each row's height: a card's, and a line more for a kind on two.
fn rows(faces: &[&Face]) -> Vec<f32> {
    let lines = |f: &Face| kind(f).lines().count();
    (faces.chunks(2))
        .map(|pair| {
            let most = pair.iter().map(|f| lines(f)).max().unwrap_or(1);
            CARD[1] + (most - 1) as f32 * KIND_LINE
        })
        .collect()
}

/// Puts `module` at the end of `chain`, whose pedals are `on`.
fn add(project: &Project, chain: Chain, on: &[Block], module: &'static str) -> Option<Command> {
    let block = Block::new(project.fresh_ids().next()?, module);
    let index = on.len();
    let insert = TopologyEdit::InsertBlock {
        chain,
        index,
        block,
    };
    let mut edits = vec![Command::Topology(insert)];
    edits.extend(starting(&block));
    Some(match edits.len() {
        1 => edits.remove(0),
        _ => Command::Batch(edits),
    })
}

/// Puts `module` on the return on `send` in place of the pedal it is
/// `on`, opening the return if it is not open, selects it and says so.
fn fit_return(
    project: &Project,
    (send, on): (usize, &[Block]),
    module: &'static str,
) -> Vec<Action> {
    let Some(id) = project.fresh_ids().next() else {
        return Vec::new();
    };
    let block = Block::new(id, module);
    let put = match project.topology().return_on(send) {
        Some(_) => TopologyEdit::InsertBlock {
            chain: Chain::Return(send),
            index: 0,
            block,
        },
        None => TopologyEdit::AddReturn { send, block },
    };
    let gone = on.iter().map(|old| TopologyEdit::RemoveBlock(old.id));
    let mut edits: Vec<Command> = gone.chain([put]).map(Command::Topology).collect();
    edits.extend(starting(&block));
    let said = match on.is_empty() {
        true => Text::ReturnOpened,
        false => Text::ReturnNow,
    };
    let name = descriptor(module).map_or(module, |d| d.name);
    vec![
        Action::Edit(Command::Batch(edits)),
        Action::Select(Select::Block(id)),
        Action::Say(format!("{} {name}", said.with(chains::letter(send)))),
    ]
}

/// The params a new pedal starts with past its defaults: the EQ has its
/// low and high cuts and two bells on, as the first version's did.
fn starting(block: &Block) -> Vec<Command> {
    let bands: &[u8] = match block.module {
        "confu.eq" => &[1, 3, 6, 8],
        _ => &[],
    };
    (bands.iter())
        .map(|band| Command::SetParam {
            block: block.id,
            id: format!("b{band}_on"),
            value: Some(1.0),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode::tests::Harness;
    use crate::panel::INSIDE;
    use crate::pedal::tests::{SLACK, drawn, sides};
    use crate::rack::Effects;
    use confu_json::Value;
    use confu_session::Actor;
    use egui::{Event, accesskit};

    /// The effects rack a pedal wide, tall enough for every card.
    const TALL: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(INSIDE, 4000.0));

    /// One frame of `rack` with `events`; each edit it asks for goes
    /// into the song. A rack edit asks for nothing else: the transport
    /// is never touched, so the groove plays on.
    fn step(h: &mut Harness, rack: &mut Effects, events: Vec<Event>) {
        for action in h.frame_in(rack, TALL, events) {
            match action {
                Action::Edit(command) => {
                    (h.session.apply(Actor::User, None, command, 0.0)).expect("the edit goes in");
                }
                other => panic!("the rack asked {other:?}"),
            }
        }
        h.frame_in(rack, TALL, Vec::new());
    }

    /// Every card says its whole name and kind inside its edges.
    #[test]
    fn a_card_says_its_whole_name_and_kind() {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::app::fonts());
        let mut drawn = ctx.run_ui(egui::RawInput::default(), |_| {});
        drawn.textures_delta.clear();
        let painter = ctx.layer_painter(egui::LayerId::background());
        let mut seen = 0;
        for face in pedal::FACES {
            let name = descriptor(face.module)
                .expect("a pedal")
                .name
                .to_uppercase();
            let [title, does] = words(&painter, face, 1.0, [Color32::BLACK; 2]);
            assert_eq!(title.text(), name);
            assert!(title.size().x <= ART[0], "{name}: {:?}", title.size());
            let foot = KIND_Y + does.size().y;
            assert!(does.size().x <= ART[0], "{name}: {:?}", does.size());
            assert!(foot <= rows(&[face])[0] - 1.0, "{name}: {foot}");
            seen += 1;
        }
        assert!(seen > 10, "{seen} pedals");
    }

    #[test]
    fn fx_edits_pedalboard_live_without_stopping_groove() {
        let text = include_str!("../../../tests/oracle/faces.json");
        let oracle = confu_json::parse(text).expect("the oracle reads");
        let cards = (oracle.get("cards").and_then(|c| c.get("cards")))
            .and_then(Value::as_array)
            .expect("cards");
        let mut h = Harness::new();
        let project = h.session.project();
        let bare = (project.tracks().iter())
            .find(|t| (project.topology().voice(t.target)).is_some_and(|v| v.effects.is_empty()))
            .expect("a track with no pedals")
            .seq;
        h.session.select(Select::Track(bare));
        let mut rack = Effects::default();
        step(&mut h, &mut rack, Vec::new());
        let events = h.click(Text::AddEffect.name());
        step(&mut h, &mut rack, events);
        // The picker: every effect, in the first version's order, at its sizes.
        let want: Vec<_> = (cards.iter())
            .map(|c| c.get("name").and_then(Value::as_str).expect("a name"))
            .collect();
        let mut keys = want.clone();
        keys.push(Text::CloseEffectList.name());
        assert_eq!(h.buttons(), keys, "the cards, then the key that shuts them");
        let first = sides(cards[0].get("card").expect("a card"));
        let origin = (h.find(want[0], Role::Button).and_then(|n| n.bounds()))
            .expect("the first card")
            .origin();
        for want in cards {
            let name = want.get("name").and_then(Value::as_str).expect("a name");
            let node = h.find(name, Role::Button).expect("its card");
            let from = |b: [f64; 4]| [b[0] - first[0], b[1] - first[1], b[2], b[3]];
            let place = from(sides(want.get("card").expect("a card")));
            let got = drawn(node, origin);
            for (g, w) in got.iter().zip(place) {
                assert!(
                    (g - w).abs() <= SLACK,
                    "{name}: drawn {got:?}, was {place:?}"
                );
            }
            let art = sides(want.get("art").expect("art"));
            let card = sides(want.get("card").expect("a card"));
            let inset = [art[0] - card[0], art[1] - card[1], art[2], art[3]];
            let ours = [INSET, INSET, ART[0], ART[1]].map(f64::from);
            for (g, w) in ours.iter().zip(inset) {
                assert!(
                    (g - w).abs() <= SLACK,
                    "{name}: art {ours:?}, was {inset:?}"
                );
            }
        }
        // A card puts its pedal on the track and shuts the picker.
        let events = h.click("Delay");
        step(&mut h, &mut rack, events);
        assert!(h.find("Reverb", Role::Button).is_none(), "the picker shut");
        assert!(
            h.find("Remove Delay", Role::Button).is_some(),
            "its Remove key"
        );
        // The footswitch bypasses the pedal and keeps it on the board.
        let lit = |h: &Harness| {
            let node = h.find("Delay on", Role::CheckBox).expect("the footswitch");
            node.toggled() == Some(accesskit::Toggled::True)
        };
        assert!(lit(&h), "a new pedal is on");
        for on in [false, true] {
            let events = h.click("Delay on");
            step(&mut h, &mut rack, events);
            assert_eq!(lit(&h), on, "the footswitch");
            assert!(
                h.find("Remove Delay", Role::Button).is_some(),
                "still on the board"
            );
        }
        // Remove takes it off; the picker offers it again.
        let events = h.click("Remove Delay");
        step(&mut h, &mut rack, events);
        assert!(h.find("Remove Delay", Role::Button).is_none(), "removed");
        let project = h.session.project();
        let track = (project.tracks().iter())
            .find(|t| t.seq == bare)
            .expect("the track");
        let voice = project.topology().voice(track.target).expect("its voice");
        assert!(voice.effects.is_empty(), "the chain as it was");
    }
}
