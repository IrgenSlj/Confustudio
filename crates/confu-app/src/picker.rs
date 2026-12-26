//! The machine picker: what a new track plays, as the first version had
//! it in the instrument panel. Two columns of tiles at its sizes, each a
//! card with its print or its icon and its name; Kick – Clap opens the
//! drum voices. A choice adds the track on a free mixer channel, as one
//! undo step, and shows its instrument. Opened by Replace instrument, a
//! choice asks Confirm replace first, then swaps the focused track's
//! machine in place, as one undo step: what it plays now and Import stay
//! off, and a lane sharing its drum kit picks only another drum voice.

use confu_song::{
    Block, BlockId, Command, Project, TopologyEdit, Track, TrackKind, Voice, descriptor,
};
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::Tokens;
use confu_widgets::vector::{Icon, Icons};
use egui::accesskit::Role;
use egui::epaint::StrokeKind;
use egui::{Align2, Color32, Id, Rect, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};

use crate::action::{Action, Ask};
use crate::asks::{Asks, pressed};
use crate::chains;
use crate::face::Kit;
use crate::kit::DRUMS;
use crate::pedal::{font, ring};
use confu_session::Select;

/// The picker's width in its units: two tiles and the gap between, as
/// wide as an instrument face.
pub const WIDTH: f32 = 2.0 * TILE[0] + GAP;
/// A tile's width and height; a tile with a note under its name, or
/// beside one that has, stands taller.
const TILE: [f32; 2] = [162.5, 183.5];
const NOTED: f32 = 200.5;
/// Between the columns, and between the rows.
const GAP: f32 = 11.0;
const ROW_GAP: f32 = 10.5;
/// The heading's height, and where the tiles start below it.
const HEAD: f32 = 23.0;
const HEAD_TYPE: f32 = 12.0;
const TOP: f32 = 34.0;
/// A print's inset from the tile's edge, and its side: square.
const INSET: f32 = 7.0;
const ART: f32 = TILE[0] - 2.0 * INSET;
/// An icon's side and its place in the tile.
const ICON: f32 = 62.5;
const ICON_AT: [f32; 2] = [50.0, 50.0];
/// The name's and the note's tops in the tile, and their type.
const NAME_Y: f32 = 160.5;
const NOTE_Y: f32 = 180.0;
const NAME_TYPE: f32 = 13.0;
const NOTE_TYPE: f32 = 11.0;
/// A text key's height: a drum voice, Back and Close.
const KEY: f32 = 44.0;
/// Confirm replace and Cancel, over the heading while a choice waits.
const ASK: f32 = 2.0 * KEY + 4.0 + ROW_GAP;
/// The shared kit's line under the tiles.
const LINE: f32 = 24.0;

/// What a tile is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pick {
    /// A track from a file.
    Import,
    /// An instrument on a melodic track: its module, its name on a new
    /// track, its print if it has one, and its lane.
    Melodic {
        module: &'static str,
        track: &'static str,
        kit: Option<Kit>,
        lane: Lane,
    },
    /// The drums, one a pad, on one track.
    Kit,
    /// Opens the drum voices.
    Drums,
    /// Opens a return on the mixer, its pedal to choose in the rack.
    Return,
    /// Not built yet: shown, not pressed.
    Proposed,
}

/// A melodic lane's setting: its lowest row's octave and its gate.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lane {
    root: f64,
    gate: f64,
}

/// A synth's lane: two octaves up from C3, three-quarter gates.
const SYNTH: Lane = Lane {
    root: -1.0,
    gate: 0.75,
};
/// An acid line's: an octave lower, half gates.
const ACID: Lane = Lane {
    root: -2.0,
    gate: 0.5,
};
/// The sampler's: from C4.
const SAMPLER: Lane = Lane {
    root: 0.0,
    gate: 0.75,
};
/// A melodic lane's rows: two octaves and the top note.
const ROWS: usize = 25;

