//! Microtuning: which pitch each key plays, for a song or for one track.
//!
//! A tuning is a scale, one period of notes in cents above its first, and a
//! map from keys to its notes. Both come from the two text files in common
//! use, `.scl` and `.kbm`. The song keeps the numbers, not the files; the
//! engine gets a table of how far each of the 128 keys is off its pitch in
//! equal temperament, so recorded notes stay key numbers.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use alloc::{format, vec};

use confu_json::Value;

use crate::SongId;
use crate::error::ProjectError;
use crate::project::{Project, Reader, Track, check_name};
use crate::write::{self, int};

/// Longest name of a tuning, in characters.
pub const TUNING_NAME: usize = 120;
/// Most notes of a scale in one period.
pub const TUNING_NOTES: usize = 1024;
/// Keys a tuning maps.
pub const KEYS: usize = 128;
/// The furthest one note of a scale lies from its first, in cents.
pub const CENTS: f64 = 12_000.0;
/// The pitch the key [`MIDDLE`] has in equal temperament, in hertz.
const C4: f64 = 261.625_565_300_598_6;
const MIDDLE: u8 = 60;
/// The whole numbers of a map as saved, and the most each may be.
const COUNTS: [(&str, u32); 5] = [
    ("first", 127),
    ("last", 127),
    ("middle", 127),
    ("reference", 127),
    ("turn", TUNING_NOTES as u32),
];
/// How far off a key without a note is written: past every pitch, where the
/// engine plays nothing.
const SILENT: f64 = 1000.0;
/// The furthest a key sounds from the middle C, in octaves: some 1 Hz to
/// 67 kHz, as for a track's own pitch.
const REACH: f64 = 8.0;

/// Which pitch each key plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Tuning {
    /// What it is called, 1 to [`TUNING_NAME`] characters.
    pub name: String,
    /// The notes above the first in cents, the last one the period.
    pub cents: Vec<f64>,
    /// Which key plays which note.
    pub keys: Keys,
}

/// A keyboard map.
#[derive(Clone, Debug, PartialEq)]
pub struct Keys {
    /// The first and the last key it tunes; the others stay as they are.
    pub range: (u8, u8),
    /// The key of the scale's first note.
    pub middle: u8,
    /// The key whose pitch is known, and that pitch in hertz.
    pub reference: (u8, f64),
    /// The notes from one turn of the map to the next.
    pub turn: u16,
    /// The note each key plays from the middle up, over and over; `None`
    /// plays nothing. Empty: every key plays the next note.
    pub notes: Vec<Option<u16>>,
}

impl Default for Keys {
    /// Every key plays the next note, from the middle C up.
    fn default() -> Self {
        Self {
            range: (0, 127),
            middle: MIDDLE,
            reference: (MIDDLE, C4),
            turn: 0,
            notes: Vec::new(),
        }
    }
}

impl Tuning {
    /// Reads a scale file and, if there is one, a keyboard map. A scale that
    /// has no name of its own takes `name`.
    pub fn read(name: &str, scl: &str, kbm: Option<&str>) -> Result<Self, String> {
        let mut lines = lines(scl);
        let title: String = (lines.next().ok_or("the scale file is empty")?.1)
            .chars()
            .filter(|c| !c.is_control())
            .take(TUNING_NAME)
            .collect();
        let title = if title.is_empty() { name } else { &title };
        let count: usize = whole(lines.next().ok_or("the scale file has no notes")?)?;
        let cents = (lines.by_ref().take(count))
            .map(interval)
            .collect::<Result<Vec<_>, _>>()?;
        if cents.len() < count {
            return Err(format!("{count} notes promised, {} found", cents.len()));
        }
        let tuning = Self {
            name: title.to_owned(),
            cents,
            keys: kbm.map_or_else(|| Ok(Keys::default()), Keys::read)?,
        };
        tuning.check()?;
        Ok(tuning)
    }

