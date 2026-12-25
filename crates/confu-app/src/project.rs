//! PROJECT in the middle: the pattern bank, four banks of sixteen tiles,
//! and under it the song strip. A tile tapped cues its pattern, which
//! starts at the playing loop's end; held, or through the Edit key, it
//! shows its pattern's keys: copy, rename, move and delete. Copy what
//! plays puts a copy of the cued pattern in the first empty tile and cues
//! it. The song strip picks the song, chains patterns into its rows and
//! turns song mode on and off; a row's tracks can play patterns of their
//! own. The bar at the foot holds what is the whole
//! project's: its files, undo and redo, the look and the settings.

use confu_sdk::Signature;
use confu_session::Select;
use confu_song::{
    Command, Cue, MAX_BARS, MAX_PATTERNS, MAX_SONGS, PATTERN_NAME, Pages, Pattern, PatternId,
    Project, Row, SONG_NAME, SONG_ROWS, SongId,
};
use confu_widgets::paint;
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::epaint::{CornerRadius, StrokeKind};
use egui::{Align2, FontId, Id, Key, Rect, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2};

use crate::action::{Action, Ask, Export};
use crate::action::{Page, Sheet};
use crate::asks::{Asks, tip};
use crate::bar::{self, Lamp, Look};
use crate::chassis::SPACE;
use crate::mode::{Cx, Mode};
use crate::sliders::node;

mod song;

/// Banks, and tiles a bank: the step pads' sixteen.
pub const BANKS: usize = 4;
pub const BANK: usize = 16;
const _: () = assert!(BANKS * BANK == MAX_PATTERNS);
/// Song rows a line of the strip, and a row's tracks.
const ROWS_A_LINE: usize = 16;
const TRACKS_A_LINE: usize = 8;

/// The height of a bar of keys, a bank's letter column, a bank tile's and a
/// row tile's heights, the gap between tiles and a key's width.
const BAR: f32 = 44.0;
const LETTER: f32 = 20.0;
const TILE: f32 = 50.0;
const ROW: f32 = 44.0;
const GAP: f32 = SPACE;
const WORD: f32 = 96.0;
const ARROW: f32 = 40.0;
/// What a delete key reads while it asks to confirm.
const SURE: &str = "Delete?";
/// The corners of the middle's well, of a bar of keys and of a glass.
const WELL: CornerRadius = CornerRadius::same(8);
const KEYS: CornerRadius = CornerRadius::same(6);
const GLASS: CornerRadius = CornerRadius::same(4);
/// How dark an empty tile is.
const EMPTY: f32 = 0.08;

/// What a name or a delete is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Named {
    Pattern(PatternId),
    Song(SongId),
}

/// The project view's own state: never saved.
#[derive(Default)]
pub struct State {
    /// The pattern whose keys the bar shows.
    menu: Option<PatternId>,
    /// A name being typed, and what it names.
    naming: Option<(Named, String)>,
    /// A delete waiting for its second press.
    asking: Option<Named>,
    /// The song row being edited.
    row: Option<usize>,
    /// The time signatures are open, for the song or that row.
    signing: bool,
    /// The tracks are open, for that row.
    tracks: bool,
}

/// A tile's place in the bank: its bank's letter and its number there.
pub fn place(index: usize) -> String {
    let bank = char::from(b'A' + (index / BANK) as u8);
    format!("{bank}{:02}", index % BANK + 1)
}

/// What a tile reads: its place, and its pattern's name when that is
/// another.
fn tile_name(index: usize, pattern: &Pattern) -> String {
    let at = place(index);
    if pattern.name == at {
        at
    } else {
        format!("{at} {}", pattern.name)
    }
}

impl Mode for State {
    fn show(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        let c = &cx.tokens.colours;
        self.fit(cx.session.project());
        paint::rounded_box(ui.painter(), rect, WELL, c.recess, &cx.tokens.shadows.well);
        let rect = rect.shrink(GAP);
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), BAR));
        let foot = rect.with_min_y(rect.bottom() - BAR);
        let bank = Rect::from_min_size(
            pos2(rect.left(), bar.bottom() + GAP),
            vec2(rect.width(), BANKS as f32 * (TILE + GAP)),
        );
        let song = Rect::from_min_max(bank.left_bottom(), pos2(rect.right(), foot.top() - GAP));
        for keys in [bar, song.with_max_y(song.top() + BAR), foot] {
            ui.painter().rect_filled(keys, KEYS, colour(c.key_bar));
        }
        self.bar(cx, ui, bar, asks);
        self.bank(cx, ui, bank, asks);
        self.song(cx, ui, song, asks);
        files(cx, ui, foot, asks);
    }
}

