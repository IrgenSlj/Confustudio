//! The engine link (`pattern.C12`), through the wire a host uses: patch
//! JSON and protocol records, applied to a real engine.
//!
//! - Random edits, undos and redos, synced at random frames while playing,
//!   leave the engine rendering bit for bit what a fresh load of the final
//!   song renders, and the transport never stops.
//! - A graph change keeps the carried modules' sound: the tails the old
//!   graph rang keep ringing.
//! - A resync after dropped edits lands on the song, still playing.
//! - A resync restates the transport a dropped press never got there: Stop
//!   at the start, a pause where it was pressed, Play playing.
//! - The player's mutes land on their bar and ride every load.

use std::collections::BTreeSet;

use confu_app::{Link, Message, Outbox};
use confu_engine::status::Show;
use confu_engine::{Engine, Patch, protocol};
use confu_session::{Actor, Effect, Session};
use confu_song::automation::{Breakpoint, kept};
use confu_song::{
    Block, Chain, Command, Cue, Project, Slot, SongId, TopologyEdit, compile as compile_song,
};

const RATE: f32 = 48_000.0;
const BLOCK: usize = 128;

/// xorshift64*: tiny, deterministic, good enough to pick edits.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn compile(project: &Project) -> confu_song::Patch {
    compile_song(project, Cue::first(project))
}

fn parse(text: &str) -> Patch {
    Patch::from_json(text, &confu_modules::MODULES).expect("the engine takes the link's patch")
}

/// Delivers messages as the worklet does; returns whether one was a load
/// and whether every load was live.
fn deliver(engine: &mut Engine, messages: Vec<Message>) -> (bool, bool) {
    let (mut loaded, mut live) = (false, true);
    for message in messages {
        match message {
            Message::Load(text) => {
                let patch = engine.receive(&text).expect("the link's patch");
                loaded |= patch.is_some();
                live &= patch.is_none_or(|patch| patch.carry.is_some());
            }
            Message::Records(bytes) => {
                let applied = protocol::apply(engine, &bytes);
                assert!(
                    applied.is_ok(),
                    "the engine refused a record at {applied:?}"
                );
            }
        }
    }
    (loaded, live)
}

fn render(engine: &mut Engine, frames: usize) -> Vec<f32> {
    let (mut left, mut right) = (vec![0.0; frames], vec![0.0; frames]);
    for (l, r) in left.chunks_mut(BLOCK).zip(right.chunks_mut(BLOCK)) {
        engine.process(l, r);
    }
    left.extend(right);
    left
}

fn from_the_top(engine: &mut Engine) -> Vec<f32> {
    engine.reset();
    engine.seek(0.0);
    engine.play();
    render(engine, 96_000)
}

fn effect(id: u32, module: &'static str) -> Block {
    Block {
        id,
        module,
        bypass: false,
        trails: false,
        key: None,
    }
}

/// An edit a person might make: mostly values, sometimes the graph.
fn random_command(r: &mut Rng, project: &Project) -> Command {
    let tracks = project.tracks();
    let track = &tracks[r.below(tracks.len())];
    let inserts: Vec<u32> = project
        .topology()
        .chain(Chain::Master)
        .into_iter()
        .chain(project.topology().chain(Chain::Voice(Slot::BASS)))
        .flatten()
        .map(|b| b.id)
        .filter(|&id| id >= 16)
        .collect();
    match r.below(10) {
        0..=2 => {
            let channel = 1 + r.below(6);
            let (id, value) = if r.below(4) == 0 {
                ("mute", r.below(2) as f64)
            } else {
                ("gain", -60.0 + 72.0 * r.unit())
            };
            Command::SetParam {
                block: Slot::MIXER,
                id: format!("ch{channel}_{id}"),
                value: Some(value),
            }
        }
        3 => Command::SetTempo {
            song: SongId(0),
            tempo: 60.0 + 140.0 * r.unit(),
        },
        4 | 5 => Command::SetStep {
            track: track.seq,
            pattern: project.patterns()[0].id,
            step: r.below(16),
            value: (r.below(2) == 0).then(|| track.default_step()),
        },
        6 => {
            let id = project.fresh_ids().next().expect("a free block id");
            let chain = if r.below(2) == 0 {
                Chain::Master
            } else {
                Chain::Voice(Slot::BASS)
            };
            let module = ["confu.delay", "confu.reverb"][r.below(2)];
            Command::Topology(TopologyEdit::InsertBlock {
                chain,
                index: 0,
                block: effect(id, module),
            })
        }
        7 if !inserts.is_empty() => {
            Command::Topology(TopologyEdit::RemoveBlock(inserts[r.below(inserts.len())]))
        }
        8 if !inserts.is_empty() => Command::Topology(TopologyEdit::SetBypass {
            block: inserts[r.below(inserts.len())],
            bypass: r.below(2) == 0,
        }),
        _ => Command::Topology(TopologyEdit::ReplaceInstrument {
            block: Slot::LEAD,
            module: ["confu.drums", "confu.synth"][r.below(2)],
        }),
    }
}

