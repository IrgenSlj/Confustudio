//! PROJECT in the middle: the pattern bank, four banks of sixteen tiles,
//! and under it the song strip. A tile tapped cues its pattern, which
//! starts at the playing loop's end; held, or through the Edit key, it
//! shows its pattern's keys: copy, rename, move and delete. Copy what
//! plays puts a copy of the cued pattern in the first empty tile and cues
//! it. The song strip picks the song, chains patterns into its rows and
//! turns song mode on and off.

use confu_session::Select;
use confu_song::{
    Command, Cue, MAX_BARS, MAX_PATTERNS, MAX_SONGS, PATTERN_NAME, Pattern, PatternId, Project,
    Row, SONG_NAME, SONG_ROWS, SongId,
};
use confu_widgets::strings::Text;
use confu_widgets::style::colour;
use confu_widgets::tokens::Tokens;
use egui::accesskit::Role;
use egui::epaint::StrokeKind;
use egui::{Align2, FontId, Id, Key, Rect, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2};

use crate::actions::key;
use crate::app::Action;
use crate::mode::{Cx, Mode};
use crate::sliders::node;
use crate::view::Asks;

/// Banks, and tiles a bank: the step pads' sixteen.
pub const BANKS: usize = 4;
pub const BANK: usize = 16;
const _: () = assert!(BANKS * BANK == MAX_PATTERNS);
/// Song rows a line of the strip.
const ROWS_A_LINE: usize = 16;

