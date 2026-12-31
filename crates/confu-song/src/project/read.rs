//! The reader: a JSON value and its document, for errors that say where.

use super::*;
use crate::dice::Dice;

/// A JSON value in its document, for errors that say where. The path is
/// looked up once there is an error: a song has thousands of values, read
/// after every edit. Migrations read older saves with it, so their errors
/// name paths too.
#[derive(Clone, Copy)]
pub struct Reader<'a> {
    /// The value read.
    pub value: &'a Value,
    /// The document, which holds the value.
    root: &'a Value,
    /// Where a strict read records each value it reaches.
    seen: Option<&'a RefCell<Vec<usize>>>,
}

/// A value's identity within its document.
fn address(value: &Value) -> usize {
    core::ptr::from_ref(value).addr()
}

/// The path from `value` to the one at `wanted`, innermost segment first;
/// empty when that is `value` itself.
fn path_to(value: &Value, wanted: usize) -> Option<Vec<String>> {
    if address(value) == wanted {
        return Some(vec![]);
    }
    let (mut path, last) = match value {
        Value::Object(fields) => fields
            .iter()
            .find_map(|(key, v)| path_to(v, wanted).map(|path| (path, key.clone()))),
        Value::Array(items) => (items.iter().enumerate())
            .find_map(|(i, v)| path_to(v, wanted).map(|path| (path, i.to_string()))),
        _ => None,
    }?;
    path.push(last);
    Some(path)
}

/// The path to the first object key under `value` whose value no reader
/// reached, innermost segment first.
fn unread(value: &Value, seen: &[usize]) -> Option<Vec<String>> {
    let mut path = match value {
        Value::Object(fields) => fields.iter().find_map(|(key, v)| {
            if seen.binary_search(&address(v)).is_err() {
                return Some((vec![], key.clone()));
            }
            unread(v, seen).map(|path| (path, key.clone()))
        }),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .find_map(|(i, v)| unread(v, seen).map(|path| (path, i.to_string()))),
        _ => None,
    }?;
    path.0.push(path.1);
    Some(path.0)
}

impl<'a> Reader<'a> {
    /// A boolean.
    pub fn boolean(&self) -> Result<bool, ProjectError> {
        match self.value {
            Value::Bool(b) => Ok(*b),
            _ => Err(self.error("expected a boolean")),
        }
    }

    /// The document root.
    pub fn root(value: &'a Value) -> Self {
        Self {
            value,
            root: value,
            seen: None,
        }
    }

