//! The song's sections on the pads, sixteen at a time, their keys, and the
//! time signatures.

use confu_song::Track;

use super::*;
use crate::seq::Cap;
use crate::tile::{Says, Tile, bare, light, lit};

/// The key that plays the song's sections in place of the pattern: whole,
/// or as `half` the one from there on.
pub(super) fn play_key(cx: &Cx, ui: &Ui, tray: Rect, half: Option<usize>, asks: &mut Asks) {
    let cue = cx.session.cue();
    let song = cx.session.selection().song();
    let on = cue.song_mode && cue.song == song;
    let key = column::Key {
        at: half.map_or((4, 2), |from| (from, 1)),
        text: Text::SongModeOf,
        label: Text::SongModeOf.name().to_owned(),
        words: ("PLAY SONG", None),
        enabled: true,
        on: Some(on),
        asks: false,
    };
    if column::key(ui, tray, &key, cx.tokens) {
        if on {
            leave_song(cx.session, cx.engine, asks);
        } else {
            let song_mode = true;
            asks.actions.push(Action::Cue(Cue {
                song,
                song_mode,
                ..cue
            }));
        }
    }
    if half.is_none() {
        column::blank(ui, tray, &[0, 1, 2, 3, 6, 7], cx.tokens);
    }
}

impl State {
    /// The sections on the pads, and after the last a place that takes the
    /// picked pattern.
    pub(super) fn sections(&mut self, cx: &Cx, ui: &mut Ui, grid: &Grid, asks: &mut Asks) {
        let (project, tokens) = (cx.session.project(), cx.tokens);
        let Some(song) = project.song(cx.session.selection().song()) else {
            return;
        };
        let now = Now::of(cx.session, cx.engine).section;
        let plays = now.filter(|_| cx.session.cue().song == song.id);
        let area = grid.pads[0].union(grid.pads[PAGE - 1]);
        let ui = &node(ui, area, "song", (Role::Group, Text::SongStrip.name()));
        for i in 0..PAGE {
            let at = self.turn * PAGE + i;
            let Some(row) = song.rows.get(at) else {
                let free = at == song.rows.len();
                let picked = cx.session.selection().pattern();
                let tile = if free {
                    Tile {
                        label: Text::AddRow.with(place_of(project, picked)),
                        enabled: true,
                        says: Says::Plus,
                        ..Tile::default()
                    }
                } else {
                    Tile::default()
                };
                let r = pads::show(ui, (grid, i), tile, &mut self.faces, tokens);
                if free && r.clicked() {
                    add_row(song, picked, asks);
                    self.pick(at);
                }
                continue;
            };
            let place = index(project, row.pattern).unwrap_or(0);
            let own = |track: &&Track| row.tracks.contains_key(&track.seq);
            let tile = Tile {
                label: heard(project, at, row),
                on: Some(at == self.row),
                enabled: true,
                says: Says::Name(project.pattern(row.pattern).map_or("", |p| &p.name)),
                end: row.signature.map_or_else(String::new, |s| s.to_string()),
                foot: format!("\u{d7}{}", row.bars),
                cap: lit(place, plays.is_some_and(|(r, _)| r == at), tokens),
                picked: at == self.row,
                lamps: (project.tracks().iter().filter(own))
                    .map(|track| crate::seq::light(track, tokens)[1])
                    .collect(),
                ..bare((at + 1).to_string())
            };
            if pads::show(ui, (grid, i), tile, &mut self.faces, tokens).clicked() {
                self.pick(at);
            }
        }
    }

