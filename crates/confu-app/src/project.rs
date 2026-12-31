//! PROJECT in the middle, on the sequencer's grid. The ribbon says what the
//! sixteen pads hold: the patterns, a bank at a time; the sections of the
//! song; or what is done with the whole of it, its file, its sound and the
//! settings. The black keys beside them act on the picked pad. A tap on a
//! pattern picks and cues it: it starts at the playing loop's end. A
//! section's time signature and the patterns its tracks play instead of its
//! own open over its pads. The screen shows the whole song ([`screen`]).

use confu_engine::status::{self, Status};
use confu_sdk::Signature;
use confu_session::{Select, Session};
use confu_song::{
    Command, Cue, MAX_BARS, MAX_PATTERNS, MAX_SONGS, PATTERN_NAME, Pages, Pattern, PatternId,
    Project, Row, SONG_NAME, SONG_ROWS, Song, SongId, slot_of,
};
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use core::time::Duration;
use egui::accesskit::Role;
use egui::epaint::CornerRadius;
use egui::{Align2, FontId, Id, Key, Rect, Sense, TextEdit, Ui, WidgetInfo};

use crate::action::{Action, Area, Ask, Export, Page, Sheet};
use crate::asks::Asks;
use crate::bar::Look;
use crate::black::{self, Face};
use crate::hues;
use crate::mode::{Cx, Mode};
use crate::pads::{Grid, PAGE};
use crate::seq::Faces;
use crate::sliders::node;

mod column;
mod file;
mod pads;
mod patterns;
mod ribbon;
mod screen;
mod song;

pub use screen::plays;

/// Banks, and patterns a bank: the pads' sixteen.
pub const BANKS: usize = 4;
pub const BANK: usize = PAGE;
const _: () = assert!(BANKS * BANK == MAX_PATTERNS);
/// The corners of the middle's well.
const WELL: CornerRadius = CornerRadius::same(8);
/// How long a key that deletes asks to be pressed again.
const ASKS_S: f64 = 2.6;

/// What the pads hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Shows {
    #[default]
    Patterns,
    Song,
    File,
}

/// What lies open over them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Open {
    /// The time signatures: the picked section's, or from FILE the song's.
    Time,
    /// The tracks of the picked section.
    Tracks,
}

/// What a name or a delete is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Named {
    Pattern(PatternId),
    Song(SongId),
    /// A section of the song, by its place.
    Section(usize),
}

/// The project view's own state: never saved.
#[derive(Default)]
pub struct State {
    shows: Shows,
    open: Option<Open>,
    /// The sixteen of what is open that the pads show.
    leaf: usize,
    /// The bank on the pads, and the pattern it was turned to with its place.
    bank: usize,
    turned: Option<(PatternId, usize)>,
    /// The picked section, of which song, and the sixteen on the pads.
    row: usize,
    of: Option<SongId>,
    turn: usize,
    /// A name being typed, and what it names.
    naming: Option<(Named, String)>,
    /// A delete waiting for its second press, and since when.
    asking: Option<(Named, f64)>,
    faces: Faces,
}

/// A pattern's place in the bank: its bank's letter and its number there.
pub fn place(index: usize) -> String {
    let bank = char::from(b'A' + (index / BANK) as u8);
    format!("{bank}{:02}", index % BANK + 1)
}

/// Where the pattern `id` is in the bank.
fn index(project: &Project, id: PatternId) -> Option<usize> {
    project.patterns().iter().position(|p| p.id == id)
}

/// [`place`] of the pattern `id`.
fn place_of(project: &Project, id: PatternId) -> String {
    index(project, id).map_or_else(String::new, place)
}

/// How a pattern is read out: its place, and its name when that is another.
fn tile_name(index: usize, pattern: &Pattern) -> String {
    let at = place(index);
    if pattern.name == at {
        at
    } else {
        format!("{at} {}", pattern.name)
    }
}

/// What the song does now.
struct Now {
    /// The pattern that plays, or would.
    pattern: PatternId,
    /// The row that plays, and the sixteenths since it began.
    section: Option<(usize, f64)>,
    /// The pattern that starts at the loop's end.
    next: Option<PatternId>,
}

impl Now {
    fn of(session: &Session, engine: Option<&Status>) -> Self {
        let (project, cue) = (session.project(), session.cue());
        let still = Self {
            pattern: cue.pattern,
            section: None,
            next: None,
        };
        let Some(engine) = engine.filter(|s| s.flags & status::PLAYING != 0) else {
            return still;
        };
        let seq = session.selection().track();
        let slot = seq.and_then(|seq| slot_of(project, seq));
        let head = (slot.and_then(|slot| engine.playheads.of(u16::try_from(slot).ok()?)))
            .map(|head| PatternId(u32::from(head.pattern)));
        let rows = project.song(cue.song).map_or(&[][..], |s| &s.rows);
        // Song mode begins at the loop's end: until then the head is
        // elsewhere.
        let begun = |row: usize| {
            let plays = seq.map(|seq| rows[row].plays(seq));
            head.is_none() || head == plays
        };
        let section = cue.section(project, engine.ticks);
        if let Some(section) = section.filter(|s| begun(s.0)) {
            return Self {
                pattern: rows[section.0].pattern,
                section: Some(section),
                next: None,
            };
        }
        let pattern = head.unwrap_or(cue.pattern);
        let sections = cue.song_mode && !rows.is_empty();
        Self {
            pattern,
            section: None,
            next: (pattern != cue.pattern && !sections).then_some(cue.pattern),
        }
    }
}