    /// Reads `value` with `read`, then refuses it if it holds a key that
    /// `read` never looked at: a strict read accepts nothing it would
    /// silently drop, at any depth. A duplicate key never gets this far;
    /// the parser refuses it.
    pub fn strict<T>(
        value: &Value,
        read: impl FnOnce(&Reader<'_>) -> Result<T, ProjectError>,
    ) -> Result<T, ProjectError> {
        let seen = RefCell::new(Vec::new());
        let out = read(&Reader {
            value,
            root: value,
            seen: Some(&seen),
        })?;
        let mut seen = seen.into_inner();
        confu_json::few::sort(&mut seen);
        match unread(value, &seen) {
            None => Ok(out),
            Some(mut path) => {
                path.reverse();
                Err(schema(path.join("."), "unexpected key"))
            }
        }
    }

    /// The reader of `value`, which this one's holds.
    pub(crate) fn child(&self, value: &'a Value) -> Self {
        if let Some(seen) = self.seen {
            seen.borrow_mut().push(address(value));
        }
        Self { value, ..*self }
    }

    /// Where this value is in its document; empty for all of it.
    fn path(&self) -> String {
        let mut path = path_to(self.root, address(self.value)).unwrap_or_default();
        path.reverse();
        path.join(".")
    }

    /// This value as it is, everything under it counted as read.
    pub fn keep(&self) -> Value {
        fn mark(value: &Value, seen: &mut Vec<usize>) {
            seen.push(address(value));
            match value {
                Value::Object(fields) => fields.iter().for_each(|(_, v)| mark(v, seen)),
                Value::Array(items) => items.iter().for_each(|v| mark(v, seen)),
                _ => {}
            }
        }
        if let Some(seen) = self.seen {
            mark(self.value, &mut seen.borrow_mut());
        }
        self.value.clone()
    }

    /// A schema error at this path.
    pub fn error(&self, message: &str) -> ProjectError {
        let mut path = self.path();
        if path.is_empty() {
            path.push_str("(root)");
        }
        schema(path, message)
    }

    /// The value at this path lies outside its range.
    pub fn out_of_range(&self, message: &str) -> ProjectError {
        ProjectError::OutOfRange {
            path: self.path(),
            message: message.into(),
        }
    }

    /// A required field of an object.
    pub fn field(&self, key: &str) -> Result<Self, ProjectError> {
        match self.value {
            Value::Object(_) => self
                .value
                .get(key)
                .map(|v| self.child(v))
                .ok_or_else(|| self.error(&format!("missing `{key}`"))),
            _ => Err(self.error("expected an object")),
        }
    }

    /// An optional field of an object; `null` reads as absent.
    pub fn optional(&self, key: &str) -> Option<Self> {
        self.value
            .get(key)
            .map(|v| self.child(v))
            .filter(|r| !matches!(r.value, Value::Null))
    }

    /// This value, unless it is `null`.
    pub fn non_null(&self) -> Option<Self> {
        (!matches!(self.value, Value::Null)).then_some(*self)
    }

    /// The items of an array.
    pub fn items(&self) -> Result<Vec<Self>, ProjectError> {
        let items = self
            .value
            .as_array()
            .ok_or_else(|| self.error("expected an array"))?;
        Ok(items.iter().map(|v| self.child(v)).collect())
    }

    /// A number.
    pub fn number(&self) -> Result<f64, ProjectError> {
        self.value
            .as_f64()
            .ok_or_else(|| self.error("expected a number"))
    }

    /// A number within `min..=max`.
    pub fn number_in(&self, min: f64, max: f64) -> Result<f64, ProjectError> {
        let n = self.number()?;
        if (min..=max).contains(&n) {
            Ok(n)
        } else {
            Err(self.error(&format!("{n} outside {min}..={max}")))
        }
    }

    /// A whole number of semitones, `-127..=127`.
    pub fn semitones(&self) -> Result<i32, ProjectError> {
        let n = self.number()?;
        if n.fract() == 0.0 && (-127.0..=127.0).contains(&n) {
            Ok(n as i32)
        } else {
            Err(self.error(&format!("{n} is not a whole semitone in -127..=127")))
        }
    }

    /// A whole number within `min..=max`.
    pub fn integer_in(&self, min: u32, max: u32) -> Result<u32, ProjectError> {
        let n = self.number()?;
        if n.fract() == 0.0 && n >= f64::from(min) && n <= f64::from(max) {
            Ok(n as u32)
        } else {
            Err(self.error(&format!("{n} is not an integer in {min}..={max}")))
        }
    }

    /// An index below `len`.
    pub fn index(&self, len: usize) -> Result<u32, ProjectError> {
        let max = u32::try_from(len).unwrap_or(u32::MAX).saturating_sub(1);
        self.integer_in(0, max)
    }

    /// A string.
    pub fn string(&self) -> Result<&'a str, ProjectError> {
        self.value
            .as_str()
            .ok_or_else(|| self.error("expected a string"))
    }

    /// A sample reference.
    pub fn sample_ref(&self) -> Result<SampleRef, ProjectError> {
        Ok(SampleRef {
            hash: self.field("hash")?.string()?.to_owned(),
            name: self.field("name")?.string()?.to_owned(),
            bytes: self.field("bytes")?.integer_in(0, u32::MAX)? as usize,
        })
    }

    /// A sound.
    pub fn sound(&self) -> Result<Sound, ProjectError> {
        let region = |r: &Self| {
            let whole = |key| {
                r.optional(key)
                    .map(|v| v.integer_in(0, u32::MAX))
                    .transpose()
            };
            let number = |key| r.optional(key).map(|v| v.number()).transpose();
            Ok(Region {
                pad: whole("pad")?,
                recording: r.field("recording")?.integer_in(0, u32::MAX)?,
                start: whole("start")?.unwrap_or(0),
                end: whole("end")?,
                tune: number("tune")?.unwrap_or(0.0),
                gain: number("gain")?.unwrap_or(1.0),
            })
        };
        let regions = self.field("regions")?.items()?;
        Ok(Sound {
            name: self.field("name")?.string()?.to_owned(),
            regions: regions.iter().map(region).collect::<Result<_, _>>()?,
        })
    }

