//! The saved project format.

use super::*;

impl Project {
    /// Reads a song saved in the current format ([`VERSION`]). Older
    /// formats open through `confu-legacy`, which brings them to this one.
    pub fn from_json(text: &str) -> Result<Self, ProjectError> {
        let value = confu_json::parse(text).map_err(ProjectError::Json)?;
        Self::from_value(&value)
    }

    /// Reads a song value in the current format ([`VERSION`]), or a newer
    /// one whose `minReader` is this format or older ([`MIN_READER`]); a
    /// host opens a newer song read-only. Every key must be one this build
    /// reads; other tools keep their data under `extensions`.
    pub fn from_value(v: &Value) -> Result<Self, ProjectError> {
        let root = Reader::root(v);
        let version = root.field("version")?.number()?;
        if version > f64::from(VERSION) {
            let needs = root.field("minReader")?.number()?;
            if needs > f64::from(VERSION) {
                return Err(ProjectError::Newer(needs.to_string()));
            }
        } else if version != f64::from(VERSION) {
            return Err(ProjectError::UnknownVersion(version.to_string()));
        }
        Reader::strict(v, Self::read)
    }

    /// The song as JSON, in the current version's format.
    pub fn to_json(&self) -> String {
        self.to_value().to_string()
    }

    /// The project as a JSON value.
    pub fn to_value(&self) -> Value {
        let track = |t: &Track| {
            let mut f = write::track_head(t);
            if let Some(colour) = &t.colour {
                f.push(("colour", Value::from(colour.as_str())));
            }
            if let Some(channel) = t.midi_channel {
                f.push(("midiChannel", write::int(channel)));
            }
            if let Some(input) = t.input {
                f.push(("input", input.to_value()));
            }
            if t.swing != 0.0 {
                f.push(("swing", Value::Number(t.swing)));
            }
            if t.fine != 0.0 {
                f.push(("fine", Value::Number(t.fine)));
            }
            if let Some(tuning) = &t.tuning {
                f.push(("tuning", tuning.to_value()));
            }
            if let Some(stick) = &t.stick {
                f.push(("stick", stick.to_value()));
            }
            write::object(f)
        };
        // Older readers know only a key track's notes, saved as its number.
        let keyed = self.topology.inserts().any(|b| b.key.is_some());
        // They refuse a swing, signature or hits key they do not know.
        let own = |s: &Song| {
            s.grid != SwingGrid::default()
                || s.signature != Signature::COMMON
                || s.rows.iter().any(|row| row.signature.is_some())
        };
        let clocked = self.tracks.iter().any(|t| t.swing != 0.0)
            || self.topology.groups.iter().any(|g| g.swing != 0.0)
            || self.songs.iter().any(own)
            || (self.tracks.iter()).any(|t| self.hits_of(t.seq) > 0);
        let used = |s: &Scene| !s.params.is_empty();
        let later = self.scenes.iter().skip(scenes::FIRST).any(used);
        let written = if later { SCENES } else { scenes::FIRST };
        let assigned = self.ends != [0, 1];
        let moved = later
            || assigned
            || !self.topology.modulators.is_empty()
            || self.tracks.iter().any(|t| t.stick.is_some())
            || self.songs.iter().any(|s| s.scale.is_some());
        let sectioned = |s: &Song| s.rows.iter().any(Row::is_section);
        let banked = !self.recordings.is_empty()
            || !self.sounds.is_empty()
            || self.tracks.iter().any(|t| t.kind == TrackKind::Kit);
        let rolled = |p: &Pattern| p.tracks.values().any(|s| !s.dice.is_empty());
        let scaled = self.tracks.iter().any(|t| t.tuning.is_some())
            || self.songs.iter().any(|s| s.tuning.is_some());
        let plain = |c: &Drawing| c.every == Every::Loop && !c.off;
        let songs = self.songs.iter().flat_map(|s| &s.rows).map(|r| &r.curves);
        let mut drawn = songs.chain(self.patterns.iter().map(|p| &p.curves));
        let round = drawn.any(|of| !of.values().flat_map(|of| of.values()).all(plain));
        let wide = self.tracks.iter().any(|t| t.fine.abs() > NEAR);
        let min_reader = if wide {
            WIDE
        } else if round {
            ROUND
        } else if scaled {
            SCALED
        } else if !self.knobs.is_empty() {
            LEARNED
        } else if self.tracks.iter().any(|t| t.fine != 0.0) {
            TUNED
        } else if self.patterns.iter().any(rolled) {
            ROLLED
        } else if banked {
            BANKED
        } else if self.songs.iter().any(sectioned) {
            SECTIONED
        } else if self.patterns.iter().any(|p| !p.curves.is_empty()) {
            DRAWN
        } else if moved {
            MODULATED
        } else if clocked {
            CLOCKED
        } else if keyed {
            KEYED
        } else {
            MIN_READER
        };
        let mut fields = vec![
            ("version", write::int(VERSION)),
            ("minReader", write::int(min_reader)),
            (
                "songs",
                Value::Array(self.songs.iter().map(write::song).collect()),
            ),
            (
                "patterns",
                Value::Array(self.patterns.iter().map(write::pattern).collect()),
            ),
            (
                "tracks",
                Value::Array(self.tracks.iter().map(track).collect()),
            ),
            ("routing", topology_value(&self.topology)),
            ("params", write::params(&self.params)),
            (
                "scenes",
                Value::Array(
                    self.scenes
                        .iter()
                        .take(written)
                        .map(|s| write::object(vec![("params", s.to_value())]))
                        .collect(),
                ),
            ),
        ];
        if assigned {
            let ends = self.ends.map(|scene| write::int(scene as u32));
            fields.push(("sceneEnds", Value::Array(ends.into())));
        }
        let numbered = |id: &u32, own: Vec<(&'static str, Value)>| {
            let mut fields = vec![("id", write::int(*id))];
            fields.extend(own);
            write::object(fields)
        };
        let recordings = self.recordings.iter();
        let recordings = recordings.map(|(id, r)| numbered(id, write::sample(r)));
        let sounds = self.sounds.iter();
        let sounds = sounds.map(|(id, s)| numbered(id, write::sound(s)));
        let samplers = self.samplers.iter().map(|(&block, &sound)| {
            write::object(vec![
                ("block", write::id(block)),
                ("sound", write::int(sound)),
            ])
        });
        let knobs = self.knobs.iter().map(|(knob, to)| {
            let mut own = write::knob(*knob);
            own.extend(write::turned(to));
            write::object(own)
        });
        // Written only when the song has any.
        for (name, all) in [
            ("recordings", recordings.collect::<Vec<_>>()),
            ("sounds", sounds.collect()),
            ("samplers", samplers.collect()),
            ("knobs", knobs.collect()),
        ] {
            if !all.is_empty() {
                fields.push((name, Value::Array(all)));
            }
        }
        if let Some(extensions) = &self.extensions {
            fields.push(("extensions", extensions.clone()));
        }
        write::object(fields)
    }