impl State {
    /// Forgets what the project no longer has.
    fn fit(&mut self, project: &Project) {
        let has = |named: Named| match named {
            Named::Pattern(id) => project.pattern(id).is_some(),
            Named::Song(id) => project.song(id).is_some(),
        };
        if self.menu.is_some_and(|id| project.pattern(id).is_none()) {
            self.menu = None;
        }
        if self.naming.as_ref().is_some_and(|(n, _)| !has(*n)) {
            self.naming = None;
        }
        if self.asking.is_some_and(|n| !has(n)) {
            self.asking = None;
        }
    }

    /// The bar over the bank: a name being typed, a pattern's keys, or
    /// Copy what plays and the Edit key.
    fn bar(&mut self, cx: &Cx, ui: &mut Ui, bar: Rect, asks: &mut Asks) {
        let project = cx.session.project();
        let tokens = cx.tokens;
        if let Some((Named::Pattern(id), _)) = self.naming {
            let label = Text::PatternNameOf.with(project.pattern(id).map_or("", |p| &p.name));
            self.name(ui, bar, (Named::Pattern(id), &label), tokens, asks);
            return;
        }
        let keys = |n: usize| -> Vec<Rect> {
            (0..n)
                .map(|i| {
                    let wide = (bar.width() - 5.0 * GAP) / 6.0;
                    let x = bar.left() + i as f32 * (wide + GAP);
                    Rect::from_min_size(pos2(x, bar.top()), vec2(wide, bar.height()))
                })
                .collect()
        };
        let bank = project.patterns();
        let room = bank.len() < MAX_PATTERNS;
        let Some((index, pattern)) = self
            .menu
            .and_then(|id| bank.iter().enumerate().find(|(_, p)| p.id == id))
        else {
            let selected = cx.session.selection().pattern();
            let at = bank.iter().position(|p| p.id == selected).unwrap_or(0);
            let k = keys(2);
            let r = key(
                ui,
                k[0],
                ("copy playing", Text::CopyPlaying.name()),
                (room, false),
                tokens,
            );
            if room && r.clicked() {
                let cued = cx.session.cue().pattern;
                copy(project, cued, cx.session.cue(), asks);
            }
            let words = Text::EditPattern.with(place(at));
            let r = key(ui, k[1], ("edit pattern", &words), (true, false), tokens);
            if r.clicked() {
                self.menu = Some(bank[at].id);
            }
            return;
        };
        let id = pattern.id;
        let tile = tile_name(index, pattern);
        let k = keys(6);
        let asking = self.asking == Some(Named::Pattern(id));
        let rows = [
            (k[0], "copy pattern", Text::CopyPattern, room),
            (k[1], "rename pattern", Text::RenamePattern, true),
            (k[2], "pattern earlier", Text::MoveEarlier, index > 0),
            (
                k[3],
                "pattern later",
                Text::MoveLater,
                index + 1 < bank.len(),
            ),
            (k[4], "delete pattern", Text::DeletePattern, bank.len() > 1),
            (k[5], "pattern done", Text::Done, true),
        ];
        for (rect, salt, text, enabled) in rows {
            let delete = text == Text::DeletePattern;
            let words = if delete && asking {
                Text::ConfirmDelete.name()
            } else {
                text.name()
            };
            let sure = delete && asking;
            let face = if sure { SURE } else { words };
            let r = key(ui, rect, (salt, face), (enabled, sure), tokens);
            let label = if text == Text::Done {
                Text::Done.name().to_owned()
            } else {
                format!("{words}: {tile}")
            };
            r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &label));
            if !(enabled && r.clicked()) {
                continue;
            }
            if !delete {
                self.asking = None;
            }
            match text {
                Text::CopyPattern => copy(project, id, cx.session.cue(), asks),
                Text::RenamePattern => {
                    self.naming = Some((Named::Pattern(id), pattern.name.clone()));
                    ui.memory_mut(|m| m.request_focus(Id::unique("project name")));
                }
                Text::MoveEarlier | Text::MoveLater => {
                    let at = if text == Text::MoveEarlier {
                        index - 1
                    } else {
                        index + 1
                    };
                    asks.actions
                        .push(Action::Edit(Command::MovePattern { pattern: id, at }));
                }
                Text::DeletePattern if asking => {
                    self.asking = None;
                    asks.actions.push(Action::Edit(Command::RemovePattern(id)));
                }
                Text::DeletePattern => self.asking = Some(Named::Pattern(id)),
                _ => self.menu = None,
            }
        }
    }

    /// The bank: a letter and sixteen tiles a bank. A pattern's tile cues
    /// it on a tap and shows its keys when held; the first empty tile
    /// makes a new pattern.
    fn bank(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        let project = cx.session.project();
        let tokens = cx.tokens;
        let c = &tokens.colours;
        let group = node(
            ui,
            rect,
            "pattern bank",
            (Role::Group, Text::PatternBank.name()),
        );
        let width = (rect.width() - LETTER - BANK as f32 * GAP) / BANK as f32;
        let bank = project.patterns();
        let selected = cx.session.selection().pattern();
        let font = FontId::proportional(tokens.styles.ui_13.size);
        for b in 0..BANKS {
            let top = rect.top() + b as f32 * (TILE + GAP);
            let letter = Rect::from_min_size(pos2(rect.left(), top), vec2(LETTER, TILE));
            let ch = char::from(b'A' + b as u8).to_string();
            group.painter().text(
                letter.center(),
                Align2::CENTER_CENTER,
                ch,
                font.clone(),
                colour(c.ink_muted),
            );
            for t in 0..BANK {
                let index = b * BANK + t;
                let x = letter.right() + GAP + t as f32 * (width + GAP);
                let tile = Rect::from_min_size(pos2(x, top), vec2(width, TILE));
                self.tile(cx, &group, (tile, index, bank.get(index), selected), asks);
            }
        }
    }

    /// One tile of the bank.
    fn tile(
        &mut self,
        cx: &Cx,
        ui: &Ui,
        (rect, index, pattern, selected): (Rect, usize, Option<&Pattern>, PatternId),
        asks: &mut Asks,
    ) {
        let project = cx.session.project();
        let tokens = cx.tokens;
        let (c, s) = (&tokens.colours, &tokens.sizes);
        let painter = ui.painter();
        let first_empty = index == project.patterns().len();
        let Some(pattern) = pattern else {
            let edge = Stroke::new(1.0, colour(c.edge));
            painter.rect(
                rect,
                s.radius_sm,
                colour(c.key_bar).gamma_multiply(EMPTY),
                edge,
                StrokeKind::Inside,
            );
            if !first_empty {
                return;
            }
            let r = ui.interact(rect, Id::unique(("pattern tile", index)), Sense::click());
            let label = Text::NewPatternIn.with(place(index));
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "+",
                FontId::proportional(tokens.styles.ui_13.size),
                colour(c.ink_muted),
            );
            ring(ui, &r, rect, tokens);
            if r.clicked() {
                let id = project.fresh_pattern_id();
                if let Some(id) = id {
                    let add = Command::AddPattern {
                        pattern: id,
                        name: place(index),
                        copy: None,
                        at: index,
                    };
                    let song = project.song(cx.session.selection().song());
                    let signature = song.map(|song| song.signature).unwrap_or_default();
                    asks.actions
                        .push(Action::Edit(one_bar(project, add, id, signature)));
                    cue(id, cx.session.cue(), asks);
                }
            }
            return;
        };
        let r = ui.interact(rect, Id::unique(("pattern tile", index)), Sense::click());
        let lit = pattern.id == selected;
        let label = Text::PatternTile.with(tile_name(index, pattern));
        r.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::Button, true, &label);
            info.selected = Some(lit);
            info
        });
        let fill = if lit { c.screen } else { c.raised };
        let ink = if lit { c.screen_ink } else { c.ink };
        let edge = Stroke::new(1.0, colour(if lit { c.focus_led } else { c.edge }));
        painter.rect(rect, s.radius_sm, colour(fill), edge, StrokeKind::Inside);
        let small = FontId::proportional(tokens.styles.ui_13.size * 0.8);
        let inner = rect.shrink(s.space_2);
        painter.text(
            inner.left_top(),
            Align2::LEFT_TOP,
            place(index),
            small,
            colour(c.ink_muted),
        );
        let clip = ui.painter_at(inner);
        clip.text(
            inner.left_bottom(),
            Align2::LEFT_BOTTOM,
            &pattern.name,
            FontId::monospace(tokens.styles.ui_13.size),
            colour(ink),
        );
        if self.menu == Some(pattern.id) {
            let ring = Stroke::new(s.stroke_bold, colour(c.accent_led));
            painter.rect_stroke(rect.shrink(2.0), s.radius_sm, ring, StrokeKind::Inside);
        }
        ring(ui, &r, rect, tokens);
        if r.long_touched() || r.secondary_clicked() {
            self.menu = Some(pattern.id);
            self.asking = None;
        } else if r.clicked() {
            self.menu = None;
            self.asking = None;
            asks.actions
                .push(Action::Select(Select::Pattern(pattern.id)));
            cue(pattern.id, cx.session.cue(), asks);
        }
    }

    /// The name field in `row` and its Save and Cancel: Enter or Save
    /// renames, Escape or Cancel leaves the name.
    fn name(
        &mut self,
        ui: &mut Ui,
        row: Rect,
        (named, label): (Named, &str),
        tokens: &Tokens,
        asks: &mut Asks,
    ) {
        let Some((_, draft)) = self.naming.as_mut() else {
            return;
        };
        let c = &tokens.colours;
        let left = |x: f32, w: f32| Rect::from_min_size(pos2(x, row.top()), vec2(w, row.height()));
        let cancel = left(row.right() - WORD, WORD);
        let save = left(cancel.left() - GAP - WORD, WORD);
        let field = Rect::from_min_max(row.min, pos2(save.left() - GAP, row.bottom()));
        let limit = match named {
            Named::Pattern(_) => PATTERN_NAME,
            Named::Song(_) => SONG_NAME,
        };
        let edit = TextEdit::singleline(draft)
            .id(Id::unique("project name"))
            .char_limit(limit)
            .font(FontId::proportional(tokens.styles.ui_13.size))
            .text_color(colour(c.ink))
            .align(Align2::LEFT_CENTER);
        let r = crate::actions::field(ui, field, edit, tokens);
        ui.ctx()
            .accesskit_node_builder(r.id, |node| node.set_label(label));
        let entered = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let escaped = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape));
        let saved = key(
            ui,
            save,
            ("keep name", Text::KeepPreset.name()),
            (true, false),
            tokens,
        )
        .clicked();
        let cancelled = key(
            ui,
            cancel,
            ("cancel name", Text::Cancel.name()),
            (true, false),
            tokens,
        )
        .clicked();
        if cancelled || escaped {
            self.naming = None;
        } else if entered || saved {
            let name = draft.trim().to_owned();
            if !name.is_empty() {
                asks.actions.push(Action::Edit(match named {
                    Named::Pattern(pattern) => Command::RenamePattern { pattern, name },
                    Named::Song(song) => Command::RenameSong { song, name },
                }));
            }
            self.naming = None;
        }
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