    /// The knob an entry names.
    pub fn knob(&self) -> Result<Knob, ProjectError> {
        let own = |key, min, max: u8| {
            let number = self.field(key)?.integer_in(min, u32::from(max))?;
            Ok(number as u8)
        };
        Ok(Knob {
            channel: own("channel", 1, MIDI_CHANNELS)?,
            controller: own("controller", 0, CONTROLLERS - 1)?,
        })
    }

    /// What an entry's knob turns.
    pub fn turned(&self) -> Result<Turned, ProjectError> {
        Ok(Turned {
            block: self.optional("block").map(|b| b.block_id()).transpose()?,
            param: self.field("param")?.string()?.to_owned(),
        })
    }

    /// A block ID.
    pub fn block_id(&self) -> Result<BlockId, ProjectError> {
        self.integer_in(0, u32::MAX)
    }

    /// A routing block.
    pub fn block(&self) -> Result<Block, ProjectError> {
        let module = self.field("module")?;
        let desc =
            registered(module.string()?).ok_or_else(|| module.error("unknown module type"))?;
        self.block_of(desc.id)
    }

    /// An insert in a stored song: a module this build doesn't know becomes
    /// a [`MISSING`] stand-in that remembers it.
    fn insert(&self, missing: &RefCell<BTreeMap<BlockId, String>>) -> Result<Block, ProjectError> {
        let module = self.field("module")?;
        let id = module.string()?;
        if registered(id).is_some() {
            return self.block();
        }
        if id == MISSING.id || id.is_empty() {
            return Err(module.error("unknown module type"));
        }
        let block = self.block_of(MISSING.id)?;
        missing.borrow_mut().insert(block.id, id.to_owned());
        Ok(block)
    }

    fn block_of(&self, module: &'static str) -> Result<Block, ProjectError> {
        let mut block = Block::new(self.field("id")?.block_id()?, module);
        if let Some(bypass) = self.optional("bypass") {
            block.bypass = bypass.boolean()?;
        }
        if let Some(trails) = self.optional("trails") {
            block.trails = trails.boolean()?;
        }
        block.key = self.optional("key").map(|k| k.key_source()).transpose()?;
        Ok(block)
    }

    /// What a pedal follows: one of its three kinds.
    pub fn key_source(&self) -> Result<KeySource, ProjectError> {
        if let Some(track) = self.optional("notes") {
            Ok(KeySource::Notes(track.block_id()?))
        } else if let Some(track) = self.optional("sound") {
            Ok(KeySource::Sound(track.block_id()?))
        } else if let Some(send) = self.optional("return") {
            let send = send.index(crate::topology::MAX_RETURNS)?;
            Ok(KeySource::Return(send as usize))
        } else {
            Err(self.error("expected notes, sound or return"))
        }
    }

    pub(super) fn topology(&self) -> Result<Topology, ProjectError> {
        let missing = RefCell::new(BTreeMap::new());
        let effects = |r: Self| {
            r.items()?
                .iter()
                .map(|e| e.insert(&missing))
                .collect::<Result<Vec<_>, _>>()
        };
        let returns = self
            .field("returns")?
            .items()?
            .iter()
            .map(|r| {
                Ok(Return {
                    send: r.field("send")?.index(crate::topology::MAX_RETURNS)? as usize,
                    effects: effects(r.field("effects")?)?,
                })
            })
            .collect::<Result<_, ProjectError>>()?;
        let voices = self
            .field("voices")?
            .items()?
            .iter()
            .map(|v| v.voice_with(|e| e.insert(&missing)))
            .collect::<Result<_, _>>()?;
        Ok(Topology {
            voices,
            mixer: self.field("mixer")?.block_id()?,
            returns,
            bus: self.field("bus")?.block_id()?,
            limiter: self.field("limiter")?.block_id()?,
            master: effects(self.field("master")?)?,
            groups: match self.optional("groups") {
                None => Vec::new(),
                Some(groups) => groups
                    .items()?
                    .iter()
                    .map(|g| {
                        Ok(Group {
                            strip: g.field("strip")?.block()?,
                            name: g.field("name")?.string()?.to_owned(),
                            effects: effects(g.field("effects")?)?,
                            swing: g.own_swing()?,
                        })
                    })
                    .collect::<Result<_, ProjectError>>()?,
            },
            // Written only when there are some.
            modulators: self.list("modulators", Self::modulator)?,
            routes: self.list("routes", Self::route)?,
            missing: missing.into_inner(),
        })
    }

