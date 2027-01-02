//! The pedals of a chain in a row, in the order the sound goes through
//! them, and after the last a place to add one. A finger or the wheel
//! scrolls the row. The ribbon turns to the track's chain, its group's or
//! the master's, and scrolls three pedals on; the keys beside them act on
//! the picked one.

use super::*;
use crate::board;
use crate::pedal::Form;
use crate::stripe::{self, Stands};
use confu_session::Select;
use confu_song::{Block, MAX_BLOCKS, add_pedal, descriptor, starting};
use confu_widgets::tokens::Rgba;
use egui::{Align2, Color32, Painter, Pos2, Sense, Shape, Stroke, StrokeKind};

/// The ribbon's keys: the track's chain, its group's, the master's, and
/// what the group or the return in hand is called.
const CHAINS: [(f32, f32); 3] = [(214.6, 70.7), (285.3, 70.7), (356.0, 79.8)];
const OWN: (f32, f32) = (435.8, 98.1);
/// Pedals a key of the ribbon scrolls on, and the least such keys.
const THREE: usize = 3;
const LEAVES: usize = 3;
/// Between two pedals; the line round the picked one, and the dashes round
/// the place for one.
const GAP: f32 = 6.7;
const PICKED: f32 = 3.3;
const DASHED: f32 = 2.6;
const DASH: f32 = 7.0;
/// The plus there and how far its words stand under it, with their sizes.
const PLUS: f32 = 30.0;
const WORDS: f32 = 15.0;
const UNDER: f32 = 30.0;
/// How dark a pedal lies that is off.
const OFF: u8 = 105;

/// What stands on a place.
#[derive(Clone, Copy)]
enum Place<'a> {
    Pedal(&'a Block),
    Add,
}

/// The row the pedals stand in: its place, points a unit of theirs, and
/// from one to the next.
struct Row {
    room: Rect,
    u: f32,
    step: f32,
}

impl Row {
    /// As tall as `room` is with each one's stripe over it, and never wider
    /// than it.
    fn of(room: Rect) -> Self {
        let u = (room.height() / (stripe::TALL + pedal::TALL)).min(room.width() / pedal::WIDTH);
        let step = pedal::WIDTH * u + GAP;
        Self { room, u, step }
    }

    /// How far to scroll from `scroll` so that all of the `at`th shows.
    fn brings(&self, at: usize, scroll: f32) -> f32 {
        let left = at as f32 * self.step;
        let least = left + self.step - GAP - self.room.width();
        scroll.max(least).min(left)
    }

    /// How long it is with `count` in it.
    fn long(&self, count: usize) -> f32 {
        count as f32 * self.step - GAP
    }

    /// The key of the ribbon, of `leaves`, for the row at `scroll`: that of
    /// the first pedal in sight, or the last where the row ends.
    fn leaf(&self, scroll: f32, (count, leaves): (usize, usize)) -> usize {
        let last = leaves.max(1) - 1;
        let most = self.long(count) - self.room.width();
        if most > 0.0 && scroll >= most - 1.0 {
            return last;
        }
        ((scroll / self.step + 0.5) as usize / THREE).min(last)
    }
}

/// A chain as the page shows it.
pub(super) struct Board<'a> {
    chain: Chain,
    pedals: &'a [Block],
    /// The limiter the master ends on, which nothing takes away.
    limiter: Option<Block>,
    /// The picked one.
    pub(super) picked: Option<Block>,
    /// Whether there is room for one more.
    room: bool,
}

impl<'a> Board<'a> {
    /// `chain`, with the selected pedal picked, or its first.
    pub(super) fn of(session: &'a confu_session::Session, chain: Chain) -> Self {
        let topology = session.project().topology();
        let pedals = topology.chain(chain).unwrap_or_default();
        let limiter = (chain == Chain::Master)
            .then(|| Block::new(topology.limiter, confu_modules::limiter::DESCRIPTOR.id));
        let selected = session.selection().block();
        let mut board = Self {
            chain,
            pedals,
            limiter,
            picked: None,
            // A return holds one pedal, which goes when it does.
            room: topology.blocks().count() < MAX_BLOCKS
                && (pedals.is_empty() || !matches!(chain, Chain::Return(_))),
        };
        let mut all = board.all();
        let first = all.next();
        let picked = first
            .into_iter()
            .chain(all)
            .find(|block| Some(block.id) == selected);
        board.picked = picked.or(first);
        board
    }