/// A tile: its name (an instrument's own when none), its icon when it
/// has no print, its note, what it is.
struct Tile {
    name: Option<Text>,
    icon: fn(&Icons) -> &Icon,
    note: Option<Text>,
    pick: Pick,
}

/// The tiles: a kit, then the first version's order, Strings beside the
/// Piano. An instrument with a module
/// takes its name from its descriptor.
const TILES: [Tile; 11] = [
    Tile {
        name: Some(Text::Kit),
        icon: |i| &i.drum,
        note: None,
        pick: Pick::Kit,
    },
    Tile {
        name: Some(Text::Sampler),
        icon: |i| &i.sample,
        note: None,
        pick: Pick::Melodic {
            module: "confu.sampler",
            track: "Sampler",
            kit: None,
            lane: SAMPLER,
        },
    },
    Tile {
        name: Some(Text::Piano),
        icon: |i| &i.keys,
        note: None,
        pick: Pick::Melodic {
            module: "confu.piano",
            track: "Piano",
            kit: Some(Kit::Piano),
            lane: SYNTH,
        },
    },
    Tile {
        name: None,
        icon: |i| &i.melodic,
        note: None,
        pick: Pick::Melodic {
            module: "confu.strings",
            track: "Strings",
            kit: Some(Kit::Strings),
            lane: SYNTH,
        },
    },
    Tile {
        name: Some(Text::KickClap),
        icon: |i| &i.drum,
        note: Some(Text::DrumVoices),
        pick: Pick::Drums,
    },
    Tile {
        name: None,
        icon: |i| &i.melodic,
        note: None,
        pick: Pick::Melodic {
            module: "confu.poly",
            track: "Poly",
            kit: Some(Kit::Poly),
            lane: SYNTH,
        },
    },
    Tile {
        name: None,
        icon: |i| &i.melodic,
        note: None,
        pick: Pick::Melodic {
            module: "confu.mono",
            track: "Mono",
            kit: Some(Kit::Mono),
            lane: SYNTH,
        },
    },
    Tile {
        name: None,
        icon: |i| &i.melodic,
        note: None,
        pick: Pick::Melodic {
            module: "confu.acid",
            track: "Acid",
            kit: Some(Kit::Acid),
            lane: ACID,
        },
    },
    Tile {
        name: Some(Text::Midi),
        icon: |i| &i.midi,
        note: Some(Text::Proposed),
        pick: Pick::Proposed,
    },
    Tile {
        name: Some(Text::ReturnTrack),
        icon: |i| &i.send,
        note: None,
        pick: Pick::Return,
    },
    Tile {
        name: Some(Text::ImportTrack),
        icon: |i| &i.import,
        note: Some(Text::InstrumentOrTrack),
        pick: Pick::Import,
    },
];

impl Tile {
    /// What it is called.
    fn name(&self) -> &'static str {
        match (self.name, self.pick) {
            (Some(text), _) => text.name(),
            (None, Pick::Melodic { module, .. }) => descriptor(module).map_or(module, |d| d.name),
            (None, _) => "",
        }
    }

    /// Its print, if it has one.
    fn kit(&self) -> Option<Kit> {
        match self.pick {
            Pick::Melodic { kit, .. } => kit,
            _ => None,
        }
    }

    /// Where its print shows, a square almost as wide as the tile, or
    /// else its icon, in the tile from `at`, `u` points a unit.
    fn art(&self, at: egui::Pos2, u: f32) -> Rect {
        let (from, side) = match self.kit() {
            Some(_) => ([INSET, INSET], ART),
            None => (ICON_AT, ICON),
        };
        Rect::from_min_size(at + vec2(from[0], from[1]) * u, vec2(side, side) * u)
    }

    /// The words on it: Import's are shorter than its name.
    fn label(&self) -> &'static str {
        match self.name {
            Some(Text::ImportTrack) => Text::Import.name(),
            _ => self.name(),
        }
    }
}

