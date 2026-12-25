//! The pedals on SEND / RETURN, between a channel's head and the mixer.

use confu_assets::{Sample, parse_key};
use confu_engine::{Engine, Patch};
use confu_modules::MODULES;
use confu_song::blend::{Slots, mixed};
use confu_song::{
    Block, Chain, Command, Cue, Project, SampleRef, TopologyEdit, compile, descriptor,
};

use super::blend::{FRAMES, RATE, SOURCE_FRAMES, render, take};

/// The document the pedals are in: `modules` in a row, each with what it is
/// set to.
fn rack(modules: &[(&'static str, &[(&str, f64)])]) -> Project {
    let mut rack = Project::factory();
    for block in pedals(&rack).to_vec() {
        let gone = Command::Topology(TopologyEdit::RemoveBlock(block.id));
        gone.apply(&mut rack).unwrap();
    }
    for &(module, settings) in modules {
        let block = Block::new(rack.fresh_ids().next().unwrap(), module);
        let chain = Chain::Master;
        let mut edits = vec![Command::Topology(TopologyEdit::InsertBlock {
            chain,
            index: rack.topology().chain(chain).unwrap().len(),
            block,
        })];
        edits.extend(settings.iter().map(|&(id, value)| Command::SetParam {
            block: block.id,
            id: id.to_owned(),
            value: Some(value),
        }));
        Command::Batch(edits).apply(&mut rack).unwrap();
    }
    rack
}

fn pedals(rack: &Project) -> &[Block] {
    rack.topology().chain(Chain::Master).unwrap()
}

/// Two players beside a silent GB-1, the pedals of `rack` on the first one's
/// channel, the second of four; only its cue is in the headphones.
fn set(takes: &[(SampleRef, Sample)], rack: Option<&Project>) -> (confu_song::Patch, Slots) {
    let project = Project::factory();
    let (mut patch, mut set) = mixed(compile(&project, Cue::first(&project)), Some(0)).unwrap();
    for (id, (take, _)) in takes.iter().enumerate() {
        let slot = set.join(&mut patch, id + 1, id as u8, take).unwrap();
        let play = ("play".to_owned(), 1.0);
        patch.modules[slot as usize].params.extend([play]);
    }
    if let Some(rack) = rack {
        let compiled = compile(rack, Cue::first(rack));
        set.insert(&mut patch, 1, &compiled, pedals(rack));
    }
    let cue = ("ch2_cue".to_owned(), 1.0);
    (patch.modules[set.mixer as usize].params).extend([cue]);
    patch.cue = Some((set.mixer, "cue_l", "cue_r"));
    (patch, set)
}

fn start(patch: &confu_song::Patch, takes: Vec<(SampleRef, Sample)>) -> Engine {
    let patch = Patch::from_json(&patch.to_json(), &MODULES).unwrap();
    let mut engine = Engine::with_patch(&MODULES, RATE as f32, 128, &patch);
    for (take, sample) in takes {
        assert!(engine.install_sample(parse_key(&take.hash).unwrap(), sample));
    }
    engine
}

/// ON and LEVEL, as the console sets them.
fn turn(engine: &mut Engine, set: &Slots, on: f32, level: f32) {
    let back = set.insert.unwrap().back as usize;
    for strip in set.strips.into_iter().flatten() {
        assert!(engine.set_param_by_id(strip as usize, "sr_on", on));
    }
    assert!(engine.set_param_by_id(back, "sr_on", on));
    assert!(engine.set_param_by_id(back, "sr_level", level));
}

fn tones() -> Vec<(SampleRef, Sample)> {
    let tone = |by: f32| move |i: u32| (i as f32 * by).sin() * 0.2;
    vec![take("c1", tone(0.031)), take("c2", tone(0.047))]
}

/// The left of the program and of the cue, for so many blocks.
fn hear(engine: &mut Engine, blocks: usize) -> [Vec<f32>; 2] {
    let mut heard = [Vec::new(), Vec::new()];
    for _ in 0..blocks {
        let [program, cue, _] = render(engine);
        heard[0].extend(program[0]);
        heard[1].extend(cue[0]);
    }
    heard
}

fn cued(engine: &mut Engine, blocks: usize) -> Vec<f32> {
    let [_, cue] = hear(engine, blocks);
    cue
}

fn furthest(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    (a.iter().zip(b)).fold(0.0, |most, (a, b)| most.max((a - b).abs()))
}

#[test]
fn mx1_insert_changes_only_its_channel_and_is_heard_in_its_cue() {
    let rack = rack(&[("confu.echo", &[]), ("confu.delay", &[])]);
    let (plain, before) = set(&tones(), None);
    let (patch, slots) = set(&tones(), Some(&rack));
    let mut reference = start(&plain, tones());
    let mut engine = start(&patch, tones());
    turn(&mut engine, &slots, 0.0, 1.0);
    // Its light out, the set is what it was, bit for bit.
    assert_eq!(hear(&mut engine, 40), hear(&mut reference, 40));

    turn(&mut engine, &slots, 1.0, 1.0);
    let [program, cue] = hear(&mut engine, 200);
    let [plain, plain_cue] = hear(&mut reference, 200);
    assert!(furthest(&cue, &plain_cue) > 0.02, "the cue has the pedals");
    assert!(furthest(&program, &plain) > 0.02, "and so has the program");

    // Its channel closed and out of the headphones, the other one in them: not
    // a bit of the pedals is left.
    for (engine, set) in [(&mut engine, &slots), (&mut reference, &before)] {
        for (id, value) in [("ch2_fader", 0.0), ("ch2_cue", 0.0), ("ch3_cue", 1.0)] {
            assert!(engine.set_param_by_id(set.mixer as usize, id, value));
        }
        hear(engine, 8);
    }
    let [program, cue] = hear(&mut engine, 60);
    assert!(program.iter().chain(&cue).any(|x| x.abs() > 0.1));
    assert_eq!([program, cue], hear(&mut reference, 60));
}

/// LEVEL half way through a pedal that needs time, itself doing nothing: the
/// two halves meet in step, and give back the channel.
#[test]
fn mx1_insert_blends_in_step_with_a_pedal_that_needs_time() {
    let rack = rack(&[("confu.saturator", &[("mix", 0.0)])]);
    let (patch, slots) = set(&tones(), Some(&rack));
    let [mut half, mut out] = [(); 2].map(|()| start(&patch, tones()));
    turn(&mut half, &slots, 1.0, 0.5);
    turn(&mut out, &slots, 0.0, 0.5);
    hear(&mut half, 8);
    hear(&mut out, 8);
    let [half, out] = [half, out].map(|mut engine| cued(&mut engine, 40));
    assert!(out.iter().any(|x| x.abs() > 0.1));
    let apart = furthest(&half, &out);
    assert!(apart < 2e-3, "{apart}");
}

/// ON put out: nothing new goes in, and what is in the pedals rings out by
/// itself, with no click.
#[test]
fn mx1_insert_rings_out_when_its_light_goes_out() {
    // A tone that stops, then another that the pedals are not to hear.
    let song = |second: f32| {
        vec![take("c3", move |i| {
            let level = match i {
                0..12_000 => 0.2,
                30_000..60_000 => second,
                _ => 0.0,
            };
            // Silence is a plain zero.
            (i as f32 * 0.05).sin() * level + 0.0
        })]
    };
    let rack = rack(&[("confu.echo", &[])]);
    let run = |second: f32, cut: bool| {
        let (patch, slots) = set(&song(second), Some(&rack));
        let mut engine = start(&patch, song(second));
        turn(&mut engine, &slots, 1.0, 1.0);
        let mut heard = cued(&mut engine, 70);
        turn(&mut engine, &slots, f32::from(!cut), 1.0);
        let left = (SOURCE_FRAMES as usize) / FRAMES - 70;
        heard.extend(cued(&mut engine, left));
        heard
    };
    let from = 70 * FRAMES;
    let (tail, kept) = (run(0.0, true), run(0.0, false));
    let most = |of: &[f32]| of.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
    assert!(most(&tail[from + 4_000..]) > 0.01, "it rings");
    assert!(
        furthest(&tail[from..], &kept[from..]) < 1e-3,
        "as if left on"
    );
    let step = |of: &[f32]| {
        of.windows(2)
            .fold(0.0_f32, |m, w| m.max((w[1] - w[0]).abs()))
    };
    assert!(step(&tail[from - 64..from + 2_400]) < 0.03, "no click");

    // The second tone comes through dry, over the same tail.
    let both = run(0.2, true);
    let alone: Vec<f32> = both.iter().zip(&tail).map(|(a, b)| a - b).collect();
    assert!(most(&alone[34_000..58_000]) > 0.19);
    let after = most(&alone[64_000..]);
    assert!(after < 1e-3, "the pedals heard it: {after}");
}

/// A pedal more, or the pedals on another channel, and those that were there
/// play on: each goes over to the next graph by what it is.
#[test]
fn mx1_insert_carries_its_pedals_over_an_edit() {
    let one = rack(&[("confu.echo", &[])]);
    let mut two = one.clone();
    let block = Block::new(two.fresh_ids().next().unwrap(), "confu.reverb");
    Command::Topology(TopologyEdit::InsertBlock {
        chain: Chain::Master,
        index: 0,
        block,
    })
    .apply(&mut two)
    .unwrap();
    let (old, from) = set(&tones(), Some(&one));
    let (next, to) = set(&tones(), Some(&two));
    let mut carry = old.carry(&next);
    from.carry(&old, to, &next, &mut carry);
    let (from, to) = (from.insert.unwrap(), to.insert.unwrap());
    assert!(carry.contains(&(from.back, to.back)));
    assert_eq!(to.pedals[0].unwrap().0, block.id);
    let echo = [from.pedals[0], to.pedals[1]].map(|pedal| pedal.unwrap().1);
    assert!(carry.contains(&(echo[0], echo[1])));
    assert!(
        carry
            .iter()
            .all(|&(_, slot)| slot != to.pedals[0].unwrap().1)
    );

    // Another kind under the same number is another pedal.
    let other = rack(&[("confu.delay", &[])]);
    let (next, to) = set(&tones(), Some(&other));
    let mut carry = old.carry(&next);
    set(&tones(), Some(&one))
        .1
        .carry(&old, to, &next, &mut carry);
    let slot = to.insert.unwrap().pedals[0].unwrap().1;
    assert!(carry.iter().all(|&(_, to)| to != slot));
}

/// No pedals, or a channel without a source: the set is as without.
#[test]
fn mx1_insert_without_pedals_or_a_source_costs_nothing() {
    let (plain, _) = set(&tones(), None);
    let empty = Project::factory();
    let on = pedals(&empty);
    assert!(on.iter().all(|block| descriptor(block.module).is_some()));
    let (mut patch, mut slots) = set(&tones(), None);
    slots.insert(&mut patch, 1, &compile(&empty, Cue::first(&empty)), &[]);
    let full = rack(&[("confu.echo", &[])]);
    let compiled = compile(&full, Cue::first(&full));
    slots.insert(&mut patch, 3, &compiled, pedals(&full));
    slots.insert(&mut patch, 4, &compiled, pedals(&full));
    assert_eq!(patch, plain);
    assert_eq!(slots.insert, None);
}

/// The pedals' document numbers its blocks far above any song's: one saves,
/// reads back and plays, and a song refuses an edit meant for it.
#[test]
fn mx1_insert_a_pedal_with_a_far_number_is_never_a_songs() {
    const FAR: u32 = 1 << 31;
    let mut far = rack(&[]);
    Command::Topology(TopologyEdit::InsertBlock {
        chain: Chain::Master,
        index: 0,
        block: Block::new(FAR, "confu.echo"),
    })
    .apply(&mut far)
    .unwrap();
    assert_eq!(Project::from_json(&far.to_json()).unwrap(), far);
    let insert = set(&tones(), Some(&far)).1.insert.unwrap();
    assert_eq!(insert.pedals[0].unwrap().0, FAR);
    let turned = Command::SetParam {
        block: FAR,
        id: "intensity".to_owned(),
        value: Some(0.3),
    };
    turned.clone().apply(&mut far).unwrap();
    let mut song = Project::factory();
    let refused = turned.apply(&mut song).unwrap_err().to_string();
    assert!(refused.contains(&FAR.to_string()), "{refused}");
    assert_eq!(song, Project::factory());
}

/// Whichever pedal it is, it falls silent once its light is out: none hums by
/// itself, and none rings for ever.
#[test]
fn mx1_insert_every_pedal_falls_silent_with_its_light_out() {
    let burst = || {
        vec![take("c4", |i| match i {
            0..24_000 => (i as f32 * 0.05).sin() * 0.3 + 0.0,
            _ => 0.0,
        })]
    };
    let effects = confu_modules::REGISTRY
        .iter()
        .filter(|d| d.block.family == confu_sdk::Family::Effect);
    let mut seen = 0;
    for d in effects {
        let (patch, slots) = set(&burst(), Some(&rack(&[(d.id, &[])])));
        let mut engine = start(&patch, burst());
        turn(&mut engine, &slots, 1.0, 1.0);
        cued(&mut engine, 90);
        turn(&mut engine, &slots, 0.0, 1.0);
        cued(&mut engine, 1_900);
        let left = cued(&mut engine, 60);
        let most = left.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
        assert!(most < 1e-4, "{} still sounds: {most}", d.id);
        seen += 1;
    }
    assert!(seen >= 12);
}