    /// Its pedals as the sound goes through them, the limiter last.
    pub(super) fn all(&self) -> impl Iterator<Item = Block> + '_ {
        self.pedals.iter().chain(&self.limiter).copied()
    }

    /// Where the picked one stands among the pedals that can change.
    fn at(&self) -> Option<usize> {
        let picked = self.picked?.id;
        self.pedals.iter().position(|pedal| pedal.id == picked)
    }

    fn is_return(&self) -> bool {
        matches!(self.chain, Chain::Return(_))
    }
}

impl State {
    pub(super) fn effects(
        &mut self,
        cx: &Cx,
        ui: &mut Ui,
        grid: &Grid,
        (chain, rack): (Chain, &mut Effects),
        asks: &mut Asks,
    ) {
        let board = Board::of(cx.session, chain);
        let row = Row::of(room(grid));
        let mut places: Vec<Place<'_>> = board.pedals.iter().map(Place::Pedal).collect();
        places.extend(board.room.then_some(Place::Add));
        places.extend(board.limiter.as_ref().map(Place::Pedal));
        let picked = board.picked.map(|pedal| pedal.id);
        if self.turned != picked {
            self.turned = picked;
            let of = |place: &Place<'_>| matches!(place, Place::Pedal(p) if Some(p.id) == picked);
            let at = places.iter().position(of).unwrap_or(0);
            self.row.to(row.brings(at, self.row.scrolled()));
        }
        let leaves = places.len().div_ceil(THREE);
        if !self.named(cx, ui, grid.bar, asks) {
            self.chains(
                cx,
                ui,
                grid.bar,
                (&board, (places.len(), leaves), &row),
                asks,
            );
        }
        match self.list {
            Some(List::Pedals | List::Swap(_)) => self.shelf(cx, ui, grid, &board, asks),
            Some(List::Chain) => self.whole(cx, ui, grid, (&board, rack), asks),
            _ => {
                self.list = None;
                self.pedals(cx, ui, &row, (&board, &places), asks);
            }
        }
        self.pedal_keys(cx, ui, grid.tray, &board, asks);
    }