/// What a press chose: a melodic tile, a kit, or a drum voice by its note.
#[derive(Clone, Copy)]
enum Choice {
    Machine(&'static Tile),
    Kit,
    Drum(u32),
}

/// The picker, while it shows.
#[derive(Default)]
pub struct Picker {
    /// Whether it shows.
    open: bool,
    /// Whether the drum voices show in place of the tiles.
    drums: bool,
    /// Whether a choice replaces the focused track's machine.
    replacing: bool,
    /// The choice that waits on Confirm replace.
    pending: Option<Choice>,
}

impl Picker {
    /// Shows it, at its tiles, to add a track.
    pub fn open(&mut self) {
        *self = Self {
            open: true,
            ..Self::default()
        };
    }

    /// Shows it, at its tiles, to replace the focused track's machine.
    pub fn replace(&mut self) {
        *self = Self {
            open: true,
            replacing: true,
            ..Self::default()
        };
    }

    /// Whether it shows.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Escape: takes back a choice that waits, else goes from the drum
    /// voices back to the tiles, else shuts it.
    pub fn escape(&mut self) {
        if self.pending.is_some() {
            self.pending = None;
        } else if self.drums {
            self.drums = false;
        } else {
            self.open = false;
        }
    }

    /// How tall it stands, in its units, over `project`'s `track`.
    pub fn height(&self, project: &Project, track: Option<&Track>) -> f32 {
        let rows = if self.drums {
            (DRUMS.len() + 2).div_ceil(2) as f32 * (KEY + ROW_GAP)
        } else {
            rows().map(|(_, tall)| tall + ROW_GAP).sum()
        };
        let ask = if self.pending.is_some() { ASK } else { 0.0 };
        let line = if self.shared(project, track) {
            LINE
        } else {
            0.0
        };
        ask + TOP + rows + line + KEY
    }

    /// Whether it replaces `track`, which shares its instrument.
    fn shared(&self, project: &Project, track: Option<&Track>) -> bool {
        let shares =
            |t: &Track| (project.tracks().iter()).any(|o| o.seq != t.seq && o.target == t.target);
        self.replacing && track.is_some_and(shares)
    }