    /// Checks that every key has a pitch or none.
    pub(crate) fn check(&self) -> Result<(), String> {
        check_name(&self.name, TUNING_NAME)?;
        if !(1..=TUNING_NOTES).contains(&self.cents.len())
            || !self.cents.iter().all(|c| (-CENTS..=CENTS).contains(c))
        {
            return Err(format!(
                "a scale has 1 to {TUNING_NOTES} notes, at most {CENTS} cents off its first"
            ));
        }
        let Keys {
            range: (first, last),
            middle,
            reference: (key, hertz),
            turn,
            notes,
        } = &self.keys;
        let most = TUNING_NOTES as u16;
        if first > last || [last, middle, key].iter().any(|&&k| usize::from(k) >= KEYS) {
            return Err("a key is 0 to 127, the first below the last".into());
        }
        if notes.len() > KEYS || *turn > most || notes.iter().flatten().any(|&n| n > most) {
            return Err(format!("a map has up to {KEYS} keys, a note up to {most}"));
        }
        if !(1.0..=20_000.0).contains(hertz) {
            return Err("the known pitch is 1 to 20000 Hz".into());
        }
        if self.above(*key).is_none() {
            return Err(format!("key {key} has the known pitch but no note"));
        }
        Ok(())
    }

    /// How far note `n` lies above the scale's first, in cents.
    fn note(&self, n: i32) -> f64 {
        let len = self.cents.len() as i32;
        let (period, at) = (n.div_euclid(len), n.rem_euclid(len) as usize);
        let within = at.checked_sub(1).map_or(0.0, |i| self.cents[i]);
        f64::from(period) * self.cents[self.cents.len() - 1] + within
    }

    /// How far `key` lies above the middle key, in cents.
    fn above(&self, key: u8) -> Option<f64> {
        let keys = &self.keys;
        let up = i32::from(key) - i32::from(keys.middle);
        let len = keys.notes.len() as i32;
        if len == 0 {
            return Some(self.note(up));
        }
        let note = keys.notes[up.rem_euclid(len) as usize]?;
        let turns = f64::from(up.div_euclid(len));
        Some(turns * self.note(keys.turn.into()) + self.note(note.into()))
    }

    /// How far each key is off its pitch in equal temperament, in octaves.
    pub(crate) fn table(&self) -> Vec<f64> {
        let (key, hertz) = self.keys.reference;
        let known = octaves(hertz / C4) - self.above(key).unwrap_or(0.0) / 1200.0;
        let (first, last) = self.keys.range;
        let off = |key: u8| {
            if !(first..=last).contains(&key) {
                return 0.0;
            }
            let equal = (f64::from(key) - f64::from(MIDDLE)) / 12.0;
            let pitch = self.above(key).map(|cents| known + cents / 1200.0);
            let heard = pitch.filter(|pitch| pitch.abs() <= REACH);
            heard.map_or(SILENT, |pitch| pitch - equal)
        };
        (0..KEYS as u8).map(off).collect()
    }

    /// As saved.
    pub fn to_value(&self) -> Value {
        let mut fields = vec![
            ("name", Value::from(self.name.as_str())),
            (
                "cents",
                Value::Array(self.cents.iter().map(|&c| Value::Number(c)).collect()),
            ),
        ];
        if self.keys != Keys::default() {
            let k = &self.keys;
            let of = [k.range.0, k.range.1, k.middle, k.reference.0].map(u16::from);
            let counts = of.into_iter().chain([k.turn]);
            let named = |((name, _), n)| (name, int(n));
            let mut keys: Vec<_> = COUNTS.into_iter().zip(counts).map(named).collect();
            let note = |n: &Option<u16>| n.map_or(Value::Null, int);
            keys.push(("hertz", Value::Number(k.reference.1)));
            keys.push(("notes", Value::Array(k.notes.iter().map(note).collect())));
            fields.push(("keys", write::object(keys)));
        }
        write::object(fields)
    }
}

impl Keys {
    /// Sets the numbers named in [`COUNTS`].
    fn set(&mut self, [first, last, middle, reference, turn]: [u16; 5]) {
        self.range = (first as u8, last as u8);
        self.middle = middle as u8;
        self.reference.0 = reference as u8;
        self.turn = turn;
    }

    /// Reads a keyboard map file.
    fn read(kbm: &str) -> Result<Self, String> {
        let mut lines = lines(kbm);
        let mut next = || lines.next().ok_or("the keyboard map ends too early");
        let len: usize = whole(next()?)?;
        let range = (whole(next()?)?, whole(next()?)?);
        let (middle, key) = (whole(next()?)?, whole(next()?)?);
        let (at, hertz) = next()?;
        let hertz = hertz.parse().map_err(|_| wrong(at, hertz))?;
        // A map of every key in turn may leave this out.
        let turn = lines.next().map_or(Ok(0), whole)?;
        if len > KEYS {
            return Err(format!("a map has up to {KEYS} keys"));
        }
        let mut notes = (lines.take(len))
            .map(|(at, word)| match word {
                "x" | "X" => Ok(None),
                _ => whole((at, word)).map(Some),
            })
            .collect::<Result<Vec<_>, _>>()?;
        // Keys left out at the end play nothing.
        notes.resize(len, None);
        Ok(Self {
            range,
            middle,
            reference: (key, hertz),
            turn: if len == 0 { 0 } else { turn },
            notes,
        })
    }
}

