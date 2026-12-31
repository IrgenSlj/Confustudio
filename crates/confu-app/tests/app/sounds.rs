//! Tests of a sound loaded on a track.

use super::*;
use confu_app::{Ask, Mic};
use confu_assets::study::Study;
use confu_modules::sampler::WHOLE;
use confu_song::{BlockId, Place, Region, SampleRef};

const WIDE: Vec2 = vec2(1440.0, 900.0);

fn file(name: &str) -> SampleRef {
    SampleRef {
        hash: "ab".repeat(32),
        name: name.into(),
        bytes: 16 + 4 * 48_000,
    }
}

/// A song whose last track is a sampler in focus, its panel open, and that
/// sampler.
fn driver(size: Vec2) -> (Driver, BlockId) {
    let mut project = Project::factory();
    let track = project.tracks().last().unwrap().clone();
    let swap = confu_song::TopologyEdit::ReplaceInstrument {
        block: track.target,
        module: "confu.sampler",
    };
    Command::Topology(swap).apply(&mut project).unwrap();
    let mut d = Driver::with(project, size);
    d.focus_track(&track.name);
    d.tap(Text::InstrumentKey.name());
    d.frame(Vec::new());
    (d, track.target)
}

/// With recordings in the library, Load sound lists them, the newest first,
/// and brings the one tapped to the sampler that asked; Open file is there
/// for another.
#[test]
fn studio_library_the_sampler_lists_the_same_recordings() {
    for size in [WIDE, vec2(390.0, 844.0)] {
        let (mut d, sampler) = driver(size);
        assert_eq!(d.app.asks(), Some(Ask::Library), "{size}");
        let long = "a recording whose name goes on and on past any key";
        d.app.library(crate::deck::library(&["horn", long, "door"]));
        d.frame(Vec::new());
        d.tap(Text::LoadSound.name());
        d.idle(50.0);
        assert_eq!(d.app.asks(), None, "{size}: the list, not the chooser");
        assert!(d.shows("horn: 1:01") && d.shows("door: 1:03"), "{size}");
        d.tap("door: 1:03");
        assert_eq!(d.app.asks(), Some(Ask::LoadSound(sampler, [2; 32])));
        d.frame(Vec::new());
        assert!(!d.shows("horn: 1:01"), "{size}: it closes");
        d.app.load_sound(file("door.wav")).unwrap();
        d.frame(Vec::new());
        assert!(d.app.session().project().sound_of(sampler).is_some());

        d.tap(Text::LoadSound.name());
        d.idle(50.0);
        d.tap(Text::OpenFile.name());
        assert_eq!(d.app.asks(), Some(Ask::Sound(sampler)), "{size}");
    }
}

/// Load sound asks the page for a file; the sampler plays the one it
/// chose, by its name, in one undo step, and the engine is told.
#[test]
fn pattern_e2_a_file_plays_on_the_sampler_that_asked() {
    for size in [WIDE, vec2(390.0, 844.0)] {
        let (mut d, sampler) = driver(size);
        let before = d.app.session().project().clone();
        assert!(d.shows(Text::NoSoundYet.name()));
        d.tap(Text::LoadSound.name());
        assert_eq!(d.app.asks(), Some(Ask::Sound(sampler)));
        d.app.load_sound(file("My\u{7} Break.v2.wav")).unwrap();
        d.frame(Vec::new());
        d.frame(Vec::new());
        assert!(d.shows("My Break.v2") && !d.shows(Text::NoSoundYet.name()));
        let project = d.app.session().project();
        let sound = &project.sounds()[&project.sound_of(sampler).unwrap()];
        assert_eq!(sound.regions, [Region::whole(None, 0)]);
        assert!(
            d.app.patch().unwrap().contains(&"ab".repeat(32)),
            "the engine is told"
        );
        d.key("KeyZ", Modifiers::COMMAND);
        d.idle(50.0);
        assert!(d.app.session().project() == &before, "{size}");
    }
}

/// Mic asks the page to record, shows how long it has, and a second tap ends
/// it: the recording plays on that sampler as a file does.
#[test]
fn sampler_microphone_records_for_the_sampler_that_asked() {
    for size in [WIDE, vec2(390.0, 844.0)] {
        let (mut d, sampler) = driver(size);
        d.tap(Text::MicTip.name());
        assert_eq!(d.app.asks(), Some(Ask::Mic(sampler)));
        d.frame(Vec::new());
        assert!(d.shows(Text::MicAsked.name()));
        d.app.listening(Mic::Waits(0.5));
        d.frame(Vec::new());
        assert!(d.shows(Text::NextBar.name()));
        d.app.listening(Mic::On {
            seconds: 67.4,
            level: 0.5,
        });
        d.frame(Vec::new());
        assert!(d.shows("1:07") && !d.shows(Text::NoSoundYet.name()));
        d.tap(Text::LoadSound.name());
        assert_eq!(d.app.asks(), None, "one at a time");
        d.tap(Text::EndMic.name());
        assert_eq!(d.app.asks(), Some(Ask::EndMic));
        d.app.listening(Mic::Ends(0.5));
        d.frame(Vec::new());
        assert!(d.shows(Text::LastBar.name()));
        d.tap(Text::EndMic.name());
        assert_eq!(d.app.asks(), Some(Ask::EndMic), "or at once");
        d.app.listening(Mic::Off);
        d.app.load_sound(file("Recording.wav")).unwrap();
        d.frame(Vec::new());
        d.frame(Vec::new());
        assert!(d.shows("Recording") && d.shows(Text::MicTip.name()));
        assert!(d.app.session().project().sound_of(sampler).is_some());
    }
}

