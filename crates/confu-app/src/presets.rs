//! Sound presets, as the first version had them: a module's param values
//! under a name, kept in the device's settings and never in a song. A
//! preset names its module, so it loads on any track that plays it, and
//! loading it is one undo step. The 16 drums and the Strings come with
//! sounds of ours, before the player's own.

use std::collections::{BTreeMap, VecDeque};

use confu_json::Value;
use confu_modules::{kit, strings};
use confu_song::{Block, Command, Project, descriptor};
use confu_widgets::strings::Text;

/// The most characters a preset's name keeps.
pub const NAME: usize = 40;

/// A module's sound under a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    /// The module it is for.
    pub module: String,
    /// The module's descriptor version when it was kept.
    pub version: u16,
    /// Param id → value; a param left out plays its default.
    pub params: BTreeMap<String, f64>,
}

pub(crate) use confu_json::few::keyed;

impl Preset {
    /// The sounds that come with `module`.
    pub fn ours(module: &str) -> Vec<Self> {
        let knob = |(id, value): (&str, f32)| (id.to_owned(), f64::from(value));
        let sound = |name: &str, version, params| Self {
            name: name.to_owned(),
            module: module.to_owned(),
            version,
            params,
        };
        if module == kit::DESCRIPTOR.id {
            let version = kit::DESCRIPTOR.version;
            let kits = kit::KITS.iter();
            kits.map(|k| sound(k.name, version, keyed(k.knobs().map(knob))))
                .collect()
        } else if module == strings::DESCRIPTOR.id {
            let version = strings::DESCRIPTOR.version;
            let sounds = strings::SOUNDS.iter();
            sounds
                .map(|(name, knobs)| sound(name, version, keyed(knobs.iter().copied().map(knob))))
                .collect()
        } else {
            Vec::new()
        }
    }

    /// `block`'s sound in `project` as a preset named `name`; values at
    /// their default are left out, so it follows a later default.
    pub fn capture(project: &Project, block: &Block, name: &str) -> Option<Self> {
        let module = descriptor(block.module)?;
        let params = keyed((module.params.iter()).filter_map(|p| {
            let value = project.param(block.id, p.id)?;
            (value != f64::from(p.default)).then(|| (p.id.to_owned(), value))
        }));
        let name: String = name.trim().chars().take(NAME).collect();
        Some(Self {
            name: if name.is_empty() {
                Text::Untitled.name().to_owned()
            } else {
                name
            },
            module: block.module.to_owned(),
            version: module.version,
            params,
        })
    }

    /// The one undo step that gives `block` this sound: each param that
    /// differs set to the preset's value, in range, or back to its default.
    pub fn load(&self, project: &Project, block: &Block) -> Option<Command> {
        project.dress(block.id, &self.params)
    }

    /// Whether `block` plays this sound now.
    pub fn matches(&self, project: &Project, block: &Block) -> bool {
        self.load(project, block).is_none()
    }

    /// The preset as the settings keep it.
    pub fn value(&self) -> Value {
        let params = (self.params.iter())
            .map(|(id, &v)| (id.clone(), Value::Number(v)))
            .collect();
        Value::Object(vec![
            ("name".into(), Value::String(self.name.clone())),
            ("module".into(), Value::String(self.module.clone())),
            ("version".into(), Value::Number(f64::from(self.version))),
            ("params".into(), Value::Object(params)),
        ])
    }

    /// The preset `value` keeps, when it is whole and its module is known.
    /// Params the module no longer has are dropped.
    pub fn read(value: &Value) -> Option<Self> {
        let module = descriptor(value.get("module")?.as_str()?)?;
        let name: String = value.get("name")?.as_str()?.chars().take(NAME).collect();
        let version =
            (value.get("version").and_then(Value::as_f64)).map_or(module.version, |v| v as u16);
        let params = keyed(
            (value.get("params")?.as_object()?.iter())
                .filter(|(id, _)| module.params.iter().any(|p| p.id == id))
                .filter_map(|(id, v)| Some((id.clone(), v.as_f64()?))),
        );
        Some(Self {
            name,
            module: module.id.to_owned(),
            version,
            params,
        })
    }
}

/// The sounds there are for an instrument, ours and then the player's, and
/// the one it plays.
pub(crate) struct Sounds {
    all: Vec<Preset>,
    at: Option<usize>,
}

impl Sounds {
    /// Those of `block`, of which the player `kept` some.
    pub fn of(project: &Project, block: &Block, kept: &[Preset]) -> Self {
        let mine = || kept.iter().filter(|p| p.module == block.module);
        let mut all = Preset::ours(block.module);
        // One the player kept under the same name stands in its place.
        all.retain(|p| !mine().any(|own| own.name == p.name));
        all.extend(mine().cloned());
        let at = all.iter().position(|p| p.matches(project, block));
        Self { all, at }
    }

