//! A whole sound by its name, for the instruments that come with some: a
//! drum machine's kits, the strings' sections. A track of drum voices moves
//! to the drum machine for its kit and keeps what it plays.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use confu_modules::kit;
use confu_song::{BlockId, Command, Project, TopologyEdit, TrackKind};

use super::pick;
use super::strip::Strip;
use crate::error::Error;

/// The drum voices, and the drum machine with their kits.
const DRUMS: &str = "confu.drums";
const KIT: &str = "confu.kit";

/// The sounds one instrument can have.
pub(super) struct Sounds<'a> {
    project: &'a Project,
    block: BlockId,
    /// What a page calls the choice: `Kit` for drums.
    name: &'static str,
    /// The move to the machine that has them, for one that has none.
    swap: Option<Command>,
    all: Vec<(&'static str, Vec<(&'static str, f32)>)>,
}

impl<'a> Sounds<'a> {
    /// Those for the instrument of `strip`, if there are any.
    pub fn of(project: &'a Project, strip: &Strip) -> Option<Self> {
        let block = strip.voice?;
        let module = project.block_descriptor(block)?.id;
        let (swap, module) = match module {
            DRUMS => {
                let module = KIT;
                let edit = TopologyEdit::ReplaceInstrument { block, module };
                (Some(Command::Topology(edit)), KIT)
            }
            own => (None, own),
        };
        let all = confu_modules::sounds(module);
        let name = if module == KIT { "Kit" } else { "Sound" };
        (!all.is_empty()).then_some(Self {
            project,
            block,
            name,
            swap,
            all,
        })
    }

    /// Whether `asked` means this choice.
    pub fn called(&self, asked: &str) -> bool {
        let asked = asked.trim().to_lowercase();
        ["kit", "sound", "preset", "drum kit", "instrument"].contains(&asked.as_str())
    }

    /// What gives it the sound `knobs`; nothing when it has it.
    fn edit(&self, knobs: &[(&str, f32)]) -> Result<Option<Command>, Error> {
        let knobs = knobs.iter().map(|&(id, v)| (id.to_owned(), f64::from(v)));
        let knobs = knobs.collect();
        let Some(swap) = &self.swap else {
            return Ok(self.project.dress(self.block, &knobs));
        };
        let mut moved = self.project.clone();
        (swap.clone().admit(&mut moved)).map_err(|e| Error::project(e, ""))?;
        // A track named after a pad, as a Rim, gets that one.
        let mut edits = Vec::from([swap.clone()]);
        for track in moved.tracks().iter().filter(|t| t.target == self.block) {
            let named = |pad: &kit::Pad| pad.name.eq_ignore_ascii_case(&track.name);
            if let (TrackKind::Drum { .. }, Some(pad)) =
                (&track.kind, kit::PADS.iter().position(named))
            {
                edits.push(Command::Topology(TopologyEdit::ReplaceTrackMachine {
                    track: track.seq,
                    kind: TrackKind::Drum { note: pad as u32 },
                }));
            }
        }
        edits.extend(moved.dress(self.block, &knobs));
        Ok(Some(Command::Batch(edits)))
    }

    /// The one it has; `its own` once a knob was turned.
    fn now(&self) -> &'static str {
        let has = |(_, knobs): &&(_, Vec<_>)| matches!(self.edit(knobs), Ok(None));
        match (&self.swap, self.all.iter().find(has)) {
            (None, Some((name, _))) => name,
            _ => "its own",
        }
    }

    /// Its line on a page.
    pub fn line(&self) -> String {
        let names: Vec<&str> = self.all.iter().map(|(name, _)| *name).collect();
        format!(
            "{}: {} (one of {})\n",
            self.name,
            self.now(),
            names.join(", ")
        )
    }

    /// The edit that gives `strip` the sound called `to`, and what it does.
    pub fn set(&self, strip: &Strip, to: &str) -> Result<(Command, String), Error> {
        let names: Vec<String> = self.all.iter().map(|(name, _)| name.to_string()).collect();
        let (name, knobs) = &self.all[pick(&self.name.to_lowercase(), &names, to)?];
        let head = format!("{} {}", strip.name, self.name);
        Ok(match self.edit(knobs)? {
            Some(edit) => {
                let was = self.now();
                (edit, format!("{head}: was {was}, now {name}."))
            }
            None => (
                Command::Batch(Vec::new()),
                format!("{head}: is {name} already."),
            ),
        })
    }
}
