//! The effects rack in the right side panel: the pedals of the chain in
//! hand, in the order the sound goes through them, one under the other.
//! The keys along its top turn it from the track to its group, a return
//! or the master. A track's pedals each have a Remove key over them, and
//! the Add effect key and its picker follow the last. A return holds one
//! pedal, which is swapped, never removed: it goes when the return does.

use std::collections::BTreeMap;

use confu_session::{Select, Session};
use confu_song::blend::PEDALS;
use confu_song::{Block, BlockId, Chain, Command, TopologyEdit};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use egui::accesskit::Role;
use egui::{Align2, FontId, Id, Rect, Ui, pos2, vec2};

mod group;

use group::Row;

use crate::action::Action;
use crate::actions;
use crate::asks::{Asks, pressed};
use crate::board::{self, Board};
use crate::chains;
use crate::mode::{Cx, Mode};
use crate::panel::{INSET, INSIDE, Roll};
use crate::pedal::{self, eq, missing};
use crate::seq::Focus;
use crate::strip::{self, places};

/// A pedal's left in the inside, and the board above the first, between
/// two and below the last, in rack units.
const LEFT: f32 = 35.5 - INSET;
const PAD: f32 = 16.0;
const GAP: f32 = 40.0;
/// The Close return key's width, in touch targets.
const CLOSE: f32 = 2.5;

/// The rack, and what it holds between frames. The wheel or a finger on
/// the board between the pedals scrolls it.
#[derive(Default)]
pub struct Effects {
    /// How far the rack is scrolled.
    roll: Roll,
    /// The Remove keys, the Add effect key and the picker.
    board: Board,
    /// The send whose return is being opened, until something else is
    /// selected: a return with no pedal has nothing to select.
    opening: Option<usize>,
    /// The groups folded on the strip.
    pub folded: Vec<BlockId>,
    /// The group's name being typed, and its Ungroup key's question.
    group: Row,
    /// The band each EQ's knobs turn, once one was touched.
    bands: BTreeMap<BlockId, usize>,
    /// The channel the mixer's pedals are on, from 1, while it shows them.
    insert: Option<usize>,
}

impl Effects {
    /// The rack of the mixer's pedals, on the channel `on`: in the document
    /// `cx` is given, whose master chain is all there is.
    pub fn insert(&mut self, on: usize) {
        self.insert = Some(on);
        self.board.first = crate::app::PEDALS;
    }

    /// Whether Escape is the rack's own: it shuts the picker.
    pub fn hold_escape(&self) -> bool {
        self.board.is_open() || self.group.asks()
    }

    /// Turns the rack to the return on `send`: to its pedal, once that is
    /// selected, or to the pedal list while it has none (`bare`).
    pub fn open(&mut self, send: usize, bare: bool) {
        *self = Self {
            opening: bare.then_some(send),
            ..Self::default()
        };
        if bare {
            self.board.open();
        }
    }

    /// Lets go of a return being opened: something was selected.
    pub fn leave(&mut self) {
        if self.opening.take().is_some() {
            self.board.close();
        }
    }

    /// The chain whose pedals show.
    pub fn chain(&self, session: &Session) -> Option<Chain> {
        match self.opening {
            Some(send) => Some(Chain::Return(send)),
            None if self.insert.is_some() => Some(Chain::Master),
            None => chains::current(session),
        }
    }

    /// What that chain is called.
    pub fn title(&self, session: &Session) -> Option<String> {
        match self.insert {
            Some(channel) => Some(Text::ChannelNumber.with(channel)),
            None => chains::title(session, self.chain(session)?),
        }
    }

