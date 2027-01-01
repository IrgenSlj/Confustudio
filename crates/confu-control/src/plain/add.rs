//! `doc.add`: a new track by its instrument, or an effect on one there is.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use confu_json::Value;
use confu_modules::{REGISTRY, kit};
use confu_sdk::Family;
use confu_song::{
    Block, Chain, Command, Project, TRACK_NAME, TopologyEdit, TrackKind, add_pedal, add_track, lane,
};

use super::sound::strip;
use super::strip::{self as strips, Strip, kinds};
use super::{Edit, REVISION, kept, pick, text};
use crate::envelope::Params;
use crate::error::{Code, Error};

/// The instruments a new track may play. The sampler is not here: it is
/// silent until `load` gives it a recording.
const PLAYED: [&str; 5] = [
    "confu.piano",
    "confu.strings",
    "confu.poly",
    "confu.mono",
    "confu.acid",
];

/// And the drums that play alone, by the note that selects each.
const DRUMS: [&str; 5] = ["Kick", "Snare", "Hat", "Open Hat", "Clap"];

/// What there is to add.
enum New {
    Track(&'static str, TrackKind),
    Effect(&'static str),
}

/// Everything there is to add, by its name: the instruments, then the effects.
fn all() -> Vec<(String, New)> {
    let named = |module: &'static str, new| (strips::kind(module), new);
    let kit = kit::DESCRIPTOR.id;
    let drum = |(note, name): (usize, &&str)| {
        let note = note as u32;
        let new = New::Track("confu.drums", TrackKind::Drum { note });
        (name.to_string(), new)
    };
    let effects = (REGISTRY.iter()).filter(|d| d.block.family == Family::Effect);
    core::iter::once(named(kit, New::Track(kit, TrackKind::Kit)))
        .chain(DRUMS.iter().enumerate().map(drum))
        .chain(PLAYED.map(|module| named(module, New::Track(module, lane(module)))))
        .chain(effects.map(|d| named(d.id, New::Effect(d.id))))
        .collect()
}

/// The names [`add`] takes for `what`.
pub(crate) fn names() -> Vec<String> {
    all().into_iter().map(|(name, _)| name).collect()
}

/// `names` with what the screen calls each: `Echo (Marsattack)`.
fn with_faces(names: Vec<String>) -> Vec<String> {
    let face = |name: &str| strips::faces().find(|(kind, _)| kind == name);
    let both = |name: String| match face(&name) {
        Some((_, face)) => format!("{name} ({face})"),
        None => name,
    };
    names.into_iter().map(both).collect()
}

/// The edit `doc.add` asks for.
pub(crate) fn add(project: &Project, params: &[(String, Value)]) -> Result<Edit, Error> {
    let p = Params::new(params, &["what", "name", "track", "instead", REVISION])?;
    made(project, &p).map_err(kept)
}

fn made(project: &Project, p: &Params) -> Result<Edit, Error> {
    // Some callers fill in every field.
    let given = |key| Ok::<_, Error>(text(p, key)?.filter(|name| !name.trim().is_empty()));
    let asked = Params::need("what", given("what")?)?;
    let names = names();
    let of = "instrument or effect";
    let at = pick(of, &names, &strips::by_kind(&asked))
        .or_else(|_| pick(of, &with_faces(names), &asked))
        .map_err(|e| Error {
            path: "what".to_string(),
            ..e
        })?;
    let (called, new) = all().swap_remove(at);
    let mut gone = None;
    let (command, name) = match new {
        New::Track(module, kind) => {
            let name = given("name")?.unwrap_or_else(|| called.clone());
            let mut room = project.clone();
            let mut commands = Vec::new();
            if let Some(instead) = given("instead")? {
                let tracks = super::tracks(project);
                let track = &project.tracks()
                    [pick("track", &tracks, &instead).map_err(|e| e.at("instead"))?];
                gone = Some(track.name.clone());
                commands.push(Command::Topology(TopologyEdit::RemoveTrack(track.seq)));
                commands.push(Command::Topology(TopologyEdit::RemoveVoice(track.target)));
                (Command::Batch(commands.clone()).admit(&mut room))
                    .map_err(|e| Error::project(e, "instead"))?;
            }
            let (command, _) = add_track(&room, module, name.trim(), kind)
                .ok_or_else(|| Error::new(Code::OutOfRange, full(project)).at("what"))?;
            commands.push(command);
            (Command::Batch(commands), None)
        }
        New::Effect(_) if given("instead")?.is_some() => {
            let message = "Only a new track takes the place of one: leave `instead` out.";
            return Err(Error::params("instead", message));
        }
        New::Effect(module) => {
            let Some(track) = given("track")? else {
                let message =
                    format!("Which `track` gets the {called}? A track, a group or Master.");
                return Err(Error::params("track", message));
            };
            let strips = strips::strips(project);
            let strip = strip(&strips, &track)?;
            (effect(project, strip, module)?, Some(strip.name.clone()))
        }
    };
    let mut after = project.clone();
    (command.clone().admit(&mut after)).map_err(|e| Error::project(e, ""))?;
    let track = name.is_none();
    let mut said = match name {
        Some(name) => with_effect(&after, &name),
        None => with_track(&after, &called),
    };
    let long = |name: &String| name.trim().chars().count() > TRACK_NAME;
    let cut = track && given("name")?.is_some_and(|name| long(&name));
    if cut {
        said += &format!(" The name was cut: a name has {TRACK_NAME} letters at most.");
    }
    if let Some(gone) = gone {
        said += &format!(" {gone} is gone; `undo` brings it back.");
    }
    Ok(Edit {
        commands: [command].into(),
        said,
    })
}

/// Why no track goes into `project`, whose mixer is full, and what to do:
/// the tracks without a step in any pattern can go.
fn full(project: &Project) -> String {
    let steps = |seq| {
        let mut patterns = project.patterns().iter();
        patterns.any(|p| (p.sequence(seq)).is_some_and(|s| s.steps.iter().any(Option::is_some)))
    };
    let tracks = project.tracks().iter().zip(super::tracks(project));
    let silent: Vec<String> = (tracks.filter(|(track, _)| !steps(track.seq)))
        .map(|(_, name)| name)
        .collect();
    let which = match silent.is_empty() {
        true => "Every track there is has steps.".to_string(),
        false => format!("These have no steps: {}.", silent.join(", ")),
    };
    format!(
        "Every mixer channel is taken. {which} To put the new track in a track's place, name that \
         one as `instead`."
    )
}

/// The pedals `strip` has, and where they are; none where none can go.
fn chain<'a>(project: &'a Project, strip: &Strip) -> Option<(Chain, &'a [Block])> {
    let topology = project.topology();
    if let Some(id) = strip.voice {
        return Some((Chain::Voice(id), &topology.voice(id)?.effects));
    }
    if strip.name == "Master" {
        return Some((Chain::Master, &topology.master));
    }
    let group = (topology.groups.iter()).find(|g| format!("{} group", g.name) == strip.name)?;
    Some((Chain::Group(group.strip.id), &group.effects))
}

/// The edit that puts `module` last on `strip`.
fn effect(project: &Project, strip: &Strip, module: &'static str) -> Result<Command, Error> {
    let (chain, on) = chain(project, strip).ok_or_else(|| {
        let message = format!(
            "{} takes no effects. A track, a group and Master do.",
            strip.name
        );
        Error::new(Code::OutOfRange, message).at("track")
    })?;
    let id = project.fresh_ids().next().ok_or_else(|| {
        Error::new(Code::OutOfRange, "The project has no room for more.").at("what")
    })?;
    Ok(add_pedal(chain, on.len(), Block::new(id, module)))
}

/// What the strip called `name` has now that its last effect is new.
fn with_effect(project: &Project, name: &str) -> String {
    let strips = strips::strips(project);
    let found = strips.iter().find(|s| s.name == name);
    let Some((strip, (_, on))) = found.and_then(|s| Some((s, chain(project, s)?))) else {
        return String::new();
    };
    let kinds = kinds(on);
    let last = on.last().map(|block| strips::Place::On(block.id));
    let switch = strip.controls.iter().find(|c| Some(c.place) == last);
    let knobs = switch.map_or(String::new(), |s| strip.knobs(s));
    format!(
        "{name}: effects are now {}. Turn the new one with `sound`: {knobs}.",
        kinds.join(" > ")
    )
}

/// What the new track, the last, is, and how it comes to sound.
fn with_track(project: &Project, called: &str) -> String {
    let Some(track) = project.tracks().last() else {
        return String::new();
    };
    let name = super::tracks(project).pop().unwrap_or_default();
    let steps = super::steps::Voicing::of(project, track).shown();
    format!(
        "{name}: a new track, {called}, no effects. It is silent until `hits` gives it steps in a \
         pattern: {steps}."
    )
}
