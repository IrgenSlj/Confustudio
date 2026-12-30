//! A known sound sent down every path of a song and compared with what comes
//! out: each channel, group, send and return, each instrument, each pedal in
//! each place, and the edits made while it plays. A module or a path added
//! later is covered by itself.

use std::f64::consts::TAU;
use std::thread;

use confu_assets::{Sample, parse_key};
use confu_engine::{BypassMode, Engine, Patch};
use confu_modules::{MODULES, REGISTRY, mixer};
use confu_sdk::{Family, ModuleDescriptor, ModuleKind, PortKind};
use confu_song::{
    Block, BlockId, Chain, Command, Cue, EngineOp, EngineState, Project, Region, SampleRef, Sound,
    Tap, TopologyEdit, Track, TrackKind, Voice, compile, diff, lane, starting,
};

const RATE: usize = 48_000;
const RATES: [usize; 3] = [44_100, RATE, 96_000];
/// What a test hears, and the recording: four times that.
const HEARD: usize = 24_000;
const LENGTH: usize = 4 * HEARD;
const TRACK: BlockId = 900;
const PROBE: BlockId = 901;
const PEDAL: BlockId = 902;
const STRIP: BlockId = 903;
const OTHER: BlockId = 904;
const RETURNS: BlockId = 910;

pub(super) type Stereo = [Vec<f32>; 2];

/// Another noise on each side, 20 dB below full scale.
pub(super) fn noise() -> Stereo {
    [77_u32, 1_234].map(|seed| {
        let mut x = seed;
        let next = |_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as f32 / u32::MAX as f32 - 0.5) * 0.2
        };
        (0..LENGTH).map(next).collect()
    })
}

/// Another low tone on each side: a jump stands out.
pub(super) fn tones() -> Stereo {
    [110.0, 165.0].map(|hz| {
        let at = |i| (0.25 * (TAU * hz * i as f64 / RATE as f64).sin()) as f32;
        (0..LENGTH).map(at).collect()
    })
}

fn edit(song: &mut Project, edit: TopologyEdit) {
    Command::Topology(edit).apply(song).unwrap();
}

fn set(song: &mut Project, block: BlockId, id: &str, value: f64) {
    let (id, value) = (id.to_owned(), Some(value));
    let set = Command::SetParam { block, id, value };
    set.apply(song).unwrap();
}

fn take() -> SampleRef {
    SampleRef {
        hash: "ab".repeat(32),
        name: "Probe".into(),
        bytes: 16 + 8 * LENGTH,
    }
}

/// `module` on a track of its own.
fn add(song: &mut Project, [track, id]: [BlockId; 2], module: &'static str, channel: usize) {
    let kind = match module {
        "confu.drums" | "confu.kit" => TrackKind::Drum { note: 0 },
        _ => lane(module),
    };
    let instrument = Block::new(id, module);
    let track = TopologyEdit::InsertTrack {
        index: song.tracks().len(),
        track: Box::new(Track::empty(track, format!("T{id}"), id, kind)),
        voice: Some(Voice {
            channel,
            instrument,
            effects: vec![],
            group: None,
        }),
    };
    edit(song, track);
    for command in starting(&instrument) {
        command.apply(song).unwrap();
    }
}

/// A song of one track that plays `module` on `channel`: no pedal, no
/// return, every level at rest. A sampler plays the probe's recording.
fn song(module: &'static str, channel: usize) -> Project {
    let mut song = Project::factory();
    for track in song.tracks().to_vec() {
        edit(&mut song, TopologyEdit::RemoveTrack(track.seq));
    }
    let old = song.topology().clone();
    for voice in &old.voices {
        edit(&mut song, TopologyEdit::RemoveVoice(voice.instrument.id));
    }
    for back in &old.returns {
        edit(&mut song, TopologyEdit::RemoveReturn(back.send));
    }
    for block in &old.master {
        edit(&mut song, TopologyEdit::RemoveBlock(block.id));
    }
    set(&mut song, old.bus, "gain", 0.0);
    add(&mut song, [TRACK, PROBE], module, channel);
    if module == "confu.sampler" {
        let sound = Sound {
            name: "Probe".into(),
            regions: vec![Region::whole(None, 0)],
        };
        let (recording, block) = (0, PROBE);
        let value = Some(take());
        for command in [
            Command::SetRecording { recording, value },
            Command::SetSound {
                sound: 0,
                value: Some(sound),
            },
            Command::PlaySound {
                block,
                sound: Some(0),
            },
        ] {
            command.apply(&mut song).unwrap();
        }
        set(&mut song, PROBE, "level", 1.0);
    }
    song
}

