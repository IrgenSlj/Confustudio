//! What the mixer's Delete key takes away: the selected track, group or
//! return; or, with the master selected, every move made on the mix, the
//! same key then being Reset. Each is one undo step.

use std::collections::BTreeSet;

use confu_session::Session;
use confu_song::{BlockId, Chain, Command, Project, TopologyEdit, Track};
use confu_widgets::strings::Text;

use crate::chains;
use crate::seq::Focus;

/// The tracks' faders after a reset, in decibels: room for many tracks to
/// add up. Groups, returns and the master go back to their defaults.
const RESET_DB: f64 = -3.0;

/// A press on the key's way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Ask whether what is selected should go.
    Ask,
    /// Take the question back.
    Cancel,
    /// Do what was asked.
    Confirm,
}

/// What the key acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The whole mix, back to neutral.
    Mix,
    /// A track, by its sequencer.
    Track(BlockId),
    /// A group and its tracks, by its strip.
    Group(BlockId),
    /// The return on a send.
    Return(usize),
}

/// What the key would act on now, or `None` where no track would be left:
/// a song keeps at least one.
pub fn target(session: &Session) -> Option<Target> {
    let target = match chains::current(session) {
        Some(Chain::Master) => return Some(Target::Mix),
        Some(Chain::Return(send)) => return Some(Target::Return(send)),
        Some(Chain::Group(strip)) => Target::Group(strip),
        Some(Chain::Voice(_)) | None => Target::Track(Focus::of(session)?.track.seq),
    };
    let project = session.project();
    (target.tracks(project).len() < project.tracks().len()).then_some(target)
}

impl Target {
    /// The tracks that go.
    fn tracks(self, project: &Project) -> Vec<&Track> {
        let topology = project.topology();
        let goes = |track: &&Track| match self {
            Self::Track(seq) => track.seq == seq,
            Self::Group(strip) => {
                (topology.voice(track.target)).is_some_and(|v| v.group == Some(strip))
            }
            Self::Mix | Self::Return(_) => false,
        };
        project.tracks().iter().filter(goes).collect()
    }

    /// What it is called: a return by its letter and its pedal.
    pub fn name(self, project: &Project) -> String {
        let topology = project.topology();
        match self {
            Self::Mix => Text::Mix.name().to_owned(),
            Self::Track(_) => (self.tracks(project).first())
                .map(|track| track.name.clone())
                .unwrap_or_default(),
            Self::Group(strip) => (topology.group(strip))
                .map(|group| group.name.clone())
                .unwrap_or_default(),
            Self::Return(send) => {
                let letter = chains::letter(send);
                match topology.return_on(send).and_then(|r| r.effects.first()) {
                    Some(pedal) => format!("{letter} {}", chains::name(send, Some(pedal))),
                    None => letter.to_string(),
                }
            }
        }
    }

    /// The one edit that does it, or `None` when it would change nothing:
    /// the mix is neutral already.
    pub fn command(self, project: &Project) -> Option<Command> {
        let commands = match self {
            Self::Mix => reset(project),
            Self::Return(send) => vec![Command::Topology(TopologyEdit::RemoveReturn(send))],
            Self::Track(_) => remove(project, &self.tracks(project)),
            Self::Group(strip) => {
                let ungroup = Command::Topology(TopologyEdit::Ungroup(strip));
                let mut commands = vec![ungroup];
                commands.extend(remove(project, &self.tracks(project)));
                commands
            }
        };
        (!commands.is_empty()).then_some(Command::Batch(commands))
    }

    /// The recordings that would go unplayed with it, by number.
    pub fn recordings(self, project: &Project) -> BTreeSet<u32> {
        project.only_played_by(&voices(project, &self.tracks(project)))
    }

    /// What goes, for the screen, in a few words.
    pub fn warning(self, project: &Project) -> String {
        match self {
            Self::Mix => Text::ResetWarning.name().to_owned(),
            Self::Return(_) => Text::ReturnWarning.with(self.name(project)),
            Self::Track(_) => Text::TrackWarning.with(self.name(project)),
            Self::Group(_) => Text::GroupWarning.with(match self.tracks(project).len() {
                1 => Text::OneTrack.name().to_owned(),
                count => Text::ManyTracks.with(count),
            }),
        }
    }
}

/// The voices that only `tracks` play.
fn voices(project: &Project, tracks: &[&Track]) -> Vec<BlockId> {
    let goes = |seq| tracks.iter().any(|track| track.seq == seq);
    let mut voices: Vec<BlockId> = Vec::new();
    for track in tracks {
        let played = (project.tracks().iter()).any(|t| t.target == track.target && !goes(t.seq));
        let voiced = project.topology().voice(track.target).is_some();
        if voiced && !played && !voices.contains(&track.target) {
            voices.push(track.target);
        }
    }
    voices
}

/// Removing `tracks`, and each voice no other track plays.
fn remove(project: &Project, tracks: &[&Track]) -> Vec<Command> {
    let voices = voices(project, tracks);
    (tracks
        .iter()
        .map(|track| TopologyEdit::RemoveTrack(track.seq)))
    .chain(voices.into_iter().map(TopologyEdit::RemoveVoice))
    .map(Command::Topology)
    .collect()
}