/// A dark key with words on it, `id` and `words`: red while it asks to
/// confirm. Its response.
fn key(
    ui: &Ui,
    rect: Rect,
    (id, words): (&str, &str),
    (enabled, asking): (bool, bool),
    tokens: &Tokens,
) -> egui::Response {
    lamp_key(ui, rect, (id, words), (enabled, asking), None, tokens)
}

/// [`key`] with a lamp, lit while what it switches is on.
fn lamp_key(
    ui: &Ui,
    rect: Rect,
    (id, words): (&str, &str),
    (enabled, asking): (bool, bool),
    on: Option<bool>,
    tokens: &Tokens,
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let r = ui.interact(rect, Id::unique(id), sense);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, words));
    let c = &tokens.colours;
    let look = Look {
        tokens,
        led: if asking { c.led_red } else { c.led },
    };
    let lamp = on
        .or(asking.then_some(true))
        .map(|lit| Lamp { lit, latched: lit });
    bar::cap(ui, &r, (rect, &words.to_uppercase()), enabled, lamp, &look);
    r
}

/// Where the keys for the song and its stems as sound stand in the foot.
const SOUND: usize = 4;
const STEMS: usize = 5;
/// How wide its keys are to each other: as their longest words need.
const SHARES: [f32; 11] = [1.2, 1.0, 1.0, 1.0, 1.2, 1.2, 0.75, 0.75, 0.75, 0.75, 1.05];