fn with(song: &Project, change: impl FnOnce(&mut Project)) -> Project {
    let mut song = song.clone();
    change(&mut song);
    song
}

fn pedal(song: &Project, chain: Chain, module: &'static str) -> Project {
    let block = Block::new(PEDAL, module);
    with(song, |song| {
        edit(
            song,
            TopologyEdit::InsertBlock {
                chain,
                index: 0,
                block,
            },
        );
        for command in starting(&block) {
            command.apply(song).unwrap();
        }
    })
}

fn off(song: &Project) -> Project {
    let (block, bypass) = (PEDAL, true);
    with(song, |song| {
        edit(song, TopologyEdit::SetBypass { block, bypass });
    })
}

fn grouped(song: &Project) -> Project {
    let group = TopologyEdit::GroupTracks {
        tracks: vec![TRACK],
        strip: STRIP,
        name: "Group".into(),
    };
    with(song, |song| edit(song, group))
}

fn compiled(song: &Project) -> confu_song::Patch {
    compile(song, Cue::first(song))
}

/// `patch` playing at `rate`, its probe's note just struck.
fn start(patch: &confu_song::Patch, probe: &Stereo, rate: usize) -> Engine {
    let parsed = Patch::from_json(&patch.to_json(), &MODULES).unwrap();
    let mut engine = Engine::with_patch(&MODULES, rate as f32, 128, &parsed);
    if !patch.assets.is_empty() {
        let mut pcm = b"CFP1".to_vec();
        for word in [rate as u32, 2, LENGTH as u32] {
            pcm.extend(word.to_le_bytes());
        }
        pcm.extend(probe.iter().flatten().flat_map(|x| x.to_le_bytes()));
        let sample = Sample::from_canonical(&pcm).unwrap();
        assert!(engine.install_sample(parse_key(&take().hash).unwrap(), sample));
    }
    engine.play();
    assert!(engine.note(patch.slots[&PROBE] as usize, true, 0.0, 1.0));
    engine
}

fn run(engine: &mut Engine, frames: usize) -> Stereo {
    let mut heard = [vec![0.0; frames], vec![0.0; frames]];
    let [left, right] = &mut heard;
    for (l, r) in left.chunks_mut(128).zip(right.chunks_mut(128)) {
        engine.process(l, r);
    }
    heard
}

/// What each of `taps` hears of `probe`, in time with it.
fn hear(song: &Project, probe: &Stereo, taps: &[Tap]) -> Vec<Stereo> {
    hear_at(RATE, song, probe, taps)
}

fn hear_at(rate: usize, song: &Project, probe: &Stereo, taps: &[Tap]) -> Vec<Stereo> {
    let mut engine = start(&compiled(song), probe, rate);
    let points: Vec<_> = taps.iter().map(|t| t.point(song).unwrap()).collect();
    engine.tap(&points, HEARD);
    run(&mut engine, HEARD);
    let tapped = |i| {
        let tap = engine.tapped(i).unwrap();
        [tap.left, tap.right].map(|side| side[tap.late..].to_vec())
    };
    (0..taps.len()).map(tapped).collect()
}

/// Whether `heard` is `probe` times `gain`, bit for bit.
fn is(heard: &Stereo, probe: &Stereo, gain: f32) -> bool {
    let same = |(h, p): (&Vec<f32>, &Vec<f32>)| h.iter().zip(p).all(|(h, p)| *h == p * gain);
    heard.iter().zip(probe).all(same)
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |most, x| most.max(x.abs()))
}

fn db(x: &[f32]) -> f64 {
    let power: f64 = x.iter().map(|x| f64::from(*x).powi(2)).sum();
    10.0 * (power / x.len() as f64).max(1e-18).log10()
}

/// The largest step from one sample to the next, on either side.
pub(super) fn step(sound: &Stereo, from: usize, frames: usize) -> f32 {
    let steps = |side: &Vec<f32>| {
        let pairs = side[from..from + frames].windows(2);
        pairs.fold(0.0_f32, |most, w| most.max((w[1] - w[0]).abs()))
    };
    steps(&sound[0]).max(steps(&sound[1]))
}