#[test]
fn pattern_c12_live_edits_leave_the_engine_where_the_final_song_puts_it() {
    for seed in 1..=16_u64 {
        let mut r = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut session = Session::new(Project::legacy_factory());
        let (mut link, mut out) = (Link::default(), Outbox::default());
        let mut engine = Engine::new(&confu_modules::MODULES, RATE, BLOCK);

        link.sync(compile(session.project()), &mut out);
        let (loaded, live) = deliver(&mut engine, out.take());
        assert!(loaded && !live, "seed {seed}: the first load is fresh");
        engine.play();

        let (mut graphs, mut now) = (0, 0.0);
        for _ in 0..40 {
            match r.below(8) {
                0 => {
                    session.undo(Actor::User).unwrap();
                }
                1 => {
                    session.redo(Actor::User).unwrap();
                }
                _ => {
                    let command = random_command(&mut r, session.project());
                    // An edit the song refuses changes nothing; that too
                    // the link must follow.
                    let _ = session.apply(Actor::User, None, command, now);
                }
            }
            now += 100.0;
            // Some frames carry several edits.
            if r.below(3) > 0 {
                link.sync(compile(session.project()), &mut out);
                let (loaded, live) = deliver(&mut engine, out.take());
                assert!(live, "seed {seed}: a graph change loads live");
                graphs += usize::from(loaded);
                render(&mut engine, BLOCK * (1 + r.below(8)));
                assert!(engine.playing(), "seed {seed}: the transport keeps playing");
            }
        }
        link.sync(compile(session.project()), &mut out);
        deliver(&mut engine, out.take());
        assert!(out.is_empty());

        let final_patch = parse(&compile(session.project()).to_json());
        let mut fresh = Engine::with_patch(&confu_modules::MODULES, RATE, BLOCK, &final_patch);
        let (a, b) = (from_the_top(&mut engine), from_the_top(&mut fresh));
        let first = a
            .iter()
            .zip(&b)
            .position(|(x, y)| x.to_bits() != y.to_bits());
        assert_eq!(
            first, None,
            "seed {seed}: the linked engine renders the final song ({graphs} graph loads)"
        );
    }
}

/// Energy of a rendered stretch.
fn energy(samples: &[f32]) -> f64 {
    samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum()
}

#[test]
fn pattern_c12_a_graph_change_keeps_the_tails_the_old_graph_rang() {
    let mut session = Session::new(Project::legacy_factory());
    let (mut link, mut out) = (Link::default(), Outbox::default());
    let mut engine = Engine::new(&confu_modules::MODULES, RATE, BLOCK);
    link.sync(compile(session.project()), &mut out);
    deliver(&mut engine, out.take());
    engine.play();
    render(&mut engine, 48_000);
    engine.stop();
    render(&mut engine, 2_560);
    let before = energy(&render(&mut engine, 2_560));
    assert!(before > 1e-6, "the song rings after it stops: {before}");

    let id = session.project().fresh_ids().next().unwrap();
    let insert = Command::Topology(TopologyEdit::InsertBlock {
        chain: Chain::Master,
        index: 0,
        block: effect(id, "confu.delay"),
    });
    assert!(session.apply(Actor::User, None, insert, 0.0).unwrap());
    let next = compile(session.project());
    assert!(!link.patch().unwrap().same_graph(&next), "a graph change");
    link.sync(next, &mut out);
    let (loaded, live) = deliver(&mut engine, out.take());
    assert!(loaded && live);
    let after = energy(&render(&mut engine, 2_560));
    assert!(
        after > before * 0.05,
        "the tails ring on through the change: {before} then {after}"
    );
}

