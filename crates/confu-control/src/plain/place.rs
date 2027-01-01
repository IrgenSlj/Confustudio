//! Where hits are read and changed: in a pattern, wherever the song plays
//! it, or in one section of the song alone.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use confu_sdk::Signature;
use confu_song::{BlockId, Command, Pattern, PatternId, Project, Row, Sequence, Song, Steps};

use super::{labels, patterns, pick};
use crate::error::{Code, Error};

/// A pattern, or one section with the patterns its tracks play.
pub(super) struct Place<'a> {
    project: &'a Project,
    /// The song's section, by its place, if it is one.
    section: Option<(&'a Song, usize)>,
    pattern: &'a Pattern,
    /// What a page calls it: `Groove`, `Groove (2)`.
    name: String,
}

/// The song's sections as pages name them: by their patterns, the second
/// of two alike as `Groove (2)`.
pub(super) fn sections(project: &Project, song: &Song) -> Vec<String> {
    let name = |id: PatternId| project.pattern(id).map_or("?", |p| p.name.as_str());
    labels(song.rows.iter().map(|row| name(row.pattern)))
}

/// Which section `asked` names: by its name, its number, or both as a page
/// writes them.
pub(super) fn section(names: &[String], asked: &str) -> Result<usize, Error> {
    let asked = asked.trim();
    pick("section", names, asked).or_else(|e| {
        let (number, name) = asked.split_once(' ').unwrap_or((asked, ""));
        let at = number.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
        at.filter(|&i| {
            let named = names.get(i);
            named.is_some_and(|n| name.is_empty() || n.eq_ignore_ascii_case(name.trim()))
        })
        .ok_or(e)
    })
}

/// The steps in a bar of `row`.
pub(super) fn bar(song: &Song, row: &Row) -> usize {
    usize::from(row.signature.unwrap_or(song.signature).eighths()) * 2
}

/// The command that adds a copy of `source` under a name of its own, and
/// the copy's ID; none when the project is full.
pub(crate) fn copied(project: &Project, source: PatternId) -> Option<(PatternId, Command)> {
    let pattern = project.fresh_pattern_id()?;
    let count = project.patterns().len();
    let name = (1..=count + 1)
        .map(|n| format!("Take {n}"))
        .find(|name| project.patterns().iter().all(|p| p.name != *name))?;
    let add = Command::AddPattern {
        pattern,
        name,
        copy: Some(source),
        at: count,
    };
    Some((pattern, add))
}

