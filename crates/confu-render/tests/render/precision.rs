//! The precision record: how far what the studio plays lies from what was
//! asked, in one saved table. `tests/precision/record.tsv` has a row for each
//! thing measured and a column for each sample rate: cents off the key, or
//! frames off the beat, the worst over the range and over both block sizes.
//!
//! A value further off than its record fails. A closer one, and a new row,
//! are recorded on purpose: `CONFU_BLESS=1 cargo test -p confu-render --test
//! render precision::`. To let one get worse, take its row out by hand first.

use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::fmt::Write as _;

use confu_assets::Sample;
use confu_engine::{Engine, Patch};
use confu_sdk::{ModuleKind, PPQ};

use crate::pitch::{
    INSTRUMENTS, KEYLESS, SINE_HZ, cents, engine, peak, recording, sampler, sine, tuned_hz,
};
use crate::support::on_every_core;

/// The rates the studio runs at: Light, and what devices ask for.
const RATES: [u32; 4] = [32_000, 44_100, 48_000, 96_000];
/// Frames a call: live, and as a file is written.
const BLOCKS: [usize; 2] = [128, 1024];
/// What the table keeps of a value, and how far platforms may differ.
const DIGIT: f64 = 0.001;

/// Measures one thing at a rate and a block size: the worst of it, signed.
type Measure = Box<dyn Fn(u32, usize) -> f64 + Send + Sync>;

/// The value furthest from nought.
fn worst(values: impl IntoIterator<Item = f64>) -> f64 {
    let far = |a: f64, b: f64| if b.abs() > a.abs() { b } else { a };
    values.into_iter().fold(0.0, far)
}

// Tuning.

/// One player without vibrato: with it the peak lies at the end of a swing.
const STRINGS: &str = r#"{"players": 0, "vibrato": 0, "drift": 0}"#;

/// Every fifth semitone from C2 to C7.
fn keys() -> impl Iterator<Item = f64> {
    (-24..=36).step_by(5).map(|key| f64::from(key) / 12.0)
}

/// How far a tone is off `target`, over the second from 0.2 s on.
fn off_key(engine: &mut Engine, rate: u32, block: usize, target: f64) -> f64 {
    let sound = play(engine, rate as usize * 5 / 4, block, |_, _| {}).0;
    let rate = f64::from(rate);
    let off = cents(
        peak(&sound, rate, target, (rate * 0.2) as usize, 60.0),
        target,
    );
    assert!(
        off.abs() < 59.0,
        "no tone within a quarter tone of {target} Hz"
    );
    off
}

/// An instrument over its keys, against its tuning.
fn tuning(id: &'static str, params: &'static str) -> Measure {
    Box::new(move |rate, block| {
        worst(keys().map(|pitch| {
            let mut e = engine(id, params, "", rate as f32);
            e.note(0, true, pitch as f32, 0.8);
            off_key(&mut e, rate, block, tuned_hz(id, pitch))
        }))
    })
}