    /// Draws it from `at`, `u` points a unit, within `clip`, over the
    /// focused `track`; a choice adds a track and shuts it, or asks to
    /// replace the track's machine.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        (at, u, clip): (egui::Pos2, f32, Rect),
        (project, track): (&Project, Option<&Track>),
        (tokens, icons): (&Tokens, &Icons),
        asks: &mut Asks,
    ) {
        let height = self.height(project, track);
        let shared = self.shared(project, track);
        let target = track.filter(|_| self.replacing);
        if let (Some(choice), Some(track)) = (self.pending, target) {
            let confirm = Rect::from_min_size(at, vec2(WIDTH, KEY) * u);
            if text_key(
                ui,
                (confirm, clip, u),
                Text::ConfirmReplace.name(),
                (true, true),
                tokens,
            ) {
                if let Some(command) = swap(track, choice) {
                    asks.actions.push(Action::Edit(command));
                    asks.actions
                        .push(Action::Say(Text::Replaced.with(&track.name)));
                }
                self.open = false;
                return;
            }
            let cancel = confirm.translate(vec2(0.0, (KEY + 4.0) * u));
            if text_key(
                ui,
                (cancel, clip, u),
                Text::Cancel.name(),
                (true, false),
                tokens,
            ) {
                self.pending = None;
            }
        }
        let at = at + vec2(0.0, if self.pending.is_some() { ASK * u } else { 0.0 });
        let place = |x: f32, y: f32| at + vec2(x, y) * u;
        let c = &tokens.colours;
        let painter = ui.painter_at(clip);
        let heading = if self.replacing {
            Text::ReplaceMachine
        } else {
            Text::AddTrack
        };
        let heading = heading.name().to_uppercase();
        let galley = painter.layout_no_wrap(heading, font(HEAD_TYPE * u), colour(c.ink));
        let words = place(0.0, HEAD / 2.0) - vec2(0.0, galley.size().y / 2.0);
        let rule = words.x + galley.size().x + 8.0 * u;
        painter.galley(words, galley, colour(c.ink));
        let y = place(0.0, HEAD / 2.0).y;
        painter.line_segment(
            [pos2(rule, y), pos2(place(WIDTH, 0.0).x, y)],
            Stroke::new(u, colour(c.edge)),
        );
        let all = Rect::from_min_size(at, vec2(WIDTH, height) * u);
        let mut node = crate::sliders::node(
            ui,
            all.intersect(clip),
            "machine picker",
            (Role::Group, Text::MachinePicker.name()),
        );
        let ui = &mut node;
        let mut chose = None;
        let mut bottom = TOP;
        if self.drums {
            let keys = DRUMS.iter().map(|t| t.name()).chain([Text::Back.name()]);
            for (i, words) in keys.enumerate() {
                let x = (i % 2) as f32 * (TILE[0] + GAP);
                let y = TOP + (i / 2) as f32 * (KEY + ROW_GAP);
                let rect = Rect::from_min_size(place(x, y), vec2(TILE[0], KEY) * u);
                let note = (u32::try_from(i).ok()).filter(|&n| (n as usize) < DRUMS.len());
                let enabled = note.is_none_or(|n| target.is_none_or(|t| keeps(t, shared, n)));
                if text_key(ui, (rect, clip, u), words, (enabled, false), tokens) {
                    match note {
                        Some(note) => chose = Some(Choice::Drum(note)),
                        None => self.drums = false,
                    }
                }
                bottom = y + KEY + ROW_GAP;
            }
        } else {
            let mut y = TOP;
            let free = chains::free(project);
            for (row, tall) in rows() {
                for (i, tile) in row.iter().enumerate() {
                    let x = i as f32 * (TILE[0] + GAP);
                    let rect = Rect::from_min_size(place(x, y), vec2(TILE[0], tall) * u);
                    let enabled = match (tile.pick, target) {
                        (Pick::Proposed, _) | (Pick::Return | Pick::Import, Some(_)) => false,
                        (Pick::Return, None) => free.is_some(),
                        (Pick::Melodic { module, .. }, Some(track)) => {
                            let playing = project.topology().voice(track.target);
                            !shared && playing.is_none_or(|v| v.instrument.module != module)
                        }
                        (Pick::Kit, Some(track)) => !shared && track.kind != TrackKind::Kit,
                        _ => true,
                    };
                    if self.tile(ui, (rect, clip, u), tile, enabled, (tokens, icons)) {
                        match tile.pick {
                            Pick::Melodic { .. } => chose = Some(Choice::Machine(tile)),
                            Pick::Kit => chose = Some(Choice::Kit),
                            Pick::Drums => self.drums = true,
                            Pick::Return => {
                                asks.actions.extend(free.map(Action::Return));
                                self.open = false;
                            }
                            Pick::Import => {
                                asks.actions.push(Action::Page(Ask::OpenSong));
                                self.open = false;
                            }
                            Pick::Proposed => {}
                        }
                    }
                }
                y += tall + ROW_GAP;
            }
            bottom = y;
        }
        if shared {
            let words = place(0.0, bottom + LINE / 2.0);
            let ink = colour(c.ink_muted);
            let font = font(NOTE_TYPE * u);
            painter.text(
                words,
                Align2::LEFT_CENTER,
                Text::SharedKit.name(),
                font,
                ink,
            );
            bottom += LINE;
        }
        let close = Rect::from_min_size(place(0.0, bottom), vec2(WIDTH, KEY) * u);
        if text_key(
            ui,
            (close, clip, u),
            Text::Close.name(),
            (true, false),
            tokens,
        ) {
            self.open = false;
        }
        let Some(choice) = chose else {
            return;
        };
        if self.replacing {
            self.pending = Some(choice);
            return;
        }
        let added = match choice {
            Choice::Machine(tile) => {
                let Pick::Melodic {
                    module,
                    track,
                    lane,
                    ..
                } = tile.pick
                else {
                    return;
                };
                add(project, module, track, melodic(lane))
            }
            Choice::Kit => add(project, "confu.kit", Text::Kit.name(), TrackKind::Kit),
            Choice::Drum(note) => add(
                project,
                "confu.drums",
                DRUMS[note as usize].name(),
                TrackKind::Drum { note },
            ),
        };
        if let Some((command, seq)) = added {
            asks.actions.push(Action::Edit(command));
            asks.actions.push(Action::Select(Select::Track(seq)));
        }
        self.open = false;
    }

