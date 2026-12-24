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
            if let Some(stick) = &t.stick {
                f.push(("stick", stick.to_value()));
            }
            write::object(f)
        };
        let sampler = self
            .topology
            .voices
            .iter()
            .any(|voice| voice.instrument.module == "confu.sampler");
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
        let min_reader = if self.songs.iter().any(sectioned) {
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
        if sampler {
            fields.push((
                "samples",
                Value::Array(
                    self.samples
                        .iter()
                        .map(|(&block, sample)| {
                            let mut fields = vec![("block", write::id(block))];
                            fields.extend(write::sample(sample));
                            write::object(fields)
                        })
                        .collect(),
                ),
            ));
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
            samples: BTreeMap::new(),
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
        // Written only when a sampler holds a sample (absent: none).
        let samples = r.optional("samples");
        for entry in samples
            .as_ref()
            .map(|s| s.items())
            .transpose()?
            .unwrap_or_default()
        {
            let block = entry.field("block")?.block_id()?;
            if project.samples.contains_key(&block) {
                return Err(entry.error("duplicate sample assignment"));
            }
            let sample = entry.sample_ref()?;
            project
                .set_sample(block, Some(sample))
                .map_err(|why| entry.error(why))?;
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