/// The bar at the foot: the project's files,
/// undo and redo, then the look, the keys and the settings.
fn files(cx: &Cx, ui: &Ui, foot: Rect, asks: &mut Asks) {
    let session = cx.session;
    let sheet = |page| Some(Action::Sheet(Some(Sheet::Settings(page))));
    // The key of the export under way counts, stops and saves it.
    let export = |stems, start, ask, save| match cx.export {
        Export::Idle => (start, Some(ask)),
        Export::Running(_) if stems != cx.stems => (start, None),
        Export::Ready if stems != cx.stems => (start, Some(ask)),
        Export::Running(_) => (Text::StopExport, Some(Ask::StopSound)),
        Export::Ready => (save, Some(Ask::SaveSound)),
    };
    let (song, stems) = (
        export(false, Text::ExportSound, Ask::ExportSound, Text::SaveExport),
        export(true, Text::ExportStems, Ask::ExportStems, Text::SaveStems),
    );
    let keys = [
        (Text::StartAfresh, Some(Action::Afresh)),
        (Text::OpenTrailer, Some(Action::Page(Ask::Trailer))),
        (Text::ImportSong, Some(Action::Page(Ask::OpenSong))),
        (Text::ExportSong, Some(Action::Page(Ask::SaveSong(None)))),
        (song.0, song.1.map(Action::Page)),
        (stems.0, stems.1.map(Action::Page)),
        (
            Text::UndoEdit,
            session.history().can_undo().then_some(Action::Undo),
        ),
        (
            Text::RedoEdit,
            session.history().can_redo().then_some(Action::Redo),
        ),
        (Text::SwitchLook, Some(Action::Look)),
        (Text::KeyCommands, sheet(Page::KEYBOARD)),
        (Text::AllSettings, sheet(Page::General)),
    ];
    let unit = (foot.width() - (keys.len() - 1) as f32 * GAP) / SHARES.iter().sum::<f32>();
    let mut left = foot.left();
    for (i, (text, action)) in keys.into_iter().enumerate() {
        let wide = SHARES[i] * unit;
        let rect = Rect::from_x_y_ranges(left..=left + wide, foot.y_range());
        left += wide + GAP;
        // The dot display has an Undo and a Redo of its own for assistive
        // tools, so these are named apart.
        let done;
        let face = match (text, cx.export) {
            (Text::UndoEdit, _) => Text::Undo.name(),
            (Text::RedoEdit, _) => Text::Redo.name(),
            (Text::StopExport, Export::Running(percent)) => {
                done = Text::Percent.with(percent);
                &done
            }
            _ => text.name(),
        };
        // One key throughout, so the keyboard stays on it.
        let id = match i {
            SOUND => Text::ExportSound,
            STEMS => Text::ExportStems,
            _ => text,
        };
        let on = action.is_some();
        let r = key(ui, rect, (id.name(), face), (on, false), cx.tokens);
        r.widget_info(|| WidgetInfo::labeled(Role::Button, on, text.name()));
        if text == Text::StopExport {
            ui.ctx()
                .accesskit_node_builder(r.id, |node| node.set_value(face));
        }
        let r = tip(r, text);
        asks.actions.extend(action.filter(|_| r.clicked()));
    }
}

