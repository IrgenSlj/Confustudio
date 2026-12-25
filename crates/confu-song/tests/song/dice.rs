//! What a track rolls: seq.generators and seq.variation.

use confu_song::{
    Command, Cue, Deal, Dice, PatternId, Project, Scale, Sequence, Shape, Step, Steps, Track,
    TrackKind, Vary, compile, reroll,
};

const P1: PatternId = PatternId(0);

fn track(project: &Project, name: &str) -> Track {
    let mut tracks = project.tracks().iter();
    tracks.find(|t| t.name == name).unwrap().clone()
}

fn sequence<'a>(project: &'a Project, track: &Track) -> &'a Sequence {
    project.patterns()[0].sequence(track.seq).unwrap()
}

/// The steps that play, as x and dots.
fn rhythm(steps: &Steps, length: usize) -> String {
    let drawn = steps.iter().take(length);
    drawn.map(|s| if s.is_some() { 'x' } else { '.' }).collect()
}

fn dealt(deal: Deal, length: u32) -> String {
    let project = Project::factory();
    let kick = track(&project, "Kick");
    let empty = Sequence {
        length,
        ..Sequence::default()
    };
    let steps = deal.onto(&kick, &empty, Scale::default(), None).unwrap();
    rhythm(&steps, 64)[..length as usize + 1].to_owned()
}

#[test]
fn seq_generators_spread_hits_evenly_and_turn_them() {
    let even = |hits, turn| Deal {
        hits,
        turn,
        ..Deal::default()
    };
    assert_eq!(dealt(even(4, 0), 16), "x...x...x...x....");
    assert_eq!(dealt(even(3, 0), 8), "x..x..x..");
    assert_eq!(dealt(even(5, 0), 8), "x.x.xx.x.");
    assert_eq!(dealt(even(3, 1), 8), ".x..x..x.");
    assert_eq!(dealt(even(3, 9), 8), dealt(even(3, 1), 8));
    assert_eq!(dealt(even(64, 0), 5), "xxxxx.", "no more than the length");
}

/// seq.generators: one seed gives one rhythm and one set of notes, all on
/// the song's scale; another seed another; steps past the length stay.
#[test]
fn seq_generators_random_steps_and_notes_come_from_the_seed() {
    let project = Project::factory();
    let lead = track(&project, "Lead");
    let mut from = Sequence::default();
    from.steps[40] = Some(Step::on_note(0.3, 5));
    let scale = Scale {
        key: 9,
        shape: Shape::Minor,
    };
    let deal = |seed| Deal {
        random: true,
        hits: 7,
        notes: true,
        seed,
        ..Deal::default()
    };
    let roll = |seed| deal(seed).onto(&lead, &from, scale, None).unwrap();
    let (first, second) = (roll(1), roll(reroll(1)));
    assert_eq!(first, roll(1));
    assert_ne!(first, second);
    let TrackKind::Melodic { root, .. } = lead.kind else {
        panic!("the lead has notes");
    };
    let root = (60.0 + root * 12.0).round() as i32;
    for steps in [&first, &second] {
        assert_eq!(rhythm(steps, 16).matches('x').count(), 7);
        assert_eq!(steps[40], from.steps[40]);
        let notes: Vec<i32> = (steps.iter().take(16).flatten())
            .map(|s| s.note.unwrap())
            .collect();
        assert!(notes.iter().all(|n| scale.contains(root + n)), "{notes:?}");
        assert!(notes.iter().any(|n| *n != notes[0]), "{notes:?}");
    }
    let free = deal(3).onto(&lead, &from, Scale::default(), None).unwrap();
    let mut notes = (free.iter().take(16).flatten()).map(|s| s.note.unwrap());
    assert!(
        notes.all(|n| [0, 7, 12].contains(&n)),
        "no scale: root, fifth, octave"
    );
}