    /// The items of an optional array, each read by `item`; absent is none.
    fn list<T>(
        &self,
        key: &str,
        item: impl Fn(&Self) -> Result<T, ProjectError>,
    ) -> Result<Vec<T>, ProjectError> {
        match self.optional(key) {
            None => Ok(Vec::new()),
            Some(list) => list.items()?.iter().map(item).collect(),
        }
    }

    pub(super) fn track(&self, topology: &Topology) -> Result<Track, ProjectError> {
        let r = self;
        let instrument = r.field("instrument")?;
        let target = instrument.block_id()?;
        let target_type = topology
            .voice(target)
            .ok_or_else(|| instrument.error("unknown instrument block"))?
            .instrument
            .module;
        let mut track = r.empty_track()?;
        track.target_type = target_type;
        if let Some(colour) = r.optional("colour") {
            let named = colour.string()?;
            check_colour(named).map_err(|m| colour.error(&m))?;
            track.colour = Some(named.to_owned());
        }
        if let Some(channel) = r.optional("midiChannel") {
            track.midi_channel = Some(channel.midi_channel()?);
        }
        if let Some(input) = r.optional("input") {
            let read = input.input()?;
            read.check().map_err(|m| input.error(&m))?;
            track.input = Some(read);
        }
        track.swing = r.own_swing()?;
        if let Some(cents) = r.optional("fine") {
            track.fine = cents.number_in(-FINE, FINE)?;
        }
        track.tuning = r.tuning()?;
        if let Some(stick) = r.optional("stick") {
            let read = stick.stick()?;
            track.check_stick(&read).map_err(|m| stick.error(&m))?;
            track.stick = Some(read);
        }
        Ok(track)
    }

    /// A track's or a group's own swing; written only when it has some.
    fn own_swing(&self) -> Result<f64, ProjectError> {
        self.optional("swing")
            .map_or(Ok(0.0), |swing| swing.number_in(0.0, 1.0))
    }

    /// What swing leans on.
    pub fn swing_grid(&self) -> Result<SwingGrid, ProjectError> {
        SwingGrid::from_note(self.integer_in(8, 16)?).ok_or_else(|| self.error("expected 8 or 16"))
    }

    /// A claimed MIDI channel.
    pub fn midi_channel(&self) -> Result<u8, ProjectError> {
        Ok(self.integer_in(1, u32::from(MIDI_CHANNELS))? as u8)
    }

    /// A track's audio input: `[n]` or `[left, right]`. A pair of one
    /// input is refused where the song is checked ([`Input::check`]).
    pub fn input(&self) -> Result<Input, ProjectError> {
        let n = |r: &Reader<'_>| Ok(r.integer_in(1, u32::from(INPUTS))? as u8);
        match self.items()?.as_slice() {
            [mono] => Ok(Input::Mono(n(mono)?)),
            [left, right] => Ok(Input::Stereo(n(left)?, n(right)?)),
            _ => Err(self.error("expected one input or two")),
        }
    }

    /// A track as a command brings it: no colour.
    pub fn empty_track(&self) -> Result<Track, ProjectError> {
        Ok(Track::empty(
            self.field("id")?.block_id()?,
            self.field("name")?.string()?.to_owned(),
            self.field("instrument")?.block_id()?,
            self.track_kind()?,
        ))
    }

    /// A track kind.
    pub fn track_kind(&self) -> Result<TrackKind, ProjectError> {
        Ok(match self.field("kind")?.string()? {
            "drum" => TrackKind::Drum {
                note: self.field("note")?.integer_in(0, 127)?,
            },
            "melodic" => TrackKind::Melodic {
                root: self.field("root")?.number_in(-8.0, 8.0)?,
                rows: {
                    let rows: Vec<f64> = self
                        .field("rows")?
                        .items()?
                        .iter()
                        .map(|x| x.number_in(-128.0, 128.0))
                        .collect::<Result<_, _>>()?;
                    if rows.is_empty() {
                        return Err(self.field("rows")?.error("needs at least one row"));
                    }
                    rows
                },
                gate: self
                    .field("gate")?
                    .number_in(NOTE_LENGTH.0, NOTE_LENGTH.1)?,
            },
            "kit" => TrackKind::Kit,
            _ => return Err(self.field("kind")?.error("expected drum, melodic or kit")),
        })
    }

