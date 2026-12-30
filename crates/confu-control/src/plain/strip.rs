//! What a sound edit can name: every track, group and return, the master
//! and the song itself, each with all its controls in one list, whichever
//! block they live on.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use confu_modules::{REGISTRY, kit};
use confu_sdk::{Curve, FADER_OFF_DB, Family, ParamDescriptor, Smoothing, Unit};
use confu_song::{
    Block, BlockId, Command, FINE, MISSING, Project, SongId, TEMPO_RANGE, TopologyEdit, Track,
    TrackKind, check_param_value,
};

use super::{labels, tracks, words};

/// A line of the mixer, or the song, with what can be set on it.
pub(super) struct Strip {
    pub name: String,
    /// The instrument, of a track.
    pub voice: Option<BlockId>,
    pub controls: Vec<Control>,
}

impl Strip {
    /// The controls of the effect that `switch` turns on and off, and what
    /// turning each up does.
    pub fn knobs(&self, switch: &Control) -> String {
        let own = self.controls.iter().filter(|c| {
            matches!((switch.place, c.place), (Place::On(a), Place::Param(b)) if a == b) && !c.rest
        });
        let own: Vec<String> = own
            .map(|c| match c.turned {
                Some((up, _)) => format!("{} (up: {up})", c.name),
                None => c.name.clone(),
            })
            .collect();
        own.join(", ")
    }
}

/// One control.
pub(super) struct Control {
    /// Its name on its strip: `Cutoff`, `Distortion Tone`.
    pub name: String,
    pub place: Place,
    pub is: ParamDescriptor,
    pub value: f64,
    /// What turning it up and down does, where a word says it.
    pub turned: Option<(&'static str, &'static str)>,
    /// Whether a page only names it: one of many, left as it came.
    pub rest: bool,
}

/// What setting a control changes.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Place {
    Param(BlockId),
    /// Whether an insert is on.
    On(BlockId),
    Tempo(SongId),
    Swing(SongId),
    /// How far a track is tuned.
    Fine(BlockId),
}

impl Control {
    /// The command that sets it to `value`.
    pub fn set(&self, value: f64) -> Command {
        match self.place {
            Place::Param(block) => Command::SetParam {
                block,
                id: self.is.id.to_string(),
                value: Some(value),
            },
            Place::On(block) => Command::Topology(TopologyEdit::SetBypass {
                block,
                bypass: value == 0.0,
            }),
            Place::Tempo(song) => Command::SetTempo { song, tempo: value },
            Place::Swing(song) => Command::SetSwing { song, swing: value },
            Place::Fine(track) => Command::SetTrackFine {
                track,
                cents: value,
            },
        }
    }

    /// Whether it is only ever on or off.
    pub fn switches(&self) -> bool {
        self.is.curve == Curve::Stepped(2)
            && (self.is.labels.is_empty() || self.is.labels == ["Off", "On"])
    }

    /// Whether it goes from left to right.
    pub fn sideways(&self) -> bool {
        self.name == "Pan"
    }

    /// `value` as a person writes it: `-6 dB`, `45%`, `30% left`, `Saw`, `on`.
    pub fn say(&self, value: f64) -> String {
        if self.switches() {
            return if value > 0.5 { "on" } else { "off" }.to_string();
        }
        if let Some(label) = self.label(value) {
            return label.to_string();
        }
        if self.sideways() {
            let share = short(value.abs() * 100.0);
            return match share.as_str() {
                "0" => "centre".to_string(),
                _ if value < 0.0 => format!("{share}% left"),
                _ => format!("{share}% right"),
            };
        }
        match self.is.unit {
            Unit::Percent => format!("{}%", short(value * 100.0)),
            Unit::Db if self.is.curve == Curve::Fader && value <= f64::from(FADER_OFF_DB) => {
                "off".to_string()
            }
            Unit::Db => format!("{} dB", short(value)),
            Unit::Hz => format!("{} Hz", short(value)),
            Unit::Ms => format!("{} ms", short(value)),
            Unit::Semitones => format!("{} semitones", short(value)),
            Unit::None if self.is.id == "tempo" => format!("{} bpm", short(value)),
            Unit::None if self.is.id == "fine" => format!("{} cents", short(value)),
            Unit::Midi if value < 0.0 => "off".to_string(),
            Unit::None | Unit::Midi => short(value),
        }
    }

