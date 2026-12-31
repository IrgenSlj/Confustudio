//! Chains of random edits (`project.every-edit-reopens`): after each one the
//! song still opens from its own save, after a whole chain it opens from its
//! file and from the browser's journal, and undoing the chain gives back the
//! first song.
//!
//! The commands are the protocol's own examples with their numbers redrawn;
//! the ones that name something in the song are drawn from the song.
//! `CHAINS=4000 CHAIN_SEED=2` runs a long campaign.

use std::collections::BTreeMap;

use confu_json::Value;
use confu_session::{Actor, Session};
use confu_song::{BlockId, Command, Cue, Project, Voice, compile};

use crate::fuzz::{commands, songs};

const EDITS: usize = 200;

/// Numbers from a seed (xorshift).
struct Draw(u64);

impl Draw {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }

    fn of<T: Clone>(&mut self, all: &[T]) -> Option<T> {
        all.get(self.below(all.len())).cloned()
    }

    /// Redraws the numbers and switches in `value`, mostly to small ones: ids
    /// and places in a song are small. `odd` of ten numbers change.
    fn redraw(&mut self, value: &mut Value, odd: usize) {
        match value {
            Value::Number(n) if self.below(10) < odd => match self.below(8) {
                0..=4 => *n = self.below(12) as f64,
                5 => *n = self.below(300) as f64,
                6 => *n += 1.0,
                _ => *n = [0.0, -1.0, 0.5, 1.0, 1e9][self.below(5)],
            },
            Value::Bool(b) => *b ^= self.below(3) == 0,
            Value::Array(all) => all.iter_mut().for_each(|v| self.redraw(v, odd)),
            Value::Object(all) => {
                let fields = all.iter_mut().filter(|(key, _)| key != "type");
                fields.for_each(|(_, v)| self.redraw(v, odd));
            }
            _ => {}
        }
    }

    /// Puts names the song knows in place of the example's.
    fn rename(&mut self, value: &mut Value, song: &Project) {
        let Value::Object(all) = value else { return };
        let topology = song.topology();
        // Instruments, pedals or modulators: a song has far more of the first.
        let blocks: Vec<BlockId> = match self.below(3) {
            0 => topology.voices.iter().map(|v| v.instrument.id).collect(),
            1 => {
                let groups = topology.groups.iter().flat_map(|g| &g.effects);
                let voices = topology.voices.iter().flat_map(|v| &v.effects);
                voices
                    .chain(groups)
                    .chain(&topology.master)
                    .map(|e| e.id)
                    .collect()
            }
            _ => topology.modulators.iter().map(|m| m.block.id).collect(),
        };
        let idle = |v: &&Voice| song.tracks().iter().all(|t| t.target != v.instrument.id);
        for (key, v) in all {
            let known: Vec<f64> = match (key.as_str(), &v) {
                ("track", Value::Number(_)) => {
                    song.tracks().iter().map(|t| f64::from(t.seq)).collect()
                }
                ("pattern", Value::Number(_)) => {
                    song.patterns().iter().map(|p| f64::from(p.id.0)).collect()
                }
                ("group", Value::Number(_)) => topology
                    .groups
                    .iter()
                    .map(|g| f64::from(g.strip.id))
                    .collect(),
                ("block", Value::Number(_)) => blocks.iter().copied().map(f64::from).collect(),
                // Only an instrument without tracks can go.
                ("instrument", Value::Number(_)) => {
                    let idle = topology.voices.iter().filter(idle);
                    idle.map(|v| f64::from(v.instrument.id)).collect()
                }
                // A modulator to add needs a name of its own.
                ("id", Value::Number(_)) => vec![9_000.0 + self.below(500) as f64],
                _ => Vec::new(),
            };
            match self.of(&known) {
                Some(id) => *v = Value::Number(id),
                None => self.rename(v, song),
            }
        }
    }

    /// The next edit to try on `song`.
    fn edit(&mut self, song: &Project) -> Option<Command> {
        match self.below(24) {
            0 => self.scene(song),
            1 => self.shape(song),
            2 => self.note(song),
            3 => self.sound(song),
            _ => {
                let mut value = confu_json::parse(&self.of(commands())?).unwrap();
                let odd = self.below(6);
                self.redraw(&mut value, odd);
                if self.below(4) > 0 {
                    self.rename(&mut value, song);
                }
                Command::from_value(&value).ok()
            }
        }
    }

    /// A scene that holds one of the song's own params.
    fn scene(&mut self, song: &Project) -> Option<Command> {
        let voice = self.of(&song.topology().voices)?.instrument.id;
        let param = self.of(song.block_descriptor(voice)?.params)?;
        let at = [param.min, param.default, param.max][self.below(3)];
        let text = format!(
            r#"{{"type":"setScene","index":{},"params":{{"{voice}":{{"{}":{at}}}}}}}"#,
            self.below(16),
            param.id
        );
        Command::from_value(&confu_json::parse(&text).ok()?).ok()
    }

    /// A sampler that plays another of the song's sounds, or none. Only a
    /// sampler takes one, and a song has few.
    fn sound(&mut self, song: &Project) -> Option<Command> {
        let voices = &song.topology().voices;
        let ids = voices.iter().map(|v| v.instrument.id);
        let is = |id: &BlockId| {
            song.block_descriptor(*id)
                .is_some_and(|d| d.id == confu_modules::sampler::DESCRIPTOR.id)
        };
        let block = self.of(&ids.filter(is).collect::<Vec<_>>())?;
        let sounds: Vec<u32> = song.sounds().keys().copied().collect();
        let sound = (self.below(3) > 0).then(|| self.of(&sounds)).flatten();
        Some(Command::PlaySound { block, sound })
    }

    /// A note of the song's, moved to any step.
    fn note(&mut self, song: &Project) -> Option<Command> {
        let track = self.of(song.tracks())?.seq;
        let pattern = self.of(song.patterns())?.id;
        let steps = &song.sequence(track, pattern)?.steps;
        let set: Vec<usize> = (0..steps.len()).filter(|i| steps[*i].is_some()).collect();
        Some(Command::MoveNote {
            track,
            pattern,
            from: self.of(&set)?,
            to: self.below(64),
            note: self.below(150) as i32 - 75,
        })
    }

    /// A shape for one of the song's modulators.
    fn shape(&mut self, song: &Project) -> Option<Command> {
        let block = self.of(&song.topology().modulators)?.block.id;
        let shape = ["[[0,1,0]]", "[[0,0,0],[0.5,1,0]]", "[]"][self.below(3)];
        let text = format!(r#"{{"type":"setShape","block":{block},"shape":{shape}}}"#);
        Command::from_value(&confu_json::parse(&text).ok()?).ok()
    }
}

fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name).map_or(default, |v| v.parse().unwrap())
}

/// The command's type, as the protocol names it.
fn name(command: &Command) -> String {
    let value = command.to_value();
    value.get("type").and_then(Value::as_str).unwrap().into()
}

/// `song` opens again from its file and from the browser's journal, whose
/// checkpoint came before the last of `edits`.
fn reopens(start: &Project, edits: &[Command], song: &Project) {
    let file = confu_legacy::file::pack(confu_legacy::file::Kind::Song, song).unwrap();
    assert!(confu_legacy::file::open(&file).unwrap().project == *song);

    let mut session = Session::new(start.clone());
    let mut kept = session.checkpoint();
    for (i, command) in edits.iter().enumerate() {
        if i == edits.len() / 2 {
            kept = session.checkpoint();
        }
        (session.apply(Actor::User, None, command.clone(), i as f64)).unwrap();
        kept.extend(session.journal());
    }
    let back = Session::recover(&[&kept], confu_legacy::open)
        .unwrap()
        .unwrap();
    assert!(back.whole && back.session.project() == song);
}

#[test]
fn chain_of_edits_always_reopens() {
    let mut draw = Draw(setting("CHAIN_SEED", 7).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut starts = vec![Project::trailer(), Project::factory()];
    starts.extend(songs().iter().map(|s| confu_legacy::open(s).unwrap()));
    let mut taken = BTreeMap::<String, usize>::new();

    for chain in 0..setting("CHAINS", 90) as usize {
        let start = &starts[chain % starts.len()];
        let mut song = start.clone();
        let (mut edits, mut back) = (Vec::new(), Vec::new());
        for _ in 0..EDITS {
            let Some(command) = draw.edit(&song) else {
                continue;
            };
            let before = song.clone();
            let Ok(inverse) = command.clone().admit(&mut song) else {
                assert!(song == before, "a refusal changes nothing: {command:?}");
                continue;
            };
            if let Err(why) = song.validate() {
                panic!("chain {chain}: {why}, after {}", command.to_value());
            }
            *taken.entry(name(&command)).or_default() += 1;
            edits.push(command);
            back.push(inverse);
        }
        compile(&song, Cue::first(&song));
        reopens(start, &edits, &song);
        for inverse in back.into_iter().rev() {
            inverse.apply(&mut song).unwrap();
        }
        assert!(song == *start, "chain {chain}: undone to the first song");
    }

    // A command no chain ever got through is one this test says nothing of.
    let never: Vec<_> = (commands().iter())
        .map(|text| name(&Command::from_value(&confu_json::parse(text).unwrap()).unwrap()))
        .filter(|name| !taken.contains_key(name))
        .collect();
    assert!(never.is_empty(), "never accepted: {never:?}");
}
