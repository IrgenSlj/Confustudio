//! Patterns and songs that come and go.

use super::*;
use crate::project::hits_in;
use alloc::collections::BTreeMap;
use confu_json::few::keyed;

/// Adds a pattern to the bank, a copy of `copy` if it names one.
pub(super) fn add_pattern(
    project: &mut Project,
    pattern: PatternId,
    name: String,
    copy: Option<PatternId>,
    at: usize,
) -> Result<Command, ProjectError> {
    if pattern.0 as usize >= MAX_PATTERNS || project.pattern(pattern).is_some() {
        return Err(invalid(format!(
            "pattern {pattern} is taken or not below {MAX_PATTERNS}"
        )));
    }
    check_name(&name, PATTERN_NAME).map_err(invalid)?;
    if at > project.patterns.len() {
        return Err(not_found(format!("no place {at} in the bank")));
    }
    let added = match copy {
        // The copy shares its steps until either side writes.
        Some(source) => Pattern {
            id: pattern,
            name,
            ..(project.pattern(source))
                .ok_or_else(|| not_found(format!("no pattern {source}")))?
                .clone()
        },
        None => Pattern {
            id: pattern,
            name,
            tracks: keyed((project.tracks.iter()).map(|t| (t.seq, Sequence::default()))),
            curves: BTreeMap::new(),
        },
    };
    for (&track, sequence) in &added.tracks {
        let new = hits_in(sequence.steps.iter());
        project.check_track_hits(track, 0, new).map_err(invalid)?;
    }
    project.patterns.insert(at, added);
    Ok(Command::RemovePattern(pattern))
}

/// Removes a pattern, and every row that plays it.
pub(super) fn remove_pattern(
    project: &mut Project,
    pattern: PatternId,
) -> Result<Command, ProjectError> {
    let index = pattern_index(project, pattern)?;
    if project.patterns.len() == 1 {
        return Err(invalid("a project keeps at least one pattern".into()));
    }
    // Rows in any song may play it: the inverse is the whole
    // project, which shares its steps with this one.
    let before = project.clone();
    project.patterns.remove(index);
    for song in &mut project.songs {
        song.rows.retain(|row| row.pattern != pattern);
        for row in &mut song.rows {
            row.tracks.retain(|_, own| *own != pattern);
        }
    }
    Ok(Command::RestoreProject(Box::new(before)))
}

/// Adds a song, a copy of `copy` if it names one.
pub(super) fn add_song(
    project: &mut Project,
    song: SongId,
    name: String,
    copy: Option<SongId>,
    at: usize,
) -> Result<Command, ProjectError> {
    if song.0 as usize >= MAX_SONGS || project.song(song).is_some() {
        return Err(invalid(format!(
            "song {song} is taken or not below {MAX_SONGS}"
        )));
    }
    check_name(&name, SONG_NAME).map_err(invalid)?;
    if at > project.songs.len() {
        return Err(not_found(format!("no place {at} among the songs")));
    }
    let new = match copy {
        Some(source) => {
            let source = project
                .song(source)
                .ok_or_else(|| not_found(format!("no song {source}")))?;
            Song {
                id: song,
                name,
                ..source.clone()
            }
        }
        None => Song {
            id: song,
            name,
            tempo: DEFAULT_TEMPO,
            swing: 0.0,
            grid: SwingGrid::default(),
            signature: Signature::COMMON,
            scale: None,
            tuning: None,
            rows: Vec::new(),
        },
    };
    project.songs.insert(at, new);
    Ok(Command::RemoveSong(song))
}

/// Removes a song.
pub(super) fn remove_song(project: &mut Project, song: SongId) -> Result<Command, ProjectError> {
    let index = song_index(project, song)?;
    if project.songs.len() == 1 {
        return Err(invalid("a project keeps at least one song".into()));
    }
    let Song {
        name,
        tempo,
        swing,
        grid,
        signature,
        scale,
        tuning,
        rows,
        ..
    } = project.songs.remove(index);
    Ok(Command::Batch(alloc::vec![
        Command::AddSong {
            song,
            name,
            copy: None,
            at: index,
        },
        Command::SetTempo { song, tempo },
        Command::SetSwing { song, swing },
        Command::SetSwingGrid { song, grid },
        Command::SetSignature { song, signature },
        Command::SetScale { song, scale },
        Command::SetTuning { song, tuning },
        Command::SetRows { song, rows },
    ]))
}
