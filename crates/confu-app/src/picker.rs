//! The machine picker: what a new track plays, as the first version had
//! it in the instrument panel. Two columns of tiles at its sizes, each a
//! card with its print or its icon and its name; Kick – Clap opens the
//! drum voices. A choice adds the track on a free mixer channel, as one
//! undo step, and shows its instrument.

use confu_song::{
    Block, BlockId, Command, Project, TRACK_NAME, TopologyEdit, Track, TrackKind, Voice, descriptor,
};
use confu_widgets::strings::Text;
use confu_widgets::style::{colour, round};
use confu_widgets::tokens::Tokens;
use confu_widgets::vector::{Icon, Icons};
use egui::accesskit::Role;
use egui::epaint::StrokeKind;
use egui::{Align2, Color32, Id, Rect, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};

use crate::app::Action;
use crate::face::Kit;
use crate::pedal::{font, ring};
use crate::view::{Asks, pressed};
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

/// What a tile is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pick {
    /// An instrument on a melodic track: its module, its name on a new
    /// track, its print if it has one, and its lane.
    Melodic {
        module: &'static str,
        track: &'static str,
        kit: Option<Kit>,
        lane: Lane,
    },
    /// Opens the drum voices.
    Drums,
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

/// The tiles in the first version's order. An instrument with a module
/// takes its name from its descriptor.
const TILES: [Tile; 9] = [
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
        note: Some(Text::Proposed),
        pick: Pick::Proposed,
    },
    Tile {
        name: Some(Text::ImportTrack),
        icon: |i| &i.import,
        note: Some(Text::InstrumentOrTrack),
        pick: Pick::Proposed,
    },
];

/// The drum voices, by the note that selects each.
const DRUMS: [Text; 5] = [Text::Kick, Text::Snare, Text::Hat, Text::Open, Text::Clap];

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

/// The picker, while it shows.
#[derive(Debug, Default)]
pub struct Picker {
    /// Whether it shows.
    open: bool,
    /// Whether the drum voices show in place of the tiles.
    drums: bool,
}

impl Picker {
    /// Shows it, at its tiles.
    pub fn open(&mut self) {
        *self = Self {
            open: true,
            drums: false,
        };
    }

    /// Whether it shows.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Escape: from the drum voices back to the tiles, else shuts it.
    pub fn escape(&mut self) {
        if self.drums {
            self.drums = false;
        } else {
            self.open = false;
        }
    }

    /// How tall it stands, in its units.
    pub fn height(&self) -> f32 {
        let rows = if self.drums {
            (DRUMS.len() + 2).div_ceil(2) as f32 * (KEY + ROW_GAP)
        } else {
            rows().map(|(_, tall)| tall + ROW_GAP).sum()
        };
        TOP + rows + KEY
    }