/// A file that comes too late is refused with the reason, and changes
/// nothing: its track went, or plays something else by now.
#[test]
fn pattern_e2_a_file_for_a_sampler_that_went_is_refused() {
    let (mut d, block) = driver(WIDE);
    assert!(d.app.load_sound(file("a.wav")).is_err(), "nobody asked");
    d.tap(Text::LoadSound.name());
    let swap = confu_song::TopologyEdit::ReplaceInstrument {
        block,
        module: "confu.synth",
    };
    let mut project = d.app.session().project().clone();
    Command::Topology(swap).apply(&mut project).unwrap();
    d.app.import(project.clone(), false).unwrap();
    let why = d.app.load_sound(file("a.wav")).unwrap_err();
    assert_eq!(why, format!("{}.", Text::SamplerGone.name()));
    assert!(d.app.session().project() == &project);
}

/// A take goes on a sampler track of its own, in hand and in one undo step;
/// or on the track in hand while that is a sampler with nothing to play.
#[test]
fn capture_share_bars_a_take_plays_on_a_sampler_track() {
    let mut d = Driver::sized(WIDE);
    let before = d.app.session().project().clone();
    d.app.take_on_track(file("CONFUstudio take.wav")).unwrap();
    d.frame(Vec::new());
    d.frame(Vec::new());
    let project = d.app.session().project();
    assert_eq!(project.tracks().len(), before.tracks().len() + 1);
    let track = project.tracks().last().unwrap();
    assert_eq!(track.name, "Take");
    let sound = &project.sounds()[&project.sound_of(track.target).unwrap()];
    assert_eq!(sound.regions, [Region::whole(None, 0)]);
    d.tap(Text::InstrumentKey.name());
    d.frame(Vec::new());
    assert!(
        d.shows("Take") && d.shows(Text::LoadSound.name()),
        "in hand"
    );
    d.key("KeyZ", Modifiers::COMMAND);
    d.idle(50.0);
    assert!(d.app.session().project() == &before, "one step");

    let (mut d, sampler) = driver(WIDE);
    let tracks = d.app.session().project().tracks().len();
    d.app.take_on_track(file("Take.wav")).unwrap();
    let project = d.app.session().project();
    assert_eq!(project.tracks().len(), tracks);
    assert!(project.sound_of(sampler).is_some());
    // That one plays something now, so the next take gets its own.
    for name in ["Take", "Take 2"] {
        d.app.take_on_track(file("Take.wav")).unwrap();
        assert_eq!(
            d.app.session().project().tracks().last().unwrap().name,
            name
        );
    }
    assert_eq!(d.app.session().project().tracks().len(), tracks + 2);
}

/// Four strokes a quarter of a second apart, each weaker, as the page
/// studies them.
fn study() -> Study {
    let mut pcm = vec![0.0_f32; 48_000];
    for (n, level) in [0.9_f32, 0.5, 0.25, 0.12].into_iter().enumerate() {
        for i in 0..4_000 {
            let turn = if i / 20 % 2 == 0 { level } else { -level };
            pcm[n * 12_000 + i] = turn * (1.0 - i as f32 / 4_000.0);
        }
    }
    let bytes = confu_assets::canonical(48_000, &[&pcm]).unwrap();
    Study::of(&confu_assets::Sample::from_canonical(&bytes).unwrap())
}

/// Whether a line on the screen has `words` in it.
fn says(d: &Driver, words: &str) -> bool {
    let mut lines = d.nodes.iter().filter_map(|(_, n)| n.value().or(n.label()));
    lines.any(|line| line.contains(words))
}

/// The screen shows the wave of the recording in hand: the page is asked
/// for its study once, and again only when it was not there.
#[test]
fn sampler_wave_the_page_studies_a_recording_once() {
    let (mut d, _) = driver(WIDE);
    assert_eq!(d.app.wants_study(), None, "nothing to show yet");
    d.tap(Text::LoadSound.name());
    d.app.load_sound(file("Break.wav")).unwrap();
    d.idle(50.0);
    let hash = "ab".repeat(32);
    assert_eq!(d.app.wants_study(), Some(hash.clone()));
    d.idle(50.0);
    assert_eq!(d.app.wants_study(), None, "asked already");
    let wave = Text::RecordingOf.with("Break");
    assert!(d.shows(&wave));

    d.app.studied(&hash, None);
    d.idle(50.0);
    let gone = Text::NotInBrowser.name();
    assert!(says(&d, gone));
    assert_eq!(d.app.wants_study(), None, "not again by itself");
    d.app.load_sound(file("Break.wav")).unwrap();
    d.idle(50.0);
    assert_eq!(
        d.app.wants_study(),
        Some(hash.clone()),
        "it may be there now"
    );
    d.app.studied(&hash, Some(study()));
    d.idle(50.0);
    assert!(says(&d, "1.00 s") && !says(&d, gone));
    let start = Text::PointOf.with("Start");
    assert!(d.shows(&start), "its ends can be dragged");
}