pub(super) fn pedals() -> Vec<&'static str> {
    let effects = REGISTRY.iter().filter(|d| d.block.family == Family::Effect);
    effects.map(|d| d.id).collect()
}

/// `check` on each of `items`, one thread each; what it found, together.
pub(super) fn each<T: Copy + Send>(
    items: &[T],
    check: impl Fn(T) -> Vec<String> + Sync,
) -> Vec<String> {
    let check = &check;
    thread::scope(|scope| {
        let work: Vec<_> = (items.iter())
            .map(|&item| scope.spawn(move || check(item)))
            .collect();
        work.into_iter().flat_map(|w| w.join().unwrap()).collect()
    })
}

#[test]
fn signal_every_channel_group_and_send_is_a_wire() {
    let probe = noise();
    let channels: Vec<_> = (0..mixer::CHANNELS).collect();
    let wrong = each(&channels, |channel| {
        let plain = song("confu.sampler", channel);
        let grouped = grouped(&plain);
        let mut wrong = Vec::new();
        for rate in RATES {
            for (song, joins) in [(&plain, Tap::Post(channel)), (&grouped, Tap::Group(0))] {
                let taps = [Tap::Pre(channel), joins, Tap::Premaster, Tap::Master];
                for (tap, heard) in taps.iter().zip(hear_at(rate, song, &probe, &taps)) {
                    if !is(&heard, &probe, 1.0) {
                        wrong.push(format!("channel {channel} at {rate} Hz: {tap:?}"));
                    }
                }
            }
        }
        wrong
    });
    assert!(wrong.is_empty(), "{wrong:#?}");

    // Each send reaches its own return, both sides, and no other.
    let sends: Vec<_> = (0..mixer::SENDS).collect();
    let wrong = each(&sends, |send| {
        let mut wrong = Vec::new();
        let plain = song("confu.sampler", 3);
        for from in [plain.clone(), grouped(&plain)] {
            let open = with(&from, |song| {
                for (send, id) in (0..mixer::SENDS).zip(RETURNS..) {
                    let block = Block::new(id, "confu.eq"); // flat: a wire
                    edit(song, TopologyEdit::AddReturn { send, block });
                }
                let letter = mixer::SEND_LETTERS[send];
                let mixer = song.topology().mixer;
                match song.topology().groups.is_empty() {
                    true => set(song, mixer, &format!("ch4_send_{letter}"), 0.5),
                    false => set(song, STRIP, &format!("send_{letter}"), 0.5),
                }
            });
            let taps: Vec<_> = (0..mixer::SENDS).map(Tap::Return).collect();
            for (at, heard) in hear(&open, &probe, &taps).iter().enumerate() {
                if !is(heard, &probe, if at == send { 0.5 } else { 0.0 }) {
                    let groups = open.topology().groups.len();
                    wrong.push(format!("send {send}, {groups} groups: return {at}"));
                }
            }
        }
        wrong
    });
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn signal_every_pedal_sounds_the_same_in_every_place() {
    let probe = noise();
    let silence = vec![0.0; LENGTH];
    let [left, right] = &probe;
    let left_only = [left.clone(), silence.clone()];
    let right_only = [silence, right.clone()];
    let wrong = each(&pedals(), |module| {
        let mut wrong = Vec::new();
        let plain = song("confu.sampler", 2);
        let places = [
            pedal(&plain, Chain::Voice(PROBE), module),
            pedal(&grouped(&plain), Chain::Group(STRIP), module),
            pedal(&plain, Chain::Master, module),
        ];
        let master = |song: &Project, probe| hear(song, probe, &[Tap::Master]).remove(0);
        let on = master(&places[0], &probe);
        for (place, song) in places.iter().enumerate() {
            if !is(&master(&off(song), &probe), &probe, 1.0) {
                wrong.push(format!("{module}: off, it changes place {place}"));
            }
            if master(song, &probe) != on {
                wrong.push(format!("{module}: another sound in place {place}"));
            }
        }
        for (side, dry) in on.iter().zip(&probe) {
            let gain = db(side) - db(&dry[..HEARD]);
            if !side.iter().all(|x| x.is_finite()) || !(-6.0..=12.0).contains(&gain) {
                wrong.push(format!("{module}: {gain:.1} dB"));
            }
        }
        // The sides stay apart: neither is lost, swapped or folded.
        for (side, probe) in [&left_only, &right_only].into_iter().enumerate() {
            let heard = master(&places[0], probe);
            let apart = db(&heard[side]) - db(&heard[1 - side]);
            if apart < 12.0 {
                wrong.push(format!("{module}: side {side} is {apart:.1} dB apart"));
            }
        }
        wrong
    });
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The instruments a track can play.
fn instruments() -> Vec<&'static ModuleDescriptor> {
    let apart = ["confu.osc", "confu.midi_out", "confu.deck"];
    (REGISTRY.iter().copied())
        .filter(|d| d.kind == ModuleKind::Instrument && !apart.contains(&d.id))
        .collect()
}

#[test]
fn signal_every_instrument_reaches_the_master_whole_and_ends() {
    let probe = tones();
    let whole = |d: &ModuleDescriptor, rate: usize| {
        let song = song(d.id, 5);
        let mut alone = compiled(&song);
        let ports: Vec<_> = (d.outputs.iter())
            .filter(|p| p.kind == PortKind::Audio)
            .map(|p| p.id)
            .collect();
        let slot = alone.slots[&PROBE];
        alone.output = (slot, ports[0], ports[ports.len() - 1]);
        let mut engine = start(&alone, &probe, rate);
        let late = engine.latency();
        let raw = run(&mut engine, HEARD).map(|side| side[late..].to_vec());

        let taps = [Tap::Pre(5), Tap::Post(5), Tap::Premaster, Tap::Master];
        let heard = hear_at(rate, &song, &probe, &taps);
        // A mono sound in the centre is 3 dB down on each side.
        let pan = if ports.len() == 1 {
            0.5_f64.sqrt()
        } else {
            1.0
        };
        let level = db(&heard[1][0]) - db(&heard[0][0]) - 20.0 * pan.log10();
        let checks = [
            ("sounds", raw.iter().all(|side| db(side) > -50.0)),
            ("reaches its channel", is(&heard[0], &raw, 1.0)),
            ("keeps its level", level.abs() < 0.01),
            ("joins the sum", heard[2] == heard[1]),
            ("is the master", is(&heard[3], &heard[2], 1.0)),
        ];
        let wrong = checks.into_iter().filter(|(_, right)| !right);
        let wrong = wrong.map(|(what, _)| format!("not so: {} {what} at {rate} Hz", d.id));
        (wrong.collect::<Vec<_>>(), engine, slot as usize)
    };
    let wrong = each(&instruments(), |d| {
        let mut wrong = [whole(d, RATES[0]).0, whole(d, RATES[2]).0].concat();
        let (more, mut engine, slot) = whole(d, RATE);
        wrong.extend(more);
        // Let go, it ends without a jump, in silence to the bit.
        let held = step(&run(&mut engine, 4_000), 0, 4_000);
        engine.note(slot, false, 0.0, 0.0);
        let end = step(&run(&mut engine, 4_000), 0, 4_000);
        run(&mut engine, 9 * RATE);
        let left = run(&mut engine, 4_800);
        if end > 1.5 * held.max(0.004) || left.iter().any(|side| peak(side) > 0.0) {
            wrong.push(format!("{}: its end steps {end}, held {held}", d.id));
        }
        wrong
    });
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Makes the song that `engine` plays, `from`, into `to`, as a host does.
fn follow(engine: &mut Engine, from: &Project, to: &Project) {
    let (from, to) = (compiled(from), compiled(to));
    let mut state = EngineState::of(&from);
    if !from.same_graph(&to) {
        let carry = from.carry(&to);
        state = state.carried(&to, &carry);
        let live = to.to_live_value(&carry).to_string();
        engine.load(&Patch::from_json(&live, &MODULES).unwrap());
    }
    for op in diff(&state, &EngineState::of(&to)) {
        let done = match op {
            EngineOp::Bypass { slot, mode } => {
                engine.set_bypass(slot as usize, BypassMode::from_code(mode).unwrap())
            }
            EngineOp::Param { slot, index, value } => {
                engine.set_param(slot as usize, index as usize, value as f32)
            }
            EngineOp::Data {
                slot,
                offset,
                values,
            } => {
                let values: Vec<_> = values.iter().map(|&v| v as f32).collect();
                engine.write_data(slot as usize, offset as usize, &values)
            }
            other => panic!("no edit here sends {other:?}"),
        };
        assert!(done);
    }
}

/// The probe's tones through an edit after `at` frames.
fn through(from: &Project, to: &Project, at: usize) -> (Stereo, Engine) {
    let mut engine = start(&compiled(from), &tones(), RATE);
    let mut heard = run(&mut engine, at);
    follow(&mut engine, from, to);
    for (side, more) in heard.iter_mut().zip(run(&mut engine, 9_000)) {
        side.extend(more);
    }
    (heard, engine)
}

/// How far the steps around the edit go beyond the sound's own, at the worst
/// of three moments.
fn jump(from: &Project, to: &Project) -> f32 {
    let at = |at| {
        let (heard, _) = through(from, to, at);
        let own = step(&heard, at - 4_000, 3_999);
        let own = own.max(step(&heard, at + 4_000, 5_000));
        step(&heard, at - 1, 4_000) - own
    };
    [9_088, 9_216, 10_240]
        .into_iter()
        .map(at)
        .fold(0.0, f32::max)
}

/// A pedal or a track that comes, goes, moves or is switched while a sound
/// plays never clicks: not in its own sound, nor in the others that wait for
/// it.
#[test]
fn signal_a_live_edit_never_clicks() {
    let plain = song("confu.sampler", 2);
    let group = grouped(&plain);
    let two = with(&plain, |song| {
        add(song, [OTHER + 1, OTHER], "confu.synth", 7);
    });
    // Each way, there and back.
    let check = |what: &str, a: &Project, b: &Project| {
        let ways = [(a, b, "there"), (b, a, "back")];
        let jumps = ways.map(|(from, to, way)| (jump(from, to), way));
        let bad = jumps.into_iter().filter(|(jump, _)| *jump > 0.025);
        bad.map(|(jump, way)| format!("{what}, {way}: {jump}"))
            .collect::<Vec<_>>()
    };
    let wrong = each(&pedals(), |module| {
        let on = pedal(&plain, Chain::Voice(PROBE), module);
        let (block, chain) = (PEDAL, Chain::Master);
        let moved = with(&on, |song| {
            edit(
                song,
                TopologyEdit::MoveBlock {
                    block,
                    chain,
                    index: 0,
                },
            );
        });
        let back = with(&plain, |song| {
            let block = Block::new(PEDAL, module);
            edit(song, TopologyEdit::AddReturn { send: 0, block });
            let mixer = song.topology().mixer;
            set(song, mixer, "ch3_send_a", 0.7);
        });
        let other = pedal(&two, Chain::Voice(OTHER), module);
        let on_group = pedal(&group, Chain::Group(STRIP), module);
        [
            check(&format!("{module} on the track"), &plain, &on),
            check(&format!("{module} switched"), &on, &off(&on)),
            check(&format!("{module} to the master"), &on, &moved),
            check(&format!("{module} on another track"), &two, &other),
            check(&format!("{module} on the group"), &group, &on_group),
            check(&format!("{module} on a return"), &plain, &back),
            check(&format!("{module}'s return switched"), &back, &off(&back)),
        ]
        .concat()
    });
    let rest = [
        check("a group", &plain, &group),
        check("another track", &plain, &two),
    ];
    let wrong = [wrong, rest.concat()].concat();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A sound that waits for another track's pedal goes on later, and is the
/// same to the bit: nothing of it is lost.
#[test]
fn signal_a_track_made_to_wait_loses_nothing() {
    let plain = song("confu.sampler", 2);
    let two = with(&plain, |song| {
        add(song, [OTHER + 1, OTHER], "confu.synth", 7);
    });
    let late = pedal(&two, Chain::Voice(OTHER), "confu.overdrive");
    for (from, to) in [(&two, &late), (&late, &two)] {
        let at = 9_216;
        let (heard, engine) = through(from, to, at);
        // Past the seam and what the limiter holds.
        let tail = at + 1_000;
        for (side, tone) in heard.iter().zip(tones()) {
            let due = &tone[tail - engine.latency()..];
            assert!(side[tail..].iter().zip(due).all(|(x, due)| x == due));
        }
    }
}
