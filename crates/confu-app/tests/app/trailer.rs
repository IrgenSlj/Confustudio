//! The trailer: the app offers it, and it shows all the studio can do. What
//! it leaves out is listed here with the reason, so a new instrument, pedal,
//! effect or kind of edit fails here until the trailer plays it.

use super::*;
use confu_app::{Ask, Ours};
use confu_engine::Activity;
use confu_modules::MODULES;
use confu_sdk::{ModuleFactory, ModuleKind};
use confu_song::{Chain, Cue, FILL, SwingGrid, compile, registry};

/// Modules it has no use for.
const QUIET: [(&str, &str); 8] = [
    ("confu.osc", "a test tone; no picker offers it"),
    ("confu.deck", "PL-1's, not a track's"),
    ("confu.sampler", "waits for its design with the owner"),
    (
        "confu.kit",
        "waits for the next trailer; five drums play one track each",
    ),
    ("confu.midi_out", "speaks to gear a listener may not have"),
    ("confu.strings", "waits for the owner's ears"),
    ("confu.autopan", "waits for the owner's ears"),
    ("confu.multiband", "waits for the owner's ears"),
];

/// Commands that leave nothing in a song to show.
const UNSEEN: [(&str, &str); 35] = [
    ("setRecording", "waits for the sampler"),
    ("setSound", "waits for the sampler"),
    ("playSound", "waits for the sampler"),
    ("mapKnob", "the player's own gear decides"),
    ("setTrackInput", "waits for the sampler"),
    ("setTempo", "the groove it grew from is already in time"),
    (
        "setSwingGrid",
        "sixteenths swing in this groove, as at the start",
    ),
    (
        "setDice",
        "its steps are written as they play; the owner decides on more",
    ),
    ("setTrackName", "a name is given when a track is added"),
    ("setTrackMidiChannel", "the player's own keyboard decides"),
    ("setTrackGroup", "a group takes its tracks when it is made"),
    ("setTrackFine", "its instruments are in tune already"),
    ("setTuning", "its keys are in equal temperament"),
    ("setTrackTuning", "its keys are in equal temperament"),
    ("setBypass", "a pedal switched off is not heard"),
    ("assignScene", "the fader starts on the first two"),
    ("moveNote", "a note reads the same wherever it was before"),
    ("setBar", "reads as steps"),
    ("editStep", "reads as steps"),
    ("removePattern", "leaves nothing"),
    ("renamePattern", "reads as a name"),
    ("movePattern", "leaves nothing"),
    ("addSong", "one song is the point"),
    ("removeSong", "leaves nothing"),
    ("moveSong", "one song has one place"),
    ("removeBlock", "leaves nothing"),
    ("removeReturn", "leaves nothing"),
    ("moveBlock", "leaves nothing"),
    ("replaceInstrument", "reads as the instrument"),
    ("replaceTrackMachine", "reads as the instrument"),
    ("moveTrack", "leaves nothing"),
    ("removeTrack", "leaves nothing"),
    ("removeVoice", "leaves nothing"),
    ("ungroup", "leaves nothing"),
    ("batch", "reads as what is in it"),
];