    /// Whether there are any.
    pub fn any(&self) -> bool {
        !self.all.is_empty()
    }

    /// The name of the one it plays, or that it is the player's own.
    pub fn name(&self) -> &str {
        self.at
            .map_or(Text::CustomSound.name(), |i| self.all[i].name.as_str())
    }

    /// Their names in order, and which of them it plays.
    pub fn names(&self) -> impl Iterator<Item = (&str, bool)> {
        let on = |i| Some(i) == self.at;
        (self.all.iter().enumerate()).map(move |(i, p)| (p.name.as_str(), on(i)))
    }

    /// The name of the one at `at`.
    pub fn called(&self, at: usize) -> &str {
        &self.all[at].name
    }

    /// The place `by` on from the one it plays, round the list.
    pub fn round(&self, by: isize) -> Option<usize> {
        let count = self.all.len().cast_signed();
        let to = match self.at {
            _ if count == 0 => return None,
            Some(i) => (i.cast_signed() + by).rem_euclid(count),
            None if by < 0 => count - 1,
            None => 0,
        };
        Some(to.cast_unsigned())
    }

    /// The place `by` on from the one it plays, no further than the ends.
    pub fn along(&self, by: isize) -> Option<usize> {
        let last = self.all.len().checked_sub(1)?;
        let from = match self.at {
            Some(i) => i.cast_signed(),
            None if by == 0 => return None,
            None if by > 0 => -1,
            None => last.cast_signed() + 1,
        };
        Some((from + by).clamp(0, last.cast_signed()).cast_unsigned())
    }

    /// Gives `block` the sound at `at`.
    pub fn load(&self, at: usize, project: &Project, block: &Block) -> Option<Command> {
        self.all.get(at)?.load(project, block)
    }
}

/// What a file of presets says it is, as the first version wrote it.
const FORMAT: &str = "confustudio-presets";

/// `presets` as a file to share, JSON.
pub(crate) fn file(presets: &[Preset]) -> String {
    let each = Value::Array(presets.iter().map(Preset::value).collect());
    format!(r#"{{"format":"{FORMAT}","version":1,"presets":{each}}}"#)
}

/// The presets in such a file that this build can play; none in any other.
pub(crate) fn opened(text: &str) -> Vec<Preset> {
    let Ok(file) = confu_json::parse(text) else {
        return Vec::new();
    };
    match (
        file.get("format").and_then(Value::as_str),
        file.get("presets"),
    ) {
        (Some(FORMAT), Some(Value::Array(all))) => all.iter().filter_map(Preset::read).collect(),
        _ => Vec::new(),
    }
}

/// What becomes of a preset from a file whose name another sound has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// It takes the other's place.
    Replace,
    /// It joins under a name of its own.
    Both,
    /// It stays out.
    Skip,
}

/// The presets of a file on their way to the player's own.
#[derive(Default)]
pub(crate) struct Arrivals {
    /// Those whose name another sound has: each waits for its answer.
    asked: VecDeque<Preset>,
    /// How many joined.
    pub came: usize,
}

impl Arrivals {
    /// Those of `file` that are new join `kept`; one that is there already
    /// has nothing to add.
    pub fn new(file: Vec<Preset>, kept: &mut Vec<Preset>) -> Self {
        let mut to = Self::default();
        for preset in file {
            match params(kept, &preset.module, &preset.name) {
                None => to.join(kept, preset),
                Some(same) if same == preset.params => {}
                Some(_) => to.asked.push_back(preset),
            }
        }
        to
    }

    /// The one to ask about, and how many more wait after it.
    pub fn asks(&self) -> Option<(&Preset, usize)> {
        Some((self.asked.front()?, self.asked.len() - 1))
    }

    /// Does as the player answers for the one asked about.
    pub fn answer(&mut self, answer: Answer, kept: &mut Vec<Preset>) {
        let Some(mut preset) = self.asked.pop_front() else {
            return;
        };
        match answer {
            Answer::Skip => return,
            Answer::Replace => {}
            Answer::Both => preset.name = self.free(kept, &preset),
        }
        self.join(kept, preset);
    }

    fn join(&mut self, kept: &mut Vec<Preset>, preset: Preset) {
        *kept = with(kept, preset);
        self.came += 1;
    }

    /// `preset`'s name with the first number no other sound has it with.
    fn free(&self, kept: &[Preset], preset: &Preset) -> String {
        let taken = |name: &str| {
            let waits = |p: &Preset| p.module == preset.module && p.name == name;
            params(kept, &preset.module, name).is_some() || self.asked.iter().any(waits)
        };
        let numbered = |n: usize| {
            let end = format!(" {n}");
            let room = NAME - end.len();
            preset.name.chars().take(room).collect::<String>() + &end
        };
        let mut names = (2..).map(numbered);
        names.find(|name| !taken(name)).unwrap_or_default()
    }
}