impl Mode for State {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        let c = &cx.tokens.colours;
        let time = ui.input(|i| i.time);
        self.fit(cx.session, time);
        let was = self.asking;
        paint::rounded_box(ui.painter(), rect, WELL, c.recess, &cx.tokens.shadows.well);
        let grid = Grid::of(rect);
        self.faces.fit(grid.pads[0].size());
        black::ribbon(ui.painter(), grid.bar, cx.tokens);
        black::column(ui.painter(), grid.tray, cx.tokens);
        if self.naming.is_some() {
            self.name(cx, ui, grid.bar, asks);
        } else {
            self.ribbon(cx, ui, grid.bar, asks);
        }
        match (self.open, self.shows) {
            (Some(Open::Time), _) => self.times(cx, ui, &grid, asks),
            (Some(Open::Tracks), _) => self.tracks(cx, ui, &grid, asks),
            (None, Shows::Patterns) => self.patterns(cx, ui, &grid, asks),
            (None, Shows::Song) => self.sections(cx, ui, &grid, asks),
            (None, Shows::File) => self.files(cx, ui, &grid, asks),
        }
        match self.shows {
            Shows::Patterns => self.pattern_keys(cx, ui, grid.tray, asks),
            Shows::Song => self.section_keys(cx, ui, grid.tray, asks),
            Shows::File => song::play_key(cx, ui, grid.tray, None, asks),
        }
        // Any other press ends the question, and time does.
        if let Some((_, since)) = self.asking {
            let pressed = ui.input(|i| {
                i.pointer.any_click() || i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)
            });
            if self.asking == was && pressed {
                self.asking = None;
            }
            let left = (since + ASKS_S - time).max(0.0);
            (ui.ctx()).request_repaint_after(Duration::from_secs_f64(left));
        }
    }
}

impl State {
    /// Forgets what the project no longer has at `time`, and shows the pads
    /// what was picked elsewhere is on.
    fn fit(&mut self, session: &Session, time: f64) {
        let project = session.project();
        let song = project.song(session.selection().song());
        let rows = song.map_or(0, |s| s.rows.len());
        if self.of != song.map(|s| s.id) {
            self.of = song.map(|s| s.id);
            self.pick(0);
        }
        if self.row >= rows.max(1) {
            self.pick(rows.saturating_sub(1));
        }
        self.turn = self.turn.min(rows.min(SONG_ROWS - 1) / PAGE);
        if rows == 0 && self.shows == Shows::Song {
            self.open = None;
        }
        let picked = session.selection().pattern();
        let turned = index(project, picked).map(|at| (picked, at));
        if turned != self.turned {
            self.turned = turned;
            self.bank = turned.map_or(0, |(_, at)| at / BANK);
        }
        let has = |named: Named| match named {
            Named::Pattern(id) => project.pattern(id).is_some(),
            Named::Song(id) => project.song(id).is_some(),
            Named::Section(row) => row == self.row && row < rows,
        };
        if self.naming.as_ref().is_some_and(|(n, _)| !has(*n)) {
            self.naming = None;
        }
        if (self.asking).is_some_and(|(n, since)| !has(n) || time - since >= ASKS_S) {
            self.asking = None;
        }
    }

    /// Picks the section `row`, and turns the pads to it.
    fn pick(&mut self, row: usize) {
        (self.row, self.turn) = (row, row / PAGE);
    }

    /// Shows `shows` on the pads.
    fn turn_to(&mut self, shows: Shows) {
        (self.shows, self.open) = (shows, None);
    }

    /// Opens `open` over the pads at its `leaf`.
    fn lay(&mut self, open: Open, leaf: usize) {
        (self.open, self.leaf) = (Some(open), leaf);
    }

    /// Whether the key that deletes `named` asks to be pressed again.
    fn asks(&self, named: Named) -> bool {
        self.asking.is_some_and(|(asked, _)| asked == named)
    }

    /// The first press asks, the second is sure: whether it is.
    fn sure(&mut self, ui: &Ui, named: Named) -> bool {
        let sure = self.asks(named);
        self.asking = (!sure).then(|| (named, ui.input(|i| i.time)));
        sure
    }