    /// The ribbon.
    fn chains(
        &mut self,
        cx: &Cx,
        ui: &Ui,
        ribbon: Rect,
        (board, (count, leaves), row): (&Board<'_>, (usize, usize), &Row),
        asks: &mut Asks,
    ) {
        let tokens = cx.tokens;
        let look = Look {
            tokens,
            led: tokens.colours.led,
            ribbon,
        };
        let mut lined = self.ends((cx, Shows::Effects), ui, &look, asks);
        let topology = cx.session.project().topology();
        let track = Focus::of(cx.session).map(|focus| focus.track);
        let group = match board.chain {
            Chain::Group(strip) => Some(strip),
            _ => (track.and_then(|track| topology.voice(track.target))).and_then(|v| v.group),
        };
        for (at, (text, to, on)) in CHAINS.into_iter().zip([
            (
                Text::TargetTrack,
                track.map(|track| Select::Track(track.seq)),
                matches!(board.chain, Chain::Voice(_)),
            ),
            (
                Text::TargetGroup,
                group.map(Select::Block),
                matches!(board.chain, Chain::Group(_)),
            ),
            (
                Text::Master,
                Some(Select::Block(topology.bus)),
                board.chain == Chain::Master,
            ),
        ]) {
            let rect = column::part(ribbon, at);
            let at = (rect, Id::unique("bay").with(text));
            let says = (text, &*text.name().to_uppercase());
            if self.switch(ui, at, says, (to.is_some(), on), &look) {
                self.rest();
                asks.actions.extend(to.map(Action::Select));
            }
            lined.push(rect);
        }
        // What is done with a group or a return itself is behind its name.
        if matches!(board.chain, Chain::Group(_) | Chain::Return(_))
            && let Some(title) = chains::title(cx.session, board.chain)
        {
            let rect = column::part(ribbon, OWN);
            let at = (rect, Id::unique("bay").with(Text::RackTarget));
            let on = self.list == Some(List::Chain);
            let text = (Text::RackTarget, &*title.to_uppercase());
            let r = black::switch(ui, at, text, (true, on), &look);
            r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &title));
            if r.clicked() {
                self.list = (!on).then_some(List::Chain);
            }
            lined.push(rect);
        }
        let keys = leaves.max(LEAVES);
        let shown = row.leaf(self.row.scrolled(), (count, leaves));
        let wide = ROOM.1 / keys as f32;
        for leaf in 0..keys {
            let rect = column::part(ribbon, (ROOM.0 + leaf as f32 * wide, wide));
            let words = format!("{}\u{2013}{}", leaf * THREE + 1, (leaf + 1) * THREE);
            let (enabled, on) = (leaf < leaves, leaf == shown && self.list.is_none());
            let at = (rect, Id::unique(("bay leaf", leaf)));
            let r = black::switch(ui, at, (Text::ShowPads, &words), (enabled, on), &look);
            let label = Text::ShowPads.with(&words);
            r.widget_info(|| WidgetInfo::selected(Role::Button, enabled, on, &label));
            if enabled && r.clicked() {
                self.row.to((leaf * THREE) as f32 * row.step);
                self.list = None;
            }
            lined.push(rect);
        }
        black::parted(ui.painter(), &lined, tokens);
    }

    /// The pedals of `row`, as far as it is scrolled.
    fn pedals(
        &mut self,
        cx: &Cx,
        ui: &mut Ui,
        row: &Row,
        (board, places): (&Board<'_>, &[Place<'_>]),
        asks: &mut Asks,
    ) {
        let light = light(cx, board.chain);
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(row.room));
        ui.shrink_clip_rect(row.room.expand(PICKED));
        let long = row.long(places.len());
        let scrolled = self.row.sideways(ui, row.room, (long, 1.0), asks);
        let size = vec2(pedal::WIDTH, stripe::TALL + pedal::TALL) * row.u;
        let slot = |n: usize| {
            let left = n as f32 * row.step - scrolled;
            Rect::from_min_size(row.room.min + vec2(left, 0.0), size)
        };
        let slots: Vec<Rect> = (0..board.pedals.len()).map(slot).collect();
        let ids: Vec<BlockId> = board.all().map(|block| block.id).collect();
        self.presets.only(&ids);
        for (n, place) in places.iter().enumerate() {
            let at = slot(n);
            if !at.intersects(row.room) {
                continue;
            }
            match place {
                Place::Add => {
                    let text = match board.chain {
                        Chain::Return(_) => Text::ChoosePedal,
                        _ => Text::AddEffect,
                    };
                    if bare(ui, at, text, cx.tokens).clicked() {
                        self.list = Some(List::Pedals);
                    }
                }
                Place::Pedal(block) => {
                    let picked = board.picked.is_some_and(|pedal| pedal.id == block.id);
                    let (head, body) = at.split_top_bottom_at_y(at.top() + stripe::TALL * row.u);
                    self.pedal(cx, ui, (body, row.u), (block, light, picked), asks);
                    let stands = match board.chain {
                        Chain::Return(_) => Stands::Fixed(None),
                        _ if n < slots.len() => Stands::In {
                            chain: board.chain,
                            at: n,
                            slots: &slots,
                        },
                        _ => Stands::Fixed(Some(Text::LastPedal)),
                    };
                    let place = (head, ui.clip_rect(), row.u);
                    stripe::show(ui, place, (cx, block, stands), &mut self.presets, asks);
                }
            }
        }
        self.row.settle(ui);
    }

    /// `block`'s pedal over `rect`: a press on it picks it.
    fn pedal(
        &mut self,
        cx: &Cx,
        ui: &mut Ui,
        (rect, u): (Rect, f32),
        (block, light, picked): (&Block, Rgba, bool),
        asks: &mut Asks,
    ) {
        let id = Id::unique(("bay pedal", block.id));
        // The keyboard picks it on the screen.
        let clip = rect.expand(PICKED).intersect(ui.clip_rect());
        let r = ui.interact(rect.intersect(clip), id, Sense::CLICK);
        let place = (rect.min, u, clip);
        (self.shown).pedal(ui, place, (cx, block, Form::Tall), light, asks);
        let (painter, corners) = (ui.painter(), pedal::corners(u));
        if block.bypass {
            painter.rect_filled(rect, corners, Color32::from_black_alpha(OFF));
        }
        if picked {
            let line = Stroke::new(PICKED, colour(light));
            painter.rect_stroke(rect, corners, line, StrokeKind::Middle);
        }
        // A knob of it that is taken picks it as well; a finger that may
        // yet scroll the row does not.
        let taken = ui.input(|i| i.pointer.any_pressed())
            && ui.rect_contains_pointer(rect.intersect(clip))
            && !self.row.held(ui);
        if !picked && (taken || r.clicked()) {
            // It stays where the finger is.
            self.turned = Some(block.id);
            asks.actions.push(Action::Select(Select::Block(block.id)));
        }
    }

    /// The effects on the pads: to add one, or in place of the picked one.
    fn shelf(&mut self, cx: &Cx, ui: &mut Ui, grid: &Grid, board: &Board<'_>, asks: &mut Asks) {
        let project = cx.session.project();
        let faces = board::available();
        let tiles = (faces.iter()).map(|face| {
            let name = descriptor(face.module).map_or(face.module, |d| d.name);
            Tile {
                print: Some((face.print, face.coat)),
                ..choice(name, face.kind.name(), true)
            }
        });
        let pressed = self.lay(ui, grid, Text::AvailablePedals, tiles, cx.tokens);
        let Some(module) = pressed.map(|at| faces[at].module) else {
            return;
        };
        let list = self.list.take();
        if let Chain::Return(send) = board.chain {
            let on = (send, board.pedals);
            asks.actions.extend(board::fit_return(project, on, module));
            return;
        }
        let Some(id) = project.fresh_ids().next() else {
            return;
        };
        let block = Block::new(id, module);
        let edit = match list {
            Some(List::Swap(old)) => {
                let Some(index) = board.pedals.iter().position(|pedal| pedal.id == old) else {
                    return;
                };
                let edits = [
                    TopologyEdit::RemoveBlock(old),
                    TopologyEdit::InsertBlock {
                        chain: board.chain,
                        index,
                        block,
                    },
                ];
                let mut edits: Vec<Command> = edits.map(Command::Topology).into();
                edits.extend(starting(&block));
                Command::Batch(edits)
            }
            _ => add_pedal(board.chain, board.pedals.len(), block),
        };
        asks.actions.push(Action::Edit(edit));
        asks.actions.push(Action::Select(Select::Block(id)));
    }

    /// What is done with the group or the return in hand, on the pads.
    fn whole(
        &mut self,
        cx: &Cx,
        ui: &mut Ui,
        grid: &Grid,
        (board, rack): (&Board<'_>, &Effects),
        asks: &mut Asks,
    ) {
        let project = cx.session.project();
        let topology = project.topology();
        let (group, texts) = match board.chain {
            Chain::Group(group) => {
                let folded = rack.folded.contains(&group);
                let fold = if folded {
                    Text::UnfoldGroup
                } else {
                    Text::FoldGroup
                };
                let sure = self.asking.asks(Named::Group(group));
                let ungroup = if sure {
                    Text::UngroupSure
                } else {
                    Text::Ungroup
                };
                (Some(group), vec![Text::RenamePattern, fold, ungroup])
            }
            _ => (None, vec![Text::CloseReturn]),
        };
        let red = cx.tokens.colours.red;
        let words: Vec<String> = texts.iter().map(|t| t.name().to_uppercase()).collect();
        let tiles = texts.iter().zip(&words).map(|(text, words)| Tile {
            label: text.name().to_owned(),
            enabled: true,
            says: Says::Word(words, None),
            cap: match text {
                Text::UngroupSure => tile::light(red, 1.0),
                _ => crate::seq::Cap::default(),
            },
            ..Tile::default()
        });
        let Some(at) = self.lay(ui, grid, Text::RackTarget, tiles, cx.tokens) else {
            return;
        };
        match (group, texts[at]) {
            (Some(group), Text::RenamePattern) => {
                let name = topology.group(group).map_or("", |g| &g.name);
                self.rename(ui, Named::Group(group), name);
            }
            (Some(group), Text::Ungroup | Text::UngroupSure) => {
                if !self.asking.press(ui, Named::Group(group)) {
                    return;
                }
                asks.actions.extend(crate::rack::ungroup(project, group));
            }
            (Some(group), _) => asks.actions.push(Action::Fold(group)),
            (None, _) => {
                if let Chain::Return(send) = board.chain {
                    asks.actions.extend(crate::rack::close(topology, send));
                }
            }
        }
        self.list = None;
    }

    /// The column beside them.
    fn pedal_keys(&mut self, cx: &Cx, ui: &Ui, tray: Rect, board: &Board<'_>, asks: &mut Asks) {
        let (project, tokens) = (cx.session.project(), cx.tokens);
        let free = self.list.is_none();
        let at = board.at();
        let pedal = at.map(|at| &board.pedals[at]);
        let name = pedal.map_or_else(
            || Text::Effect.name().to_owned(),
            |p| pedal::called(project.topology(), p),
        );
        let count = board.pedals.len();
        // In a return there is only one pedal, and it stays while it does.
        let inserts = free && at.is_some() && !board.is_return();
        let key = |at, text: Text, words, enabled| column::Key {
            at,
            text,
            label: text.name().to_owned(),
            words: (words, None),
            enabled,
            on: None,
            asks: false,
        };
        let swaps = matches!(self.list, Some(List::Swap(_)));
        let replace = column::Key {
            on: Some(swaps),
            ..key(
                (0, 1),
                Text::SwapPedal,
                "REPLACE",
                swaps || (free && at.is_some()),
            )
        };
        if column::key(ui, tray, &replace, tokens) {
            self.list = pedal.filter(|_| !swaps).map(|p| List::Swap(p.id));
        }
        let mut edit = None;
        let copy = key((1, 1), Text::CopyPedal, "COPY", inserts && board.room);
        if column::key(ui, tray, &copy, tokens)
            && let Some((at, id)) = at.zip(project.fresh_ids().next())
        {
            edit = Some((
                copied(project, (board.chain, at + 1), &board.pedals[at], id),
                id,
            ));
        }
        let back = inserts && at.is_some_and(|at| at > 0);
        let on = inserts && at.is_some_and(|at| at + 1 < count);
        for (slot, text, words, enabled, by) in [
            (2, Text::MoveEarlier, "\u{2039} MOVE", back, -1),
            (3, Text::MoveLater, "MOVE \u{203a}", on, 1),
        ] {
            if column::key(ui, tray, &key((slot, 1), text, words, enabled), tokens)
                && let Some((at, pedal)) = at.zip(pedal)
            {
                let to = TopologyEdit::MoveBlock {
                    block: pedal.id,
                    chain: board.chain,
                    index: at.saturating_add_signed(by),
                };
                edit = Some((Command::Topology(to), pedal.id));
                self.turned = None;
            }
        }
        let adds = self.list == Some(List::Pedals);
        let add = column::Key {
            on: Some(adds),
            ..key(
                (4, 2),
                Text::AddEffect,
                "ADD EFFECT",
                adds || (free && board.room),
            )
        };
        if column::key(ui, tray, &add, tokens) {
            self.list = (!adds).then_some(List::Pedals);
        }
        let plays = pedal.is_some_and(|pedal| !pedal.bypass);
        let switch = column::Key {
            label: Text::OnSaid.with(&name),
            on: Some(plays && free),
            ..key((6, 1), Text::OnSaid, "ON", free && at.is_some())
        };
        if column::key(ui, tray, &switch, tokens)
            && let Some(pedal) = pedal
        {
            let switch = TopologyEdit::SetBypass {
                block: pedal.id,
                bypass: plays,
            };
            edit = Some((Command::Topology(switch), pedal.id));
        }
        let asked = pedal.is_some_and(|pedal| self.asking.asks(Named::Pedal(pedal.id)));
        let words = if asked { "CONFIRM" } else { "REMOVE" };
        let remove = column::Key {
            label: if asked {
                Text::ConfirmDelete.name().to_owned()
            } else {
                Text::RemoveSaid.with(&name)
            },
            asks: asked,
            ..key((7, 1), Text::RemoveSaid, words, inserts)
        };
        if column::key(ui, tray, &remove, tokens)
            && let Some((at, pedal)) = at.zip(pedal)
            && self.asking.press(ui, Named::Pedal(pedal.id))
        {
            // The next one is picked, or the last one left.
            let next = (board.pedals.get(at + 1)).or(at.checked_sub(1).map(|at| &board.pedals[at]));
            let remove = Command::Topology(TopologyEdit::RemoveBlock(pedal.id));
            asks.actions.push(Action::Edit(remove));
            let next = next.map(|pedal| Action::Select(Select::Block(pedal.id)));
            asks.actions.extend(next);
        }
        if let Some((edit, pick)) = edit {
            asks.actions.push(Action::Edit(edit));
            asks.actions.push(Action::Select(Select::Block(pick)));
        }
    }
}