/// Every setting of the mixer, the pedals, the groups and the master back
/// to its default, and the tracks' faders to [`RESET_DB`]. The instruments
/// keep their sound and the pedals their places.
fn reset(project: &Project) -> Vec<Command> {
    let topology = project.topology();
    let faders: Vec<String> = (topology.voices.iter())
        .map(|voice| format!("ch{}_gain", voice.channel + 1))
        .collect();
    let mut commands = Vec::new();
    for block in topology.blocks() {
        let instrument = (topology.voices.iter()).any(|voice| voice.instrument.id == block.id);
        if instrument || topology.modulator(block.id).is_some() {
            continue;
        }
        for param in project
            .block_descriptor(block.id)
            .map_or(&[][..], |d| d.params)
        {
            let fader = block.id == topology.mixer && faders.iter().any(|id| id == param.id);
            let to = fader.then_some(RESET_DB);
            let default = project.parameter_default(block.id, param);
            let now = project.param(block.id, param.id).unwrap_or(default);
            if now != to.unwrap_or(default) {
                commands.push(Command::SetParam {
                    block: block.id,
                    id: param.id.to_owned(),
                    value: to,
                });
            }
        }
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_session::{Actor, Select};

    /// A session with `track` selected.
    fn on(track: &str) -> Session {
        let mut session = Session::new(Project::legacy_factory());
        let seq = (session.project().tracks().iter())
            .find(|t| t.name == track)
            .expect("the track")
            .seq;
        session.select(Select::Track(seq));
        session
    }

    /// Does `command` in one undo step.
    fn run(session: &mut Session, command: Command) {
        session
            .apply(Actor::User, None, command, 0.0)
            .expect("an edit the song takes");
    }

    /// A deleted track takes the voice only it plays; one of a kit's
    /// leaves the kit to the others.
    #[test]
    fn a_track_goes_with_the_voice_only_it_plays() {
        for (name, voices) in [("Bass", 1), ("Kick", 0)] {
            let mut session = on(name);
            let before = session.project().clone();
            let target = target(&session).expect("a track to spare");
            assert_eq!(target.name(&before), name);
            run(&mut session, target.command(&before).expect("an edit"));
            let after = session.project();
            assert_eq!(after.tracks().len() + 1, before.tracks().len());
            let gone = before.topology().voices.len() - after.topology().voices.len();
            assert_eq!(gone, voices, "{name}");
            session.undo(Actor::User).expect("one step");
            assert_eq!(session.project(), &before);
        }
    }

    /// A group goes with its tracks, but never with every track there is.
    #[test]
    fn a_group_goes_with_its_tracks_unless_they_are_all_there_are() {
        let mut session = on("Bass");
        let tracks = session.project().tracks();
        let own = |t: &&Track| tracks.iter().filter(|o| o.target == t.target).count() == 1;
        let two: Vec<BlockId> = tracks.iter().filter(own).map(|t| t.seq).take(2).collect();
        let strip = session.project().fresh_ids().next().expect("an id");
        let group = Command::Topology(TopologyEdit::GroupTracks {
            tracks: two.clone(),
            strip,
            name: "Low".to_owned(),
        });
        run(&mut session, group);
        session.select(Select::Block(strip));
        let before = session.project().clone();
        let target = target(&session).expect("a group to spare");
        assert_eq!(target, Target::Group(strip));
        assert!(target.warning(&before).contains("2 tracks"));
        run(&mut session, target.command(&before).expect("an edit"));
        assert!(session.project().topology().groups.is_empty());
        assert!((session.project().tracks().iter()).all(|t| !two.contains(&t.seq)));

        // Down to one track, and to one group of all of them.
        let mut session = Session::new(before);
        while session.project().tracks().len() > 2 {
            let track = (session.project().tracks().iter())
                .find(|t| !two.contains(&t.seq))
                .expect("a track outside the group");
            let commands = remove(session.project(), &[track]);
            run(&mut session, Command::Batch(commands));
        }
        session.select(Select::Block(strip));
        assert_eq!(super::target(&session), None, "every track is in the group");
        session.select(Select::Track(two[0]));
        assert_eq!(super::target(&session), Some(Target::Track(two[0])));
    }

    /// A reset puts the mixer and every pedal back, the tracks' faders to
    /// their rest, and leaves the instruments and the pedals in place; a
    /// second one has nothing to do.
    #[test]
    fn a_reset_mix_keeps_the_instruments_and_the_pedals() {
        let mut session = on("Bass");
        let bus = session.project().topology().bus;
        session.select(Select::Block(bus));
        let target = target(&session).expect("the mix");
        assert_eq!(target, Target::Mix);
        let before = session.project().clone();
        run(&mut session, target.command(&before).expect("an edit"));
        let after = session.project();
        assert_eq!(after.topology(), before.topology());
        for voice in &after.topology().voices {
            let sound = voice.instrument.id;
            assert_eq!(after.params().get(&sound), before.params().get(&sound));
            let fader = format!("ch{}_gain", voice.channel + 1);
            let level = after.param(after.topology().mixer, &fader);
            assert_eq!(level, Some(RESET_DB));
        }
        assert_eq!(after.param(bus, "gain"), None, "the master at its default");
        assert_eq!(target.command(after), None, "nothing left to do");
    }
}