/// A recording played at another key.
fn transposing(rate: u32, block: usize) -> f64 {
    let bytes = sine();
    worst(keys().filter(|pitch| *pitch <= 1.0).map(|pitch| {
        let mut e = sampler(r#"{"level": 1}"#, bytes, rate as f32);
        e.note(0, true, pitch as f32, 1.0);
        off_key(&mut e, rate, block, SINE_HZ * pitch.exp2())
    }))
}

/// A deck at another speed.
fn varispeed(rate: u32, block: usize) -> f64 {
    let bytes = sine();
    let speeds = [0.5, 0.84, 0.94, 1.0, 1.06, 1.16, 2.0];
    worst(speeds.map(|speed| {
        let params = format!(r#"{{"play": 1, "rate": {speed}}}"#);
        let mut e = engine("confu.deck", &params, NO_NAME, rate as f32);
        assert!(e.install_sample([0; 32], Sample::from_canonical(bytes).unwrap()));
        off_key(&mut e, rate, block, SINE_HZ * speed)
    }))
}

// Timing.

/// The data of a module that plays the recording with the digest 0.
const NO_NAME: &str = r#", "data": [[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]]"#;
/// A tempo at which no step falls on a whole frame, at any rate.
const TEMPO: f64 = 133.3;
/// A sixteenth, in ticks.
const STEP: f64 = PPQ / 4.0;
/// The host acts between calls: this many frames apart, a whole number of
/// blocks of either size.
const TURN: usize = 1024;
/// Where the pulse's middle lies in its recording, in seconds.
const MIDDLE: f64 = 0.01;

/// Plays `frames`, the host's `act` before every [`TURN`]: both sides added,
/// and the MIDI clock's pulses.
fn play(
    engine: &mut Engine,
    frames: usize,
    block: usize,
    mut act: impl FnMut(&mut Engine, usize),
) -> (Vec<f32>, Vec<u64>) {
    let (mut sound, mut pulses) = (Vec::with_capacity(frames), Vec::new());
    let (mut l, mut r) = (vec![0.0; block], vec![0.0; block]);
    while sound.len() < frames {
        if sound.len().is_multiple_of(TURN) {
            act(engine, sound.len());
        }
        engine.process(&mut l, &mut r);
        sound.extend(l.iter().zip(&r).map(|(l, r)| l + r));
        let clock = engine.drain_midi().filter(|e| e.bytes[0] == 0xF8);
        pulses.extend(clock.map(|e| e.frame));
    }
    (sound, pulses)
}

/// A soft pulse of 8 frames' spread, whose middle a parabola finds exactly.
fn pulse() -> &'static [u8] {
    recording(4_800, |n| {
        let off = (f64::from(n) - MIDDLE * 48_000.0) / 8.0;
        // Nothing where it would be too small for a sample.
        if off.abs() < 9.0 {
            0.5 * (-0.5 * off * off).exp()
        } else {
            0.0
        }
    })
}

/// Where the pulse near frame `about` has its middle.
fn middle(sound: &[f32], rate: u32, about: f64) -> f64 {
    let reach = rate as usize / 100;
    let from = (about.round() as usize).saturating_sub(reach).max(1);
    let near = from..(from + 2 * reach).min(sound.len() - 1);
    let top = near.max_by(|a, b| sound[*a].total_cmp(&sound[*b])).unwrap();
    assert!(sound[top] > 1e-3, "no pulse about frame {about}");
    let [a, b, c] = [top - 1, top, top + 1].map(|k| f64::from(sound[k]).ln());
    top as f64 + 0.5 * (a - c) / (a - 2.0 * b + c)
}

/// How far the pulses are off `asked`, their starts in frames.
fn off_beat(sound: &[f32], rate: u32, asked: impl IntoIterator<Item = f64>) -> f64 {
    let lead = MIDDLE * f64::from(rate);
    worst((asked.into_iter()).map(|at| middle(sound, rate, at + lead) - (at + lead)))
}

/// A tempo that changes at the frames given.
struct Tempi(Vec<(usize, f64)>);

impl Tempi {
    /// Jumps up and down, one every second or so.
    fn jumping(rate: u32) -> Self {
        let turn = |k: usize| (k * rate as usize).next_multiple_of(TURN);
        let tempi = [TEMPO, 171.7, 60.1, 239.9, 97.3];
        Self(
            tempi
                .iter()
                .enumerate()
                .map(|(k, bpm)| (turn(k), *bpm))
                .collect(),
        )
    }

    fn set(&self, engine: &mut Engine, frame: usize) {
        for (_, bpm) in self.0.iter().filter(|(at, _)| *at == frame) {
            engine.set_tempo(*bpm);
        }
    }

    /// The frame `tick` falls on, in parts of one. A new tempo counts from
    /// the last frame played before it, as the transport's contract says.
    fn frame(&self, rate: u32, tick: f64) -> f64 {
        let (mut from, mut passed) = (0.0, 0.0);
        for (k, &(_, bpm)) in self.0.iter().enumerate() {
            let a_frame = bpm * PPQ / (60.0 * f64::from(rate));
            let end = self
                .0
                .get(k + 1)
                .map_or(f64::INFINITY, |next| next.0 as f64 - 1.0);
            let ticks = (end - from) * a_frame;
            if tick < passed + ticks {
                return from + (tick - passed) / a_frame;
            }
            (from, passed) = (end, passed + ticks);
        }
        unreachable!("the last tempo has no end")
    }
}

/// A frame of `tick` at [`TEMPO`].
fn frame(rate: u32, tick: f64) -> f64 {
    tick * 60.0 * f64::from(rate) / (TEMPO * PPQ)
}

/// A sequencer that plays `steps` on the pulse, and what `then` hangs after
/// it, which is `(modules, cables, the output)`.
fn beat(
    (params, steps): (&str, &str),
    (level, then): (&str, Option<&str>),
    (bytes, rate, block): (&'static [u8], u32, usize),
) -> Engine {
    let (more, cables, out) = match then {
        None => (String::new(), "", r#"[1, "l", "r"]"#),
        Some(echo) => (
            format!(r#", {{"slot": 2, {echo}}}"#),
            r#", {"from": [1, "l"], "to": [2, "l"]}, {"from": [1, "r"], "to": [2, "r"]}"#,
            r#"[2, "l", "r"]"#,
        ),
    };
    let json = format!(
        r#"{{"tempo": {TEMPO}, "modules": [
            {{"slot": 0, "type": "confu.seq", "params": {{{params}}}, "data": [{steps}]}},
            {{"slot": 1, "type": "confu.sampler"{level}{NO_NAME}}}{more}],
        "cables": [{{"from": [0, "events"], "to": [1, "events"]}}{cables}],
        "output": {out}}}"#
    );
    let patch = Patch::from_json(&json, &confu_modules::MODULES).unwrap();
    let mut e = Engine::with_patch(&confu_modules::MODULES, rate as f32, block, &patch);
    assert!(e.install_sample([0; 32], Sample::from_canonical(bytes).unwrap()));
    e.play();
    e
}

/// The rows of a sequencer's `steps`.
fn rows(steps: impl IntoIterator<Item = usize>) -> String {
    let rows: Vec<_> = (steps.into_iter())
        .map(|k| format!("[{k}, 0, 1, 1, 0, 0.5]"))
        .collect();
    rows.join(", ")
}

/// Sixteenths, every second one late by half of `swing`.
fn steps(swing: f64) -> Measure {
    Box::new(move |rate, block| {
        let swung = format!(r#""swing": {swing}"#);
        let mut e = beat((&swung, &rows(0..16)), ("", None), (pulse(), rate, block));
        let sound = play(&mut e, 6 * rate as usize, block, |_, _| {}).0;
        let late = |k: u32| if k % 2 == 1 { 0.5 * swing } else { 0.0 };
        let asked = (0..48).map(|k| frame(rate, (f64::from(k) + late(k)) * STEP));
        off_beat(&sound, rate, asked)
    })
}

/// Sixteenths while the tempo jumps.
fn tempo_changes(rate: u32, block: usize) -> f64 {
    let tempi = Tempi::jumping(rate);
    let mut e = beat(("", &rows(0..16)), ("", None), (pulse(), rate, block));
    let frames = 5 * rate as usize;
    let sound = play(&mut e, frames, block, |e, at| tempi.set(e, at)).0;
    let asked = (0..).map(|k| tempi.frame(rate, f64::from(k) * STEP));
    off_beat(
        &sound,
        rate,
        asked.take_while(|at| *at < 4.9 * f64::from(rate)),
    )
}

/// Another pattern asked for in the middle of a loop, and the first again.
fn cues(rate: u32, block: usize) -> f64 {
    const OTHER: usize = 5;
    let song = rows([0, 64 * OTHER, 64 * OTHER + 6]);
    let mut e = beat(("", &song), ("", None), (pulse(), rate, block));
    let pattern = e.descriptor(0).unwrap().param_index("pattern").unwrap();
    let turn = |step: f64| (frame(rate, step * STEP) as usize).next_multiple_of(TURN);
    let (there, back) = (turn(7.0), turn(25.0));
    let sound = play(&mut e, 5 * rate as usize, block, |e, at| {
        if at == there || at == back {
            assert!(e.set_param(0, pattern, if at == there { OTHER as f32 } else { 0.0 }));
        }
    });
    let asked = [0.0, 16.0, 22.0, 32.0].map(|step| frame(rate, step * STEP));
    off_beat(&sound.0, rate, asked)
}

/// The MIDI clock's 24 pulses a beat while the tempo jumps.
fn midi_clock(rate: u32, block: usize) -> f64 {
    let tempi = Tempi::jumping(rate);
    let mut e = beat(("", &rows([0])), ("", None), (pulse(), rate, block));
    e.set_midi_clock(0, true);
    let frames = 5 * rate as usize;
    let pulses = play(&mut e, frames, block, |e, at| tempi.set(e, at)).1;
    assert!(pulses.len() > 200, "{} pulses", pulses.len());
    let late = e.latency() as f64;
    let asked = (0..).map(|k| tempi.frame(rate, f64::from(k) * PPQ / 24.0));
    worst((pulses.iter().zip(asked)).map(|(at, asked)| *at as f64 - late - asked))
}

/// The first `count` repeats, an eighth apart, of a pulse on step `at`.
fn echoes(pedal: &'static str, count: u32, at: usize) -> Measure {
    Box::new(move |rate, block| {
        let one = (r#""length": 64"#, &*rows([at]));
        let mut e = beat(one, ("", Some(pedal)), (pulse(), rate, block));
        let step = |k: u32| frame(rate, (at as f64 + f64::from(k) * 2.0) * STEP);
        let frames = step(count + 1) as usize;
        let sound = play(&mut e, frames, block, |_, _| {}).0;
        off_beat(&sound, rate, (1..=count).map(step))
    })
}

/// A curve that climbs over a bar moves the level of a steady sound: how
/// late the level is at each quarter of the way.
fn automation(rate: u32, block: usize) -> f64 {
    let steady = recording(48_000 * 4, |_| 0.5);
    let level = r#", "modulation": [{"param": "level", "seq": 0,
        "lanes": [{"pattern": 0, "points": [[0, 0, 0], [16, 1, 0]]}]}]"#;
    let mut e = beat(("", &rows([0])), (level, None), (steady, rate, block));
    let bar = frame(rate, 16.0 * STEP);
    let mut sound = play(&mut e, bar as usize, block, |_, _| {}).0;
    sound.truncate(bar as usize);
    // Both sides at half of full scale make one. What comes before the curve
    // has taken hold is not its lateness.
    worst([0.25, 0.5, 0.75].map(|part| {
        let under = sound.iter().rposition(|x| f64::from(*x) < part);
        under.expect("the curve starts at nought") as f64 + 1.0 - part * bar
    }))
}

// The table.

/// Everything measured, by name.
fn measures() -> Vec<(String, Measure)> {
    let mut all: Vec<(String, Measure)> = Vec::new();
    let mut add = |name: &str, measure| all.push((name.to_owned(), measure));
    for &(id, params) in INSTRUMENTS {
        add(&format!("cents {id}"), tuning(id, params));
    }
    add("cents confu.strings", tuning("confu.strings", STRINGS));
    add("cents confu.sampler", Box::new(transposing));
    add("cents confu.deck", Box::new(varispeed));
    add("frames steps", steps(0.0));
    add("frames swing", steps(0.6));
    add("frames tempo changes", Box::new(tempo_changes));
    add("frames cues", Box::new(cues));
    add("frames midi clock", Box::new(midi_clock));
    let delay = r#""type": "confu.delay", "params": {"time": 1, "tone": 16000}"#;
    let echo = r#""type": "confu.echo",
        "params": {"time": 1, "heads": 0, "wear": 0, "dry": 0, "tone": 1}"#;
    for (id, pedal) in [("confu.delay", delay), ("confu.echo", echo)] {
        add(&format!("frames {id}"), echoes(pedal, 3, 32));
        add(
            &format!("frames {id} as a song starts"),
            echoes(pedal, 3, 0),
        );
    }
    add("frames automation", Box::new(automation));
    all
}

/// The values of each row, one a rate.
type Table = BTreeMap<String, Vec<f64>>;

fn measured() -> Table {
    let all = measures();
    let cells: Vec<_> = (all.iter())
        .flat_map(|(name, measure)| RATES.map(|rate| (name, measure, rate)))
        .collect();
    let values = on_every_core(&cells, |(_, measure, rate)| {
        worst(BLOCKS.map(|block| measure(*rate, block)))
    });
    let mut table = Table::new();
    for ((name, ..), value) in cells.iter().zip(values) {
        // Nought has no sign.
        let kept = (value / DIGIT).round() * DIGIT + 0.0;
        table.entry((*name).clone()).or_default().push(kept);
    }
    table
}

fn written(table: &Table) -> String {
    let mut text = "worst error".to_owned();
    for rate in RATES {
        write!(text, "\t{rate} Hz").unwrap();
    }
    text.push('\n');
    for (name, values) in table {
        text.push_str(name);
        for value in values {
            write!(text, "\t{value:+.3}").unwrap();
        }
        text.push('\n');
    }
    text
}

fn read(text: &str) -> Table {
    let row = |line: &str| {
        let (name, values) = line.split_once('\t').expect("a name and its values");
        let values = values.split('\t').map(|v| v.parse().expect("a number"));
        (name.to_owned(), values.collect())
    };
    text.lines().skip(1).map(row).collect()
}

/// What is wrong with `now` beside `kept`: the values that got worse, and
/// what is to be recorded: closer values, and rows only one of them has.
fn compared(kept: &Table, now: &Table) -> (Vec<String>, Vec<String>) {
    let (mut worse, mut other) = (Vec::new(), Vec::new());
    for name in kept.keys().filter(|name| !now.contains_key(*name)) {
        other.push(format!("{name} is measured no more"));
    }
    for (name, values) in now {
        let Some(old) = kept.get(name).filter(|old| old.len() == values.len()) else {
            other.push(format!("{name} is new"));
            continue;
        };
        for ((rate, old), new) in RATES.iter().zip(old).zip(values) {
            let more = new.abs() - old.abs();
            let line = format!("{name} at {rate} Hz: {old:+.3} before, {new:+.3} now");
            if more > 1.5 * DIGIT {
                worse.push(line);
            } else if (new - old).abs() > 1.5 * DIGIT {
                other.push(line);
            }
        }
    }
    (worse, other)
}

#[test]
fn precision_is_no_worse_than_its_record() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/precision/record.tsv"
    );
    let now = measured();
    println!("{}", written(&now));
    for module in confu_modules::REGISTRY {
        let keyed = module.kind == ModuleKind::Instrument && !KEYLESS.contains(&module.id);
        let row = now.contains_key(&format!("cents {}", module.id));
        assert!(row || !keyed, "{} is not measured", module.id);
    }
    let kept = read(&std::fs::read_to_string(path).unwrap_or_default());
    let (worse, other) = compared(&kept, &now);
    assert!(worse.is_empty(), "further off than the record: {worse:#?}");
    if std::env::var_os("CONFU_BLESS").is_some() {
        std::fs::write(path, written(&now)).unwrap();
        return;
    }
    assert!(
        other.is_empty(),
        "tests/precision/record.tsv is stale: rerun with CONFU_BLESS=1: {other:#?}"
    );
}

