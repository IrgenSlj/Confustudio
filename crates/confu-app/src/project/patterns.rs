//! The patterns on the pads, a bank at a time, and their keys.

use super::*;
use crate::tile::{RESTS, Says, Tile, WAITS, bare, light};

/// The next pattern flashes this often.
const FLASHES: f64 = 2.0;

impl State {
    /// The bank on the pads: a pattern's is picked and cued by a tap, the
    /// first free place takes a new one.
    pub(super) fn patterns(&mut self, cx: &Cx, ui: &mut Ui, grid: &Grid, asks: &mut Asks) {
        let (project, tokens) = (cx.session.project(), cx.tokens);
        let bank = project.patterns();
        let picked = cx.session.selection().pattern();
        let now = Now::of(cx.session, cx.engine);
        // Less motion was asked for: the next one says so instead.
        let calm = ui.style().animation_time == 0.0;
        let bright = (ui.input(|i| i.time) * FLASHES).fract() < 0.5;
        let area = grid.pads[0].union(grid.pads[PAGE - 1]);
        let name = (Role::Group, Text::PatternBank.name());
        let ui = &node(ui, area, "pattern bank", name);
        for i in 0..PAGE {
            let index = self.bank * BANK + i;
            let Some(pattern) = bank.get(index) else {
                let free = index == bank.len();
                let tile = if free {
                    Tile {
                        label: Text::NewPatternIn.with(place(index)),
                        enabled: true,
                        says: Says::Plus,
                        ..bare(place(index))
                    }
                } else {
                    bare(place(index))
                };
                let r = pads::show(ui, (grid, i), tile, &mut self.faces, tokens);
                if free && r.clicked() {
                    new(cx, index, asks);
                }
                continue;
            };
            let next = now.next == Some(pattern.id);
            if next && !calm {
                (ui.ctx()).request_repaint_after(Duration::from_secs_f64(0.5 / FLASHES));
            }
            let tile = Tile {
                label: Text::PatternTile.with(tile_name(index, pattern)),
                on: Some(pattern.id == picked),
                enabled: true,
                says: Says::Name(&pattern.name),
                foot: if next && calm { "NEXT" } else { "" }.to_owned(),
                cap: light(
                    hues::pattern(index, tokens),
                    match now.pattern == pattern.id {
                        true => 1.0,
                        false if next && !calm => {
                            if bright {
                                1.0
                            } else {
                                WAITS
                            }
                        }
                        false => RESTS,
                    },
                ),
                picked: pattern.id == picked,
                ..bare(place(index))
            };
            if pads::show(ui, (grid, i), tile, &mut self.faces, tokens).clicked() {
                asks.actions
                    .push(Action::Select(Select::Pattern(pattern.id)));
                cue(pattern.id, cx.session.cue(), asks);
            }
        }
    }

    /// The keys that act on the picked pattern.
    pub(super) fn pattern_keys(&mut self, cx: &Cx, ui: &Ui, tray: Rect, asks: &mut Asks) {
        let project = cx.session.project();
        let bank = project.patterns();
        let id = cx.session.selection().pattern();
        let Some(index) = index(project, id) else {
            return;
        };
        let (pattern, at) = (&bank[index], place(index));
        let tile = tile_name(index, pattern);
        let song = project.song(cx.session.selection().song());
        let deletes = self.asking.asks(Named::Pattern(id));
        let of = |text: Text| format!("{}: {tile}", text.name());
        let keys = [
            (0, 1, Text::EditPattern, "EDIT", true),
            (1, 1, Text::CopyPattern, "COPY", bank.len() < MAX_PATTERNS),
            (2, 1, Text::MoveEarlier, "\u{2039} MOVE", index > 0),
            (
                3,
                1,
                Text::MoveLater,
                "MOVE \u{203a}",
                index + 1 < bank.len(),
            ),
            (
                4,
                2,
                Text::AddRow,
                "ADD TO SONG",
                song.is_some_and(|s| s.rows.len() < SONG_ROWS),
            ),
            (6, 1, Text::RenamePattern, "RENAME", true),
            (7, 1, Text::DeletePattern, "DELETE", bank.len() > 1),
        ];
        for (from, many, text, word, enabled) in keys {
            let asks_again = deletes && text == Text::DeletePattern;
            let key = column::Key {
                at: (from, many),
                text,
                label: match text {
                    Text::EditPattern | Text::AddRow => text.with(&at),
                    _ if asks_again => of(Text::ConfirmDelete),
                    _ => of(text),
                },
                words: (if asks_again { "CONFIRM" } else { word }, None),
                enabled,
                on: None,
                asks: asks_again,
            };
            if !column::key(ui, tray, &key, cx.tokens) {
                continue;
            }
            let moves = |at| Action::Edit(Command::MovePattern { pattern: id, at });
            match text {
                Text::EditPattern => asks.actions.push(Action::Area(Area::Sequencer)),
                Text::CopyPattern => copy(project, id, cx.session.cue(), asks),
                Text::MoveEarlier => asks.actions.push(moves(index - 1)),
                Text::MoveLater => asks.actions.push(moves(index + 1)),
                Text::AddRow => {
                    if let Some(song) = song {
                        add_row(song, id, asks);
                        self.pick(song.rows.len());
                    }
                }
                Text::RenamePattern => self.rename(ui, Named::Pattern(id), &pattern.name),
                _ => {
                    if self.asking.press(ui, Named::Pattern(id)) {
                        asks.actions.push(Action::Edit(Command::RemovePattern(id)));
                    }
                }
            }
        }
    }

    /// The tracks of the picked section, each with the pattern it plays
    /// there. A tap gives it the picked pattern, or the section's again.
    pub(super) fn tracks(&mut self, cx: &Cx, ui: &mut Ui, grid: &Grid, asks: &mut Asks) {
        let (project, tokens) = (cx.session.project(), cx.tokens);
        let Some(song) = project.song(cx.session.selection().song()) else {
            return;
        };
        let Some(row) = song.rows.get(self.row) else {
            return;
        };
        let picked = cx.session.selection().pattern();
        let from = self.leaf * PAGE;
        for i in 0..PAGE {
            let Some(track) = project.tracks().get(from + i) else {
                pads::show(ui, (grid, i), bare(String::new()), &mut self.faces, tokens);
                continue;
            };
            let plays = row.plays(track.seq);
            let own = row.tracks.contains_key(&track.seq);
            let at = place_of(project, plays);
            let hue = hues::pattern(index(project, plays).unwrap_or(0), tokens);
            let tile = Tile {
                label: Text::TrackInRow.with(format!("{} {at}", track.name)),
                on: Some(own),
                enabled: true,
                says: Says::Name(&track.name),
                foot: at,
                cap: light(hue, if own { 1.0 } else { pads::RESTS }),
                ..bare(format!("{:02}", from + i + 1))
            };
            if !pads::show(ui, (grid, i), tile, &mut self.faces, tokens).clicked() {
                continue;
            }
            let mut rows = song.rows.clone();
            let own = &mut rows[self.row].tracks;
            if plays != picked && picked != row.pattern {
                own.insert(track.seq, picked);
            } else if own.remove(&track.seq).is_none() {
                continue;
            }
            set_rows(song, rows, asks);
        }
    }
}

/// A new pattern at `index`, a bar of the song's signature long, cued.
fn new(cx: &Cx, index: usize, asks: &mut Asks) {
    let project = cx.session.project();
    let Some(id) = project.fresh_pattern_id() else {
        return;
    };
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
    asks.actions.push(Action::Select(Select::Pattern(id)));
    cue(id, cx.session.cue(), asks);
}