    /// Reads a song value of the current version (no migration).
    fn read(r: &Reader<'_>) -> Result<Self, ProjectError> {
        let topology = r.field("routing")?.topology()?;
        let tracks = r
            .field("tracks")?
            .items()?
            .iter()
            .map(|track| track.track(&topology))
            .collect::<Result<Vec<_>, _>>()?;
        topology
            .check(&tracks)
            .map_err(|m| r.field("routing").unwrap().error(&m))?;
        let patterns = r.field("patterns")?.patterns(&tracks, &topology)?;
        let songs = r.field("songs")?.songs(&patterns, &tracks, &topology)?;
        let mut project = Self {
            songs,
            patterns,
            tracks,
            topology,
            params: BTreeMap::new(),
            recordings: BTreeMap::new(),
            sounds: BTreeMap::new(),
            samplers: BTreeMap::new(),
            knobs: BTreeMap::new(),
            scenes: Vec::new(),
            ends: [0, 1],
            extensions: r
                .optional("extensions")
                .map(|e| match e.value {
                    Value::Object(_) => Ok(e.keep()),
                    _ => Err(e.error("expected an object")),
                })
                .transpose()?,
        };
        for track in &project.tracks {
            hits::fits(project.hits_of(track.seq))
                .map_err(|why| r.field("patterns").unwrap().error(&why))?;
        }
        // `from_value` has checked the version.
        r.field("version")?.number()?;
        r.field("minReader")?.integer_in(MIN_READER, VERSION)?;
        // Each written only when the song has any.
        let all = |name| {
            r.optional(name)
                .map_or(Ok(Vec::new()), |entries| entries.items())
        };
        let twice = |entry: &Reader<'_>| entry.error("its number is taken");
        for entry in all("recordings")? {
            let id = entry.field("id")?.index(RECORDINGS)?;
            let old = project.set_recording(id, Some(entry.sample_ref()?));
            if old.map_err(|why| entry.error(&why))?.is_some() {
                return Err(twice(&entry));
            }
        }
        for entry in all("sounds")? {
            let id = entry.field("id")?.index(SOUNDS)?;
            let old = project.set_sound(id, Some(entry.sound()?));
            if old.map_err(|why| entry.error(&why))?.is_some() {
                return Err(twice(&entry));
            }
        }
        for entry in all("samplers")? {
            let block = entry.field("block")?.block_id()?;
            let sound = entry.field("sound")?.index(SOUNDS)?;
            let old = project.play_sound(block, Some(sound));
            if old.map_err(|why| entry.error(&why))?.is_some() {
                return Err(entry.error("the sampler has a sound already"));
            }
        }
        for entry in all("knobs")? {
            let old = project.map_knob(entry.knob()?, Some(entry.turned()?));
            if old.map_err(|why| entry.error(&why))?.is_some() {
                return Err(entry.error("the knob turns something already"));
            }
        }
        project.params = r
            .field("params")?
            .params(|block, id, value| project.check_stored_param(block, id, value))?;
        project.scenes = r
            .field("scenes")?
            .items()?
            .iter()
            .map(|s| s.scene(&project))
            .collect::<Result<_, _>>()?;
        let first = scenes::FIRST;
        if ![first, SCENES].contains(&project.scenes.len()) {
            return Err(r
                .field("scenes")?
                .error(&format!("expected {first} or {SCENES} scenes")));
        }
        project.scenes.resize(SCENES, Scene::default());
        // Written only once a scene has moved to A or B (absent: the first two).
        if let Some(ends) = r.optional("sceneEnds") {
            let [a, b] = &ends.items()?[..] else {
                return Err(ends.error("expected two scenes"));
            };
            let scene = |end: &Reader<'_>| end.index(SCENES).map(|i| i as usize);
            project.ends = [scene(a)?, scene(b)?];
        }
        Ok(project)
    }
}