/// seq.generators on a kit: the pad in hand gets the rhythm, the others
/// keep theirs.
#[test]
fn seq_generators_deal_one_pad_of_a_kit() {
    let project = Project::factory();
    let mut kit = track(&project, "Lead");
    kit.kind = TrackKind::Kit;
    let mut from = Sequence::default();
    from.steps[0] = Some(Step::on_note(0.8, 3).with_pad(5).unwrap());
    from.steps[1] = Some(Step::on_note(0.8, 5));
    let deal = Deal {
        hits: 4,
        ..Deal::default()
    };
    let steps = (deal.onto(&kit, &from, Scale::default(), Some(5))).unwrap();
    let pads = |i: usize| steps[i].as_ref().map(Step::pads).unwrap_or_default();
    assert_eq!(pads(0), [3, 5]);
    assert_eq!(pads(1), Vec::<i32>::new());
    assert_eq!(pads(4), [5]);
}

fn varied(amounts: [f64; 3], seed: u32) -> Project {
    let mut project = Project::factory();
    let track = track(&project, "Bass").seq;
    let [velocity, timing, length] = amounts;
    let vary = Vary {
        velocity,
        timing,
        length,
        seed,
    };
    let dice = Dice {
        deal: None,
        vary: Some(vary),
    };
    let set = Command::SetDice {
        track,
        pattern: P1,
        dice,
    };
    let undo = set.apply(&mut project).unwrap();
    let mut back = project.clone();
    undo.apply(&mut back).unwrap();
    assert_eq!(back, Project::factory(), "its undo is exact");
    project
}

/// seq.variation: the same seed plays the same, another seed otherwise; an
/// amount moves its own part of a step and nothing else; the written steps
/// never change, and the seed survives a save.
#[test]
fn seq_variation_varies_what_plays_from_a_kept_seed() {
    let plain = Project::factory();
    let bass = track(&plain, "Bass");
    let was = sequence(&plain, &bass);
    let play = |project: &Project| -> Vec<Step> {
        let played = sequence(project, &bass).played(&bass);
        played.map(|(_, s)| s.into_owned()).collect()
    };
    let gate = bass.gate();
    let written = play(&plain);
    assert!(written.len() > 3);
    for (amounts, part) in [
        ([1.0, 0.0, 0.0], 0),
        ([0.0, 1.0, 0.0], 1),
        ([0.0, 0.0, 1.0], 2),
    ] {
        let now = play(&varied(amounts, 7));
        let of = |s: &Step| [s.velocity, s.micro, s.length.unwrap_or(gate)];
        for other in 0..3 {
            let moved = written
                .iter()
                .zip(&now)
                .any(|(a, b)| of(a)[other] != of(b)[other]);
            assert_eq!(moved, other == part, "amount {part} moves {other}");
        }
    }
    let all = varied([0.6, 0.4, 0.5], 7);
    assert_eq!(play(&all), play(&varied([0.6, 0.4, 0.5], 7)));
    assert_ne!(play(&all), play(&varied([0.6, 0.4, 0.5], reroll(7))));
    assert_eq!(sequence(&all, &bass).steps, was.steps, "as written");
    let cue = Cue::first(&all);
    assert_ne!(
        compile(&all, cue),
        compile(&plain, cue),
        "the engine hears it"
    );
    assert_eq!(play(&varied([0.0; 3], 7)), written, "no amount, no change");

    let saved = all.to_json();
    assert!(saved.starts_with(r#"{"version":27,"minReader":27,"#));
    assert_eq!(Project::from_json(&saved).unwrap(), all);
    assert!(!plain.to_json().contains("\"dice\""), "none, not saved");
}

#[test]
fn dice_out_of_range_are_refused() {
    let mut project = Project::factory();
    let track = track(&project, "Bass").seq;
    let deal = |hits, turn| Dice {
        deal: Some(Deal {
            hits,
            turn,
            ..Deal::default()
        }),
        vary: None,
    };
    let vary = |velocity| Dice {
        deal: None,
        vary: Some(Vary {
            velocity,
            timing: 0.0,
            length: 0.0,
            seed: 1,
        }),
    };
    for dice in [
        deal(0, 0),
        deal(65, 0),
        deal(4, 64),
        vary(1.5),
        vary(f64::NAN),
    ] {
        let set = Command::SetDice {
            track,
            pattern: P1,
            dice,
        };
        assert!(set.apply(&mut project).is_err());
    }
    assert_eq!(project, Project::factory());
}