#[test]
fn pattern_c12_a_resync_lands_on_the_song_while_playing() {
    let mut session = Session::new(Project::legacy_factory());
    let (mut link, mut out) = (Link::default(), Outbox::default());
    let mut engine = Engine::new(&confu_modules::MODULES, RATE, BLOCK);
    link.sync(compile(session.project()), &mut out);
    link.effects(&[Effect::Play], None, &mut out);
    deliver(&mut engine, out.take());
    render(&mut engine, 12_800);

    // Edits the engine never got.
    let mut r = Rng(7);
    for _ in 0..20 {
        let command = random_command(&mut r, session.project());
        let _ = session.apply(Actor::User, None, command, 0.0);
        link.sync(compile(session.project()), &mut out);
        out.take();
    }
    link.resync(&mut out);
    let (loaded, live) = deliver(&mut engine, out.take());
    assert!(loaded && live, "a resync loads live");
    assert!(engine.playing(), "and keeps the transport playing");

    let final_patch = parse(&compile(session.project()).to_json());
    let mut fresh = Engine::with_patch(&confu_modules::MODULES, RATE, BLOCK, &final_patch);
    let (a, b) = (from_the_top(&mut engine), from_the_top(&mut fresh));
    assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
}

#[test]
fn a_resync_restates_the_transport_a_dropped_press_never_got() {
    let session = Session::new(Project::legacy_factory());
    let playing = || {
        let (mut link, mut out) = (Link::default(), Outbox::default());
        let mut engine = Engine::new(&confu_modules::MODULES, RATE, BLOCK);
        link.sync(compile(session.project()), &mut out);
        link.effects(&[Effect::Play], None, &mut out);
        deliver(&mut engine, out.take());
        assert!(energy(&render(&mut engine, 24_000)) > 0.0, "it sounds");
        (link, out, engine)
    };
    // Renders on, then resyncs; returns the energy of the half second
    // after.
    let resync = |link: &mut Link, out: &mut Outbox, engine: &mut Engine| {
        render(engine, 9_600);
        link.resync(out);
        deliver(engine, out.take());
        let _ = render(engine, 4_800);
        energy(&render(engine, 24_000))
    };

    // Stop: the engine stops at the start, its notes released and the
    // rebuilt pedals quiet.
    let (mut link, mut out, mut engine) = playing();
    link.effects(
        &[Effect::Stop, Effect::Rewind],
        Some(engine.position()),
        &mut out,
    );
    out.take();
    render(&mut engine, BLOCK);
    assert!(engine.playing(), "the dropped Stop left it playing");
    let after = resync(&mut link, &mut out, &mut engine);
    assert!(!engine.playing(), "the resync stops it");
    assert_eq!(engine.position(), 0.0, "at the start");
    assert_eq!(after, 0.0, "and it falls silent");

    // A pause stops where it was pressed, not where the resync finds it.
    let (mut link, mut out, mut engine) = playing();
    let pressed = engine.position();
    link.effects(&[Effect::Stop], Some(pressed), &mut out);
    out.take();
    let after = resync(&mut link, &mut out, &mut engine);
    assert!(!engine.playing());
    assert_eq!(engine.position(), pressed);
    assert_eq!(after, 0.0);

    // Play from stopped plays.
    let (mut link, mut out, mut engine) = playing();
    link.effects(&[Effect::Stop, Effect::Rewind], None, &mut out);
    deliver(&mut engine, out.take());
    link.effects(&[Effect::Play], None, &mut out);
    out.take();
    let after = resync(&mut link, &mut out, &mut engine);
    assert!(engine.playing(), "the dropped Play plays");
    assert!(after > 0.0);

    // A resync while playing as told plays on from where it is.
    let (mut link, mut out, mut engine) = playing();
    let before = engine.position();
    render(&mut engine, 9_600);
    link.resync(&mut out);
    deliver(&mut engine, out.take());
    assert!(engine.playing() && engine.position() > before);
}

