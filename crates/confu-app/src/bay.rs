//! The instrument and the pedals on the pads' place, as the settings can
//! have them: the track's instrument on one page, or the pedals of a chain
//! three beside each other, as tall as the pads. The ribbon turns from one
//! to the other, the black keys act on the instrument or the picked pedal,
//! and what they offer to choose lies on the sixteen pads. The strip, the
//! screen and the performance strip stay as they are.

use confu_song::{BlockId, Chain, Command, GROUP_NAME, Project, TRACK_NAME, TopologyEdit};
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::epaint::CornerRadius;
use egui::{Id, Key as Press, Rect, Response, Ui, WidgetInfo, vec2};

use crate::action::{self, Action, Panels};
use crate::asks::Asks;
use crate::bar::Look;
use crate::black::{self, page as column};
use crate::chains;
use crate::chooser::{self, Chooser};
use crate::colour::Picker;
use crate::control::Held;
use crate::mode::Cx;
use crate::pads::{Grid, PAGE};
use crate::pedal::{self, Pedals};
use crate::presets;
use crate::rack::Effects;
use crate::room::Roll;
use crate::seq::{Faces, Focus};
use crate::settings::Settings;
use crate::tile::{self, Says, Tile};

mod effects;
mod instrument;
pub mod way;

/// The corners of the middle's well.
const WELL: CornerRadius = CornerRadius::same(8);
/// The ribbon's first two parts: their left edges and widths.
const TABS: [(f32, f32); 2] = [(0.0, 125.6), (125.6, 89.0)];
/// The room on it before Undo.
const ROOM: (f32, f32) = (533.9, 201.6);

/// Which of the two is on the pads' place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    Instrument,
    Effects,
}

impl Shows {
    /// What of `open` covers the pads, as the settings have it.
    pub fn of(open: Panels, settings: &Settings) -> Option<Self> {
        match open {
            _ if !settings.on_pads => None,
            Panels { effects: true, .. } => Some(Self::Effects),
            Panels {
                instrument: true, ..
            } => Some(Self::Instrument),
            _ => None,
        }
    }
}

/// What lies on the pads to choose from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum List {
    /// The machines, for a new track.
    Tracks,
    /// The machines, in place of the track's.
    Machines,
    /// The step's locks, to take away.
    Locks,
    /// The effects, to add one.
    Pedals,
    /// The effects, in place of this one.
    Swap(BlockId),
    /// What is done with a group or a return itself.
    Chain,
}

/// What a name is typed for, or a key asks about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Named {
    /// The track.
    Track(BlockId),
    /// Its sound, by its instrument.
    Sound(BlockId),
    /// A pedal.
    Pedal(BlockId),
    /// A group.
    Group(BlockId),
}

/// What it holds between frames.
#[derive(Default)]
pub struct State {
    /// What shows, of what: a list and a question end with it.
    of: Option<(Shows, Option<Chain>, Option<BlockId>)>,
    list: Option<List>,
    naming: Option<(Named, String)>,
    asking: column::Sure<Named>,
    /// The colour key's window.
    colour: Picker,
    /// An action of a track that a key command pressed.
    pressed: Option<(BlockId, action::Press)>,
    /// How far the row of pedals is scrolled, and the picked one it was
    /// last scrolled to.
    row: Roll,
    turned: Option<BlockId>,
    /// What it keeps of the pedals it shows, and their presets.
    shown: Pedals,
    presets: Chooser,
    faces: Faces,
}

impl State {
    /// Whether Escape is its own: it takes back what is open or asked.
    pub fn hold_escape(&self) -> bool {
        self.list.is_some()
            || self.naming.is_some()
            || self.asking.of().is_some()
            || self.colour.is_open()
            || self.presets.hold_escape()
    }

    /// Lays the machines for a new track on the pads.
    pub fn pick(&mut self) {
        self.rest();
        self.list = Some(List::Tracks);
    }

    /// Presses an action of `track` from the keyboard, as it next shows.
    pub fn press(&mut self, track: BlockId, press: action::Press) {
        self.list = None;
        self.pressed = Some((track, press));
    }

    /// Takes back all that is open, asked or being typed.
    pub fn rest(&mut self) {
        self.list = None;
        self.naming = None;
        self.asking.end();
        self.colour = Picker::default();
        self.presets.escape();
    }