/// A recording in pieces shows how many there are, and its ends no more.
#[test]
fn sampler_wave_shows_the_pieces_of_a_kit() {
    let (mut d, sampler) = driver(WIDE);
    let project = d.app.session().project();
    let track = project.tracks().iter().find(|t| t.target == sampler);
    let cuts = Place::Cuts(&[0, 12_000, 24_000, 36_000]);
    let chop = project.sampled(track.unwrap().seq, file("Break"), cuts);
    let mut project = project.clone();
    chop.unwrap().apply(&mut project).unwrap();
    d.app.import(project, false).unwrap();
    d.idle(50.0);
    d.app.studied(&"ab".repeat(32), Some(study()));
    d.idle(50.0);
    assert!(says(&d, &Text::PiecesOf.with(4)));
    assert!(!d.shows(&Text::PointOf.with("Start")));
}

/// Where the pieces of what `sampler` plays start, in order.
fn starts(d: &Driver, sampler: BlockId) -> Vec<u32> {
    let project = d.app.session().project();
    let sound = &project.sounds()[&project.sound_of(sampler).unwrap()];
    let mut starts: Vec<_> = sound.regions.iter().map(|r| r.start).collect();
    starts.sort_unstable();
    starts
}

/// A driver whose sampler plays four strokes the page has studied.
fn studied(size: Vec2) -> (Driver, BlockId) {
    let (mut d, sampler) = driver(size);
    d.tap(Text::LoadSound.name());
    d.app.load_sound(file("Break.wav")).unwrap();
    d.app.studied(&"ab".repeat(32), Some(study()));
    d.idle(50.0);
    (d, sampler)
}

/// The panel's keys cut the recording at its hits or into equal parts, more
/// or fewer of them, each press one undo step; the track becomes a kit.
#[test]
fn sampler_cuts_the_keys_cut_a_recording() {
    for size in [WIDE, vec2(390.0, 844.0)] {
        let (mut d, sampler) = studied(size);
        let whole = d.app.session().project().clone();
        let hits = study().strongest(study().usual as usize);
        assert!(hits.len() > 2, "{hits:?}");
        d.tap(Text::CutHits.name());
        d.idle(50.0);
        assert_eq!(starts(&d, sampler), hits, "{size}");
        let kind = |d: &Driver| {
            let tracks = d.app.session().project().tracks();
            tracks
                .iter()
                .find(|t| t.target == sampler)
                .unwrap()
                .kind
                .clone()
        };
        assert_eq!(kind(&d), confu_song::TrackKind::Kit);
        d.tap(Text::FewerPieces.name());
        d.idle(50.0);
        assert_eq!(starts(&d, sampler), study().strongest(hits.len() - 1));
        d.tap(Text::MorePieces.name());
        d.idle(50.0);
        assert_eq!(starts(&d, sampler), hits);
        d.tap(Text::CutEqual.name());
        d.idle(50.0);
        assert_eq!(starts(&d, sampler), study().equal[3]);
        d.tap(Text::MorePieces.name());
        d.idle(50.0);
        assert_eq!(starts(&d, sampler), study().equal[4]);
        d.tap(Text::CutWhole.name());
        d.idle(50.0);
        assert_eq!(starts(&d, sampler), [0]);
        for _ in 0..6 {
            d.key("KeyZ", Modifiers::COMMAND);
            d.idle(50.0);
        }
        assert!(d.app.session().project() == &whole, "a step a press");
    }
}

/// A piece is split at the hit inside it, and joined with the next again.
#[test]
fn sampler_cuts_a_piece_is_split_and_joined() {
    let (mut d, sampler) = studied(WIDE);
    let split = Text::SplitPieceTip.name();
    d.tap(split);
    d.idle(50.0);
    let two = starts(&d, sampler);
    assert_eq!(two.len(), 2);
    let hits: Vec<u32> = study().hits.iter().map(|h| h.0).collect();
    assert!(hits.contains(&two[1]), "{two:?} at one of {hits:?}");
    d.tap(split);
    d.idle(50.0);
    assert_eq!(starts(&d, sampler).len(), 3);
    for left in [2, 1, 1] {
        d.tap(Text::JoinPieceTip.name());
        d.idle(50.0);
        assert_eq!(starts(&d, sampler).len(), left);
    }
}

