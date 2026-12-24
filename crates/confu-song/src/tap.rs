//! The strip chain's named taps (B4). A voice's sound runs through its
//! inserts and its mixer strip into a group or the sum, joined there by the
//! returns; the sum runs through the master's gain and inserts into the
//! limiter. Each name is one place on that way, wherever the engine keeps
//! it. Meters measure a channel at the same places.

use confu_modules::{master, mixer};
use confu_sdk::TapPoint;

use crate::compile::slot_of;
use crate::project::Project;

/// A place on the strip chain to listen, record or measure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    /// A mixer channel after its EQ and filter, before fader, pan and mute.
    Pre(usize),
    /// A mixer channel as it joins its group or the sum.
    Post(usize),
    /// A group, by its place in the song, as it joins the sum.
    Group(usize),
    /// The return on a send, at its level, as it joins the sum.
    Return(usize),
    /// The sum of the ungrouped channels, the groups and the returns.
    Premaster,
    /// What is heard: after the master's gain, inserts and limiter.
    Master,
}

impl Tap {
    /// Where the engine playing `project` keeps this tap; `None` when the
    /// song has no such channel, group or return.
    pub fn point(self, project: &Project) -> Option<TapPoint> {
        let topology = project.topology();
        let voice = |channel| topology.voices.iter().any(|v| v.channel == channel);
        let (block, channel) = match self {
            Self::Pre(n) => (topology.mixer, voice(n).then_some(Some(mixer::PRE + n))?),
            Self::Post(n) => (topology.mixer, voice(n).then_some(Some(n))?),
            Self::Group(n) => (topology.groups.get(n)?.strip.id, None),
            Self::Return(send) => (topology.bus, topology.return_on(send).map(|_| Some(send))?),
            Self::Premaster => (topology.bus, Some(master::SUM)),
            Self::Master => (topology.limiter, None),
        };
        let slot = slot_of(project, block)? as usize;
        Some(TapPoint { slot, channel })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Block, Chain, Command, Cue, TopologyEdit, compile};
    use alloc::{vec, vec::Vec};
    use confu_engine::{Engine, Patch};

    const SR: f32 = 48_000.0;
    const FRAMES: usize = 96_000;

    /// The trailer with its first two tracks in a group, and a pedal
    /// that looks ahead on one of them, on the group and on a channel
    /// outside it, so the group joins the sum later than the channels.
    fn song() -> Project {
        let mut song = Project::trailer();
        let tracks = song.tracks()[..2].iter().map(|t| t.seq).collect();
        let strip = song.fresh_ids().next().expect("an id");
        let group = Command::Topology(TopologyEdit::GroupTracks {
            tracks,
            strip,
            name: "Drums".into(),
        });
        group.apply(&mut song).expect("a group");
        let topology = song.topology();
        let alone = topology.voices.iter().find(|v| v.group.is_none());
        let member = topology.voices.iter().find(|v| v.group.is_some());
        let voices = [alone, member].map(|v| v.expect("both kinds").instrument.id);
        let chains = voices.map(Chain::Voice).into_iter();
        for chain in chains.chain([Chain::Group(strip)]) {
            put(&mut song, chain, "confu.overdrive");
        }
        song
    }

    fn put(song: &mut Project, chain: Chain, module: &'static str) {
        let block = Block::new(song.fresh_ids().next().expect("an id"), module);
        let edit = Command::Topology(TopologyEdit::InsertBlock {
            chain,
            index: 0,
            block,
        });
        edit.apply(song).expect("one more pedal");
    }

    /// `song` played for [`FRAMES`] with `taps` on: the program's left side
    /// and each tap from the frame the clock started, in time.
    fn play(song: &Project, taps: &[Tap], block: usize) -> (Vec<f32>, Vec<[Vec<f32>; 2]>) {
        let drop = song.patterns()[10].id; // the second drop, the busiest
        let cue = Cue {
            pattern: drop,
            ..Cue::first(song)
        };
        let patch = compile(song, cue).to_json();
        let patch = Patch::from_json(&patch, &confu_modules::MODULES).expect("a patch");
        let mut engine = Engine::with_patch(&confu_modules::MODULES, SR, 128, &patch);
        let points: Vec<_> = (taps.iter())
            .map(|t| t.point(song).unwrap_or_else(|| panic!("{t:?}")))
            .collect();
        engine.tap(&points, FRAMES);
        engine.play();
        let (mut left, mut right) = (vec![0.0; FRAMES], vec![0.0; FRAMES]);
        for (l, r) in left.chunks_mut(block).zip(right.chunks_mut(block)) {
            engine.process(l, r);
        }
        let heard = (0..taps.len())
            .map(|i| {
                let tap = engine.tapped(i).expect("a tap");
                assert_eq!(tap.left.len(), FRAMES);
                [tap.left, tap.right].map(|side| side[tap.late..].to_vec())
            })
            .collect();
        (left, heard)
    }

