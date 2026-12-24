//! A track of one song put into another: its instrument, its sound, its
//! pedals and what moves them come along; its steps and its place in the mix
//! stay behind.

use confu_song::{
    Block, Chain, Command, KeySource, Project, Region, SampleRef, Sound, TRACK_NAME, TopologyEdit,
    Track,
};

/// `rich.json`, whose Lead has a modulator, with two pedals on that track:
/// one off, one that follows the kick.
fn rich() -> (Project, Track) {
    let text = include_str!("../../../../tests/project/rich.json");
    let mut project = Project::from_json(text).unwrap();
    let find = |name| (project.tracks().iter().find(|t| t.name == name)).cloned();
    let (lead, kick) = (find("Lead").unwrap(), find("Kick").unwrap());
    let ids: Vec<_> = project.fresh_ids().take(2).collect();
    let at = project.topology().voice(lead.target).unwrap().effects.len();
    for (i, module) in ["confu.overdrive", "confu.ducker"].into_iter().enumerate() {
        let edit = TopologyEdit::InsertBlock {
            chain: Chain::Voice(lead.target),
            index: at + i,
            block: Block::new(ids[i], module),
        };
        Command::Topology(edit).apply(&mut project).unwrap();
    }
    for edit in [
        TopologyEdit::SetBypass {
            block: ids[0],
            bypass: true,
        },
        TopologyEdit::SetKey {
            block: ids[1],
            key: Some(KeySource::Notes(kick.seq)),
        },
    ] {
        Command::Topology(edit).apply(&mut project).unwrap();
    }
    let drive = Command::SetParam {
        block: ids[0],
        id: "drive".into(),
        value: Some(0.7),
    };
    drive.apply(&mut project).unwrap();
    let lead = (project.tracks().iter().find(|t| t.seq == lead.seq)).unwrap();
    (project.clone(), lead.clone())
}

/// What `track` sounds like, without the IDs that differ between songs:
/// each block's module, whether it is off, its key and its params, then
/// its modulators and what they move, but for the track's channel: that
/// is its place in the mix, which stays.
fn sound(project: &Project, track: &Track) -> impl PartialEq + std::fmt::Debug + use<> {
    let topology = project.topology();
    let voice = topology.voice(track.target).unwrap();
    let blocks: Vec<_> = [voice.instrument]
        .into_iter()
        .chain(voice.effects.clone())
        .collect();
    let place = |id| blocks.iter().position(|b| b.id == id);
    let params = |id| project.params().get(&id).cloned().unwrap_or_default();
    let chain: Vec<_> = (blocks.iter())
        .map(|b| (b.module, b.bypass, b.trails, params(b.id)))
        .collect();
    let mut moved = Vec::new();
    for m in topology.modulators.iter().filter(|m| m.track == track.seq) {
        let routes: Vec<_> = (topology.routes.iter())
            .filter(|r| r.from == m.block.id && r.to != topology.mixer)
            .map(|r| (r.output, place(r.to), r.param.clone(), r.amount))
            .collect();
        moved.push((m.block.module, params(m.block.id), m.shape.clone(), routes));
    }
    (
        track.kind.clone(),
        track.colour.clone(),
        track.stick.clone(),
        chain,
        moved,
    )
}

#[test]
fn track_a_track_goes_into_another_song_with_its_sound() {
    let (from, lead) = rich();
    let mut song = Project::trailer();
    let before = song.clone();
    let (command, seq) = song.graft(&from, lead.seq).unwrap();
    let undo = command.apply(&mut song).unwrap();
    assert_eq!(song.tracks().len(), before.tracks().len() + 1);
    let new = song.tracks().last().unwrap();
    assert_eq!(new.seq, seq);
    assert_eq!(sound(&song, new), sound(&from, &lead));
    assert_ne!(sound(&song, new), sound(&song, &song.tracks()[0]));
    // The key was another song's track.
    let keys = &song.topology().voice(new.target).unwrap().effects;
    assert!(keys.iter().all(|b| b.key.is_none()));
    for pattern in song.patterns() {
        let steps = song.sequence(seq, pattern.id).unwrap();
        assert_eq!(steps, &Default::default(), "no steps come along");
    }
    song.validate().unwrap();
    undo.apply(&mut song).unwrap();
    assert!(song == before, "one undo takes it out");
}