/// Two fingers move two cuts in one undo step, which calling one off calls
/// off; a cut stops at its neighbour.
#[test]
fn sampler_cuts_fingers_move_cuts_on_the_wave() {
    let (mut d, sampler) = studied(WIDE);
    d.tap(Text::CutEqual.name());
    d.idle(50.0);
    for _ in 0..2 {
        d.tap(Text::FewerPieces.name());
        d.idle(50.0);
    }
    let before = starts(&d, sampler);
    assert_eq!(before.len(), 4);
    let (a, b) = (
        d.centre(&Text::CutOf.with(2)),
        d.centre(&Text::CutOf.with(4)),
    );
    let by = vec2(30.0, 0.0);
    d.fingers(&[(5, Phase::Down, a), (6, Phase::Down, b)]);
    d.fingers(&[(5, Phase::Move, a + by), (6, Phase::Move, b - by)]);
    d.idle(20.0);
    let now = starts(&d, sampler);
    assert!(now[1] > before[1] && now[3] < before[3], "{now:?}");
    assert_eq!([now[0], now[2]], [before[0], before[2]]);
    d.fingers(&[(5, Phase::Up, a + by), (6, Phase::Up, b - by)]);
    d.idle(50.0);
    let undo = |d: &mut Driver| {
        d.key("KeyZ", Modifiers::COMMAND);
        d.idle(50.0);
    };
    assert_eq!(starts(&d, sampler), now);
    undo(&mut d);
    assert_eq!(starts(&d, sampler), before, "both in one step");
    d.fingers(&[(5, Phase::Down, a), (6, Phase::Down, b)]);
    d.fingers(&[(5, Phase::Move, a + by), (6, Phase::Move, b - by)]);
    d.idle(20.0);
    d.fingers(&[(5, Phase::Cancel, a + by), (6, Phase::Up, b - by)]);
    d.idle(50.0);
    assert_eq!(starts(&d, sampler), before, "called off");

    let c = d.centre(&Text::CutOf.with(3));
    let far = vec2(-900.0, 0.0);
    d.fingers(&[(7, Phase::Down, c)]);
    d.fingers(&[(7, Phase::Move, c + far)]);
    d.fingers(&[(7, Phase::Up, c + far)]);
    d.idle(50.0);
    let last = starts(&d, sampler);
    assert_eq!(last.len(), 4);
    assert!(
        last[2] > before[1] && last[2] < before[1] + 1_000,
        "{last:?}"
    );
    undo(&mut d);
    assert_eq!(starts(&d, sampler), before);
}

/// A tap on a piece takes its pad in hand, which Split then cuts.
#[test]
fn sampler_cuts_a_tap_on_a_piece_takes_it_in_hand() {
    let mut d = Driver::sized(WIDE);
    d.app.take_on_track(file("Take.wav")).unwrap();
    d.app.studied(&"ab".repeat(32), Some(study()));
    d.idle(50.0);
    d.tap(Text::InstrumentKey.name());
    d.idle(50.0);
    let sampler = d.app.session().project().tracks().last().unwrap().target;
    d.tap(Text::CutEqual.name());
    d.idle(50.0);
    for _ in 0..3 {
        d.tap(Text::FewerPieces.name());
        d.idle(50.0);
    }
    assert_eq!(starts(&d, sampler), study().equal[0]);
    d.tap(&Text::PieceOf.with(2));
    d.idle(50.0);
    d.tap(Text::SplitPieceTip.name());
    d.idle(50.0);
    let now = starts(&d, sampler);
    assert_eq!(now[..2], study().equal[0][..], "the second is cut: {now:?}");
}

/// A busy recording is first cut into one group of pads, the strongest hits.
#[test]
fn sampler_cuts_a_busy_recording_starts_with_a_group_of_pads() {
    let (mut d, sampler) = driver(WIDE);
    d.tap(Text::LoadSound.name());
    d.app.load_sound(file("Break.wav")).unwrap();
    let busy = Study {
        usual: 24,
        hits: (0..24)
            .map(|n| (n * 2_000, 1.0 - n as f32 / 100.0))
            .collect(),
        ..study()
    };
    d.app.studied(&"ab".repeat(32), Some(busy.clone()));
    d.idle(50.0);
    d.tap(Text::CutHits.name());
    d.idle(50.0);
    assert_eq!(starts(&d, sampler), busy.strongest(16));
    d.tap(Text::MorePieces.name());
    d.idle(50.0);
    assert_eq!(starts(&d, sampler), busy.strongest(17));
}