    /// The keys that turn the rack from one chain to another, in `row`:
    /// the track's and the master's, and between them the return's in
    /// hand and the track's group's.
    fn tabs(&mut self, ui: &mut Ui, row: Rect, (cx, chain): (&Cx<'_>, Chain), asks: &mut Asks) {
        let topology = cx.session.project().topology();
        let track = Focus::of(cx.session).map(|focus| focus.track);
        let mut tabs = Vec::new();
        if let Some(track) = track {
            let on = matches!(chain, Chain::Voice(_));
            let words = Text::TargetTrack.name().to_owned();
            tabs.push((words, on, Some(Action::Select(Select::Track(track.seq)))));
        }
        if let Chain::Return(send) = chain {
            tabs.push((Text::SlReturn.with(chains::letter(send)), true, None));
        }
        let group = match chain {
            Chain::Group(strip) => Some(strip),
            _ => (track.and_then(|track| topology.voice(track.target))).and_then(|v| v.group),
        };
        if let Some(strip) = group {
            let on = chain == Chain::Group(strip);
            let words = Text::TargetGroup.name().to_owned();
            tabs.push((words, on, Some(Action::Select(Select::Block(strip)))));
        } else if matches!(chain, Chain::Voice(_)) && places::room(cx.session.project()) {
            // One finger's way to a group: the track in hand, then others
            // dragged in.
            let words = Text::AddGroup.name().to_owned();
            tabs.push((words, false, Some(Action::MixKey(strip::Key::Gather))));
        }
        let words = Text::Master.name().to_owned();
        let to = Some(Action::Select(Select::Block(topology.bus)));
        tabs.push((words, chain == Chain::Master, to));
        let target = Text::RackTarget.name();
        crate::sliders::node(ui, row, "rack target", (Role::RadioGroup, target));
        let gap = cx.tokens.sizes.space_2;
        let width = (row.width() + gap) / tabs.len() as f32 - gap;
        for (n, (words, on, to)) in tabs.into_iter().enumerate() {
            let left = row.left() + n as f32 * (width + gap);
            let rect = Rect::from_min_size(pos2(left, row.top()), vec2(width, row.height()));
            let id = Id::unique(("rack target", n));
            if !pressed(ui, &actions::tab(ui, rect, (id, &words), on, cx.tokens)) {
                continue;
            }
            self.board.close();
            asks.actions.extend(to);
        }
    }

    /// A return's own row: what it holds, and the key that closes it.
    fn chip(&self, ui: &Ui, row: Rect, (cx, send): (&Cx<'_>, usize), asks: &mut Asks) {
        let (tokens, topology) = (cx.tokens, cx.session.project().topology());
        ui.painter().text(
            row.left_center(),
            Align2::LEFT_CENTER,
            Text::OnePedal.name(),
            FontId::proportional(tokens.styles.ui_13.size),
            colour(tokens.colours.ink_muted),
        );
        let width = CLOSE * tokens.sizes.touch_min;
        let key = Rect::from_min_max(pos2(row.right() - width, row.top()), row.max);
        let words = ("close return", Text::CloseReturn.name());
        if pressed(ui, &actions::key(ui, key, words, (true, false), tokens)) {
            let close = Command::Topology(TopologyEdit::RemoveReturn(send));
            let said = Text::ReturnClosed.with(chains::letter(send));
            asks.actions.extend([
                Action::Edit(close),
                Action::Select(Select::Block(topology.bus)),
                Action::Say(said),
            ]);
        }
    }
}

impl Mode for Effects {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        self.draw(cx, ui, rect, asks);
        self.roll.settle(ui);
    }
}

impl Effects {
    fn draw(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        let Some(chain) = self.chain(cx.session) else {
            return;
        };
        if self.hold_escape() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.board.close();
            self.group.unask();
        }
        let project = cx.session.project();
        let topology = project.topology();
        let (c, s) = (&cx.tokens.colours, &cx.tokens.sizes);
        let row = Rect::from_min_size(
            pos2(rect.left(), rect.top() + s.space_2),
            vec2(rect.width(), s.touch_min),
        );
        let mut under = rect.top();
        if self.insert.is_none() {
            self.tabs(ui, row, (cx, chain), asks);
            under = row.bottom();
        }
        if let Chain::Return(send) = chain
            && topology.return_on(send).is_some()
        {
            self.chip(ui, row.translate(vec2(0.0, s.touch_min)), (cx, send), asks);
            under += s.touch_min;
        }
        if let Chain::Group(group) = chain {
            let row = row.translate(vec2(0.0, s.touch_min));
            let shut = self.folded.contains(&group);
            self.group.show(ui, row, (cx, group, shut), asks);
            under += s.touch_min;
        }
        let rect = Rect::from_min_max(pos2(rect.left(), under + s.space_2), rect.max);
        let u = rect.width() / INSIDE;
        let effects = topology.chain(chain).unwrap_or_default();
        // A return's pedal has no Remove key over it.
        let head = match chain {
            Chain::Return(_) => 0.0,
            _ => board::HEAD,
        };
        let painter = ui.painter_at(rect);
        let font = FontId::proportional(cx.tokens.styles.ui_13.size);
        // A bare board says so, on as many lines as it takes.
        let bare = effects.is_empty().then(|| {
            let words = match chain {
                Chain::Return(send) => Text::NoPedal.with(chains::letter(send)),
                _ => Text::NoEffects.name().to_owned(),
            };
            let ink = colour(c.ink_muted);
            painter.layout(words, font.clone(), ink, pedal::WIDTH * u)
        });
        let empty = (bare.as_ref()).map_or(0.0, |words| words.size().y / u + PAD);
        // The master ends on its limiter, which nothing takes away.
        let last = match chain {
            Chain::Master if self.insert.is_none() => pedal::face("confu.limiter"),
            _ => None,
        };
        let full = self.insert.is_some() && effects.len() >= PEDALS;
        let more = if full { 0.0 } else { self.board.height() };
        let tall: f32 = (effects.iter())
            .map(|b| head + pedal::face(b.module).map_or(missing::HEIGHT, |f| f.height) + GAP)
            .sum::<f32>()
            + empty
            + more
            + last.map_or(0.0, |f| GAP + f.height)
            + 2.0 * PAD;
        // A track's pedals light in its colour, the others in the LED's.
        let light = match (chain, Focus::of(cx.session)) {
            (Chain::Voice(_), Some(focus)) => crate::seq::light(focus.track, cx.tokens)[1],
            _ => c.led,
        };
        let mut top = PAD - self.roll.roll(ui, rect, (tall, u), asks);
        let left = rect.left() + LEFT * u;
        if let Some(words) = bare {
            let ink = colour(c.ink_muted);
            painter.galley(pos2(left, rect.top() + top * u), words, ink);
            top += empty;
        }
        for block in effects {
            top += head;
            let at = pos2(left, rect.top() + top * u);
            if !matches!(chain, Chain::Return(_)) {
                (self.board).remove(ui, (at, u, rect), (topology, block), cx.tokens, asks);
            }
            match pedal::face(block.module) {
                Some(face) if block.module == confu_modules::eq::DESCRIPTOR.id => {
                    let band = self.bands.entry(block.id).or_insert(eq::FIRST);
                    let turned = eq::face(face, *band);
                    pedal::show(ui, (at, u, rect), (cx, block, &turned), light, asks);
                    let name = pedal::called(topology, block);
                    eq::show(ui, (at, u, rect), (cx, block, &name), light, band, asks);
                    top += face.height + GAP;
                }
                Some(face) => {
                    pedal::show(ui, (at, u, rect), (cx, block, face), light, asks);
                    top += face.height + GAP;
                }
                None => {
                    missing::show(ui, (at, u, rect), (topology, block), cx.tokens);
                    top += missing::HEIGHT + GAP;
                }
            }
        }
        let at = pos2(left, rect.top() + top * u);
        let look = (cx.tokens, cx.icons);
        // Measured before the key may open or shut the list.
        top += more + GAP;
        if !full {
            (self.board).show(ui, (at, u, rect), (project, chain, effects), look, asks);
        }
        if let Some(face) = last {
            let at = pos2(left, rect.top() + top * u);
            let limiter = Block::new(topology.limiter, face.module);
            pedal::show(ui, (at, u, rect), (cx, &limiter, face), light, asks);
        }
    }
}
