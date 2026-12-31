//! What is done with the whole song, on the pads: which song, its file, its
//! sound, its time, and the device's look, keys and settings.

use confu_song::SwingGrid;

use super::*;
use crate::asks::tip;
use crate::seq::Cap;
use crate::tile::{Says, Tile, light};

/// What a pad does.
enum Does {
    Nothing,
    Ask(Box<Action>),
    Pick(SongId),
    New,
    Rename,
    Time,
    Swing(SwingGrid),
    Delete,
}

impl State {
    pub(super) fn files(&mut self, cx: &Cx, ui: &Ui, grid: &Grid, asks: &mut Asks) {
        let (project, cue) = (cx.session.project(), cx.session.cue());
        let songs = project.songs();
        let count = songs.len();
        let picked = cx.session.selection().song();
        let at = songs.iter().position(|s| s.id == picked).unwrap_or(0);
        let song = &songs[at];
        let turn = |by: usize| match count {
            1 => Does::Nothing,
            _ => Does::Pick(songs[(at + by) % count].id),
        };
        let page = |ask| Does::Ask(Box::new(Action::Page(ask)));
        let sheet = |page| Does::Ask(Box::new(Action::Sheet(Some(Sheet::Settings(page)))));
        // The pad of the export under way fills, stops and saves it.
        let export = |stems, start, ask, save| match cx.export {
            Export::Running(_) if stems != cx.stems => (start, Does::Nothing),
            Export::Running(_) => (Text::StopExport, page(Ask::StopSound)),
            Export::Ready if stems == cx.stems => (save, page(Ask::SaveSound)),
            _ => (start, page(ask)),
        };
        let eighths = song.grid == SwingGrid::Eighth;
        let grid_of = if eighths {
            SwingGrid::Sixteenth
        } else {
            SwingGrid::Eighth
        };
        let deletes = self.asking.asks(Named::Song(song.id));
        let named = |does: bool, what| if does { what } else { Does::Nothing };
        let all = [
            (Text::PreviousSong, turn(count - 1)),
            (Text::NextSong, turn(1)),
            (Text::NewSong, named(count < MAX_SONGS, Does::New)),
            (Text::RenameSong, Does::Rename),
            (Text::ImportSong, page(Ask::OpenSong)),
            (Text::ExportSong, page(Ask::SaveSong(None))),
            export(false, Text::ExportSound, Ask::ExportSound, Text::SaveExport),
            export(true, Text::ExportStems, Ask::ExportStems, Text::SaveStems),
            (Text::TimeSignature, Does::Time),
            (Text::SwingOnEighths, Does::Swing(grid_of)),
            (Text::StartAfresh, page(Ask::Ours(Ours::Start))),
            (Text::OpenTrailer, page(Ask::Ours(Ours::Trailer))),
            (Text::SwitchLook, Does::Ask(Box::new(Action::Look))),
            (Text::KeyCommands, sheet(Page::KEYBOARD)),
            (Text::AllSettings, sheet(Page::General)),
            (Text::DeleteSong, named(count > 1, Does::Delete)),
        ];
        let signature = song.signature.to_string();
        let led = cx.tokens.colours.led;
        for (i, (text, does)) in all.into_iter().enumerate() {
            let deletes = deletes && text == Text::DeleteSong;
            let percent = match (text, cx.export) {
                (Text::StopExport, Export::Running(percent)) => Some(percent),
                _ => None,
            };
            let words = match text {
                Text::PreviousSong => "\u{2039} SONG".to_owned(),
                Text::NextSong => "SONG \u{203a}".to_owned(),
                Text::RenameSong => "RENAME".to_owned(),
                Text::TimeSignature => "TIME".to_owned(),
                Text::StopExport => Text::Percent.with(percent.unwrap_or_default()),
                _ if deletes => "CONFIRM".to_owned(),
                _ => text.name().to_uppercase(),
            };
            let time = text == Text::TimeSignature;
            let ready = matches!(text, Text::SaveExport | Text::SaveStems);
            let swings = text == Text::SwingOnEighths;
            let tile = Tile {
                label: match text {
                    _ if time => Text::SignatureOf.with(&signature),
                    _ if deletes => Text::ConfirmDelete.name().to_owned(),
                    _ => text.name().to_owned(),
                },
                on: swings.then_some(eighths),
                enabled: !matches!(does, Does::Nothing),
                says: Says::Word(&words, time.then_some(signature.as_str())),
                cap: match percent {
                    Some(percent) => Cap {
                        across: percent as f32 / 100.0,
                        ..light(led, 1.0)
                    },
                    None if deletes => light(cx.tokens.colours.red, 1.0),
                    None if ready || (swings && eighths) => light(led, 1.0),
                    None => Cap::default(),
                },
                ..Tile::default()
            };
            let r = pads::show(ui, (grid, i), tile, &mut self.faces, cx.tokens);
            if percent.is_some() {
                ui.ctx()
                    .accesskit_node_builder(r.id, |node| node.set_value(words.as_str()));
            }
            if !tip(r, text).clicked() {
                continue;
            }
            match does {
                Does::Nothing => {}
                Does::Ask(action) => asks.actions.push(*action),
                Does::Pick(to) => {
                    asks.actions.push(Action::Select(Select::Song(to)));
                    asks.actions.push(Action::Cue(Cue { song: to, ..cue }));
                }
                Does::New => {
                    let Some(id) = project.fresh_song_id() else {
                        continue;
                    };
                    asks.actions.push(Action::Edit(Command::AddSong {
                        song: id,
                        name: format!("Song {}", count + 1),
                        copy: None,
                        at: count,
                    }));
                    asks.actions.push(Action::Select(Select::Song(id)));
                }
                Does::Rename => self.rename(ui, Named::Song(song.id), &song.name),
                Does::Time => self.lay(Open::Time, song::leaf_of(song.signature)),
                Does::Swing(grid) => asks.actions.push(Action::Edit(Command::SetSwingGrid {
                    song: song.id,
                    grid,
                })),
                Does::Delete => {
                    if self.asking.press(ui, Named::Song(song.id)) {
                        asks.actions
                            .push(Action::Edit(Command::RemoveSong(song.id)));
                    }
                }
            }
        }
    }
}