/// The light `chain`'s pedals have: a track's in its colour, the others in
/// the LED's.
pub(crate) fn light(cx: &Cx, chain: Chain) -> Rgba {
    match (chain, Focus::of(cx.session)) {
        (Chain::Voice(_), Some(focus)) => crate::seq::light(focus.track, cx.tokens)[1],
        _ => cx.tokens.colours.led,
    }
}

/// Puts a copy of `pedal` with its settings into `chain` at `index`, as the
/// block `id`.
fn copied(
    project: &Project,
    (chain, index): (Chain, usize),
    pedal: &Block,
    id: BlockId,
) -> Command {
    let block = Block { id, ..*pedal };
    let insert = TopologyEdit::InsertBlock {
        chain,
        index,
        block,
    };
    let params = descriptor(pedal.module).map_or(&[][..], |d| d.params);
    let set = params.iter().filter_map(|param| {
        Some(Command::SetParam {
            block: id,
            id: param.id.to_owned(),
            value: Some(project.param(pedal.id, param.id)?),
        })
    });
    Command::Batch(
        std::iter::once(Command::Topology(insert))
            .chain(set)
            .collect(),
    )
}

/// The place for one more pedal over `rect`: a dashed box with a plus and
/// what a press does, `text`.
fn bare(ui: &Ui, rect: Rect, text: Text, tokens: &Tokens) -> Response {
    let r = ui.interact(rect, Id::unique("bay add"), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, text.name()));
    let c = &tokens.colours;
    let ink = colour(if r.is_pointer_button_down_on() {
        c.ink
    } else {
        c.grey_600
    });
    let painter = ui.painter();
    let u = rect.width() / pedal::WIDTH;
    dashes(
        painter,
        rect.shrink(DASHED / 2.0),
        u,
        colour(tokens.pedal.dash),
    );
    let word = |words: &str, size, at: Pos2| {
        painter.text(
            at,
            Align2::CENTER_CENTER,
            words,
            crate::fittings::words(size),
            ink,
        );
    };
    let middle = rect.center();
    word("+", PLUS, middle - vec2(0.0, UNDER / 2.0));
    let words = text.name().to_uppercase();
    word(&words, WORDS, middle + vec2(0.0, UNDER / 2.0));
    if r.has_focus() {
        let line = Stroke::new(tokens.sizes.stroke_bold, colour(c.focus));
        painter.rect_stroke(rect, pedal::corners(u), line, StrokeKind::Inside);
    }
    r
}

/// A dashed line round `rect`, its corners a pedal's at `u`.
fn dashes(painter: &Painter, rect: Rect, u: f32, ink: Color32) {
    const ARC: usize = 6;
    let radii = pedal::corners(u);
    let corners = [
        (rect.left_top(), vec2(1.0, 1.0), radii.nw),
        (rect.right_top(), vec2(-1.0, 1.0), radii.ne),
        (rect.right_bottom(), vec2(-1.0, -1.0), radii.se),
        (rect.left_bottom(), vec2(1.0, -1.0), radii.sw),
    ];
    let mut path = Vec::new();
    for (n, (at, into, radius)) in corners.into_iter().enumerate() {
        let centre = at + into * f32::from(radius);
        for step in 0..=ARC {
            // Clockwise from the left side: each corner a quarter on.
            let turn = (n as f32 + step as f32 / ARC as f32) * core::f32::consts::FRAC_PI_2;
            path.push(centre + vec2(-turn.cos(), -turn.sin()) * f32::from(radius));
        }
    }
    path.push(path[0]);
    let line = Stroke::new(DASHED, ink);
    painter.extend(Shape::dashed_line(&path, line, DASH, DASH * 0.6));
}