/// A bank's letter column, a bank tile's and a row tile's heights, the
/// gap between tiles and a key's width.
const LETTER: f32 = 20.0;
const TILE: f32 = 54.0;
const ROW: f32 = 44.0;
const GAP: f32 = 4.0;
const WORD: f32 = 96.0;
const ARROW: f32 = 40.0;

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
        let project = cx.session.project();
        let touch = cx.tokens.sizes.touch_min;
        self.fit(project);
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), touch));
        let bank = Rect::from_min_size(
            pos2(rect.left(), bar.bottom() + GAP),
            vec2(rect.width(), BANKS as f32 * (TILE + GAP)),
        );
        let song = Rect::from_min_max(pos2(rect.left(), bank.bottom() + GAP), rect.max);
        self.bar(cx, ui, bar, asks);
        self.bank(cx, ui, bank, asks);
        self.song(cx, ui, song, asks);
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
                    let x = bar.left() + i as f32 * (WORD + GAP);
                    Rect::from_min_size(pos2(x, bar.top()), vec2(WORD, bar.height()))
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
            let r = key(ui, rect, (salt, words), (enabled, delete && asking), tokens);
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
            painter.rect_stroke(rect, s.radius_sm, edge, StrokeKind::Inside);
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
                    asks.actions.push(Action::Edit(Command::AddPattern {
                        pattern: id,
                        name: place(index),
                        copy: None,
                        at: index,
                    }));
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

    /// The song strip: its keys, then its rows sixteen a line and the key
    /// that adds the selected pattern.
    fn song(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        let project = cx.session.project();
        let tokens = cx.tokens;
        let song_id = cx.session.selection().song();
        let Some(song) = project.song(song_id) else {
            return;
        };
        let group = node(ui, rect, "song", (Role::Group, Text::SongStrip.name()));
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), tokens.sizes.touch_min));
        if self.row.is_some_and(|r| r >= song.rows.len()) {
            self.row = None;
        }
        if let Some((Named::Song(id), _)) = self.naming {
            self.name(
                ui,
                head,
                (Named::Song(id), Text::SongName.name()),
                tokens,
                asks,
            );
        } else {
            self.song_keys(cx, &group, head, asks);
        }
        let lines = Rect::from_min_max(pos2(rect.left(), head.bottom() + GAP), rect.max);
        self.rows(cx, &group, lines, asks);
    }

    /// Song mode, the song picker, then the song's keys or the selected
    /// row's.
    fn song_keys(&mut self, cx: &Cx, ui: &Ui, head: Rect, asks: &mut Asks) {
        let project = cx.session.project();
        let tokens = cx.tokens;
        let songs = project.songs();
        let song_id = cx.session.selection().song();
        let at = songs.iter().position(|s| s.id == song_id).unwrap_or(0);
        let song = &songs[at];
        let cue = cx.session.cue();
        let left =
            |x: f32, w: f32| Rect::from_min_size(pos2(x, head.top()), vec2(w, head.height()));
        // Song mode, lit while the cued song plays.
        let mode = left(head.left(), WORD);
        let on = cue.song_mode && cue.song == song.id;
        let r = key(
            ui,
            mode,
            ("song mode", Text::SongMode.name()),
            (true, false),
            tokens,
        );
        r.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::Button, true, Text::SongModeOf.name());
            info.selected = Some(on);
            info
        });
        if on {
            let c = &tokens.colours;
            let dot = pos2(mode.left() + tokens.sizes.space_4, mode.center().y);
            ui.painter().circle_filled(dot, 3.0, colour(c.accent_led));
        }
        if r.clicked() {
            asks.actions.push(Action::Cue(Cue {
                song: song.id,
                song_mode: !on,
                ..cue
            }));
        }
        // The song picker: ‹ name ›.
        let back = left(mode.right() + GAP, ARROW);
        let screen = left(back.right() + GAP, 2.0 * WORD);
        let next = left(screen.right() + GAP, ARROW);
        let count = songs.len();
        let mut pick = None;
        for (rect, salt, text, glyph, by) in [
            (back, "previous song", Text::PreviousSong, "‹", count - 1),
            (next, "next song", Text::NextSong, "›", 1),
        ] {
            let r = key(ui, rect, (salt, glyph), (count > 1, false), tokens);
            r.widget_info(|| WidgetInfo::labeled(Role::Button, count > 1, text.name()));
            if count > 1 && r.clicked() {
                pick = Some((at + by) % count);
            }
        }
        let r = crate::presets::small_screen(ui, screen, ("song screen", &song.name), tokens);
        r.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::ComboBox, true, Text::SongPicked.name());
            info.current_text_value = Some(song.name.clone());
            info
        });
        if let Some(to) = pick {
            let to = songs[to].id;
            self.row = None;
            asks.actions.push(Action::Select(Select::Song(to)));
            asks.actions.push(Action::Cue(Cue { song: to, ..cue }));
        }
        let x = next.right() + 2.0 * GAP;
        let k = |i: usize| left(x + i as f32 * (WORD + GAP), WORD);
        if let Some(row) = self.row {
            let rows = &song.rows;
            let bars = rows[row].bars;
            let set = |rows: Vec<Row>| {
                Action::Edit(Command::SetRows {
                    song: song.id,
                    rows,
                })
            };
            for (i, salt, text, enabled) in [
                (0, "fewer bars", Text::FewerBars, bars > 1),
                (1, "more bars", Text::MoreBars, bars < MAX_BARS),
                (2, "remove row", Text::RemoveRow, true),
                (3, "row done", Text::Done, true),
            ] {
                let r = key(ui, k(i), (salt, text.name()), (enabled, false), tokens);
                if !(enabled && r.clicked()) {
                    continue;
                }
                let mut next = rows.clone();
                match text {
                    Text::FewerBars => next[row].bars -= 1,
                    Text::MoreBars => next[row].bars += 1,
                    Text::RemoveRow => {
                        next.remove(row);
                        self.row = None;
                    }
                    _ => {
                        self.row = None;
                        continue;
                    }
                }
                asks.actions.push(set(next));
            }
            return;
        }
        let asking = self.asking == Some(Named::Song(song.id));
        for (i, salt, text, enabled) in [
            (0, "new song", Text::NewSong, count < MAX_SONGS),
            (1, "rename song", Text::RenameSong, true),
            (2, "delete song", Text::DeleteSong, count > 1),
        ] {
            let delete = text == Text::DeleteSong;
            let words = if delete && asking {
                Text::ConfirmDelete.name()
            } else {
                text.name()
            };
            let r = key(ui, k(i), (salt, words), (enabled, delete && asking), tokens);
            if !(enabled && r.clicked()) {
                continue;
            }
            match text {
                Text::NewSong => {
                    if let Some(id) = project.fresh_song_id() {
                        let name = format!("Song {}", count + 1);
                        asks.actions.push(Action::Edit(Command::AddSong {
                            song: id,
                            name,
                            copy: None,
                            at: count,
                        }));
                        asks.actions.push(Action::Select(Select::Song(id)));
                    }
                }
                Text::RenameSong => {
                    self.naming = Some((Named::Song(song.id), song.name.clone()));
                    ui.memory_mut(|m| m.request_focus(Id::unique("project name")));
                }
                _ if asking => {
                    self.asking = None;
                    asks.actions
                        .push(Action::Edit(Command::RemoveSong(song.id)));
                }
                _ => self.asking = Some(Named::Song(song.id)),
            }
        }
    }

    /// The selected song's rows, sixteen a line, each its pattern and its
    /// bars; then the key that adds the selected pattern, and the length.
    fn rows(&mut self, cx: &Cx, ui: &Ui, rect: Rect, asks: &mut Asks) {
        let project = cx.session.project();
        let tokens = cx.tokens;
        let (c, s) = (&tokens.colours, &tokens.sizes);
        let Some(song) = project.song(cx.session.selection().song()) else {
            return;
        };
        let width = (rect.width() - (ROWS_A_LINE - 1) as f32 * GAP) / ROWS_A_LINE as f32;
        let at = |i: usize| {
            let (line, col) = (i / ROWS_A_LINE, i % ROWS_A_LINE);
            Rect::from_min_size(
                pos2(
                    rect.left() + col as f32 * (width + GAP),
                    rect.top() + line as f32 * (ROW + GAP),
                ),
                vec2(width, ROW),
            )
        };
        let bank = project.patterns();
        let painter = ui.painter();
        for (i, row) in song.rows.iter().enumerate() {
            let tile = at(i);
            let index = bank.iter().position(|p| p.id == row.pattern);
            let name = index.map_or_else(String::new, place);
            let r = ui.interact(tile, Id::unique(("song row", i)), Sense::click());
            let lit = self.row == Some(i);
            let label = Text::SongRow.with(format!("{} {name}, {}", i + 1, bars(row.bars)));
            r.widget_info(|| {
                let mut info = WidgetInfo::labeled(Role::Button, true, &label);
                info.selected = Some(lit);
                info
            });
            let fill = if lit { c.screen } else { c.raised };
            let ink = if lit { c.screen_ink } else { c.ink };
            let edge = Stroke::new(1.0, colour(c.edge));
            painter.rect(tile, s.radius_sm, colour(fill), edge, StrokeKind::Inside);
            let font = FontId::proportional(tokens.styles.ui_13.size * 0.85);
            let inner = tile.shrink(s.space_2);
            painter.text(
                inner.left_top(),
                Align2::LEFT_TOP,
                name,
                font.clone(),
                colour(ink),
            );
            painter.text(
                inner.right_bottom(),
                Align2::RIGHT_BOTTOM,
                format!("×{}", row.bars),
                font,
                colour(c.ink_muted),
            );
            ring(ui, &r, tile, tokens);
            if r.clicked() {
                self.row = if lit { None } else { Some(i) };
                self.asking = None;
            }
        }
        let n = song.rows.len();
        let selected = cx.session.selection().pattern();
        if n < SONG_ROWS {
            let tile = at(n);
            let place_of = bank.iter().position(|p| p.id == selected).map(place);
            let label = Text::AddRow.with(place_of.as_deref().unwrap_or(""));
            let r = key(ui, tile, ("add row", "+"), (true, false), tokens);
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
            if r.clicked() {
                let mut rows = song.rows.clone();
                rows.push(Row {
                    pattern: selected,
                    bars: 1,
                });
                asks.actions.push(Action::Edit(Command::SetRows {
                    song: song.id,
                    rows,
                }));
            }
        }
        let total: u32 = song.rows.iter().map(|r| r.bars).sum();
        let lines = (n + 1).min(SONG_ROWS).div_ceil(ROWS_A_LINE);
        let below = pos2(rect.right(), rect.top() + lines as f32 * (ROW + GAP));
        painter.text(
            below,
            Align2::RIGHT_TOP,
            Text::BarsInAll.with(total),
            FontId::proportional(tokens.styles.ui_13.size),
            colour(c.ink_muted),
        );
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
        let r = ui.put(field.shrink2(vec2(0.0, tokens.sizes.space_2)), edit);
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