/// Whether the engine holds `seq`'s sequencer muted, where `link` last put
/// it.
fn muted(engine: &Engine, link: &Link, seq: u32) -> bool {
    let slot = link.patch().expect("a patch").slots[&seq] as usize;
    let mute = (confu_song::descriptor("confu.seq").and_then(|d| d.param_index("mute")))
        .expect("the sequencer has a mute");
    engine.params(slot).expect("the slot")[mute] == 1.0
}

#[test]
fn the_mutes_land_on_their_bar_and_ride_every_load() {
    let mut session = Session::new(Project::legacy_factory());
    let (mut link, mut out) = (Link::default(), Outbox::default());
    let mut engine = Engine::new(&confu_modules::MODULES, RATE, BLOCK);
    let tracks = session.project().tracks();
    let (seq, other) = (tracks[0].seq, tracks[1].seq);
    let silent = BTreeSet::from([seq]);
    link.silence(&silent, None, &mut out);
    assert!(out.is_empty(), "no engine yet: nothing to tell");
    link.sync(compile(session.project()), &mut out);
    deliver(&mut engine, out.take());
    assert!(muted(&engine, &link, seq), "the first load carries it");
    assert!(!muted(&engine, &link, other));

    engine.play();
    render(&mut engine, 4_800);
    let bar = 4.0 * confu_sdk::PPQ;
    link.silence(&BTreeSet::new(), Some(bar), &mut out);
    deliver(&mut engine, out.take());
    assert!(muted(&engine, &link, seq), "it waits for the bar");
    while engine.position() < bar {
        render(&mut engine, BLOCK);
    }
    assert!(!muted(&engine, &link, seq), "and lands on it");
    link.silence(&BTreeSet::new(), None, &mut out);
    assert!(out.is_empty(), "what holds is not sent again");

    link.silence(&silent, None, &mut out);
    deliver(&mut engine, out.take());
    assert!(muted(&engine, &link, seq), "at once");
    let id = session.project().fresh_ids().next().unwrap();
    let insert = Command::Topology(TopologyEdit::InsertBlock {
        chain: Chain::Master,
        index: 0,
        block: effect(id, "confu.delay"),
    });
    assert!(session.apply(Actor::User, None, insert, 0.0).unwrap());
    link.sync(compile(session.project()), &mut out);
    let (loaded, live) = deliver(&mut engine, out.take());
    assert!(
        loaded && live && muted(&engine, &link, seq),
        "a carried module keeps it"
    );
    link.resync(&mut out);
    deliver(&mut engine, out.take());
    assert!(
        muted(&engine, &link, seq),
        "a module built afresh starts with it"
    );
    let fresh = parse(&link.fresh(Vec::new()).expect("a song"));
    let fresh = Engine::with_patch(&confu_modules::MODULES, RATE, BLOCK, &fresh);
    assert!(muted(&fresh, &link, seq), "and so does a new engine");
    assert!(!muted(&fresh, &link, other));
}