    /// Starts to type a new name in place of `name`.
    fn rename(&mut self, ui: &Ui, named: Named, name: &str) {
        self.naming = Some((named, name.to_owned()));
        ui.memory_mut(|m| m.request_focus(Id::unique("project name")));
    }

    /// The name field in the ribbon and its Save and Cancel: Enter or Save
    /// renames, Escape or Cancel leaves the name.
    fn name(&mut self, cx: &Cx, ui: &mut Ui, ribbon: Rect, asks: &mut Asks) {
        let Some((named, draft)) = self.naming.as_mut() else {
            return;
        };
        let (named, tokens) = (*named, cx.tokens);
        let (limit, label) = match named {
            Named::Pattern(id) => {
                let name = cx.session.project().pattern(id).map_or("", |p| &p.name);
                (PATTERN_NAME, Text::PatternNameOf.with(name))
            }
            _ => (SONG_NAME, Text::SongName.name().to_owned()),
        };
        let look = Look {
            tokens,
            led: tokens.colours.led,
            ribbon,
        };
        let [save, cancel] = ribbon::ends(ribbon);
        let field = ribbon.with_max_x(save.left()).shrink2(egui::vec2(8.0, 0.0));
        let edit = TextEdit::singleline(draft)
            .id(Id::unique("project name"))
            .char_limit(limit)
            .font(FontId::proportional(tokens.styles.ui_13.size))
            .text_color(colour(tokens.colours.ink))
            .align(Align2::LEFT_CENTER);
        let r = crate::actions::field(ui, field, edit, tokens);
        ui.ctx()
            .accesskit_node_builder(r.id, |node| node.set_label(label));
        let ended = |key| r.lost_focus() && ui.input(|i| i.key_pressed(key));
        let (entered, escaped) = (ended(Key::Enter), ended(Key::Escape));
        let keys = [(save, Text::KeepPreset), (cancel, Text::Cancel)];
        let [saved, cancelled] = keys.map(|(rect, text)| {
            let at = (rect, Id::unique("project name").with(text));
            black::key(ui, at, (text, &text.name().to_uppercase()), true, &look).clicked()
        });
        black::parted(ui.painter(), &[cancel], tokens);
        if !(saved || cancelled || entered || escaped) {
            return;
        }
        let name = draft.trim().to_owned();
        if (entered || saved) && !name.is_empty() {
            match named {
                Named::Pattern(pattern) => {
                    let rename = Command::RenamePattern { pattern, name };
                    asks.actions.push(Action::Edit(rename));
                }
                Named::Song(song) => {
                    let rename = Command::RenameSong { song, name };
                    asks.actions.push(Action::Edit(rename));
                }
                Named::Section(_) => {}
            }
        }
        self.naming = None;
    }
}

/// "1 bar", "4 bars".
fn bars(n: u32) -> String {
    if n == 1 {
        Text::OneBar.name().to_owned()
    } else {
        Text::BarCount.with(n)
    }
}

/// `add`, with the new pattern's tracks one bar of `signature` long; new
/// tracks have a bar of 4/4 already.
fn one_bar(project: &Project, add: Command, pattern: PatternId, signature: Signature) -> Command {
    let length = Pages::of(signature).bar() as u32;
    if signature == Signature::COMMON {
        return add;
    }
    let lengths = project.tracks().iter().map(|track| Command::SetLength {
        track: track.seq,
        pattern,
        length,
    });
    Command::Batch(std::iter::once(add).chain(lengths).collect())
}

/// Adds the pattern `picked` to the end of `song`, for a bar of the
/// signature it has there already.
fn add_row(song: &Song, picked: PatternId, asks: &mut Asks) {
    let mut rows = song.rows.clone();
    rows.push(Row {
        signature: song.own_signature(picked),
        ..Row::new(picked, 1)
    });
    set_rows(song, rows, asks);
}

/// Gives `song` these `rows`.
fn set_rows(song: &Song, rows: Vec<Row>, asks: &mut Asks) {
    asks.actions.push(Action::Edit(Command::SetRows {
        song: song.id,
        rows,
    }));
}

/// Copies `from` into the first empty place and cues the copy.
fn copy(project: &Project, from: PatternId, cued: Cue, asks: &mut Asks) {
    let Some(id) = project.fresh_pattern_id() else {
        return;
    };
    let at = project.patterns().len();
    asks.actions.push(Action::Edit(Command::AddPattern {
        pattern: id,
        name: place(at),
        copy: Some(from),
        at,
    }));
    asks.actions.push(Action::Select(Select::Pattern(id)));
    cue(id, cued, asks);
}

/// Cues `pattern` on its own: song mode ends at the loop's end.
fn cue(pattern: PatternId, cued: Cue, asks: &mut Asks) {
    asks.actions.push(Action::Cue(Cue {
        pattern,
        song_mode: false,
        ..cued
    }));
}

#[cfg(test)]
mod tests;
