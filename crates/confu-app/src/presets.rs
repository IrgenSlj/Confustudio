//! Sound presets, as the first version had them: a module's param values
//! under a name, kept in the device's settings and never in a song. A
//! preset names its module, so it loads on any track that plays it, and
//! loading it is one undo step. The 16 drums and the Strings come with
//! sounds of ours, before the player's own.

use std::collections::BTreeMap;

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
