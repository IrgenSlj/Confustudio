//! Times the document → engine wiring on a full song: compile, engine state,
//! diff, patch JSON size, and the parse + live load the audio thread pays.
use confu_doc::{Command, EngineState, Song, compile, diff};
use confu_engine::{Engine, Patch};
use std::time::Instant;

fn time<T>(label: &str, runs: u32, mut f: impl FnMut() -> T) -> T {
    let start = Instant::now();
    let mut out = None;
    for _ in 0..runs {
        out = Some(std::hint::black_box(f()));
    }
    println!(
        "{label:>36}: {:>8.1} µs",
        start.elapsed().as_secs_f64() * 1e6 / f64::from(runs)
    );
    out.unwrap()
}

fn main() {
    // A dense song: every pattern of every track filled.
    let mut song = Song::factory();
    let tracks: Vec<_> = song
        .tracks()
        .iter()
        .map(|t| {
            (
                t.seq,
                matches!(t.kind, confu_doc::TrackKind::Melodic { .. }),
            )
        })
        .collect();
    for (seq, melodic) in tracks {
        for pattern in 0..confu_doc::PATTERNS {
            for step in 0..confu_doc::STEPS {
                let value = Some(if melodic {
                    confu_doc::Step::on_note(0.8, 0)
                } else {
                    confu_doc::Step::new(0.8)
                });
                Command::SetStep {
                    track: seq,
                    pattern,
                    step,
                    value,
                }
                .apply(&mut song)
                .unwrap();
            }
        }
    }
    let patch = time("compile", 200, || compile(&song));
    let state = time("EngineState::of", 200, || EngineState::of(&patch));
    time("diff (same song)", 200, || diff(&state, &state));
    let json = time("to_json", 200, || patch.to_json());
    println!("{:>36}: {:>8} bytes", "patch JSON", json.len());
    let parsed = time("Patch::from_json (audio thread)", 200, || {
        Patch::from_json(&json).unwrap()
    });
    // A live edit: one delay inserted on a voice, everything else carried.
    let mut edited = song.clone();
    let voice = edited.topology().voices[1].instrument.id;
    Command::Topology(confu_doc::TopologyEdit::InsertBlock {
        chain: confu_doc::Chain::Voice(voice),
        index: 0,
        block: confu_doc::Block {
            id: 900,
            module: "confu.delay",
            bypass: false,
            trails: false,
            key: None,
        },
    })
    .apply(&mut edited)
    .unwrap();
    let next = compile(&edited);
    let carry = patch.carry(&next);
    let live_json = next.to_live_value(&carry).to_string();
    println!("{:>36}: {:>8} bytes", "live edit JSON", live_json.len());
    time("live Patch::from_json (audio thread)", 200, || {
        Patch::from_json(&live_json).unwrap()
    });
    let mut engine = Engine::with_patch(48_000.0, 128, &parsed);
    let mut live = parsed.clone();
    live.carry = Some(parsed.modules.iter().map(|m| (m.slot, m.slot)).collect());
    time("Engine::load, all carried (audio)", 200, || {
        engine.load(&live)
    });
    time("Engine::load, fresh (audio)", 50, || engine.load(&parsed));
}