#[test]
fn the_watched_block_is_named_again_after_a_load_that_moves_it() {
    let mut session = Session::new(Project::legacy_factory());
    let ids: Vec<_> = session.project().fresh_ids().take(3).collect();
    let mut edit = |edit| {
        let edit = Command::Topology(edit);
        assert!(session.apply(Actor::User, None, edit, 0.0).unwrap());
        compile(session.project())
    };
    let mut patch = None;
    for (index, module) in ["confu.delay", "confu.eq", "confu.ensemble"]
        .into_iter()
        .enumerate()
    {
        patch = Some(edit(TopologyEdit::InsertBlock {
            chain: Chain::Voice(Slot::BASS),
            index,
            block: effect(ids[index], module),
        }));
    }
    let (mut link, mut out) = (Link::default(), Outbox::default());
    let mut engine = Engine::new(&confu_modules::MODULES, RATE, BLOCK);
    engine.prepare_watch();
    let slot = |link: &Link, block| link.patch().expect("a patch").slots[&block] as usize;

    link.sync(patch.expect("a patch"), &mut out);
    let was = slot(&link, ids[1]);
    link.watch(Some(ids[1]), &mut out);
    deliver(&mut engine, out.take());
    assert_eq!(engine.watching(), Some(was));
    link.watch(Some(ids[1]), &mut out);
    assert!(out.is_empty(), "what holds is not sent again");

    // The edit gives its slot to the next pedal, which shows at once.
    link.sync(edit(TopologyEdit::RemoveBlock(ids[0])), &mut out);
    assert_eq!(slot(&link, ids[2]), was, "the edit moved them");
    link.watch(Some(ids[2]), &mut out);
    deliver(&mut engine, out.take());
    assert_eq!(engine.watching(), Some(was));
    link.watch(None, &mut out);
    deliver(&mut engine, out.take());
    assert_eq!(engine.watching(), None);
    // The screen's picture is told apart, a change at a time.
    link.look(Some((ids[2], Show::Wave)), &mut out);
    deliver(&mut engine, out.take());
    assert_eq!((engine.looking(), engine.watching()), (Some(was), None));
    link.look(Some((ids[2], Show::Wave)), &mut out);
    assert!(out.is_empty(), "what holds is not sent again");
    link.look(Some((ids[2], Show::Bands)), &mut out);
    assert!(!out.is_empty(), "a spectrum in place of the waveform is");
    link.look(None, &mut out);
    deliver(&mut engine, out.take());
    assert_eq!(engine.looking(), None);
}

#[test]
fn a_drawn_curve_travels_alone_and_sounds_as_a_load_of_the_song() {
    let mut session = Session::new(Project::legacy_factory());
    let (mut link, mut out) = (Link::default(), Outbox::default());
    let mut engine = Engine::new(&confu_modules::MODULES, RATE, BLOCK);
    link.sync(compile(session.project()), &mut out);
    deliver(&mut engine, out.take());
    engine.play();
    render(&mut engine, 12_800);

    let project = session.project();
    let song = compile(project).to_json().len();
    let pattern = project.patterns()[0].id;
    let voice = Slot::BASS;
    let control = project.drawable(voice, "cutoff").expect("a control");
    let point = |at: f64, value: f64| Breakpoint {
        at,
        value,
        tension: 0.0,
    };
    // Drawn, moved, thinned, gone, drawn again.
    let edits = [
        Some(vec![point(0.0, 0.2), point(8.0, 0.9)]),
        Some(vec![point(0.0, 0.7), point(8.0, 0.1)]),
        Some(vec![point(2.0, 0.5)]),
        None,
        Some(vec![point(0.0, 0.3), point(4.0, 0.6), point(12.0, 0.4)]),
    ];
    let mut sounds = Vec::new();
    for points in edits {
        let set = Command::SetCurve {
            block: voice,
            param: "cutoff".to_owned(),
            over: pattern.into(),
            points: points.map(|points| kept(control, &points).into()),
        };
        assert!(session.apply(Actor::User, None, set, 0.0).unwrap());
        link.sync(compile(session.project()), &mut out);
        let messages = out.take();
        let bytes: usize = (messages.iter())
            .map(|m| match m {
                Message::Load(text) => text.len(),
                Message::Records(bytes) => bytes.len(),
            })
            .sum();
        assert!(bytes < 600 && bytes * 20 < song, "{bytes} bytes of {song}");
        let (loaded, _) = deliver(&mut engine, messages);
        assert!(!loaded, "the graph stays");
        assert!(engine.playing());
        render(&mut engine, 6_400);
        let patch = parse(&compile(session.project()).to_json());
        let mut fresh = Engine::with_patch(&confu_modules::MODULES, RATE, BLOCK, &patch);
        let (a, b) = (from_the_top(&mut engine), from_the_top(&mut fresh));
        assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
        sounds.push(a);
    }
    assert!(sounds.windows(2).all(|pair| pair[0] != pair[1]), "it moves");
}