#[test]
fn track_a_grafted_track_gets_a_name_of_its_own() {
    let from = Project::factory();
    let mut song = from.clone();
    let lead = from.tracks().last().unwrap();
    for name in ["Lead 2", "Lead 3"] {
        let (command, _) = song.graft(&from, lead.seq).unwrap();
        command.apply(&mut song).unwrap();
        assert_eq!(song.tracks().last().unwrap().name, name);
    }
    assert!(
        song.tracks()
            .iter()
            .all(|t| t.name.chars().count() <= TRACK_NAME)
    );
    // Until the mixer has no channel left, or for no track at all.
    while let Some((command, _)) = song.graft(&from, lead.seq) {
        command.apply(&mut song).unwrap();
    }
    assert_eq!(song.free_channel(), None);
    assert!(from.graft(&from, u32::MAX).is_none());
}

/// A lane of a shared drum kit takes a kit of its own along.
#[test]
fn track_alone_is_a_song_of_that_track() {
    let (rich, lead) = rich();
    for (project, track) in [(rich, lead)].into_iter().chain({
        let trailer = Project::trailer();
        trailer
            .tracks()
            .iter()
            .map(|t| (trailer.clone(), t.clone()))
            .collect::<Vec<_>>()
    }) {
        let alone = project.alone(track.seq).unwrap();
        alone.validate().unwrap();
        let [only] = alone.tracks() else {
            panic!("{} tracks", alone.tracks().len());
        };
        assert_eq!(only.name, track.name);
        assert_eq!(
            sound(&alone, only),
            sound(&project, &track),
            "{}",
            track.name
        );
        assert_eq!(alone.topology().voices.len(), 1);
    }
}

/// A sampler's track takes its sound and the recordings that is cut from
/// wherever it goes; a song that has them already shares them.
#[test]
fn track_keeps_the_sound_it_plays() {
    let mut from = Project::factory();
    let lead = from.tracks().last().unwrap().clone();
    let sample = |digit: &str| SampleRef {
        hash: digit.repeat(64),
        name: "Rim".into(),
        bytes: 4096,
    };
    let sound = |recording| Sound {
        name: "Rim".into(),
        regions: vec![Region::whole(Some(3), recording)],
    };
    for command in [
        Command::Topology(TopologyEdit::ReplaceInstrument {
            block: lead.target,
            module: "confu.sampler",
        }),
        Command::SetRecording {
            recording: 5,
            value: Some(sample("a")),
        },
        Command::SetSound {
            sound: 2,
            value: Some(sound(5)),
        },
        Command::PlaySound {
            block: lead.target,
            sound: Some(2),
        },
    ] {
        command.apply(&mut from).unwrap();
    }
    let alone = from.alone(lead.seq).unwrap();
    let file = Project::from_json(&alone.to_json()).unwrap();
    // Another recording is in the first place already.
    let mut song = Project::factory();
    Command::SetRecording {
        recording: 0,
        value: Some(sample("b")),
    }
    .apply(&mut song)
    .unwrap();
    for _ in 0..2 {
        let (command, seq) = song.graft(&file, file.tracks()[0].seq).unwrap();
        command.apply(&mut song).unwrap();
        let new = song.tracks().iter().find(|t| t.seq == seq).unwrap();
        assert_eq!(song.sound_of(new.target), Some(0));
        assert_eq!(song.sounds()[&0], sound(1));
        assert_eq!(song.recordings()[&1], sample("a"));
        assert_eq!((song.sounds().len(), song.recordings().len()), (1, 2));
    }
}

/// A name longer than a track's is cut to fit, with its number too.
#[test]
fn project_track_a_new_tracks_name_always_fits() {
    let mut project = Project::factory();
    let track = project.tracks()[0].seq;
    for want in ["Midnight", "Midnig 2"] {
        let name = project.free_track_name("Midnight choir");
        assert_eq!(name, want);
        let rename = Command::SetTrackName { track, name };
        rename.apply(&mut project).expect("the name fits");
    }
    assert_eq!(project.free_track_name("Tape of rain"), "Tape of");
}