impl<'a> Place<'a> {
    /// The place a caller names by `pattern` or by `section`. A section
    /// counts under either: `Groove (2)` is no pattern.
    pub fn find(
        project: &'a Project,
        pattern: Option<&str>,
        section: Option<&str>,
    ) -> Result<Self, Error> {
        let at = |song: &'a Song, asked: &str| {
            let names = sections(project, song);
            let i = self::section(&names, asked)?;
            let pattern = project.pattern(song.rows[i].pattern);
            Ok(Self {
                project,
                section: Some((song, i)),
                pattern: pattern.ok_or_else(|| Error::new(Code::NotFound, "no pattern"))?,
                name: names[i].clone(),
            })
        };
        let song = project.songs().first().filter(|s| !s.rows.is_empty());
        match (section, pattern, song) {
            (Some(asked), _, Some(song)) => at(song, asked),
            (Some(_), None, None) => {
                let message = "The song has no sections yet: name a `pattern`.";
                Err(Error::new(Code::NotFound, message).at("section"))
            }
            (_, Some(asked), song) => {
                let names = patterns(project);
                match pick("pattern", &names, asked) {
                    Ok(i) => Ok(Self {
                        project,
                        section: None,
                        pattern: &project.patterns()[i],
                        name: names[i].clone(),
                    }),
                    Err(e) => song.and_then(|song| at(song, asked).ok()).ok_or(e),
                }
            }
            (None, None, _) => Err(Error::params(
                "pattern",
                "Say which `pattern`, or which `section` to change that one alone.",
            )),
        }
    }

    fn row(&self) -> Option<&'a Row> {
        self.section.map(|(song, i)| &song.rows[i])
    }

    /// The pattern `track` plays here.
    fn plays(&self, track: BlockId) -> PatternId {
        self.row().map_or(self.pattern.id, |row| row.plays(track))
    }

    /// What `track` plays here.
    pub fn sequence(&self, track: BlockId) -> Option<&'a Sequence> {
        self.project.sequence(track, self.plays(track))
    }

    pub fn signature(&self) -> Signature {
        let song = self.project.songs().first();
        match (self.section, song) {
            (Some((song, i)), _) => song.rows[i].signature.unwrap_or(song.signature),
            (None, Some(song)) => song.signature_of(self.pattern.id),
            (None, None) => Signature::default(),
        }
    }

    /// The sections that play this pattern, by their places and names.
    fn played(&self) -> Vec<(usize, String, &'a Row)> {
        let Some(song) = self.project.songs().first() else {
            return Vec::new();
        };
        let named = song.rows.iter().zip(sections(self.project, song));
        (named.enumerate())
            .filter(|(_, (row, _))| row.pattern == self.pattern.id)
            .map(|(i, (row, name))| (i, name, row))
            .collect()
    }

    /// What a page is about: `Section 10 Groove (2), bars 62-69 (8).`
    pub fn title(&self, tracks: &[String]) -> String {
        if let Some((song, at)) = self.section {
            let from: u32 = song.rows[..at].iter().map(|row| row.bars).sum();
            let bars = song.rows[at].bars;
            return format!(
                "Section {} {}, bars {}-{} ({bars}).",
                at + 1,
                self.name,
                from + 1,
                from + bars
            );
        }
        let played: Vec<String> = (self.played().iter())
            .map(|(i, name, row)| {
                let bars = if row.bars == 1 { "bar" } else { "bars" };
                let own: Vec<&str> = (self.project.tracks().iter().zip(tracks))
                    .filter(|(t, _)| row.plays(t.seq) != row.pattern)
                    .map(|(_, name)| name.as_str())
                    .collect();
                let own = match own.is_empty() {
                    true => String::new(),
                    false => format!(", its own {}", own.join(", ")),
                };
                format!("{} {name} ({} {bars}{own})", i + 1, row.bars)
            })
            .collect();
        match played.is_empty() {
            true => format!("Pattern {}. No section plays it.", self.name),
            false => format!("Pattern {}. Played in: {}.", self.name, played.join(", ")),
        }
    }

    /// What an edit is about, as an answer starts: `Pattern Groove`.
    pub fn head(&self) -> String {
        match self.section {
            Some((_, i)) => format!("Section {} {} only", i + 1, self.name),
            None => {
                let names: Vec<String> = self.played().into_iter().map(|(_, n, _)| n).collect();
                let heard = match names.len() {
                    0 | 1 => String::new(),
                    _ => format!(", in {}", names.join(", ")),
                };
                format!("Pattern {}{heard}", self.name)
            }
        }
    }

    /// Where `track` has its steps from when that is not the section's
    /// pattern, as ` (from Take 1)`.
    pub fn from(&self, track: BlockId) -> String {
        let other = Some(self.plays(track)).filter(|&id| id != self.pattern.id);
        let other = other.and_then(|id| self.project.pattern(id));
        other.map_or(String::new(), |p| format!(" (from {})", p.name))
    }

    /// The sections that play this pattern, but not for `track`.
    pub fn without(&self, track: BlockId) -> Vec<String> {
        if self.section.is_some() {
            return Vec::new();
        }
        let played = self.played().into_iter();
        played
            .filter(|(_, _, row)| row.plays(track) != row.pattern)
            .map(|(_, name, _)| name)
            .collect()
    }

    /// How many steps of what `track` plays here the song gets through,
    /// where it goes on longest; none where it never plays them.
    pub fn heard(&self, track: BlockId) -> Option<usize> {
        let steps = |song: &Song, row: &Row| bar(song, row) * row.bars as usize;
        if let Some((song, i)) = self.section {
            return Some(steps(song, &song.rows[i]));
        }
        let song = self.project.songs().first()?;
        let rows = song.rows.iter();
        rows.filter(|row| row.plays(track) == self.pattern.id)
            .map(|row| steps(song, row))
            .max()
    }

    /// The length of the longest track here.
    pub fn longest(&self) -> u32 {
        let tracks = self.project.tracks().iter();
        let lengths = tracks.filter_map(|t| Some(self.sequence(t.seq)?.length));
        lengths.max().unwrap_or(0)
    }

    /// Gives `track` these `steps` of a `length` here, and the pattern it plays them from
    /// now when that is a new one for it. A section that shares its pattern
    /// gets a copy for the track: what the others play stays.
    pub fn put(
        &self,
        track: BlockId,
        steps: Steps,
        length: u32,
    ) -> Result<(Command, Option<String>), Error> {
        let source = self.plays(track);
        let now = self.sequence(track);
        let grown = now.is_some_and(|s| s.length != length);
        let set = |pattern, steps| {
            let steps = Command::SetSteps {
                track,
                pattern,
                steps,
            };
            let length = Command::SetLength {
                track,
                pattern,
                length,
            };
            match grown {
                true => Command::Batch([length, steps].into()),
                false => steps,
            }
        };
        let same = !grown && now.is_some_and(|s| s.steps == steps);
        let Some((song, at)) = self.section.filter(|_| !same) else {
            return Ok((set(source, steps), None));
        };
        let others = |test: &dyn Fn(&Row) -> bool| {
            let songs = self.project.songs().iter();
            songs
                .flat_map(|s| s.rows.iter().enumerate().map(move |(i, r)| (s.id, i, r)))
                .any(|(s, i, row)| (s, i) != (song.id, at) && test(row))
        };
        if !others(&|row| row.plays(track) == source) {
            return Ok((set(source, steps), None));
        }
        // A pattern this section has to itself takes this track too.
        let own = song.rows[at].tracks.values().copied().find(|&id| {
            id != self.pattern.id
                && !others(&|row| row.pattern == id || row.tracks.values().any(|&p| p == id))
                && self.project.sequence(track, id) == self.sequence(track)
        });
        let mut commands = Vec::new();
        let pattern = match own {
            Some(id) => id,
            None => {
                let full = || Error::new(Code::Disabled, "There is no room for another pattern.");
                let (id, add) = copied(self.project, source).ok_or_else(full)?;
                commands.push(add);
                id
            }
        };
        let name = match (self.project.pattern(pattern), commands.first()) {
            (Some(own), _) => own.name.clone(),
            (None, Some(Command::AddPattern { name, .. })) => name.clone(),
            _ => pattern.0.to_string(),
        };
        let mut rows = song.rows.clone();
        rows[at].tracks.insert(track, pattern);
        commands.push(Command::SetRows {
            song: song.id,
            rows,
        });
        commands.push(set(pattern, steps));
        Ok((Command::Batch(commands), Some(name)))
    }
}