    /// The name of the position `value` is at, where positions have names.
    fn label(&self, value: f64) -> Option<&'static str> {
        let Curve::Stepped(steps) = self.is.curve else {
            return None;
        };
        let at = self.is.to_normalized(value as f32) * f32::from(steps.max(2) - 1);
        self.is.labels.get((at + 0.5) as usize).copied()
    }

    /// What it may be set to, and what up does.
    /// Why `to` is no value of it.
    pub fn refuses(&self, to: &str) -> String {
        let is = match self.switches() || !self.is.labels.is_empty() {
            true => format!("is {}", self.range()),
            false => format!("goes from {}", self.ends()),
        };
        format!("{} cannot be {to}: it {is}.", self.name)
    }

    /// The values it goes between.
    fn ends(&self) -> String {
        let [min, max] = [self.is.min, self.is.max].map(|end| self.say(end.into()));
        format!("{min} to {max}")
    }

    /// The values it takes, and what turning it up does.
    pub fn range(&self) -> String {
        if self.switches() {
            return "on or off".to_string();
        }
        if !self.is.labels.is_empty() {
            return format!("one of {}", self.is.labels.join(", "));
        }
        let (min, max) = (f64::from(self.is.min), f64::from(self.is.max));
        if self.sideways() {
            return format!("{} to {}", self.say(min), self.say(max));
        }
        let up = (self.turned).map_or(String::new(), |(up, _)| format!("; up: {up}"));
        format!("{}{up}", self.ends())
    }
}

/// `value` with the digits a person reads: 560, 0.35, -4.5.
pub(super) fn short(value: f64) -> String {
    let digits = match value.abs() {
        v if v >= 100.0 => 0,
        v if v >= 10.0 => 1,
        _ => 2,
    };
    let text = format!("{value:.digits$}");
    let text = match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.'),
        false => &text,
    };
    if text == "-0" { "0" } else { text }.to_string()
}

/// A control no module has.
const fn own(
    id: &'static str,
    name: &'static str,
    unit: Unit,
    range: (f32, f32),
) -> ParamDescriptor {
    ParamDescriptor {
        id,
        name,
        unit,
        min: range.0,
        max: range.1,
        default: range.0,
        curve: Curve::Linear,
        smoothing: Smoothing::None,
        labels: &[],
    }
}

const TEMPO: ParamDescriptor = own(
    "tempo",
    "Tempo",
    Unit::None,
    (TEMPO_RANGE.0 as f32, TEMPO_RANGE.1 as f32),
);
const SWING: ParamDescriptor = own("swing", "Swing", Unit::Percent, (0.0, 1.0));
const TUNING: ParamDescriptor = ParamDescriptor {
    default: 0.0,
    ..own("fine", "Fine", Unit::None, (-FINE as f32, FINE as f32))
};
const ON: ParamDescriptor = ParamDescriptor {
    curve: Curve::Stepped(2),
    ..own("on", "On", Unit::None, (0.0, 1.0))
};

/// The control `is`, which no module has, at `value`.
fn own_control(is: ParamDescriptor, place: Place, value: f64) -> Control {
    Control {
        name: is.name.to_string(),
        place,
        turned: words::turned("", &is),
        is,
        value,
        rest: false,
    }
}

/// Of a block with more controls than this, a page names those left as
/// they came in one line.
const MANY: usize = 24;

/// What a module is called in plain words, from its ID: `confu.echo` is
/// `Echo`.
pub(super) fn kind(module: &str) -> String {
    let id = module.rsplit('.').next().unwrap_or(module);
    if id == "eq" || id == "lfo" {
        return id.to_uppercase();
    }
    let mut letters = id.replace('_', " ");
    if let Some(first) = letters.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    letters
}

/// The effects whose name on screen is another than their kind: both, the
/// kind first.
pub(super) fn faces() -> impl Iterator<Item = (String, &'static str)> {
    let effects = (REGISTRY.iter()).filter(|d| d.block.family == Family::Effect);
    let both = effects.map(|d| (kind(d.id), d.name));
    both.filter(|(kind, face)| !face.starts_with(kind.as_str()))
}

