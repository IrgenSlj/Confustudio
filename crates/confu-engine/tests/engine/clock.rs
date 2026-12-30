//! MIDI clock out: what gear on a host port hears of the song.

use confu_engine::{Engine, MidiEvent, Patch};

/// A sound through a pedal that takes time, so the program is late.
const LATE: &str = r#"{
    "modules": [
        {"slot": 0, "type": "confu.osc"},
        {"slot": 1, "type": "confu.overdrive"}
    ],
    "cables": [{"from": [0, "out"], "to": [1, "l"]}],
    "output": [1, "l", "r"]
}"#;

const POSITION: u8 = 0xF2;
const PULSE: u8 = 0xF8;
const START: u8 = 0xFA;
const CONTINUE: u8 = 0xFB;
const STOP: u8 = 0xFC;

fn engine(patch: &str) -> Engine {
    let patch = Patch::from_json(patch, &confu_modules::MODULES).unwrap();
    let mut engine = Engine::with_patch(&confu_modules::MODULES, 48_000.0, 512, &patch);
    engine.set_midi_clock(2, true);
    engine
}

/// What leaves in `frames`, and the frames a click begins on.
fn run(engine: &mut Engine, frames: usize, block: usize) -> (Vec<MidiEvent>, Vec<u64>) {
    let (mut sent, mut clicks) = (Vec::new(), Vec::new());
    let mut quiet = 0;
    let mut left = frames;
    while left > 0 {
        let n = block.min(left);
        let from = engine.frame();
        engine.process(&mut vec![0.0; n], &mut vec![0.0; n]);
        sent.extend(engine.drain_midi());
        // A click is a sine from zero: its first frame is the one before.
        for (i, x) in engine.click_buffer()[..n].iter().enumerate() {
            if *x == 0.0 {
                quiet += 1;
            } else {
                if quiet >= 40 {
                    clicks.push(from + i as u64 - 1);
                }
                quiet = 0;
            }
        }
        left -= n;
    }
    (sent, clicks)
}

fn frames(sent: &[MidiEvent], status: u8) -> Vec<u64> {
    let such = sent.iter().filter(|e| e.bytes[0] == status);
    such.map(|e| e.frame).collect()
}

/// Every 24th pulse is on a heard beat, whatever the tempo does, and the
/// others lie evenly between.
#[test]
fn midi_clock_out_keeps_the_heard_beat_through_tempo_changes() {
    let mut engine = engine(LATE);
    assert!(engine.latency() > 0);
    engine.set_click(true);
    engine.play();
    let (mut sent, mut clicks) = (Vec::new(), Vec::new());
    for tempo in [120.0, 93.7, 174.0, 60.1] {
        engine.set_tempo(tempo);
        let (more, beats) = run(&mut engine, 100_000, 128);
        sent.extend(more);
        clicks.extend(beats);
    }
    assert_eq!(sent[0].bytes[0], START);
    assert!(sent.iter().all(|e| e.port == 2));
    let pulses = frames(&sent, PULSE);
    assert_eq!(pulses[0], engine.latency() as u64);
    assert_eq!(sent.len(), pulses.len() + 1);
    let beats: Vec<_> = pulses.iter().copied().step_by(24).collect();
    assert!(clicks.len() > 10);
    assert_eq!(beats[..clicks.len()], clicks);
    let gaps: Vec<_> = pulses.windows(2).map(|w| w[1] - w[0]).collect();
    // The first tempo's: 1,000 frames a pulse.
    assert!(gaps[..90].iter().all(|gap| *gap == 1_000));
}

#[test]
fn midi_clock_out_is_the_same_at_any_block_size() {
    let sent = |block| {
        let mut engine = engine(LATE);
        engine.set_tempo(133.3);
        engine.seek(1_000.0);
        engine.play();
        run(&mut engine, 50_000, block).0
    };
    let whole = sent(512);
    for block in [1, 7, 128] {
        assert_eq!(sent(block), whole, "{block}");
    }
}

/// From the middle gear is told the next sixteenth and comes in on it; a
/// stop and a jump end it first.
#[test]
fn midi_clock_out_continues_from_a_song_position() {
    let mut engine = engine(r#"{"modules": []}"#);
    // Sixteenth 131, less a quarter of one.
    engine.seek(131.0 * 240.0 - 60.0);
    engine.play();
    let (sent, _) = run(&mut engine, 12_000, 128);
    assert_eq!(sent[0].bytes, [POSITION, 3, 1]);
    assert_eq!(sent[0].frame, 0);
    // 60 ticks at 120 BPM and 960 a beat.
    assert_eq!(frames(&sent, CONTINUE), [1_500]);
    let at = sent.iter().position(|e| e.bytes[0] == CONTINUE).unwrap();
    assert_eq!((sent[at + 1].frame, sent[at + 1].bytes[0]), (1_500, PULSE));
    assert!(frames(&sent, START).is_empty());

    engine.seek(0.0);
    let (sent, _) = run(&mut engine, 128, 128);
    let kinds: Vec<_> = sent.iter().map(|e| e.bytes[0]).collect();
    assert_eq!(kinds, [STOP, START, PULSE]);

    engine.stop();
    let (sent, _) = run(&mut engine, 12_000, 128);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].bytes[0], STOP);
}

/// A port switched on or off under way changes nothing for the others.
#[test]
fn midi_clock_out_a_port_joins_and_leaves_a_playing_song() {
    let of = |sent: Vec<MidiEvent>, port| {
        let own = sent.into_iter().filter(move |e| e.port == port);
        own.map(|e| (e.frame, e.bytes)).collect::<Vec<_>>()
    };
    let hear = |other: bool| {
        let mut engine = engine(LATE);
        engine.play();
        let mut sent = run(&mut engine, 10_000, 128).0;
        engine.set_midi_clock(5, other);
        sent.extend(run(&mut engine, 20_000, 128).0);
        engine.set_midi_clock(5, false);
        engine.set_midi_clock(200, true);
        sent.extend(run(&mut engine, 10_000, 128).0);
        sent
    };
    assert_eq!(of(hear(true), 2), of(hear(false), 2));
    let joined = of(hear(true), 5);
    assert_eq!(joined[0].1, [POSITION, 2, 0]);
    let kinds: Vec<_> = joined.iter().map(|e| e.1[0]).collect();
    assert_eq!(kinds.iter().filter(|k| **k == CONTINUE).count(), 1);
    assert_eq!(kinds.last(), Some(&STOP));
    assert!(of(hear(false), 5).is_empty());
}