/// The settings of `module`'s sound called `name`, the player's or ours.
fn params(kept: &[Preset], module: &str, name: &str) -> Option<BTreeMap<String, f64>> {
    let ours = Preset::ours(module);
    (kept.iter().chain(&ours))
        .find(|p| p.module == module && p.name == name)
        .map(|p| p.params.clone())
}

/// Those `kept` with `preset` among them, in place of one of its module that
/// has its name.
pub(crate) fn with(kept: &[Preset], preset: Preset) -> Vec<Preset> {
    let mut all = kept.to_vec();
    let same = |p: &Preset| p.module == preset.module && p.name == preset.name;
    match all.iter_mut().find(|p| same(p)) {
        Some(old) => *old = preset,
        None => all.push(preset),
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn echo(name: &str, intensity: f64) -> Preset {
        Preset {
            name: name.to_owned(),
            module: "confu.echo".to_owned(),
            version: 1,
            params: [("intensity".to_owned(), intensity)].into(),
        }
    }

    #[test]
    fn a_file_of_presets_opens_as_it_was_saved() {
        let kept = [echo("Say \"hi\"", 0.5), echo("Tail", 0.75)];
        assert_eq!(opened(&file(&kept)), kept);
        // What the first version saved, one of a module no one has.
        let first = r#"{ "format": "confustudio-presets", "version": 1, "presets": [
            { "name": "Tail", "module": "confu.echo", "version": 1, "params": { "intensity": 0.75, "gone": 1 } },
            { "name": "Odd", "module": "confu.none", "version": 1, "params": {} }
        ] }"#;
        assert_eq!(opened(first), kept[1..]);
        for other in [
            "",
            "no",
            "[]",
            "{}",
            r#"{"confustudio":"settings","presets":[]}"#,
        ] {
            assert!(opened(other).is_empty(), "{other}");
        }
    }

    #[test]
    fn a_name_another_sound_has_waits_for_its_answer() {
        let own = [echo("Dub", 0.25), echo("Same", 0.5)];
        let file = || vec![echo("Dub", 0.75), echo("Same", 0.5), echo("New", 1.0)];
        for (answer, dub, came) in [
            (Answer::Replace, vec![("Dub", 0.75)], 2),
            (Answer::Both, vec![("Dub", 0.25), ("Dub 2", 0.75)], 2),
            (Answer::Skip, vec![("Dub", 0.25)], 1),
        ] {
            let mut kept = own.to_vec();
            let mut arrivals = Arrivals::new(file(), &mut kept);
            assert_eq!((kept.len(), arrivals.came), (3, 1), "the new one is in");
            assert_eq!(arrivals.asks(), Some((&echo("Dub", 0.75), 0)));
            arrivals.answer(answer, &mut kept);
            assert_eq!((arrivals.asks(), arrivals.came), (None, came));
            let named = kept.iter().filter(|p| p.name.starts_with("Dub"));
            let named: Vec<_> = named.map(|p| (&*p.name, p.params["intensity"])).collect();
            assert_eq!(named, dub);
        }
    }

    /// A sound of ours counts as one there is, and a number never takes the
    /// name of another or runs over the longest name.
    #[test]
    fn a_free_name_is_no_one_elses() {
        let ours = Preset::ours(kit::DESCRIPTOR.id).remove(0);
        let mut other = ours.clone();
        other.params.insert("kick_tune".to_owned(), 61.5);
        let mut kept = Vec::new();
        let arrivals = Arrivals::new(vec![ours, other.clone()], &mut kept);
        assert_eq!(arrivals.asks(), Some((&other, 0)));

        let long = "x".repeat(NAME);
        let two = format!("{} 2", "x".repeat(NAME - 2));
        let mut kept = vec![echo(&long, 0.1), echo(&two, 0.2)];
        let mut arrivals = Arrivals::new(vec![echo(&long, 0.3)], &mut kept);
        arrivals.answer(Answer::Both, &mut kept);
        assert_eq!(kept[2].name, format!("{} 3", "x".repeat(NAME - 2)));
    }

    /// The sounds listed here are those the control protocol gives by name.
    /// One list for both would cost the page 358 bytes.
    #[test]
    fn our_sounds_are_the_ones_agents_find() {
        for module in confu_modules::REGISTRY {
            let ours: Vec<_> = (Preset::ours(module.id).into_iter())
                .map(|p| (p.name, p.params))
                .collect();
            let knob = |(id, value): (&str, f32)| (id.to_owned(), f64::from(value));
            let theirs: Vec<_> = (confu_modules::sounds(module.id).into_iter())
                .map(|(name, knobs)| (name.to_owned(), keyed(knobs.into_iter().map(knob))))
                .collect();
            assert_eq!(ours, theirs, "{}", module.id);
        }
    }
}