/// `asked` with an effect's name on screen as its kind: `Marsattack Tone` is
/// `Echo Tone`.
pub(super) fn by_kind(asked: &str) -> String {
    let low = asked.to_lowercase();
    let face = faces().find(|(_, face)| low.contains(&face.to_lowercase()));
    face.map_or_else(
        || asked.to_string(),
        |(kind, face)| low.replace(&face.to_lowercase(), &kind),
    )
}

/// The kinds of `blocks`, the second of two alike as `Echo (2)`.
pub(super) fn kinds(blocks: &[Block]) -> Vec<String> {
    let kinds: Vec<String> = blocks.iter().map(|b| kind(b.module)).collect();
    labels(kinds.iter().map(String::as_str))
}

/// What the return on send `n` is called: its pedal's kind.
pub(super) fn return_name(project: &Project, n: usize) -> Option<String> {
    let pedal = project.topology().return_on(n)?.effects.first()?;
    Some(kind(pedal.module))
}

struct Gather<'a> {
    project: &'a Project,
    controls: Vec<Control>,
}

impl Gather<'_> {
    /// Adds the controls of `block` that `name` names.
    fn add(&mut self, block: BlockId, name: impl Fn(&ParamDescriptor) -> Option<(String, bool)>) {
        let Some(module) = self.project.block_descriptor(block) else {
            return;
        };
        for is in module.params {
            // Some follow the rest of the project, as a channel's output its group.
            if check_param_value(module, is.id, f64::from(is.default)).is_err() {
                continue;
            }
            let Some((name, rest)) = name(is) else {
                continue;
            };
            let default = self.project.parameter_default(block, is);
            let value = self.project.param(block, is.id).unwrap_or(default);
            self.controls.push(Control {
                name,
                place: Place::Param(block),
                is: *is,
                value,
                turned: words::turned(module.id, is),
                rest: rest && value == default,
            });
        }
    }

    /// Adds the pedals of a chain, each with a switch, its names after its
    /// kind's.
    fn chain(&mut self, blocks: &[Block], switched: bool) {
        for (block, kind) in blocks.iter().zip(kinds(blocks)) {
            if block.module == MISSING.id {
                continue;
            }
            if switched {
                self.controls.push(Control {
                    name: kind.clone(),
                    place: Place::On(block.id),
                    is: ON,
                    value: f64::from(u8::from(!block.bypass)),
                    turned: None,
                    rest: false,
                });
            }
            let many =
                (self.project.block_descriptor(block.id)).is_some_and(|m| m.params.len() > MANY);
            self.add(block.id, |is| Some((format!("{kind} {}", is.name), many)));
        }
    }

    /// Adds the mixer's channel `n`, or a group's strip: what every line of
    /// the mixer has.
    fn channel(&mut self, block: BlockId, channel: Option<usize>) {
        let prefix = channel.map(|n| (format!("ch{}_", n + 1), format!("Ch {} ", n + 1)));
        let project = self.project;
        self.add(block, |is| {
            let (id, name) = match &prefix {
                Some((id, name)) => (
                    is.id.strip_prefix(id.as_str())?,
                    is.name.strip_prefix(name.as_str())?,
                ),
                None => (is.id, is.name),
            };
            if let Some(send) = id.strip_prefix("send_") {
                let (letter, pre) = match send.strip_suffix("_pre") {
                    Some(letter) => (letter, true),
                    None => (send, false),
                };
                let n = letter.bytes().next()?.checked_sub(b'a')?;
                let to = return_name(project, usize::from(n))?;
                let end = if pre { " Pre-Fader" } else { "" };
                return Some((format!("{to} Send{end}"), pre));
            }
            Some(match id {
                "gain" => ("Volume".to_string(), false),
                "pan" => ("Pan".to_string(), false),
                "mute" | "solo" => (name.to_string(), false),
                _ => (name.to_string(), true),
            })
        });
    }
}

/// Whether `id` is a control of the drum `track` plays, or of its whole
/// instrument; the rest are other drums'.
fn drum(track: &Track, id: &str) -> bool {
    let TrackKind::Drum { note } = track.kind else {
        return true;
    };
    let is = track.target_descriptor();
    if is.id == kit::DESCRIPTOR.id && (note as usize) < kit::PADS.len() {
        let mut own = kit::knobs(note as usize);
        return id == "level" || own.any(|i| is.params[i].id == id);
    }
    let voices = ["kick_", "snare_", "hat_", "open_", "clap_"];
    let mine = voices.get(note as usize).copied().unwrap_or("");
    let open = note == 3 && id == "hat_tone";
    open || id.starts_with(mine) || !voices.iter().any(|v| id.starts_with(v))
}