/// Copies `from` into the first empty tile and cues the copy.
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

/// The focus ring round a focused tile.
fn ring(ui: &Ui, r: &egui::Response, rect: Rect, tokens: &Tokens) {
    if r.has_focus() {
        let s = &tokens.sizes;
        let ring = Stroke::new(s.stroke_bold, colour(tokens.colours.focus_led));
        ui.painter()
            .rect_stroke(rect.expand(2.0), s.radius_sm, ring, StrokeKind::Outside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode::tests::Harness;
    use confu_session::{Actor, Session};
    use confu_song::SwingGrid;
    use egui::Event;

    /// The middle of the device.
    const MIDDLE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(880.0, 600.0));

    /// Applies what the view asked, as the app does.
    fn run(session: &mut Session, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Edit(edit) => {
                    (session.apply(Actor::User, None, edit, 0.0)).expect("the edit applies");
                }
                Action::Select(change) => {
                    if let Select::Pattern(pattern) = change {
                        let cue = session.cue();
                        session.cue_to(Cue { pattern, ..cue });
                    }
                    session.select(change);
                }
                Action::Cue(cue) => {
                    session.cue_to(cue);
                }
                other => panic!("asked {other:?}"),
            }
        }
    }

    /// Clicks the control named `label` and applies what it asks.
    fn press(h: &mut Harness, view: &mut State, label: &str) {
        h.frame_in(view, MIDDLE, Vec::new());
        let click = h.click(label);
        let actions = h.frame_in(view, MIDDLE, click);
        run(&mut h.session, actions);
        h.frame_in(view, MIDDLE, Vec::new());
    }

    fn names(session: &Session) -> Vec<String> {
        let bank = session.project().patterns();
        bank.iter().map(|p| p.name.clone()).collect()
    }

    fn rows(session: &Session) -> Vec<Row> {
        let song = session.selection().song();
        (session.project().song(song)).map_or_else(Vec::new, |s| s.rows.clone())
    }

    #[test]
    fn project_foot_undoes_and_opens_the_settings() {
        let mut h = Harness::new();
        let mut view = State::default();
        h.frame_in(&mut view, MIDDLE, Vec::new());
        let none = h.click(Text::UndoEdit.name());
        assert_eq!(h.frame_in(&mut view, MIDDLE, none), [], "nothing to undo");
        press(&mut h, &mut view, Text::CopyPlaying.name());
        let settings = Action::Sheet(Some(Sheet::Settings(Page::General)));
        for (text, asked) in [
            (Text::UndoEdit, vec![Action::Undo]),
            (Text::SwitchLook, vec![Action::Look]),
            (Text::AllSettings, vec![settings]),
            (Text::ExportSong, vec![Action::Page(Ask::SaveSong(None))]),
        ] {
            let click = h.click(text.name());
            assert_eq!(h.frame_in(&mut view, MIDDLE, click), asked, "{text:?}");
            h.frame_in(&mut view, MIDDLE, Vec::new());
        }
    }

    /// The words on the foot's keys leave room at both sides, the longest
    /// too.
    #[test]
    fn project_foot_words_leave_room_beside_them() {
        let mut h = Harness::new();
        h.frame_in(&mut State::default(), MIDDLE, Vec::new());
        for text in [
            Text::StartAfresh,
            Text::ImportSong,
            Text::ExportSound,
            Text::ExportStems,
        ] {
            let node = h.find(text.name(), Role::Button).expect("a key");
            let key = node.bounds().expect("a place").width() as f32;
            let says = text.name().to_uppercase();
            let at = h.words.iter().position(|w| *w == says).expect("its words");
            let room = (key - h.widths[at]) / 2.0;
            assert!(room >= bar::BESIDE_LABEL, "{says}: {room} in {key}");
        }
    }

    #[test]
    fn project_export_wav_shows_how_far_it_is_and_then_saves() {
        let mut h = Harness::new();
        let mut view = State::default();
        for (export, text, ask) in [
            (Export::Idle, Text::ExportSound, Ask::ExportSound),
            (Export::Running(42), Text::StopExport, Ask::StopSound),
            (Export::Ready, Text::SaveExport, Ask::SaveSound),
        ] {
            h.export = export;
            h.frame_in(&mut view, MIDDLE, Vec::new());
            let click = h.click(text.name());
            let asked = h.frame_in(&mut view, MIDDLE, click);
            assert_eq!(asked, [Action::Page(ask)], "{export:?}");
            h.frame_in(&mut view, MIDDLE, Vec::new());
        }
    }

    #[test]
    fn project_saves_what_plays_names_moves_chains_and_deletes() {
        let mut h = Harness::new();
        let mut view = State::default();
        let first = h.session.project().patterns().len();
        assert_eq!(first, 1, "the factory song has one pattern");
        let start = h.session.cue().pattern;
        // Copy what plays lands in the first empty tile and cues the copy.
        press(&mut h, &mut view, Text::CopyPlaying.name());
        let bank = h.session.project().patterns();
        assert_eq!(bank.len(), 2);
        let copy = bank[1].id;
        assert_eq!(bank[1].name, "A02");
        assert_eq!(h.session.cue().pattern, copy);
        assert_eq!(h.session.selection().pattern(), copy);
        // Its keys rename it and move it first.
        press(&mut h, &mut view, &Text::EditPattern.with("A02"));
        press(&mut h, &mut view, "Rename: A02");
        assert!(h.find("Name of pattern A02", Role::TextInput).is_some());
        let mut typed = vec![Event::Text("Drop".into())];
        typed.extend([true, false].map(|pressed| Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }));
        let clear = vec![Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }];
        h.frame_in(&mut view, MIDDLE, clear);
        let actions = h.frame_in(&mut view, MIDDLE, typed);
        run(&mut h.session, actions);
        h.frame_in(&mut view, MIDDLE, Vec::new());
        assert_eq!(names(&h.session)[1], "Drop");
        press(&mut h, &mut view, "Earlier: A02 Drop");
        assert_eq!(names(&h.session)[0], "Drop");
        // A tap cues a tile's pattern.
        let other = tile_name(1, &h.session.project().patterns()[1]);
        press(&mut h, &mut view, &Text::PatternTile.with(other));
        assert_eq!(h.session.cue().pattern, start);
        press(&mut h, &mut view, &Text::PatternTile.with("A01 Drop"));
        assert_eq!(h.session.cue().pattern, copy);
        // The song swings on eighths, and back on steps.
        let grid = |h: &Harness| h.session.project().songs()[0].grid;
        press(&mut h, &mut view, Text::SwingOnEighths.name());
        assert_eq!(grid(&h), SwingGrid::Eighth);
        press(&mut h, &mut view, Text::SwingOnEighths.name());
        assert_eq!(grid(&h), SwingGrid::Sixteenth);
        // The song chains it twice, the first row for two bars.
        let before = rows(&h.session).len();
        press(&mut h, &mut view, &Text::AddRow.with("A01"));
        press(&mut h, &mut view, &Text::AddRow.with("A01"));
        assert_eq!(rows(&h.session).len(), before + 2);
        let row = format!("{} A01, 1 bar", before + 1);
        press(&mut h, &mut view, &Text::SongRow.with(&row));
        press(&mut h, &mut view, Text::MoreBars.name());
        assert_eq!(rows(&h.session)[before].bars, 2);
        // The Song key plays the song's rows; a tile goes back to looping.
        press(&mut h, &mut view, Text::SongModeOf.name());
        assert!(h.session.cue().song_mode);
        press(&mut h, &mut view, Text::SongModeOf.name());
        assert!(!h.session.cue().song_mode);
        // Delete asks twice, then takes the pattern and its rows; undo
        // brings both back.
        press(&mut h, &mut view, &Text::EditPattern.with("A01"));
        press(&mut h, &mut view, "Delete: A01 Drop");
        assert_eq!(names(&h.session).len(), 2, "the first press only asks");
        press(&mut h, &mut view, "Confirm delete: A01 Drop");
        assert_eq!(names(&h.session).len(), 1);
        assert_eq!(rows(&h.session).len(), before);
        assert!((h.session.undo(Actor::User)).expect("an undo"));
        assert_eq!(names(&h.session)[0], "Drop");
        assert_eq!(rows(&h.session).len(), before + 2);
    }

    #[test]
    fn project_bank_places_read_a01_to_d16() {
        assert_eq!(place(0), "A01");
        assert_eq!(place(15), "A16");
        assert_eq!(place(16), "B01");
        assert_eq!(place(MAX_PATTERNS - 1), "D16");
    }
}