/// The pieces go on the steps of the pattern in focus, one undo step: as
/// many bars as come nearest to how long the recording is.
#[test]
fn sampler_steps_the_key_writes_the_pieces() {
    for size in [WIDE, vec2(390.0, 844.0)] {
        let (mut d, sampler) = studied(size);
        let song = d.app.session().selection().song();
        let tempo = Command::SetTempo { song, tempo: 118.0 };
        let mut project = d.app.session().project().clone();
        tempo.apply(&mut project).unwrap();
        d.app.import(project, false).unwrap();
        d.idle(50.0);
        // A second at 118 beats a minute is close to two beats.
        assert!(d.shows(&Text::StepsLong.with(8)), "{size}");
        d.tap(Text::CutHits.name());
        d.idle(50.0);
        let before = d.app.session().project().clone();
        let cuts = starts(&d, sampler);
        assert_eq!(cuts.len(), 4, "{cuts:?}");
        d.tap(Text::ToStepsTip.name());
        d.idle(50.0);
        let project = d.app.session().project();
        let pattern = d.app.session().selection().pattern();
        let track = project.tracks().iter().find(|t| t.target == sampler);
        let sequence = project.sequence(track.unwrap().seq, pattern).unwrap();
        assert_eq!(sequence.length, 8);
        let on: Vec<_> = (0..64).filter(|&n| sequence.steps[n].is_some()).collect();
        assert_eq!(on, [0, 2, 4, 6]);
        d.key("KeyZ", Modifiers::COMMAND);
        d.idle(50.0);
        assert!(d.app.session().project() == &before, "one step");
    }
}

/// Tap plays the recording, and each tap after it cuts at the hit that is
/// heard; the cuts land together when it is over, one undo step.
#[test]
fn sampler_taps_cut_the_recording_where_it_is_heard() {
    for size in [WIDE, vec2(390.0, 844.0)] {
        let (mut d, sampler) = studied(size);
        let whole = d.app.session().project().clone();
        let hits = study().strongest(4);
        d.tap(Text::CutTapTip.name());
        let from = d.time * 1000.0;
        let (.., on, pitch, _) = *d.notes.last().expect("a note");
        assert_eq!((on, pitch), (true, WHOLE), "all of it");
        // A little late on the second hit, early on the third, twice.
        for at in [30.0, 300.0, 760.0, 790.0] {
            while d.time * 1000.0 < from + at {
                d.idle(10.0);
            }
            d.tap(Text::CutTapTip.name());
            assert!(d.app.session().project() == &whole, "it plays on");
        }
        assert!(says(&d, &Text::PiecesOf.with(3)), "{size}");
        while d.time * 1000.0 < from + 1_100.0 {
            d.idle(20.0);
        }
        let near = |a: u32, b: u32| a.abs_diff(b) < 10;
        let cuts = starts(&d, sampler);
        assert_eq!(cuts.len(), 3, "{size} {cuts:?}");
        assert!(cuts[0] == 0 && near(cuts[1], hits[1]) && near(cuts[2], hits[3]));
        d.key("KeyZ", Modifiers::COMMAND);
        d.idle(50.0);
        assert!(d.app.session().project() == &whole, "one step");
    }
}

/// Cut in pieces, the whole recording plays all the same, from its start
/// and whatever its ends are set to; the cuts there were stay.
#[test]
fn sampler_taps_play_a_cut_recording_from_its_start() {
    for size in [WIDE, vec2(390.0, 844.0)] {
        let (mut d, sampler) = studied(size);
        d.tap(Text::CutHits.name());
        d.idle(50.0);
        let mut project = d.app.session().project().clone();
        let (block, id) = (sampler, "start".to_owned());
        let half = Some(0.5);
        let set = Command::SetParam {
            block,
            id,
            value: half,
        };
        set.apply(&mut project).unwrap();
        d.app.import(project, false).unwrap();
        d.idle(50.0);
        let hits = starts(&d, sampler);
        assert_eq!(hits.len(), 4);
        d.tap(Text::CutTapTip.name());
        let from = d.time * 1000.0;
        let (.., on, pitch, _) = *d.notes.last().expect("a note");
        assert!(on && pitch >= WHOLE, "{size} {pitch}");
        // Far from any hit, in the last piece but one.
        while d.time * 1000.0 < from + 640.0 {
            d.idle(10.0);
        }
        d.tap(Text::CutTapTip.name());
        while d.time * 1000.0 < from + 1_100.0 {
            d.idle(20.0);
        }
        let cuts = starts(&d, sampler);
        assert_eq!(cuts.len(), 5, "{size} {cuts:?}");
        assert!((27_000..33_000).contains(&cuts[3]), "{size} {cuts:?}");
    }
}

/// Done ends it early, a tap far from any hit cuts where it fell, and the
/// wave itself can be tapped. Cutting it some other way ends it too.
#[test]
fn sampler_taps_end_early_and_fall_where_they_are() {
    let (mut d, sampler) = studied(WIDE);
    let whole = d.app.session().project().clone();
    d.tap(Text::CutTapTip.name());
    d.idle(400.0);
    d.tap(Text::CutHere.name());
    d.idle(50.0);
    d.tap(Text::Done.name());
    d.idle(50.0);
    let cuts = starts(&d, sampler);
    assert_eq!(cuts.len(), 2, "{cuts:?}");
    assert!((16_000..21_000).contains(&cuts[1]), "{cuts:?}");
    assert!(d.shows(Text::ToSteps.name()) || d.shows(Text::ToStepsTip.name()));

    d.app.import(whole.clone(), false).unwrap();
    d.idle(50.0);
    d.tap(Text::CutTapTip.name());
    d.idle(50.0);
    d.tap(Text::CutHits.name());
    d.idle(50.0);
    assert_eq!(starts(&d, sampler).len(), 4);
    assert!(!d.shows(Text::Done.name()), "over");
    // Done without a tap changes nothing.
    d.app.import(whole.clone(), false).unwrap();
    d.idle(50.0);
    d.tap(Text::CutTapTip.name());
    d.idle(50.0);
    d.tap(Text::Done.name());
    d.idle(50.0);
    assert!(d.app.session().project() == &whole);
}