/// Whether `song` shows what `command` does; `None` for one nobody listed.
fn shows(song: &Project, command: &str) -> Option<bool> {
    let start = Project::factory();
    let (first, topology) = (&song.songs()[0], song.topology());
    let steps = || song.patterns().iter().flat_map(|p| p.tracks.values());
    let scenes = song.scenes().iter().filter(|s| !s.params.is_empty());
    Some(match command {
        "setSwing" => first.swing > 0.0,
        "setSignature" => first.rows.iter().any(|r| r.signature.is_some()),
        "setScale" => first.scale.is_some(),
        "setGroupSwing" => topology.groups.iter().any(|g| g.swing > 0.0),
        "setTrackSwing" => song.tracks().iter().any(|t| t.swing > 0.0),
        "setTrackColour" => song.tracks().iter().any(|t| t.colour.is_some()),
        "setStick" => song.tracks().iter().any(|t| t.stick.is_some()),
        "setParam" => song.params() != start.params(),
        "setStep" | "setSteps" => steps().any(|s| !s.steps.is_empty()),
        "setLength" => steps().any(|s| s.length % 16 != 0),
        "setCurve" => song.patterns().iter().any(|p| !p.curves.is_empty()),
        "setShape" | "addModulator" => topology.modulators.iter().any(|m| m.shape.len() > 1),
        "setRoute" => !topology.routes.is_empty(),
        "setRows" => first.rows.len() > 1,
        "addPattern" => song.patterns().len() > 1,
        "renameSong" => first.name != start.songs()[0].name,
        "setScene" | "lockScene" => scenes.count() > 1,
        "insertBlock" => !topology.master.is_empty(),
        "addReturn" => topology.returns.len() > start.topology().returns.len(),
        "setTrails" => topology.blocks().any(|b| b.trails),
        "setKey" => topology.blocks().any(|b| b.key.is_some()),
        "insertTrack" => song.tracks().len() > start.tracks().len(),
        "splitTrack" => topology.voices.len() == song.tracks().len(),
        "groupTracks" => topology.groups.len() > 1,
        "moveGroup" | "resizeGroup" | "renameGroup" => !topology.groups.is_empty(),
        _ => return None,
    })
}

#[test]
fn project_trailer_plays_every_instrument_pedal_and_modulator() {
    let song = Project::trailer();
    let used: Vec<&str> = song.topology().blocks().map(|b| b.module).collect();
    for d in MODULES.descriptors() {
        let sounds = matches!(
            d.kind,
            ModuleKind::Instrument | ModuleKind::Effect | ModuleKind::Modulator
        );
        let reason = QUIET.iter().find(|(id, _)| *id == d.id);
        if sounds {
            let there = used.contains(&d.id);
            assert_ne!(there, reason.is_some(), "{}: {reason:?}", d.id);
        }
    }
    // Every track plays, every scene and pedal is on, and each chain has one.
    for track in song.tracks() {
        let mut patterns = song.patterns().iter();
        let plays = patterns.any(|p| !p.tracks[&track.seq].steps.is_empty());
        assert!(plays, "{} never plays", track.name);
    }
    let topology = song.topology();
    assert!(topology.blocks().all(|b| !b.bypass));
    for group in &topology.groups {
        let chain = topology.chain(Chain::Group(group.strip.id));
        assert!(chain.is_some_and(|c| !c.is_empty()), "{}", group.name);
    }
}

#[test]
fn project_trailer_shows_every_kind_of_edit() {
    let song = Project::trailer();
    for spec in registry::COMMANDS {
        let reason = UNSEEN.iter().find(|(name, _)| *name == spec.name);
        match (shows(&song, spec.name), reason) {
            (None, Some(_)) | (Some(true), None) => {}
            (Some(false), _) => panic!("the trailer does not show {}", spec.name),
            (None, None) => panic!("{} is new: show it, or say why not", spec.name),
            (Some(true), Some(_)) => panic!("{} is shown and excused", spec.name),
        }
    }
    let names = registry::COMMANDS.iter().map(|spec| spec.name);
    let names: Vec<_> = names.collect();
    assert!(UNSEEN.iter().all(|(name, _)| names.contains(name)));
    assert_eq!(song.songs()[0].grid, SwingGrid::default());

    // Everything a step can hold. A new field stops this from compiling.
    let mut seen = [false; 11];
    for step in (song.patterns().iter())
        .flat_map(|p| p.tracks.values())
        .flat_map(|s| s.steps.iter().flatten())
    {
        let Step {
            velocity,
            accent,
            note,
            chance,
            condition,
            ratchet,
            micro,
            length,
            locks,
            chord,
            hits,
        } = step;
        let holds = [
            *velocity < 0.5,
            *accent,
            note.is_some(),
            *chance < 1.0,
            *condition > 0,
            *ratchet > 1,
            *micro != 0.0,
            length.is_some(),
            !locks.is_empty(),
            !chord.is_empty(),
            !hits.is_empty(),
        ];
        for (seen, holds) in seen.iter_mut().zip(holds) {
            *seen |= holds;
        }
    }
    assert_eq!(seen, [true; 11]);
}