    /// The keys that act on the picked section, and the one that plays the
    /// song.
    pub(super) fn section_keys(&mut self, cx: &Cx, ui: &Ui, tray: Rect, asks: &mut Asks) {
        let project = cx.session.project();
        let Some(song) = project.song(cx.session.selection().song()) else {
            return;
        };
        let (at, rows) = (self.row, &song.rows);
        let row = rows.get(at);
        let signature = row.and_then(|r| r.signature).unwrap_or(song.signature);
        let signature = signature.to_string();
        let deletes = self.asking.asks(Named::Section(at));
        let has = |fits: &dyn Fn(&Row) -> bool| row.is_some_and(fits);
        let open = |open| Some(self.open == Some(open));
        let keys = [
            (Text::FewerBars, "\u{2212} BARS", has(&|r| r.bars > 1), None),
            (Text::MoreBars, "+ BARS", has(&|r| r.bars < MAX_BARS), None),
            (Text::MoveEarlier, "\u{2039} MOVE", at > 0, None),
            (Text::MoveLater, "MOVE \u{203a}", at + 1 < rows.len(), None),
            (Text::RowTracks, "TRACKS", row.is_some(), open(Open::Tracks)),
            (Text::TimeSignature, "TIME", row.is_some(), open(Open::Time)),
            (Text::RemoveRow, "REMOVE", row.is_some(), None),
        ];
        for (i, (text, word, enabled, on)) in keys.into_iter().enumerate() {
            let asks_again = deletes && text == Text::RemoveRow;
            let time = text == Text::TimeSignature;
            let key = column::Key {
                // PLAY SONG lies between TRACKS and TIME.
                at: (if i < 5 { i } else { i + 1 }, 1),
                text,
                label: match text {
                    _ if asks_again => Text::ConfirmDelete.name().to_owned(),
                    // Open, the signatures themselves are named so.
                    Text::TimeSignature if on == Some(false) => Text::SignatureOf.with(&signature),
                    _ => text.name().to_owned(),
                },
                words: (
                    if asks_again { "CONFIRM" } else { word },
                    time.then_some(signature.as_str()),
                ),
                enabled,
                on,
                asks: asks_again,
            };
            if !column::key(ui, tray, &key, cx.tokens) {
                continue;
            }
            let mut next = rows.clone();
            match text {
                Text::RowTracks | Text::TimeSignature if on == Some(true) => {
                    self.open = None;
                    continue;
                }
                Text::RowTracks => {
                    self.lay(Open::Tracks, 0);
                    continue;
                }
                Text::TimeSignature => {
                    let own = row.map_or(song.signature, |r| r.signature.unwrap_or(song.signature));
                    self.lay(Open::Time, leaf_of(own));
                    continue;
                }
                Text::FewerBars => next[at].bars -= 1,
                Text::MoreBars => next[at].bars += 1,
                Text::MoveEarlier => {
                    next.swap(at, at - 1);
                    self.pick(at - 1);
                }
                Text::MoveLater => {
                    next.swap(at, at + 1);
                    self.pick(at + 1);
                }
                _ => {
                    if !self.asking.press(ui, Named::Section(at)) {
                        continue;
                    }
                    next.remove(at);
                }
            }
            set_rows(song, next, asks);
        }
        play_key(cx, ui, tray, Some(5), asks);
    }

    /// Every time signature, for the song or the picked section, which can
    /// follow the song too: a choice sets it and brings the pads back.
    pub(super) fn times(&mut self, cx: &Cx, ui: &mut Ui, grid: &Grid, asks: &mut Asks) {
        let Some(song) = (cx.session.project()).song(cx.session.selection().song()) else {
            return;
        };
        let row = (self.shows == Shows::Song).then_some(self.row);
        let row = row.filter(|&row| row < song.rows.len());
        let now = row.map_or(Some(song.signature), |row| song.rows[row].signature);
        let follow = row.filter(|_| self.leaf == 0).map(|_| None);
        let shown = Signature::all().filter(|&s| leaf_of(s) == self.leaf);
        let mut choices = follow.into_iter().chain(shown.map(Some));
        for i in 0..PAGE {
            let Some(choice) = choices.next() else {
                let tile = Tile::default();
                pads::show(ui, (grid, i), tile, &mut self.faces, cx.tokens);
                continue;
            };
            let words = choice.map_or("AS THE SONG".to_owned(), |s| s.to_string());
            let on = choice == now;
            let label = choice.map_or(Text::SongSignature.name().to_owned(), |_| {
                Text::SignatureOf.with(&words)
            });
            let tile = Tile {
                label,
                on: Some(on),
                choice: true,
                enabled: true,
                says: Says::Word(&words, None),
                cap: if on {
                    light(cx.tokens.colours.led, 1.0)
                } else {
                    Cap::default()
                },
                ..Tile::default()
            };
            if !pads::show(ui, (grid, i), tile, &mut self.faces, cx.tokens).clicked() {
                continue;
            }
            self.open = None;
            if on {
                continue;
            }
            match row {
                Some(row) => {
                    let mut rows = song.rows.clone();
                    rows[row].signature = choice;
                    set_rows(song, rows, asks);
                }
                None => asks.actions.push(Action::Edit(Command::SetSignature {
                    song: song.id,
                    signature: choice.unwrap_or_default(),
                })),
            }
        }
    }
}

/// The sixteen of the signatures that `signature` is on: quarters, then
/// eighths.
pub(super) fn leaf_of(signature: Signature) -> usize {
    usize::from(signature.to_string().ends_with("/8"))
}

/// The section `row` at `at`, as a screen reader hears it.
fn heard(project: &Project, at: usize, row: &Row) -> String {
    let name = place_of(project, row.pattern);
    let mut label = Text::SongRow.with(format!("{} {name}, {}", at + 1, bars(row.bars)));
    if let Some(own) = row.signature {
        label.push_str(&format!(", {own}"));
    }
    for track in project.tracks() {
        if let Some(&own) = row.tracks.get(&track.seq) {
            label.push_str(&format!(", {} {}", track.name, place_of(project, own)));
        }
    }
    label
}