/// A recording of the drums as the page hands it back.
fn drums(name: &str) -> SampleRef {
    SampleRef {
        bytes: 16 + 8 * 48_000 * 40,
        ..file(name)
    }
}

/// A sampler without a sound offers our kits: one tapped is recorded by the
/// page and plays from its pads, in one undo step.
#[test]
fn sampler_drums_recorded_our_kits_fill_an_empty_sampler() {
    for size in [WIDE, vec2(390.0, 844.0)] {
        let (mut d, sampler) = driver(size);
        let before = d.app.session().project().clone();
        assert!(d.app.kit_job().is_none());
        // On the phone the panel covers other words: they are painted too.
        for kit in confu_modules::kit::KITS.iter().filter(|_| size == WIDE) {
            let b = d.node(&Text::OurKitTip.with(kit.name)).bounds();
            let b = b.expect("bounds");
            let [x0, x1, y0, y1] = [b.x0, b.x1, b.y0, b.y1].map(|v| v as f32);
            let letters: Vec<f32> = (d.painted().iter())
                .filter_map(|p| match &p.primitive {
                    egui::epaint::Primitive::Mesh(mesh) => Some(mesh),
                    _ => None,
                })
                .filter(|mesh| mesh.texture_id == egui::TextureId::default())
                .flat_map(|mesh| &mesh.vertices)
                .filter(|v| v.uv != egui::epaint::WHITE_UV && (y0..y1).contains(&v.pos.y))
                .map(|v| (v.pos.x - x0).min(x1 - v.pos.x))
                .filter(|spare| *spare > -3.0)
                .collect();
            let spare = letters.iter().copied().fold(f32::MAX, f32::min);
            assert!(letters.len() >= 4 * 3, "{} is written", kit.name);
            assert!(spare >= 4.0, "{} has {spare:.1} left", kit.name);
        }
        d.tap(&Text::OurKitTip.with("Kingston"));
        assert_eq!(d.app.asks(), Some(Ask::OurKit(sampler, 6)));
        let job = d.app.kit_job().expect("a song to render");
        let has = |words: &str| job.windows(words.len()).any(|w| w == words.as_bytes());
        assert!(has("Kingston.wav") && has("confu.kit"));
        let other = d.app.kit_sampled(drums("Miami.wav"));
        assert!(other.is_err(), "another kit's");
        d.app.kit_sampled(drums("Kingston.wav")).unwrap();
        d.frame(Vec::new());
        d.frame(Vec::new());
        assert!(d.shows("Kingston") && !d.shows(Text::NoSoundYet.name()));
        assert!(
            !d.shows(&Text::OurKitTip.with("Kingston")),
            "it has a sound"
        );
        let project = d.app.session().project();
        let sound = &project.sounds()[&project.sound_of(sampler).unwrap()];
        assert_eq!((sound.name.as_str(), sound.regions.len()), ("Kingston", 16));
        assert!(d.app.kit_sampled(drums("Kingston.wav")).is_err(), "once");
        d.key("KeyZ", Modifiers::COMMAND);
        d.idle(50.0);
        assert!(d.app.session().project() == &before, "{size}");
    }
}

/// Sample this kit records the drums of a kit track as their knobs are, for
/// a new sampler track of its name.
#[test]
fn sampler_drums_recorded_a_kit_track_gets_a_sampled_twin() {
    let (mut d, _) = driver(WIDE);
    let kit = d.app.session().project().tracks().last().unwrap().clone();
    let swap = confu_song::TopologyEdit::ReplaceTrackMachine {
        track: kit.seq,
        kind: confu_song::TrackKind::Kit,
    };
    let tune = Command::SetParam {
        block: kit.target,
        id: "deep_tune".into(),
        value: Some(71.0),
    };
    let mut project = Project::factory();
    let edits = vec![Command::Topology(swap), tune];
    Command::Batch(edits).apply(&mut project).unwrap();
    d = Driver::with(project, WIDE);
    d.focus_track(&kit.name);
    d.tap(Text::InstrumentKey.name());
    d.frame(Vec::new());
    d.tap(Text::SampleKitTip.name());
    assert_eq!(d.app.asks(), Some(Ask::SampleKit(kit.seq)));
    let job = String::from_utf8_lossy(&d.app.kit_job().unwrap()).into_owned();
    assert!(job.contains("71"), "its own tune");
    let count = d.app.session().project().tracks().len();
    let own = format!("{}.wav", kit.name);
    d.app.kit_sampled(drums(&own)).unwrap();
    d.frame(Vec::new());
    let project = d.app.session().project();
    let twin = project.tracks().last().unwrap();
    assert_eq!(project.tracks().len(), count + 1);
    assert_eq!(twin.target_descriptor().id, "confu.sampler");
    assert_eq!(twin.kind, confu_song::TrackKind::Kit);
    let sound = &project.sounds()[&project.sound_of(twin.target).unwrap()];
    assert_eq!(sound.regions.len(), 16);
    assert!(twin.name.starts_with(&kit.name) && twin.name != kit.name);
}