    /// A tile: its card, its print's plate or its icon, its name and
    /// note. Whether it was pressed.
    fn tile(
        &self,
        ui: &Ui,
        (rect, clip, u): (Rect, Rect, f32),
        tile: &Tile,
        enabled: bool,
        (tokens, icons): (&Tokens, &Icons),
    ) -> bool {
        let c = &tokens.colours;
        let mut painter = ui.painter_at(clip);
        if !enabled {
            painter.multiply_opacity(0.45);
        }
        let edge = Stroke::new(u, colour(tokens.pedal.chrome_edge));
        let card = colour(tokens.pedal.decal);
        painter.rect(rect, round(8.0 * u), card, edge, StrokeKind::Inside);
        let ink = colour(c.ink);
        let art = tile.art(rect.min, u);
        match tile.kit() {
            Some(kit) => {
                painter.rect_filled(art, round(4.0 * u), kit.sky(tokens));
            }
            None => (tile.icon)(icons).paint(&painter, art, ink),
        }
        let name = rect.min + vec2(INSET, NAME_Y) * u;
        painter.text(
            name,
            Align2::LEFT_TOP,
            tile.label(),
            font(NAME_TYPE * u),
            ink,
        );
        if let Some(note) = tile.note {
            let at = rect.min + vec2(INSET, NOTE_Y) * u;
            let muted = colour(c.ink_muted);
            painter.text(
                at,
                Align2::LEFT_TOP,
                note.name(),
                font(NOTE_TYPE * u),
                muted,
            );
        }
        let shown = rect.intersect(clip);
        if !shown.is_positive() {
            return false;
        }
        let r = ui.interact(
            shown,
            Id::unique(("machine tile", tile.name())),
            Sense::click(),
        );
        r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, tile.name()));
        ring(ui, &r, tokens);
        enabled && pressed(ui, &r)
    }
}

/// The tiles in rows of two, each row as tall as its tallest tile.
fn rows() -> impl Iterator<Item = (&'static [Tile], f32)> {
    TILES.chunks(2).map(|row| {
        let noted = row.iter().any(|t| t.note.is_some());
        (row, if noted { NOTED } else { TILE[1] })
    })
}

/// A key with words on it, as wide as `rect`, red while it asks to
/// confirm. Whether it was pressed.
fn text_key(
    ui: &Ui,
    (rect, clip, u): (Rect, Rect, f32),
    words: &str,
    (enabled, asking): (bool, bool),
    tokens: &Tokens,
) -> bool {
    let c = &tokens.colours;
    let mut painter = ui.painter_at(clip);
    if !enabled {
        painter.multiply_opacity(0.45);
    }
    let edge = Stroke::new(u, colour(c.edge));
    let (fill, ink) = if asking {
        (c.led_red, c.milk_50)
    } else {
        (c.raised, c.ink)
    };
    painter.rect(rect, round(8.0 * u), colour(fill), edge, StrokeKind::Inside);
    let ink: Color32 = colour(ink);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        words,
        font(NAME_TYPE * u),
        ink,
    );
    let shown = rect.intersect(clip);
    if !shown.is_positive() {
        return false;
    }
    let r = ui.interact(shown, Id::unique(("picker key", words)), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, words));
    ring(ui, &r, tokens);
    enabled && pressed(ui, &r)
}

/// The module of the drum voices, one drum to a track.
const DRUMS_ID: &str = "confu.drums";