    fn peak(x: &[f32]) -> f32 {
        x.iter().fold(0.0, |p, x| p.max(x.abs()))
    }

    /// Every tap that joins the sum, as the song is routed.
    fn joining(song: &Project) -> Vec<Tap> {
        let topology = song.topology();
        let alone = topology.voices.iter().filter(|v| v.group.is_none());
        (alone.map(|v| Tap::Post(v.channel)))
            .chain((0..topology.groups.len()).map(Tap::Group))
            .chain(topology.returns.iter().map(|r| Tap::Return(r.send)))
            .collect()
    }

    /// Channels, groups and returns add up to the premaster to the last
    /// bits, look-ahead pedals and all, whatever block the host asks for.
    #[test]
    fn post_taps_null_against_the_premaster() {
        let song = song();
        let mut taps = joining(&song);
        assert!(taps.contains(&Tap::Group(0)) && taps.contains(&Tap::Return(0)));
        taps.push(Tap::Premaster);
        let (_, mut heard) = play(&song, &taps, 128);
        assert_eq!(heard, play(&song, &taps, 300).1, "any block size");
        let sum = heard.pop().expect("the premaster");
        for side in 0..2 {
            assert!(peak(&sum[side]) > 0.1, "it plays");
            let left_over = (0..sum[side].len()).map(|i| {
                let parts = heard.iter().map(|tap| tap[side].get(i));
                let parts: Option<f64> = parts.map(|x| x.map(|&x| f64::from(x))).sum();
                parts.map_or(0.0, |parts| (parts - f64::from(sum[side][i])).abs())
            });
            let db = 20.0 * left_over.fold(1e-12, f64::max).log10();
            assert!(db < -120.0, "side {side}: {db:.1} dB left over");
        }
    }

    /// Each tap answers to its own control and to none that comes after it.
    #[test]
    fn each_tap_is_its_own_place_on_the_chain() {
        let song = song();
        let topology = song.topology();
        let channel = |grouped: bool| {
            let voice = (topology.voices.iter()).find(|v| v.group.is_some() == grouped);
            voice.expect("both kinds").channel
        };
        let (member, alone) = (channel(true), channel(false));
        let strip = topology.groups[0].strip.id;
        let (mixer, bus) = (topology.mixer, topology.bus);
        let taps = [
            Tap::Pre(member),
            Tap::Post(member),
            Tap::Group(0),
            Tap::Return(0),
            Tap::Premaster,
            Tap::Master,
        ];
        let (program, plain) = play(&song, &taps, 128);
        let peaks = plain.iter().map(|tap| peak(&tap[0]));
        let quiet: Vec<_> = (taps.iter().zip(peaks))
            .filter(|(_, p)| *p < 0.001)
            .collect();
        assert!(quiet.is_empty(), "all sound, but {quiet:?}");
        assert!(program.ends_with(&plain[5][0]), "the master is the program");
        // A control, and the first tap that hears it.
        let ch = |n: usize, what: &str| alloc::format!("ch{}_{what}", n + 1);
        for (block, id, value, first) in [
            (mixer, ch(member, "eq_low"), 12.0, 0),
            (mixer, ch(member, "mute"), 1.0, 1),
            (strip, "mute".into(), 1.0, 2),
            (bus, "return_a".into(), 0.0, 3),
            (mixer, ch(alone, "mute"), 1.0, 4),
            (bus, "gain".into(), -12.0, 5),
        ] {
            let mut changed = song.clone();
            let edit = Command::SetParam {
                block,
                id: id.clone(),
                value: Some(value),
            };
            edit.apply(&mut changed).expect("a setting");
            let (_, heard) = play(&changed, &taps, 128);
            for (i, tap) in taps.iter().enumerate() {
                let moved = heard[i] != plain[i];
                assert!(i >= first || !moved, "{id} moves {tap:?}");
                assert!(i != first || moved, "{id} leaves {tap:?}");
            }
            if value == 1.0 && first < 3 {
                assert_eq!(peak(&heard[first][0]), 0.0, "{id}: silent");
            }
        }
        for none in [Tap::Pre(15), Tap::Post(15), Tap::Group(9), Tap::Return(7)] {
            assert_eq!(none.point(&song), None, "{none:?}");
        }
    }
}