/// Every strip of `project`, as the page names them: the tracks first, in
/// their order, then the groups, the returns, `Master` and `Song`.
pub(super) fn strips(project: &Project) -> Vec<Strip> {
    let topology = project.topology();
    let gathered = |fill: &dyn Fn(&mut Gather)| {
        let mut g = Gather {
            project,
            controls: Vec::new(),
        };
        fill(&mut g);
        g.controls
    };
    let mut strips = Vec::new();
    for (track, name) in project.tracks().iter().zip(tracks(project)) {
        let controls = gathered(&|g| {
            let Some(voice) = topology.voice(track.target) else {
                return;
            };
            g.channel(topology.mixer, Some(voice.channel));
            let many = track.target_descriptor().params.len() > MANY;
            g.add(track.target, |is| {
                let mine = drum(track, is.id);
                mine.then(|| (is.name.to_string(), many && track.kind == TrackKind::Kit))
            });
            if track.tunes() {
                g.controls
                    .push(own_control(TUNING, Place::Fine(track.seq), track.fine));
            }
            g.chain(&voice.effects, true);
        });
        let voice = Some(track.target);
        strips.push(Strip {
            name,
            voice,
            controls,
        });
    }
    for group in &topology.groups {
        let controls = gathered(&|g| {
            g.channel(group.strip.id, None);
            g.chain(&group.effects, true);
        });
        let name = format!("{} group", group.name);
        strips.push(Strip {
            name,
            voice: None,
            controls,
        });
    }
    for back in &topology.returns {
        let Some(name) = return_name(project, back.send) else {
            continue;
        };
        let letter = char::from(b'a' + back.send as u8);
        let controls = gathered(&|g| {
            g.add(topology.bus, |is| {
                (is.id.strip_prefix("return_")?.starts_with(letter))
                    .then(|| ("Volume".to_string(), false))
            });
            for block in &back.effects {
                g.add(block.id, |is| Some((is.name.to_string(), false)));
            }
        });
        let name = format!("{name} return");
        strips.push(Strip {
            name,
            voice: None,
            controls,
        });
    }
    let controls = gathered(&|g| {
        g.add(topology.bus, |is| {
            (is.id == "gain").then(|| ("Volume".to_string(), false))
        });
        g.chain(&topology.master, true);
        g.add(topology.limiter, |is| {
            Some((format!("Limiter {}", is.name), false))
        });
    });
    strips.push(Strip {
        name: "Master".to_string(),
        voice: None,
        controls,
    });
    if let Some(song) = project.songs().first() {
        let controls = [
            own_control(TEMPO, Place::Tempo(song.id), song.tempo),
            own_control(SWING, Place::Swing(song.id), song.swing),
        ];
        strips.push(Strip {
            name: "Song".to_string(),
            voice: None,
            controls: controls.into(),
        });
    }
    let names = labels(strips.iter().map(|s| s.name.as_str()));
    for (strip, name) in strips.iter_mut().zip(names) {
        strip.name = name;
    }
    strips
}

/// The names of the pads of the kit `track` plays, from pad 0 up.
pub(super) fn pads(project: &Project, track: &Track) -> Vec<String> {
    if project
        .block_descriptor(track.target)
        .is_some_and(|m| m.id == "confu.kit")
    {
        return kit::PADS.iter().map(|p| p.name.to_string()).collect();
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_as_a_person_writes_them() {
        for (value, text) in [
            (560.4, "560"),
            (0.35, "0.35"),
            (-4.5, "-4.5"),
            (12.0, "12"),
            (-0.001, "0"),
            (100.0, "100"),
        ] {
            assert_eq!(short(value), text);
        }
    }

    #[test]
    fn no_two_controls_of_a_strip_share_a_name() {
        for project in [Project::factory(), Project::trailer()] {
            for strip in strips(&project) {
                let mut names: Vec<_> = strip
                    .controls
                    .iter()
                    .map(|c| c.name.to_lowercase())
                    .collect();
                names.sort();
                let all = names.len();
                names.dedup();
                assert_eq!(names.len(), all, "{}", strip.name);
            }
        }
    }
}