    /// 1 to [`STEPS`] steps, `null` for empty, each checked against
    /// `track` when given. All `null` allocates nothing.
    pub fn steps(&self, track: Option<&Track>) -> Result<Steps, ProjectError> {
        let items = self.items()?;
        if items.is_empty() || items.len() > STEPS {
            return Err(self.error(&format!("expected 1 to {STEPS} steps")));
        }
        let mut steps = Steps::default();
        for (i, reader) in items.iter().enumerate() {
            if let Some(reader) = reader.non_null() {
                let step = reader.step()?;
                if let Some(track) = track {
                    Project::check_step(track, &step).map_err(|m| reader.error(&m))?;
                }
                steps[i] = Some(step);
            }
        }
        Ok(steps)
    }

    /// A display name of 1 to `max` characters.
    pub fn name(&self, max: usize) -> Result<String, ProjectError> {
        let name = self.string()?;
        check_name(name, max).map_err(|m| self.error(&m))?;
        Ok(name.to_owned())
    }

    /// One track's sequence: its steps checked against `track`.
    pub fn sequence(&self, track: &Track) -> Result<Sequence, ProjectError> {
        Ok(Sequence {
            length: self.field("length")?.integer_in(1, STEPS as u32)?,
            steps: self.field("steps")?.steps(Some(track))?,
            dice: (self.optional("dice")).map_or(Ok(Dice::default()), |r| r.dice())?,
        })
    }

    /// Curves, block → param → points, within `steps` on what `topology` has;
    /// their shape alone without one.
    fn curves(&self, topology: Option<&Topology>, steps: usize) -> Result<Curves, ProjectError> {
        let mut out = Curves::new();
        self.each(|r, block, id| {
            let mut drawing = automation::read_curve(r)?;
            if let Some(topology) = topology {
                automation::admit(topology, block, id, &mut drawing, steps)
                    .map_err(|m| r.error(&m))?;
            }
            out.entry(block).or_default().insert(id.to_owned(), drawing);
            Ok(())
        })?;
        Ok(out)
    }

    /// The pattern bank: 1 to [`MAX_PATTERNS`] patterns with unique IDs,
    /// each holding a sequence for every one of `tracks` (a track the save
    /// leaves out plays the default), and curves on what `topology` has.
    pub(super) fn patterns(
        &self,
        tracks: &[Track],
        topology: &Topology,
    ) -> Result<Vec<Pattern>, ProjectError> {
        let items = self.items()?;
        if items.is_empty() || items.len() > MAX_PATTERNS {
            return Err(self.error(&format!("expected 1 to {MAX_PATTERNS} patterns")));
        }
        let mut patterns: Vec<Pattern> = Vec::with_capacity(items.len());
        for p in &items {
            let id = p.field("id")?;
            let pattern_id = PatternId(id.index(MAX_PATTERNS)?);
            if patterns.iter().any(|other| other.id == pattern_id) {
                return Err(id.error("duplicate pattern ID"));
            }
            let mut sequences = BTreeMap::new();
            for entry in p.field("tracks")?.items()? {
                let key = entry.field("track")?;
                let seq = key.block_id()?;
                let track = tracks
                    .iter()
                    .find(|t| t.seq == seq)
                    .ok_or_else(|| key.error("unknown track"))?;
                if sequences
                    .last_key_value()
                    .is_some_and(|(&last, _)| last >= seq)
                {
                    return Err(key.error("tracks must be unique and in ascending ID order"));
                }
                sequences.insert(seq, entry.sequence(track)?);
            }
            for track in tracks {
                sequences.entry(track.seq).or_default();
            }
            // Written only by a pattern that draws one.
            let curves = (p.optional("curves")).map_or(Ok(Curves::new()), |curves| {
                curves.curves(Some(topology), STEPS)
            })?;
            patterns.push(Pattern {
                id: pattern_id,
                name: p.field("name")?.name(PATTERN_NAME)?,
                tracks: sequences,
                curves,
            });
        }
        Ok(patterns)
    }

    /// A time signature, as `3/4`.
    pub fn signature(&self) -> Result<Signature, ProjectError> {
        let text = self.string()?;
        Signature::all()
            .find(|s| s.to_string() == text)
            .ok_or_else(|| self.error("expected a time signature, 2/4 to 7/4 or 4/8 to 15/8"))
    }

