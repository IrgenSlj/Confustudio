//! The stems of a song: which places on the strip chain get a file of their
//! own, and what each file is called.

use alloc::{format, string::String, vec::Vec};

use crate::project::Project;
use crate::tap::Tap;

/// One stem: a stereo file of what one tap played.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stem {
    /// Its file, without the ending. A group's own tracks are in a folder
    /// named as the group's file is.
    pub name: String,
    /// Where it is heard.
    pub tap: Tap,
}

impl Stem {
    /// Whether it joins the sum itself: these alone add up to the mix
    /// before the master. The others are already in their group's.
    pub fn joins(&self) -> bool {
        !self.name.contains('/')
    }
}

impl Project {
    /// A stem for each channel, group and return, numbered in the mixer's
    /// order so that a folder lists them that way.
    pub fn stems(&self) -> Vec<Stem> {
        let topology = self.topology();
        let mut stems = Vec::new();
        let channels = |of: Option<usize>, folder: &str, stems: &mut Vec<Stem>| {
            let strip = of.map(|g| topology.groups[g].strip.id);
            let voices = topology.voices.iter().filter(|v| v.group == strip);
            for (i, voice) in voices.enumerate() {
                let tracks = self.tracks().iter();
                let names: Vec<_> = (tracks.filter(|t| t.target == voice.instrument.id))
                    .map(|t| t.name.as_str())
                    .collect();
                stems.push(Stem {
                    name: format!("{folder}{}", numbered(i, &names.join(" + "))),
                    tap: Tap::Post(voice.channel),
                });
            }
        };
        channels(None, "", &mut stems);
        let mut place = stems.len();
        for (g, group) in topology.groups.iter().enumerate() {
            let name = numbered(place, &group.name);
            place += 1;
            let folder = format!("{name}/");
            stems.push(Stem {
                name,
                tap: Tap::Group(g),
            });
            channels(Some(g), &folder, &mut stems);
        }
        for back in &topology.returns {
            let letter = char::from(b'A' + back.send as u8);
            stems.push(Stem {
                name: numbered(place, &format!("Return {letter}")),
                tap: Tap::Return(back.send),
            });
            place += 1;
        }
        stems
    }
}

fn numbered(place: usize, name: &str) -> String {
    format!("{:02} {}", place + 1, file_name(name))
}

/// `name` without what a file system refuses.
pub fn file_name(name: &str) -> String {
    let refused = |c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c);
    let safe = name.chars().map(|c| if refused(c) { '-' } else { c });
    let name: String = safe.collect();
    name.trim_matches(['.', ' ']).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, TopologyEdit};

    #[test]
    fn capture_stems_name_every_channel_group_and_return() {
        let mut song = Project::trailer();
        let topology = song.topology();
        let groups = topology.groups.len();
        let count = topology.voices.len() + groups + topology.returns.len();
        assert_eq!(song.stems().len(), count);
        let tracks = song.tracks()[..2].iter().map(|t| t.seq).collect();
        let strip = song.fresh_ids().next().expect("an id");
        let group = Command::Topology(TopologyEdit::GroupTracks {
            tracks,
            strip,
            name: "A/B".into(),
        });
        group.apply(&mut song).expect("a group");
        let stems = song.stems();
        assert_eq!(stems.len(), count + 1);
        let at = stems.iter().position(|s| s.tap == Tap::Group(groups));
        let group = &stems[at.expect("the group's own file")];
        assert!(group.name.ends_with(" A-B"), "{}", group.name);
        let members = (stems.iter()).filter(|s| s.name.starts_with(&format!("{}/", group.name)));
        assert!(members.count() > 0);
        let inside = stems.iter().filter(|s| !s.joins()).count();
        let grouped = song.topology().voices.iter().filter(|v| v.group.is_some());
        assert_eq!(inside, grouped.count());
        let mut names: Vec<_> = stems.iter().map(|s| &s.name).collect();
        let listed = names.clone();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), stems.len(), "no two alike: {listed:?}");
        assert!(stems.iter().all(|s| s.tap.point(&song).is_some()));
    }
}