    /// Draws what `shows` over `rect`, the pedals of the chain that `rack`
    /// has in hand.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        (cx, shows, rack): (&Cx<'_>, Shows, &mut Effects),
        asks: &mut Asks,
    ) {
        let session = cx.session;
        let chain = rack.chain(session).filter(|_| shows == Shows::Effects);
        let of = Some((shows, chain, session.selection().track()));
        if self.of != of {
            // The list of a new track is laid before the track is there.
            let list = self.list.filter(|_| self.of.is_none());
            self.of = of;
            self.rest();
            self.list = list;
            self.turned = None;
        }
        if rack.lays() {
            self.list = Some(List::Pedals);
        }
        if self.naming.is_none() && self.hold_escape() && ui.input(|i| i.key_pressed(Press::Escape))
        {
            self.rest();
        }
        let tokens = cx.tokens;
        let shadow = &tokens.shadows.well;
        paint::rounded_box(ui.painter(), rect, WELL, tokens.colours.recess, shadow);
        let grid = Grid::page(rect);
        self.faces.fit(grid.pads[0].size());
        black::ribbon(ui.painter(), grid.bar, tokens);
        black::column(ui.painter(), grid.tray, tokens);
        match (shows, chain) {
            (Shows::Effects, Some(chain)) => self.effects(cx, ui, &grid, (chain, rack), asks),
            (Shows::Effects, None) => {}
            (Shows::Instrument, _) => self.instrument(cx, ui, &grid, asks),
        }
        self.asking.settle(ui);
    }

    /// The parts of the ribbon that are always there, INSTRUMENT, EFFECTS,
    /// Undo and Redo. Returns those with a line at their left.
    fn ends(
        &mut self,
        (cx, shows): (&Cx, Shows),
        ui: &Ui,
        look: &Look<'_>,
        asks: &mut Asks,
    ) -> Vec<Rect> {
        for (at, (to, text)) in TABS.into_iter().zip([
            (Shows::Instrument, Text::InstrumentPanel),
            (Shows::Effects, Text::ShowEffects),
        ]) {
            let rect = column::part(look.ribbon, at);
            let says = (text, &*text.name().to_uppercase());
            if self.switch(
                ui,
                (rect, Id::unique("bay").with(text)),
                says,
                (true, to == shows),
                look,
            ) {
                self.rest();
                if to != shows {
                    asks.actions.push(Action::Panels(Panels {
                        instrument: to == Shows::Instrument,
                        effects: to == Shows::Effects,
                        pedals: false,
                    }));
                }
            }
        }
        let [undo, redo] = column::history(cx, ui, column::ENDS, look, asks);
        vec![column::part(look.ribbon, TABS[1]), undo, redo]
    }

    /// A key of the ribbon that stays on: whether it was pressed.
    fn switch(
        &self,
        ui: &Ui,
        at: (Rect, Id),
        (text, says): (Text, &str),
        (enabled, on): (bool, bool),
        look: &Look<'_>,
    ) -> bool {
        let r = black::switch(ui, at, (text, says), (enabled, on), look);
        r.widget_info(|| WidgetInfo::selected(Role::Button, enabled, on, text.name()));
        enabled && r.clicked()
    }

    /// The ribbon as a field, while a name is typed: whether it is.
    fn named(&mut self, cx: &Cx, ui: &mut Ui, ribbon: Rect, asks: &mut Asks) -> bool {
        let Some((named, draft)) = self.naming.as_mut() else {
            return false;
        };
        let (project, tokens) = (cx.session.project(), cx.tokens);
        let track = Focus::of(cx.session).map_or("", |f| &f.track.name);
        let (limit, label) = match named {
            Named::Sound(_) => (presets::NAME, Text::PresetName.with(track)),
            Named::Group(_) => (GROUP_NAME, Text::GroupName.name().to_owned()),
            _ => (TRACK_NAME, Text::TrackName.name().to_owned()),
        };
        let look = Look {
            tokens,
            led: tokens.colours.led,
            ribbon,
        };
        let Some(typed) = column::typed(ui, draft, (limit, label), &look) else {
            return true;
        };
        let named = *named;
        self.naming = None;
        let keep = |name| match named {
            Named::Track(track) => Some(Action::Edit(Command::SetTrackName { track, name })),
            Named::Group(group) => {
                let rename = TopologyEdit::RenameGroup { group, name };
                Some(Action::Edit(Command::Topology(rename)))
            }
            Named::Sound(block) => {
                let voice = project.topology().voice(block)?;
                chooser::keep((project, &voice.instrument), &name, cx.settings)
            }
            Named::Pedal(_) => None,
        };
        asks.actions.extend(typed.and_then(keep));
        true
    }

    /// Starts to type a name for `named` in place of `name`.
    fn rename(&mut self, ui: &Ui, named: Named, name: &str) {
        self.naming = Some((named, name.to_owned()));
        column::begin(ui);
    }

    /// Lays `tiles` on the pads, named `text` together: the one pressed.
    fn lay<'a>(
        &mut self,
        ui: &mut Ui,
        grid: &Grid,
        text: Text,
        tiles: impl IntoIterator<Item = Tile<'a>>,
        tokens: &Tokens,
    ) -> Option<usize> {
        let name = text.name();
        let ui = &mut crate::node::node(ui, room(grid), name, (Role::Group, name));
        let mut tiles = tiles.into_iter();
        let mut pressed = None;
        for at in 0..PAGE {
            let tile = tiles.next().unwrap_or_default();
            let enabled = tile.enabled;
            let r = tile::show(ui, (grid, at), tile, &mut self.faces, tokens);
            if enabled && r.clicked() {
                pressed = Some(at);
            }
        }
        pressed
    }
}

/// The room the sixteen pads take.
fn room(grid: &Grid) -> Rect {
    grid.pads[0].union(grid.pads[PAGE - 1])
}

/// A pad with a `name` to choose, and what `kind` of thing it is.
fn choice<'a>(name: &'a str, kind: &str, enabled: bool) -> Tile<'a> {
    Tile {
        label: name.to_owned(),
        enabled,
        says: Says::Label(name),
        corner: kind.to_owned(),
        ..Tile::default()
    }
}