    /// Song rows, each naming one of `patterns`; what they have of their own
    /// is [`section::check_sections`]' to check.
    pub fn rows(&self, patterns: Option<&[Pattern]>) -> Result<Vec<Row>, ProjectError> {
        let items = self.items()?;
        if items.len() > SONG_ROWS {
            return Err(self.error(&format!("more than {SONG_ROWS} rows")));
        }
        items
            .iter()
            .map(|row| {
                let pattern = row.field("pattern")?;
                let id = PatternId(pattern.index(MAX_PATTERNS)?);
                if patterns.is_some_and(|all| all.iter().all(|p| p.id != id)) {
                    return Err(pattern.error("unknown pattern"));
                }
                let mut tracks = BTreeMap::new();
                if let Some(own) = row.optional("tracks") {
                    let fields = own.value.as_object();
                    for (key, pattern) in fields.ok_or_else(|| own.error("expected an object"))? {
                        let pattern = own.child(pattern);
                        let track = (key.parse()).map_err(|_| pattern.error("not a track ID"))?;
                        tracks.insert(track, PatternId(pattern.index(MAX_PATTERNS)?));
                    }
                }
                Ok(Row {
                    pattern: id,
                    bars: row.field("bars")?.integer_in(1, MAX_BARS)?,
                    signature: (row.optional("signature"))
                        .map(|s| s.signature())
                        .transpose()?,
                    tracks,
                    curves: (row.optional("curves"))
                        .map_or(Ok(Curves::new()), |c| c.curves(None, SECTION_STEPS))?,
                })
            })
            .collect()
    }

    /// The songs: 1 to [`MAX_SONGS`] with unique IDs.
    pub(super) fn songs(
        &self,
        patterns: &[Pattern],
        tracks: &[Track],
        topology: &Topology,
    ) -> Result<Vec<Song>, ProjectError> {
        let items = self.items()?;
        if items.is_empty() || items.len() > MAX_SONGS {
            return Err(self.error(&format!("expected 1 to {MAX_SONGS} songs")));
        }
        let mut songs: Vec<Song> = Vec::with_capacity(items.len());
        for s in &items {
            let id = s.field("id")?;
            let song_id = SongId(id.index(MAX_SONGS)?);
            if songs.iter().any(|other| other.id == song_id) {
                return Err(id.error("duplicate song ID"));
            }
            let of = s.field("rows")?;
            let mut rows = of.rows(Some(patterns))?;
            section::check_sections(&mut rows, patterns, tracks, topology)
                .map_err(|m| of.error(&m))?;
            let tuning = s.tuning()?;
            crate::tuning::check(tuning.as_deref()).map_err(|m| s.error(&m))?;
            songs.push(Song {
                id: song_id,
                name: s.field("name")?.name(SONG_NAME)?,
                tempo: s.field("tempo")?.tempo()?,
                swing: s.field("swing")?.number_in(0.0, 1.0)?,
                grid: s
                    .optional("swingGrid")
                    .map_or(Ok(SwingGrid::default()), |grid| grid.swing_grid())?,
                signature: s
                    .optional("signature")
                    .map_or(Ok(Signature::COMMON), |s| s.signature())?,
                scale: s.optional("scale").map(|s| s.scale()).transpose()?,
                tuning,
                rows,
            });
        }
        Ok(songs)
    }

    /// A tempo within [`TEMPO_RANGE`].
    pub fn tempo(&self) -> Result<f64, ProjectError> {
        self.number_in(TEMPO_RANGE.0, TEMPO_RANGE.1)
    }

    /// A bar's steps or a page of them, 1 to [`PAGE_STEPS`], `null` for
    /// empty.
    pub fn bar(&self) -> Result<Box<[Option<Step>]>, ProjectError> {
        let steps = self.items()?;
        if !(1..=PAGE_STEPS).contains(&steps.len()) {
            return Err(self.error(&format!("expected 1 to {PAGE_STEPS} steps")));
        }
        let step = |step: &Self| step.non_null().map(|s| s.step()).transpose();
        steps.iter().map(step).collect()
    }

    /// A voice chain.
    pub fn voice(&self) -> Result<Voice, ProjectError> {
        self.voice_with(Self::block)
    }

