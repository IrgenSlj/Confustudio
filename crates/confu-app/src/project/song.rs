//! The song strip: the song picker, its keys and its rows.

use confu_song::{Song, SwingGrid, Track};

use super::*;

/// The radius of the lamp of a track with a pattern of its own.
const LAMP: f32 = 2.0;

/// `track`, and where the pattern is that it plays in `row`.
fn plays(project: &Project, row: &Row, track: &Track) -> String {
    let id = row.plays(track.seq);
    let at = project.patterns().iter().position(|p| p.id == id);
    format!("{} {}", track.name, at.map_or_else(String::new, place))
}

/// The tracks of a row, eight a line, each with the pattern it plays there.
/// A tap gives it the pattern picked in the bank, or the row's again.
fn tracks(cx: &Cx, ui: &Ui, rect: Rect, (song, row): (&Song, usize), asks: &mut Asks) {
    let project = cx.session.project();
    let tokens = cx.tokens;
    let c = &tokens.colours;
    let painter = ui.painter();
    painter.rect_filled(rect, GLASS, colour(c.screen));
    let picked = cx.session.selection().pattern();
    let at = |id| project.patterns().iter().position(|p| p.id == id);
    let foot = rect.with_min_y(rect.bottom() - 2.0 * GAP - tokens.styles.ui_13.size);
    painter.text(
        foot.center(),
        Align2::CENTER_CENTER,
        Text::TapGives.with(at(picked).map_or_else(String::new, place)),
        FontId::proportional(tokens.styles.ui_13.size),
        colour(c.screen_ink),
    );
    let rect = rect.shrink(GAP).with_max_y(foot.top());
    let width = (rect.width() - (TRACKS_A_LINE - 1) as f32 * GAP) / TRACKS_A_LINE as f32;
    let lines = project.tracks().len().div_ceil(TRACKS_A_LINE).max(1) as f32;
    let high = ((rect.height() - (lines - 1.0) * GAP) / lines).min(ROW);
    for (i, track) in project.tracks().iter().enumerate() {
        let (line, col) = (i / TRACKS_A_LINE, i % TRACKS_A_LINE);
        let step = vec2(col as f32 * (width + GAP), line as f32 * (high + GAP));
        let tile = Rect::from_min_size(rect.min + step, vec2(width, high));
        let words = plays(project, &song.rows[row], track);
        let own = song.rows[row].tracks.get(&track.seq).copied();
        let id = format!("row track {}", track.seq);
        let r = lamp_key(
            ui,
            tile,
            (&id, &words),
            (true, false),
            Some(own.is_some()),
            tokens,
        );
        let label = Text::TrackInRow.with(&words);
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, own.is_some(), &label));
        if !r.clicked() {
            continue;
        }
        let mut rows = song.rows.clone();
        let own_now = &mut rows[row].tracks;
        if own.is_none_or(|own| own != picked) && picked != song.rows[row].pattern {
            own_now.insert(track.seq, picked);
        } else if own_now.remove(&track.seq).is_none() {
            continue;
        }
        asks.actions.push(Action::Edit(Command::SetRows {
            song: song.id,
            rows,
        }));
    }
}

