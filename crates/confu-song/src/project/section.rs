//! A section of a song: a pattern played for some bars, with what is its own.

use super::*;

/// The most sixteenths a section lasts: [`MAX_BARS`] of 15/8.
pub const SECTION_STEPS: usize = MAX_BARS as usize * 30;

/// Most points the curves of [`FILL`] have in one song's sections.
pub const SONG_FILLS: usize = seq::SONG_FILLS;

/// A song row: a pattern played for some bars.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The pattern every track plays but those in `tracks`.
    pub pattern: PatternId,
    /// Length in bars of its signature, `1..=MAX_BARS`.
    pub bars: u32,
    /// Its own time signature; `None` follows the song's.
    pub signature: Option<Signature>,
    /// The tracks that play another pattern here.
    pub tracks: BTreeMap<BlockId, PatternId>,
    /// What it draws over the whole section, in sixteenths from its start: a
    /// curve here plays over the pattern's. Nothing empty is kept.
    pub curves: Curves,
}

impl Row {
    /// `bars` of `pattern`, with nothing of its own.
    pub fn new(pattern: PatternId, bars: u32) -> Self {
        Self {
            pattern,
            bars,
            signature: None,
            tracks: BTreeMap::new(),
            curves: Curves::new(),
        }
    }

    /// The pattern `track` plays.
    pub fn plays(&self, track: BlockId) -> PatternId {
        self.tracks.get(&track).copied().unwrap_or(self.pattern)
    }

    /// How long it plays in `song`, in ticks.
    pub fn ticks(&self, song: &Song) -> f64 {
        let signature = self.signature.unwrap_or(song.signature);
        f64::from(self.bars) * signature.bar_ticks()
    }

    /// Whether only the newest readers know all it holds.
    pub(crate) fn is_section(&self) -> bool {
        !self.tracks.is_empty() || !self.curves.is_empty()
    }
}

/// What a curve is drawn over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    /// The loop of a pattern, in its steps.
    Pattern(PatternId),
    /// A section of a song, by its row, in sixteenths.
    Section {
        /// The song.
        song: SongId,
        /// The row.
        row: usize,
    },
}

impl From<PatternId> for Span {
    fn from(pattern: PatternId) -> Self {
        Self::Pattern(pattern)
    }
}

impl Span {
    /// Where its last point has to come before.
    pub fn steps(self) -> usize {
        match self {
            Self::Pattern(_) => STEPS,
            Self::Section { .. } => SECTION_STEPS,
        }
    }
}

impl Project {
    /// The curves drawn over `span`, if the project has it.
    pub fn curves(&self, span: Span) -> Option<&Curves> {
        match span {
            Span::Pattern(id) => Some(&self.pattern(id)?.curves),
            Span::Section { song, row } => Some(&self.song(song)?.rows.get(row)?.curves),
        }
    }

    /// The curve of `block`'s `param` over `span`, if one is drawn.
    pub fn curve(&self, span: Span, block: BlockId, param: &str) -> Option<&Drawing> {
        self.curves(span)?.get(&block)?.get(param)
    }

    /// Those over `span`, to draw in.
    pub(crate) fn curves_mut(&mut self, span: Span) -> Option<&mut Curves> {
        match span {
            Span::Pattern(id) => {
                let pattern = self.patterns.iter_mut().find(|p| p.id == id)?;
                Some(&mut pattern.curves)
            }
            Span::Section { song, row } => {
                let song = self.songs.iter_mut().find(|s| s.id == song)?;
                Some(&mut song.rows.get_mut(row)?.curves)
            }
        }
    }

    /// Every pattern's and section's curves.
    pub(crate) fn drawn_mut(&mut self) -> impl Iterator<Item = &mut Curves> {
        let sections = self.songs.iter_mut().flat_map(|s| &mut s.rows);
        (self.patterns.iter_mut().map(|p| &mut p.curves)).chain(sections.map(|r| &mut r.curves))
    }

    /// Checks what `rows` have of their own, and fits their curves.
    pub(crate) fn check_sections(&self, rows: &mut [Row]) -> Result<(), String> {
        check_sections(rows, &self.patterns, &self.tracks, &self.topology)
    }
}

/// [`Project::check_sections`] while the project is still being read.
pub(super) fn check_sections(
    rows: &mut [Row],
    patterns: &[Pattern],
    tracks: &[Track],
    topology: &Topology,
) -> Result<(), String> {
    for row in rows.iter_mut() {
        for (track, pattern) in &row.tracks {
            if tracks.iter().all(|t| t.seq != *track) {
                return Err(format!("no track {track}"));
            }
            if patterns.iter().all(|p| p.id != *pattern) {
                return Err(format!("no pattern {pattern}"));
            }
        }
        for (&block, curves) in &mut row.curves {
            for (id, drawing) in curves {
                automation::admit(topology, block, id, drawing, SECTION_STEPS)?;
            }
        }
    }
    let fill = |row: &Row| Some(row.curves.get(&topology.mixer)?.get(FILL)?.points.len());
    if rows.iter().filter_map(fill).sum::<usize>() > SONG_FILLS {
        return Err(format!(
            "a song's sections draw at most {SONG_FILLS} points of `{FILL}`"
        ));
    }
    Ok(())
}