/// The lines of a file that say something, with their numbers: the first in
/// full, of the others the first word.
fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    (text.lines().enumerate())
        .filter(|(_, line)| !line.starts_with('!'))
        .enumerate()
        .map(|(i, (at, line))| match i {
            0 => (at + 1, line.trim()),
            _ => (at + 1, line.split_whitespace().next().unwrap_or("")),
        })
}

fn wrong(at: usize, word: &str) -> String {
    let word: String = word.chars().take(24).collect();
    format!("line {at}: `{word}` is no number that fits there")
}

/// A whole number; a map's first line may say more after it.
fn whole<T: core::str::FromStr>((at, line): (usize, &str)) -> Result<T, String> {
    let word = line.split_whitespace().next().unwrap_or("");
    word.parse().map_err(|_| wrong(at, word))
}

/// A note of a scale file: cents with a point, else a ratio.
fn interval((at, word): (usize, &str)) -> Result<f64, String> {
    let bad = || wrong(at, word);
    if word.contains('.') {
        return word.parse().map_err(|_| bad());
    }
    let (over, under) = word.split_once('/').unwrap_or((word, "1"));
    let part = |digits: &str| match digits.parse::<u64>() {
        Ok(n) if n > 0 => Ok(n as f64),
        _ => Err(bad()),
    };
    Ok(1200.0 * octaves(part(over)? / part(under)?))
}

impl Project {
    /// What tunes `track` in `song`: its own tuning, else the song's.
    pub fn tuning<'a>(&'a self, song: SongId, track: &'a Track) -> Option<&'a Tuning> {
        let own = track.tuning.as_deref();
        own.or_else(|| self.song(song).and_then(|s| s.tuning.as_deref()))
    }

    /// The key whose pitch on `track` in `song` lies nearest to `hertz`, and
    /// how far above that pitch it is, in cents.
    pub fn nearest_key(&self, song: SongId, track: &Track, hertz: f64) -> Option<(u8, f64)> {
        let heard = octaves(hertz / C4);
        let table = self.tuning(song, track).map(Tuning::table);
        let above = |key: u8| {
            let off = table.as_ref().map_or(0.0, |t| t[usize::from(key)]);
            let pitch = (f64::from(key) - f64::from(MIDDLE)) / 12.0 + off;
            (key, (heard - pitch) * 1200.0)
        };
        (0..KEYS as u8)
            .map(above)
            .filter(|(_, cents)| cents.abs() <= CENTS)
            .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
    }
}

impl Reader<'_> {
    /// The tuning told here, if any: applying the command checks it.
    pub fn tuning(&self) -> Result<Option<Arc<Tuning>>, ProjectError> {
        let Some(r) = self.optional("tuning") else {
            return Ok(None);
        };
        let mut cents = Vec::new();
        for note in r.field("cents")?.items()? {
            cents.push(note.number()?);
        }
        let mut keys = Keys::default();
        if let Some(k) = r.optional("keys") {
            let mut counts = [0; 5];
            for (count, (name, most)) in counts.iter_mut().zip(COUNTS) {
                *count = k.field(name)?.integer_in(0, most)? as u16;
            }
            keys.set(counts);
            keys.reference.1 = k.field("hertz")?.number()?;
            for note in k.field("notes")?.items()? {
                let note = note.non_null().map(|n| n.integer_in(0, COUNTS[4].1));
                keys.notes.push(note.transpose()?.map(|n| n as u16));
            }
        }
        Ok(Some(Arc::new(Tuning {
            name: r.field("name")?.string()?.to_owned(),
            cents,
            keys,
        })))
    }
}

/// Checks a tuning, if there is one.
pub(crate) fn check(tuning: Option<&Tuning>) -> Result<(), String> {
    tuning.map_or(Ok(()), Tuning::check)
}

/// How many octaves a ratio of two pitches spans.
fn octaves(ratio: f64) -> f64 {
    libm::log(ratio) / core::f64::consts::LN_2
}