/// The loop has a tab of its own beside the screen, and its three sliders.
#[test]
fn sampler_loop_has_a_tab_of_its_own() {
    let (mut d, _) = driver(WIDE);
    for (tab, slider) in [
        ("Source bank", Text::SlCharacter),
        ("Playback bank", Text::SlAttack),
        ("Loop bank", Text::SlLoopFrom),
    ] {
        d.tap(tab);
        d.frame(Vec::new());
        assert!(d.shows(&format!(
            "Screen sliders: {}",
            tab.trim_end_matches(" bank")
        )));
        assert!(d.shows(slider.name()), "{tab}");
    }
}

/// A note a little under G3 that dies away, as the page studies it.
fn held() -> Study {
    let turn = |i: usize| std::f32::consts::TAU * 194.0 * i as f32 / 48_000.0;
    let fade = |i: usize| 0.4 * (-(i as f32) / 96_000.0).exp();
    let pcm: Vec<f32> = (0..48_000).map(|i| fade(i) * turn(i).sin()).collect();
    let bytes = confu_assets::canonical(48_000, &[&pcm]).unwrap();
    Study::of(&confu_assets::Sample::from_canonical(&bytes).unwrap())
}

/// Three keys fit a recording to the song: its note in tune with the keys,
/// its level, and its best loop. Each is lit while it holds, takes itself
/// back when pressed again, and is one undo step.
#[test]
fn sampler_fit_tunes_levels_and_loops_a_recording() {
    for size in [WIDE, vec2(390.0, 844.0)] {
        let (mut d, sampler) = driver(size);
        d.tap(Text::LoadSound.name());
        d.app.load_sound(file("Note.wav")).unwrap();
        d.app.studied(&"ab".repeat(32), Some(held()));
        d.idle(50.0);
        let before = d.app.session().project().clone();
        let piece = |d: &Driver| {
            let project = d.app.session().project();
            project.sounds()[&project.sound_of(sampler).unwrap()].regions[0].clone()
        };
        let loops = |d: &Driver| d.app.session().project().param(sampler, "loop");
        // 194 Hz is 5.18 semitones under C4, and 0.18 of that is no key.
        d.tap(Text::InTuneTip.name());
        d.idle(50.0);
        assert!((piece(&d).tune - 5.18).abs() < 0.03, "{}", piece(&d).tune);
        d.tap(Text::EvenTip.name());
        d.idle(50.0);
        assert!((piece(&d).gain - 0.891 / 0.4).abs() < 0.03);
        d.tap(Text::FindLoopTip.name());
        d.idle(50.0);
        assert_eq!(piece(&d).end, Some(held().turn[1]));
        assert_eq!(loops(&d), Some(1.0), "{size}");
        for key in [Text::InTuneTip, Text::EvenTip, Text::FindLoopTip] {
            d.tap(key.name());
            d.idle(50.0);
        }
        assert_eq!(piece(&d), Region::whole(None, 0));
        assert_eq!(loops(&d).unwrap_or(0.0), 0.0);
        for _ in 0..6 {
            d.key("KeyZ", Modifiers::COMMAND);
            d.idle(50.0);
        }
        assert!(d.app.session().project() == &before, "a step a press");
    }
}

/// Even brings the pieces of a beat to one peak; tuning and looping are for
/// a recording in one piece, and wait.
#[test]
fn sampler_fit_evens_the_pieces_of_a_beat() {
    let (mut d, sampler) = studied(WIDE);
    d.tap(Text::CutHits.name());
    d.idle(50.0);
    let gains = |d: &Driver| -> Vec<f64> {
        let project = d.app.session().project();
        let sound = &project.sounds()[&project.sound_of(sampler).unwrap()];
        sound.regions.iter().map(|r| r.gain).collect()
    };
    let before = d.app.session().project().clone();
    d.tap(Text::InTuneTip.name());
    d.tap(Text::FindLoopTip.name());
    d.idle(50.0);
    assert!(d.app.session().project() == &before);
    d.tap(Text::EvenTip.name());
    d.idle(50.0);
    let gains = gains(&d);
    for (gain, peak) in gains.iter().zip([0.9, 0.5, 0.25]) {
        let level = gain * peak;
        assert!((0.8..0.98).contains(&level), "{gains:?}");
    }
}