/// Whether a replacement may give `track` the drum voice `note`: not the
/// one it plays, and, sharing its instrument, only while it is a drum.
fn keeps(track: &Track, shared: bool, note: u32) -> bool {
    match track.kind {
        TrackKind::Drum { note: now } if track.target_descriptor().id == DRUMS_ID => now != note,
        TrackKind::Drum { .. } => !shared,
        TrackKind::Melodic { .. } | TrackKind::Kit => !shared,
    }
}

/// The edit that gives `track` the machine `choice`, as one undo step:
/// its place, channel and pedals stay. A drum lane turned melodic keeps
/// the tile's lane setting; a melodic lane keeps its own.
fn swap(track: &Track, choice: Choice) -> Option<Command> {
    let edit = |e| Command::Topology(e);
    match choice {
        Choice::Kit => Some(edit(TopologyEdit::ReplaceTrackMachine {
            track: track.seq,
            kind: TrackKind::Kit,
        })),
        Choice::Drum(note) => {
            let lane = edit(TopologyEdit::ReplaceTrackMachine {
                track: track.seq,
                kind: TrackKind::Drum { note },
            });
            // A drum lane keeps what it plays: one on a kit is given the
            // drum voices first.
            if !matches!(track.kind, TrackKind::Drum { .. })
                || track.target_descriptor().id == DRUMS_ID
            {
                return Some(lane);
            }
            let voices = edit(TopologyEdit::ReplaceInstrument {
                block: track.target,
                module: DRUMS_ID,
            });
            Some(Command::Batch(vec![voices, lane]))
        }
        Choice::Machine(tile) => {
            let Pick::Melodic { module, lane, .. } = tile.pick else {
                return None;
            };
            let mut commands = Vec::new();
            if !matches!(track.kind, TrackKind::Melodic { .. }) {
                commands.push(edit(TopologyEdit::ReplaceTrackMachine {
                    track: track.seq,
                    kind: melodic(lane),
                }));
            }
            commands.push(edit(TopologyEdit::ReplaceInstrument {
                block: track.target,
                module,
            }));
            commands.extend(voicing(module, track.target));
            Some(Command::Batch(commands))
        }
    }
}

/// A new instrument's own starting settings: the acid line starts with
/// its own voicing, as the first version's did.
fn voicing(module: &str, instrument: BlockId) -> Option<Command> {
    (module == "confu.acid").then(|| Command::SetParam {
        block: instrument,
        id: "voicing".into(),
        value: Some(1.0),
    })
}

/// A melodic lane from its setting.
fn melodic(lane: Lane) -> TrackKind {
    TrackKind::Melodic {
        root: lane.root,
        rows: (0..ROWS).map(|i| i as f64).collect(),
        gate: lane.gate,
    }
}

/// The edit that adds a sampler track named `name`, as [`add`] does.
pub(crate) fn add_sampler(project: &Project, name: &str) -> Option<(Command, BlockId)> {
    TILES.iter().find_map(|tile| match tile.pick {
        Pick::Melodic { module, lane, .. } if crate::sound::plays(module) => {
            add(project, module, name, melodic(lane))
        }
        _ => None,
    })
}

/// The edit that adds a track playing `module` on a voice of its own,
/// last, on the first free mixer channel, named `name` or, when a track
/// has that, numbered after it; and the new track's ID. None when every
/// channel is taken.
fn add(
    project: &Project,
    module: &'static str,
    name: &str,
    kind: TrackKind,
) -> Option<(Command, BlockId)> {
    let channel = project.free_channel()?;
    let mut ids = project.fresh_ids();
    let (seq, instrument) = (ids.next()?, ids.next()?);
    let track = Track::empty(seq, project.free_track_name(name), instrument, kind);
    let insert = Command::Topology(TopologyEdit::InsertTrack {
        index: project.tracks().len(),
        track: Box::new(track),
        voice: Some(Voice {
            channel,
            instrument: Block::new(instrument, module),
            effects: Vec::new(),
            group: None,
        }),
    });
    let command = match voicing(module, instrument) {
        Some(set) => Command::Batch(vec![insert, set]),
        None => insert,
    };
    Some((command, seq))
}

#[cfg(test)]
mod tests;