/// Automation reaches a track's instrument, a pedal, the mixer, FILL and
/// each of the master's effects.
#[test]
fn project_trailer_moves_what_can_be_moved() {
    let song = Project::trailer();
    let topology = song.topology();
    let curves = |block| {
        let of = song.patterns().iter();
        of.filter_map(move |p| p.curves.get(&block))
            .flat_map(|of| of.keys().map(String::as_str))
    };
    let punched: Vec<&str> = curves(Slot::PUNCH).collect();
    // Its other params set how one of these sounds.
    let held = [
        "repeat", "tape", "filter", "crush", "cut", "arp", "gate", "echo", "wash",
    ];
    let shapes = [
        "repeat_div",
        "tape_time",
        "resonance",
        "gate_div",
        "echo_feedback",
        "wash_decay",
    ];
    for p in descriptor("confu.punch").unwrap().params {
        let known = held.contains(&p.id) || shapes.contains(&p.id);
        assert!(known, "{} is new: play it in the trailer", p.id);
        assert!(!held.contains(&p.id) || punched.contains(&p.id), "{}", p.id);
    }
    assert!(curves(topology.mixer).any(|param| param == FILL));
    let moves = |of: &dyn Fn(u32) -> bool| topology.routes.iter().any(|r| of(r.to));
    assert!(moves(&|id| topology.voice(id).is_some()), "an instrument");
    assert!(moves(&|id| id == topology.mixer), "the mixer");
    let pedal = |id| {
        let mut voices = topology.voices.iter().flat_map(|v| &v.effects);
        voices.any(|b| b.id == id)
    };
    assert!(moves(&pedal), "a pedal");
}

/// B11 on a whole song: played from several places, stopped until every tail
/// is out and played again, it renders the same to the bit with sleep on and
/// off, and stopped it leaves only its modulators running.
#[test]
fn pattern_b11_the_trailer_sounds_the_same_asleep() {
    const RATE: usize = 24_000;
    const PLACES: usize = 8;
    /// Seconds a stop goes on once the last tail is out. The tails of one
    /// place last 77 s, of the others 38 to 49 (2026-12-31).
    const BEYOND: usize = 5;
    /// The place, in the Drop, whose stop goes on to the end: a module that
    /// wakes by itself long after its tail is seen there.
    const WHOLE: usize = 5;
    let song = Project::trailer();
    let patch = compile(&song, Cue::arrangement(&song)).to_json();
    let patch = Patch::from_json(&patch, &MODULES).unwrap();
    let running = |engine: &Engine| -> Vec<_> {
        (0..engine.slot_count())
            .filter(|&s| engine.activity(s).is_some_and(|a| a != Activity::Asleep))
            .filter_map(|s| Some(engine.descriptor(s)?.id))
            .filter(|&id| id != "confu.lfo")
            .collect()
    };
    let place = |n: usize| {
        let mut engines = [true, false].map(|sleeping| {
            let mut engine = Engine::with_patch(&MODULES, RATE as f32, 128, &patch);
            engine.set_sleeping(sleeping);
            engine.seek((n * 8 * 4 * 960) as f64);
            engine
        });
        for (seconds, plays) in [(5, true), (120, false), (3, true)] {
            for engine in &mut engines {
                if plays { engine.play() } else { engine.stop() }
            }
            let mut quiet = 0;
            for block in 0..seconds * RATE / 128 {
                let [asleep, awake] = engines.each_mut().map(|engine| {
                    let mut out = [[0.0f32; 128]; 2];
                    let [l, r] = &mut out;
                    engine.process(l, r);
                    out.map(|side| side.map(f32::to_bits))
                });
                assert!(asleep == awake, "place {n}, block {block} (plays: {plays})");
                if !plays && n != WHOLE {
                    let out = running(&engines[0]).is_empty();
                    quiet = if out { quiet + 1 } else { 0 };
                    if quiet == BEYOND * RATE / 128 {
                        break;
                    }
                }
            }
            if !plays {
                let awake = running(&engines[0]);
                assert!(awake.is_empty(), "place {n}, stopped: {awake:?} run on");
            }
        }
    };
    std::thread::scope(|scope| {
        let place = &place;
        for n in 0..PLACES {
            scope.spawn(move || place(n));
        }
    });
}