    fn voice_with(
        &self,
        effect: impl Fn(&Self) -> Result<Block, ProjectError>,
    ) -> Result<Voice, ProjectError> {
        Ok(Voice {
            channel: self
                .field("channel")?
                .index(confu_modules::mixer::CHANNELS)? as usize,
            instrument: {
                let instrument = self.field("instrument")?;
                let block = instrument.block()?;
                if block.bypass {
                    return Err(instrument.error("only inserts can be bypassed"));
                }
                block
            },
            effects: self
                .field("effects")?
                .items()?
                .iter()
                .map(effect)
                .collect::<Result<_, _>>()?,
            group: self.optional("group").map(|g| g.block_id()).transpose()?,
        })
    }

    /// A step.
    pub fn step(&self) -> Result<Step, ProjectError> {
        let locks = self.field("locks")?;
        let fields = locks
            .value
            .as_object()
            .ok_or_else(|| locks.error("expected an object"))?;
        Ok(Step {
            velocity: self.field("velocity")?.number()?,
            accent: match self.optional("accent") {
                None => false,
                Some(reader) => match reader.value {
                    Value::Bool(value) => *value,
                    _ => return Err(reader.error("expected a boolean")),
                },
            },
            note: self.optional("note").map(|r| r.semitones()).transpose()?,
            chance: self.field("chance")?.number()?,
            condition: self.field("condition")?.integer_in(0, 99)?,
            ratchet: self.field("ratchet")?.integer_in(0, 99)?,
            micro: self.field("micro")?.number()?,
            length: self.optional("length").map(|r| r.number()).transpose()?,
            chord: match self.optional("chord") {
                None => Vec::new(),
                Some(r) => r
                    .items()?
                    .iter()
                    .map(Reader::semitones)
                    .collect::<Result<_, _>>()?,
            },
            hits: match self.optional("hits") {
                None => Vec::new(),
                Some(r) => (r.items()?.iter().map(Reader::hit)).collect::<Result<_, _>>()?,
            },
            locks: fields
                .iter()
                .map(|(k, v)| Ok((k.clone(), locks.child(v).number()?)))
                .collect::<Result<_, ProjectError>>()?,
        })
    }

    /// One played hit: `[time, note, velocity, length]`.
    fn hit(&self) -> Result<Hit, ProjectError> {
        let items = self.items()?;
        let [time, note, velocity, length] = &items[..] else {
            return Err(self.error("expected [time, note, velocity, length]"));
        };
        Ok(Hit {
            time: time.number()?,
            note: note.semitones()?,
            velocity: velocity.number()?,
            length: length.number()?,
        })
    }

    /// A scene of `song`.
    pub fn scene(&self, project: &Project) -> Result<Scene, ProjectError> {
        Ok(Scene {
            params: self
                .field("params")?
                .params(|block, id, value| project.check_stored_param(block, id, value))?,
        })
    }

    /// A param map, `block ID → param ID → value`, each value passed
    /// through `check`. Empty inner maps are dropped.
    pub fn params(
        &self,
        check: impl Fn(BlockId, &str, f64) -> Result<(), String>,
    ) -> Result<BTreeMap<BlockId, BTreeMap<String, f64>>, ProjectError> {
        let mut out: BTreeMap<_, BTreeMap<_, _>> = BTreeMap::new();
        self.each(|r, block, id| {
            let value = r.number()?;
            check(block, id, value).map_err(|m| r.error(&m))?;
            out.entry(block).or_default().insert(id.to_owned(), value);
            Ok(())
        })?;
        Ok(out)
    }

    /// Every entry of a map `block ID → param ID → …`, in the order written.
    fn each(
        &self,
        mut take: impl FnMut(&Reader<'_>, BlockId, &str) -> Result<(), ProjectError>,
    ) -> Result<(), ProjectError> {
        let object = |r: &Self| {
            r.value
                .as_object()
                .ok_or_else(|| r.error("expected an object"))
        };
        let mut seen = Vec::new();
        for (key, inner) in object(self)? {
            let r = self.child(inner);
            let block: BlockId = key.parse().map_err(|_| r.error("keys must be block IDs"))?;
            let fields = object(&r)?;
            for (id, value) in fields {
                take(&r.child(value), block, id)?;
            }
            if !fields.is_empty() && (key != &block.to_string() || seen.contains(&block)) {
                return Err(r.error("expected a unique, canonical block ID"));
            }
            seen.push(block);
        }
        Ok(())
    }
}

/// Why nothing can be drawn for `block`'s `param`.
pub(crate) fn no_curve(block: BlockId, param: &str) -> String {
    format!("block {block} has no control `{param}` that takes a curve")
}