#[test]
fn precision_a_tone_and_a_pulse_moved_by_a_known_amount_read_back() {
    for rate in RATES {
        let hz = f64::from(rate);
        for moved in [-17.3, -1.0, -0.05, 0.0, 0.05, 0.4, 12.0] {
            let tone = SINE_HZ * f64::exp2(moved / 1200.0);
            let wave = |n: u32| (0.5 * (TAU * tone * f64::from(n) / hz).sin()) as f32;
            let tone: Vec<f32> = (0..rate * 5 / 4).map(wave).collect();
            let off = cents(peak(&tone, hz, SINE_HZ, 100, 20.0), SINE_HZ);
            assert!((off - moved).abs() < 0.05, "{moved} cents read {off}");
        }
        for moved in [-31.0, -1.0, -0.3, 0.0, 0.5, 7.25] {
            let spread = 8.0 * hz / 48_000.0;
            let place = 1_000.0 + MIDDLE * hz + moved;
            let wave = |n: u32| (-0.5 * ((f64::from(n) - place) / spread).powi(2)).exp() as f32;
            let pulse: Vec<f32> = (0..4_000).map(wave).collect();
            let off = off_beat(&pulse, rate, [1_000.0]);
            assert!((off - moved).abs() < 0.01, "{moved} frames read {off}");
        }
    }
}

#[test]
fn precision_a_worse_value_fails_and_a_better_one_waits_to_be_recorded() {
    let table = |value: f64| Table::from([("a".to_owned(), vec![value; RATES.len()])]);
    let kept = table(-0.5);
    assert_eq!(read(&written(&kept)), kept);
    assert_eq!(compared(&kept, &kept), (vec![], vec![]));
    let (worse, other) = compared(&kept, &table(0.51));
    assert_eq!((worse.len(), other.len()), (RATES.len(), 0));
    let (worse, other) = compared(&kept, &table(-0.49));
    assert_eq!((worse.len(), other.len()), (0, RATES.len()));
    for (kept, now) in [(&kept, &Table::new()), (&Table::new(), &kept)] {
        assert_eq!(compared(kept, now).1.len(), 1, "a row on one side only");
    }
}