/// The second press of a key gives back what was there before the first, not
/// the plain values: the levels of a kit's drums, a tuning made by hand, the
/// ends and settings of a piece.
#[test]
fn sampler_fit_a_second_press_gives_back_what_was_there() {
    let whole = |cut: bool, heard: fn() -> Study| {
        let (mut d, sampler) = driver(WIDE);
        d.tap(Text::LoadSound.name());
        d.app.load_sound(file("Break.wav")).unwrap();
        d.app.studied(&"ab".repeat(32), Some(heard()));
        d.idle(50.0);
        if cut {
            d.tap(Text::CutHits.name());
            d.idle(50.0);
        }
        let mut project = d.app.session().project().clone();
        let sound = project.sound_of(sampler).unwrap();
        let mut value = project.sounds()[&sound].clone();
        for (n, region) in value.regions.iter_mut().enumerate() {
            region.gain = 2.5 - 0.5 * n as f64;
            region.tune = 0.5;
        }
        if !cut {
            value.regions[0].end = Some(held().frames - 100);
        }
        let mut edits = vec![Command::SetSound {
            sound,
            value: Some(value),
        }];
        for (id, value) in [("length", 0.9), ("reverse", 1.0), ("loop_from", 0.25)] {
            edits.push(Command::SetParam {
                block: sampler,
                id: id.to_owned(),
                value: Some(value),
            });
        }
        Command::Batch(edits).apply(&mut project).unwrap();
        let name = project.tracks().last().unwrap().name.clone();
        let mut d = Driver::with(project, WIDE);
        d.focus_track(&name);
        d.tap(Text::InstrumentKey.name());
        d.app.studied(&"ab".repeat(32), Some(heard()));
        d.idle(50.0);
        d
    };
    let presses = |d: &mut Driver, key: Text| {
        let before = d.app.session().project().clone();
        d.tap(key.name());
        d.idle(50.0);
        assert!(d.app.session().project() != &before, "{key:?} fits it");
        d.tap(key.name());
        d.idle(50.0);
        assert!(
            d.app.session().project() == &before,
            "{key:?} gives it back"
        );
    };
    presses(&mut whole(true, study), Text::EvenTip);
    let mut d = whole(false, held);
    for key in [Text::InTuneTip, Text::EvenTip, Text::FindLoopTip] {
        presses(&mut d, key);
    }
}

/// A recording this browser has lost is found again by its sound, its size
/// or its name, and keeps its pieces; any other file takes its place.
#[test]
fn pattern_e2_a_lost_recording_is_found_again() {
    let other = |name: &str, bytes: usize| SampleRef {
        hash: "cd".repeat(32),
        name: name.into(),
        bytes,
    };
    let size = file("").bytes;
    let lost = || {
        let (mut d, sampler) = studied(WIDE);
        d.tap(Text::CutHits.name());
        d.idle(50.0);
        d.tap(Text::LoadSound.name());
        d.idle(50.0);
        d.app.studied(&"ab".repeat(32), None);
        (d, sampler)
    };
    let (mut d, sampler) = lost();
    let before = d.app.session().project().clone();
    let cut = starts(&d, sampler);
    d.app.load_sound(file("Anything.wav")).unwrap();
    d.idle(50.0);
    assert!(d.app.session().project() == &before, "the same sound");
    assert!(d.app.wants_study().is_some(), "and it is looked at again");
    for found in [other("Take.wav", size), other("Break.wav", size + 400)] {
        let (mut d, sampler) = lost();
        d.app.load_sound(found.clone()).unwrap();
        d.idle(50.0);
        assert_eq!(starts(&d, sampler), cut, "{found:?}");
        let project = d.app.session().project();
        assert_eq!(project.recordings()[&0].hash, found.hash);
        d.key("KeyZ", Modifiers::COMMAND);
        d.idle(50.0);
        assert!(d.app.session().project() == &before, "one step");
    }
    let (mut d, sampler) = lost();
    d.app.load_sound(other("Take.wav", size + 400)).unwrap();
    d.idle(50.0);
    assert_eq!(starts(&d, sampler), [0], "another file");
    // One of its name that ends before its pieces do is another file too,
    // and so is a take just recorded, whatever its name and size.
    let (mut d, sampler) = lost();
    d.app
        .load_sound(other("Break.wav", 16 + 4 * 16_000))
        .unwrap();
    d.idle(50.0);
    assert_eq!(starts(&d, sampler), [0], "a shorter one");
    // Its size does not tell how many channels share it, so one that could
    // hold the pieces only with fewer is another file as well.
    let (mut d, sampler) = lost();
    d.app
        .load_sound(other("Break.wav", 16 + 4 * 40_000))
        .unwrap();
    d.idle(50.0);
    assert_eq!(starts(&d, sampler), [0], "one a little shorter");
    let (mut d, sampler) = lost();
    d.tap(Text::MicTip.name());
    d.idle(50.0);
    d.app.load_sound(other("Break.wav", size)).unwrap();
    d.idle(50.0);
    assert_eq!(starts(&d, sampler), [0], "a new take");
    // One that is there gives way to any file, of its size too.
    let (mut d, sampler) = studied(WIDE);
    d.tap(Text::CutHits.name());
    d.idle(50.0);
    d.tap(Text::LoadSound.name());
    d.app.load_sound(other("Take.wav", size)).unwrap();
    d.idle(50.0);
    assert_eq!(starts(&d, sampler), [0]);
}