/// Release level: -16 to -14 LUFS, the range AES TD1008 gives for music, and
/// a true peak under -1 dBTP. Rendered at half the usual rate, and in parts
/// side by side, each from a little before its place: neither moves it by a
/// tenth.
#[test]
fn project_trailer_is_mixed_to_release_level() {
    const RATE: f64 = 24_000.0;
    const PARTS: usize = 8;
    /// Seconds a part plays before it is heard: its echoes ring by then.
    const BEFORE: f64 = 6.0;
    let song = Project::trailer();
    let patch = compile(&song, Cue::arrangement(&song)).to_json();
    let patch = Patch::from_json(&patch, &MODULES).unwrap();
    let beats: u32 = (song.songs()[0].rows.iter())
        .map(|r| r.bars * r.signature.map_or(4, |s| u32::from(s.beats())))
        .sum();
    let seconds = f64::from(beats) * 60.0 / song.songs()[0].tempo;
    assert!((120.0..=180.0).contains(&seconds), "{seconds} s");
    let part = |n: usize| {
        let from = seconds * n as f64 / PARTS as f64;
        let before = BEFORE.min(from);
        let mut engine = Engine::with_patch(&MODULES, RATE as f32, 128, &patch);
        engine.seek((from - before) / seconds * f64::from(beats) * 960.0);
        engine.play();
        let mut sides = [Vec::new(), Vec::new()];
        let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
        let frames = |seconds: f64| (seconds * RATE) as u64;
        while engine.frame() < frames(before + seconds / PARTS as f64) {
            let heard = engine.frame() >= frames(before);
            engine.process(&mut l, &mut r);
            if heard {
                sides[0].extend(l);
                sides[1].extend(r);
            }
        }
        sides
    };
    let mut meter = Meter::new(RATE);
    std::thread::scope(|scope| {
        let part = &part;
        let parts = std::array::from_fn::<_, PARTS, _>(|n| scope.spawn(move || part(n)));
        for sides in parts.map(|p| p.join().unwrap()) {
            meter.process(&sides[0], &sides[1]);
        }
    });
    let (loud, peak) = (meter.integrated(), meter.true_peak());
    println!(
        "trailer: {loud:.1} LUFS, {peak:.1} dBTP, {:.1} LU",
        meter.range()
    );
    assert!((-16.0..=-14.0).contains(&loud), "{loud} LUFS");
    assert!(peak <= -1.0, "{peak} dBTP");
}

#[test]
fn project_trailer_opens_from_the_project_page() {
    let mut d = Driver::new();
    let before = d.app.session().project().clone();
    d.tap(Text::ShowProject.name());
    d.tap(Text::FileTab.name());
    d.tap(Text::OpenTrailer.name());
    assert_eq!(d.app.asks(), Some(Ask::Ours(Ours::Trailer)));
    d.app.open_ours(Project::trailer()).unwrap();
    d.idle(50.0);
    assert!(d.app.session().project() == &Project::trailer());
    let cue = d.app.session().cue();
    assert!(cue.song_mode, "from its first section to its last");
    d.tap(Text::UndoEdit.name());
    assert!(d.app.session().project() == &before, "one undo step");
}