    /// Draws it from `at`, `u` points a unit, within `clip`; a choice
    /// adds the track and shuts it.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        (at, u, clip): (egui::Pos2, f32, Rect),
        project: &Project,
        (tokens, icons): (&Tokens, &Icons),
        asks: &mut Asks,
    ) {
        let place = |x: f32, y: f32| at + vec2(x, y) * u;
        let c = &tokens.colours;
        let painter = ui.painter_at(clip);
        let heading = Text::AddTrack.name().to_uppercase();
        let galley = painter.layout_no_wrap(heading, font(HEAD_TYPE * u), colour(c.ink));
        let words = place(0.0, HEAD / 2.0) - vec2(0.0, galley.size().y / 2.0);
        let rule = words.x + galley.size().x + 8.0 * u;
        painter.galley(words, galley, colour(c.ink));
        let y = place(0.0, HEAD / 2.0).y;
        painter.line_segment(
            [pos2(rule, y), pos2(place(WIDTH, 0.0).x, y)],
            Stroke::new(u, colour(c.edge)),
        );
        let all = Rect::from_min_size(at, vec2(WIDTH, self.height()) * u);
        let mut node = crate::sliders::node(
            ui,
            all.intersect(clip),
            "machine picker",
            (Role::Group, Text::AddTrack.name()),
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
                if text_key(ui, (rect, clip, u), words, true, tokens) {
                    match u8::try_from(i)
                        .ok()
                        .filter(|&n| usize::from(n) < DRUMS.len())
                    {
                        Some(note) => chose = Some((None, u32::from(note))),
                        None => self.drums = false,
                    }
                }
                bottom = y + KEY + ROW_GAP;
            }
        } else {
            let mut y = TOP;
            for (row, tall) in rows() {
                for (i, tile) in row.iter().enumerate() {
                    let x = i as f32 * (TILE[0] + GAP);
                    let rect = Rect::from_min_size(place(x, y), vec2(TILE[0], tall) * u);
                    if self.tile(ui, (rect, clip, u), tile, (tokens, icons)) {
                        match tile.pick {
                            Pick::Melodic { .. } => chose = Some((Some(tile), 0)),
                            Pick::Drums => self.drums = true,
                            Pick::Proposed => {}
                        }
                    }
                }
                y += tall + ROW_GAP;
            }
            bottom = y;
        }
        let close = Rect::from_min_size(place(0.0, bottom), vec2(WIDTH, KEY) * u);
        if text_key(ui, (close, clip, u), Text::Close.name(), true, tokens) {
            self.open = false;
        }
        let Some((tile, note)) = chose else {
            return;
        };
        let added = match tile.map(|t| t.pick) {
            Some(Pick::Melodic {
                module,
                track,
                lane,
                ..
            }) => add(project, module, track, melodic(lane)),
            _ => add(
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
        (tokens, icons): (&Tokens, &Icons),
    ) -> bool {
        let c = &tokens.colours;
        let enabled = tile.pick != Pick::Proposed;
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

/// A key with words on it, as wide as `rect`. Whether it was pressed.
fn text_key(
    ui: &Ui,
    (rect, clip, u): (Rect, Rect, f32),
    words: &str,
    enabled: bool,
    tokens: &Tokens,
) -> bool {
    let c = &tokens.colours;
    let painter = ui.painter_at(clip);
    let edge = Stroke::new(u, colour(c.edge));
    painter.rect(
        rect,
        round(8.0 * u),
        colour(c.raised),
        edge,
        StrokeKind::Inside,
    );
    let ink: Color32 = colour(c.ink);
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

/// A melodic lane from its setting.
fn melodic(lane: Lane) -> TrackKind {
    TrackKind::Melodic {
        root: lane.root,
        rows: (0..ROWS).map(|i| i as f64).collect(),
        gate: lane.gate,
    }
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
    let taken = |n: &str| project.tracks().iter().any(|t| t.name == n);
    let mut named = name.to_owned();
    for n in 2.. {
        if !taken(&named) {
            break;
        }
        let ending = format!(" {n}");
        let keep = TRACK_NAME.saturating_sub(ending.len());
        named = name.chars().take(keep).collect::<String>() + &ending;
    }
    let track = Track::empty(seq, named, instrument, kind);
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
    // The acid line starts with its own voicing, as the first version's did.
    let command = match module {
        "confu.acid" => Command::Batch(vec![
            insert,
            Command::SetParam {
                block: instrument,
                id: "voicing".into(),
                value: Some(1.0),
            },
        ]),
        _ => insert,
    };
    Some((command, seq))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode::tests::Harness;
    use crate::panel::Instrument;
    use crate::pedal::tests::{SLACK, drawn, sides};
    use confu_json::Value;
    use confu_session::Actor;
    use egui::Event;
    use egui::accesskit::{self, ActionRequest, TreeId};

    /// The instrument panel a face wide, tall enough for every tile.
    const TALL: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(WIDTH, 4000.0));

    /// A screen reader's click on the control named `label`.
    fn click(h: &Harness, label: &str) -> Vec<Event> {
        vec![Event::AccessKitActionRequest(ActionRequest {
            action: accesskit::Action::Click,
            target_tree: TreeId::ROOT,
            target_node: h.node(label),
            data: None,
        })]
    }

    /// The node with `role` named `label`, if one is drawn.
    fn find<'h>(h: &'h Harness, label: &str, role: Role) -> Option<&'h accesskit::Node> {
        (h.nodes.iter())
            .find(|(_, n)| n.role() == role && h.name(n).as_deref() == Some(label))
            .map(|(_, n)| n)
    }

    /// The names of the buttons drawn, in reading order: by rows, then
    /// left to right.
    fn buttons(h: &Harness) -> Vec<String> {
        let mut all: Vec<_> = (h.nodes.iter())
            .filter(|(_, n)| n.role() == Role::Button)
            .filter_map(|(_, n)| Some((n.bounds()?.origin(), h.name(n)?)))
            .collect();
        all.sort_by(|(a, _), (b, _)| (a.y, a.x).partial_cmp(&(b.y, b.x)).expect("drawn"));
        all.into_iter().map(|(_, name)| name).collect()
    }

    #[test]
    fn instruments_instrument_picker_two_columns_square_tiles() {
        let text = include_str!("../../../tests/oracle/faces.json");
        let oracle = confu_json::parse(text).expect("the oracle reads");
        let tiles = (oracle.get("tiles").and_then(Value::as_array)).expect("tiles");
        let mut h = Harness::new();
        let mut panel = Instrument::default();
        panel.pick();
        h.frame_in(&mut panel, TALL, Vec::new());
        let names: Vec<_> = TILES.iter().map(Tile::name).collect();
        let want: Vec<_> = (tiles.iter())
            .map(|t| t.get("name").and_then(Value::as_str).expect("a name"))
            .collect();
        assert_eq!(names, want, "the first version's tiles, in its order");
        let first = sides(tiles[0].get("box").expect("a box"));
        let node = find(&h, names[0], Role::Button).expect("the first tile");
        let origin = node.bounds().expect("bounds").origin();
        for (tile, want) in TILES.iter().zip(tiles) {
            let name = tile.name();
            let node = find(&h, name, Role::Button).unwrap_or_else(|| panic!("no tile {name}"));
            let from = |b: [f64; 4]| [b[0] - first[0], b[1] - first[1], b[2], b[3]];
            let place = from(sides(want.get("box").expect("a box")));
            let got = drawn(node, origin);
            for (g, w) in got.iter().zip(place) {
                assert!(
                    (g - w).abs() <= SLACK,
                    "{name}: drawn {got:?}, was {place:?}"
                );
            }
            let at = pos2(place[0] as f32, place[1] as f32);
            let art = tile.art(at, 1.0);
            let art = [art.left(), art.top(), art.width(), art.height()].map(f64::from);
            let was = from(sides(want.get("art").expect("art")));
            for (g, w) in art.iter().zip(was) {
                assert!((g - w).abs() <= SLACK, "{name}: art {art:?}, was {was:?}");
            }
            let proposed = tile.pick == Pick::Proposed;
            assert_eq!(node.is_disabled(), proposed, "{name}: pressable");
        }
        // Kick – Clap shows the drum voices; Back the tiles again.
        let events = click(&h, Text::KickClap.name());
        h.frame_in(&mut panel, TALL, events);
        h.frame_in(&mut panel, TALL, Vec::new());
        let keys = ["Kick", "Snare", "Hat", "Open", "Clap", "Back", "Close"];
        assert_eq!(buttons(&h), keys, "the drum voices");
        let events = click(&h, Text::Back.name());
        h.frame_in(&mut panel, TALL, events);
        h.frame_in(&mut panel, TALL, Vec::new());
        assert!(
            find(&h, "AcidLove", Role::Button).is_some(),
            "the tiles again"
        );
        let events = click(&h, Text::Close.name());
        h.frame_in(&mut panel, TALL, events);
        h.frame_in(&mut panel, TALL, Vec::new());
        assert!(find(&h, "AcidLove", Role::Button).is_none(), "shut");
    }

    #[test]
    fn instruments_adds_acid_bass_track_own_controls() {
        let mut h = Harness::new();
        let mut panel = Instrument::default();
        panel.pick();
        h.frame_in(&mut panel, TALL, Vec::new());
        let before = h.session.project().tracks().len();
        let events = click(&h, "AcidLove");
        for action in h.frame_in(&mut panel, TALL, events) {
            match action {
                Action::Edit(command) => {
                    (h.session.apply(Actor::User, None, command, 0.0)).expect("the track goes in");
                }
                Action::Select(change) => {
                    h.session.select(change);
                }
                other => panic!("asked {other:?}"),
            }
        }
        let project = h.session.project().clone();
        assert_eq!(project.tracks().len(), before + 1, "a track more");
        let track = project.tracks().last().expect("the new track");
        assert_eq!(track.name, "Acid");
        assert_eq!(h.session.selection().track(), Some(track.seq), "in focus");
        // Its face shows: the voice's own controls, not the synth's.
        h.frame_in(&mut panel, TALL, Vec::new());
        assert!(find(&h, "AcidLove", Role::Group).is_some(), "its face");
        for knob in ["Accent", "Env Mod"] {
            assert!(find(&h, knob, Role::Slider).is_some(), "{knob}");
        }
        assert!(find(&h, "Detune", Role::Slider).is_none(), "no synth knob");
        // It keeps through a reload, voicing and all.
        let read = Project::from_json(&project.to_json()).expect("the song reads back");
        let track = read.tracks().last().expect("the track");
        let voice = read.topology().voice(track.target).expect("its voice");
        assert_eq!(
            (track.name.as_str(), voice.instrument.module),
            ("Acid", "confu.acid")
        );
        let voicing = read.param(voice.instrument.id, "voicing");
        assert_eq!(voicing, Some(1.0), "the acid's own voicing");
    }
}