impl State {
    /// The song strip: its keys, then its rows sixteen a line and the key
    /// that adds the selected pattern.
    pub(super) fn song(&mut self, cx: &Cx, ui: &mut Ui, rect: Rect, asks: &mut Asks) {
        let project = cx.session.project();
        let tokens = cx.tokens;
        let song_id = cx.session.selection().song();
        let Some(song) = project.song(song_id) else {
            return;
        };
        let group = node(ui, rect, "song", (Role::Group, Text::SongStrip.name()));
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), BAR));
        if self.row.is_some_and(|r| r >= song.rows.len()) {
            self.row = None;
        }
        self.tracks &= self.row.is_some();
        if let Some((Named::Song(id), _)) = self.naming {
            self.name(
                ui,
                head,
                (Named::Song(id), Text::SongName.name()),
                tokens,
                asks,
            );
        } else if self.signing {
            self.signatures(&group, head, song, tokens, asks);
        } else {
            self.song_keys(cx, &group, head, asks);
        }
        let lines = Rect::from_min_max(pos2(rect.left(), head.bottom() + GAP), rect.max);
        match self.row.filter(|_| self.tracks) {
            Some(row) => tracks(cx, &group, lines, (song, row), asks),
            None => self.rows(cx, &group, lines, asks),
        }
    }

    /// Every time signature, for the song or the selected row, which can
    /// follow the song too: a choice sets it and brings the keys back.
    fn signatures(&mut self, ui: &Ui, head: Rect, song: &Song, tokens: &Tokens, asks: &mut Asks) {
        let row = self.row.map(|row| (row, song.rows[row].signature));
        let now = row.map_or(Some(song.signature), |(_, own)| own);
        let follow = row.map(|_| None);
        let choices: Vec<Option<Signature>> =
            (follow.into_iter().chain(Signature::all().map(Some))).collect();
        let n = choices.len() as f32;
        let width = (head.width() - (n - 1.0) * GAP) / n;
        for (i, choice) in choices.into_iter().enumerate() {
            let x = head.left() + i as f32 * (width + GAP);
            let rect = Rect::from_min_size(pos2(x, head.top()), vec2(width, head.height()));
            let words = choice.map_or("=".to_owned(), |s| s.to_string());
            let on = choice == now;
            let salt = format!("signature {words}");
            let r = key(ui, rect, (&salt, &words), (true, false), tokens);
            let label = choice.map_or(Text::SongSignature.name().to_owned(), |_| {
                Text::SignatureOf.with(&words)
            });
            r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, &label));
            if on {
                let under = pos2(rect.center().x, rect.bottom() - tokens.sizes.space_2);
                let led = colour(tokens.colours.accent_led);
                ui.painter().circle_filled(under, 3.0, led);
            }
            if !r.clicked() {
                continue;
            }
            self.signing = false;
            if on {
                continue;
            }
            let edit = match (row, choice) {
                (Some((row, _)), signature) => {
                    let mut rows = song.rows.clone();
                    rows[row].signature = signature;
                    Command::SetRows {
                        song: song.id,
                        rows,
                    }
                }
                (None, signature) => Command::SetSignature {
                    song: song.id,
                    signature: signature.unwrap_or_default(),
                },
            };
            asks.actions.push(Action::Edit(edit));
        }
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
        let words = ("song mode", Text::SongMode.name());
        let r = lamp_key(ui, mode, words, (true, false), Some(on), tokens);
        r.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::Button, true, Text::SongModeOf.name());
            info.selected = Some(on);
            info
        });
        if r.clicked() {
            asks.actions.push(Action::Cue(Cue {
                song: song.id,
                song_mode: !on,
                ..cue
            }));
        }
        // The song picker: ‹ name ›.
        let back = left(mode.right() + GAP, ARROW);
        let screen = left(back.right() + GAP, 1.5 * WORD);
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
        // A row has a key more.
        let n = if self.row.is_some() { 6 } else { 5 };
        let wide = (head.right() - x - (n - 1) as f32 * GAP) / n as f32;
        let k = |i: usize| left(x + i as f32 * (wide + GAP), wide);
        // The signature of the song or the selected row; it opens them all.
        let own = self.row.and_then(|row| song.rows[row].signature);
        let shown = own.unwrap_or(song.signature).to_string();
        let words = ("time signature", shown.as_str());
        let r = tip(
            key(ui, k(n - 1), words, (true, false), tokens),
            Text::TimeSignature,
        );
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, Text::SignatureOf.with(words.1)));
        if r.clicked() {
            self.signing = true;
        }
        if let Some(row) = self.row {
            let rows = &song.rows;
            let bars = rows[row].bars;
            let set = |rows: Vec<Row>| {
                Action::Edit(Command::SetRows {
                    song: song.id,
                    rows,
                })
            };
            let words = ("row tracks", Text::RowTracks.name());
            let r = tip(
                lamp_key(ui, k(3), words, (true, false), Some(self.tracks), tokens),
                Text::RowTracks,
            );
            r.widget_info(|| WidgetInfo::selected(Role::Button, true, self.tracks, words.1));
            if r.clicked() {
                self.tracks = !self.tracks;
            }
            for (i, face, text, enabled) in [
                (0, "− bar", Text::FewerBars, bars > 1),
                (1, "+ bar", Text::MoreBars, bars < MAX_BARS),
                (2, "− row", Text::RemoveRow, true),
                (4, "Done", Text::Done, true),
            ] {
                let r = key(ui, k(i), (text.name(), face), (enabled, false), tokens);
                r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text.name()));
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
        // Swing on eighths, lit while the song's does.
        let eighths = song.grid == SwingGrid::Eighth;
        let words = ("swing grid", Text::SwingOnEighths.name());
        let r = tip(
            lamp_key(ui, k(3), words, (true, false), Some(eighths), tokens),
            Text::SwingOnEighths,
        );
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, eighths, words.1));
        if r.clicked() {
            let grid = if eighths {
                SwingGrid::Sixteenth
            } else {
                SwingGrid::Eighth
            };
            asks.actions.push(Action::Edit(Command::SetSwingGrid {
                song: song.id,
                grid,
            }));
        }
        let asking = self.asking == Some(Named::Song(song.id));
        for (i, face, text, enabled) in [
            (0, "New", Text::NewSong, count < MAX_SONGS),
            (1, "Rename", Text::RenameSong, true),
            (2, "Delete", Text::DeleteSong, count > 1),
        ] {
            let delete = text == Text::DeleteSong;
            let sure = delete && asking;
            let (words, face) = if sure {
                (Text::ConfirmDelete.name(), SURE)
            } else {
                (text.name(), face)
            };
            let r = key(ui, k(i), (text.name(), face), (enabled, sure), tokens);
            r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, words));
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
        let painter = ui.painter();
        painter.rect_filled(rect, GLASS, colour(c.screen));
        let n = song.rows.len();
        let small = FontId::proportional(tokens.styles.ui_13.size);
        if n == 0 {
            let words = Text::SongEmpty.name();
            let ink = colour(c.screen_ink);
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                words,
                small.clone(),
                ink,
            );
        }
        let total = rect.with_min_y(rect.bottom() - 2.0 * GAP - tokens.styles.ui_13.size);
        let rect = rect.shrink(GAP).with_max_y(total.top());
        let width = (rect.width() - (ROWS_A_LINE - 1) as f32 * GAP) / ROWS_A_LINE as f32;
        // Every line shows: a long song's are lower.
        let lines = (n + 1).min(SONG_ROWS).div_ceil(ROWS_A_LINE) as f32;
        let high = ((rect.height() - (lines - 1.0) * GAP) / lines).min(ROW);
        let at = |i: usize| {
            let (line, col) = (i / ROWS_A_LINE, i % ROWS_A_LINE);
            Rect::from_min_size(
                pos2(
                    rect.left() + col as f32 * (width + GAP),
                    rect.top() + line as f32 * (high + GAP),
                ),
                vec2(width, high),
            )
        };
        let bank = project.patterns();
        for (i, row) in song.rows.iter().enumerate() {
            let tile = at(i);
            let index = bank.iter().position(|p| p.id == row.pattern);
            let name = index.map_or_else(String::new, place);
            let r = ui.interact(tile, Id::unique(("song row", i)), Sense::click());
            let lit = self.row == Some(i);
            let mut label = Text::SongRow.with(format!("{} {name}, {}", i + 1, bars(row.bars)));
            if let Some(own) = row.signature {
                label.push_str(&format!(", {own}"));
            }
            let own = |track: &&Track| row.tracks.contains_key(&track.seq);
            let own: Vec<&Track> = project.tracks().iter().filter(own).collect();
            for track in &own {
                label.push_str(&format!(", {}", plays(project, row, track)));
            }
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
                font.clone(),
                colour(c.ink_muted),
            );
            if let Some(own) = row.signature {
                let at = inner.left_bottom();
                painter.text(at, Align2::LEFT_BOTTOM, own.to_string(), font, colour(ink));
            }
            // A lamp for each track that plays a pattern of its own, along
            // the foot, as many as fit.
            let room = (inner.width() / (3.0 * LAMP)) as usize;
            for (n, track) in own.iter().take(room).enumerate() {
                let at = tile.left_bottom() + vec2(s.space_2 + LAMP, -2.0 * LAMP);
                let [_, led] = crate::seq::light(track, tokens);
                let at = at + vec2(n as f32 * 3.0 * LAMP, 0.0);
                painter.circle_filled(at, LAMP, colour(led));
            }
            ring(ui, &r, tile, tokens);
            if r.clicked() {
                self.row = if lit { None } else { Some(i) };
                self.asking = None;
            }
        }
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
                    signature: song.own_signature(selected),
                    ..Row::new(selected, 1)
                });
                asks.actions.push(Action::Edit(Command::SetRows {
                    song: song.id,
                    rows,
                }));
            }
        }
        let bars: u32 = song.rows.iter().map(|r| r.bars).sum();
        painter.text(
            total.right_center() - vec2(2.0 * GAP, 0.0),
            Align2::RIGHT_CENTER,
            Text::BarsInAll.with(bars),
            small,
            colour(c.led),
        );
    }
}
