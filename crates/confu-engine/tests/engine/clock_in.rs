//! MIDI clock in: the song follows gear on a host port.

use confu_engine::{Engine, Patch};
use confu_sdk::PPQ;

const RATE: f64 = 48_000.0;
const PORT: u8 = 3;
/// Frames a pulse is on its way before the engine is told of it.
const WAY: f64 = 1_500.0;

/// A sound through a pedal that takes time, so the program is late.
const LATE: &str = r#"{
    "modules": [
        {"slot": 0, "type": "confu.osc"},
        {"slot": 1, "type": "confu.overdrive"}
    ],
    "cables": [{"from": [0, "out"], "to": [1, "l"]}],
    "output": [1, "l", "r"],
    "tempo": 100
}"#;

/// Gear whose tempo is its own affair, its messages up to `jitter` frames
/// early or late.
struct Gear {
    engine: Engine,
    /// When its next pulse is, in frames, and its place in its song.
    at: f64,
    pulse: u64,
    jitter: f64,
    seed: u32,
}

impl Gear {
    fn new(jitter: f64) -> Self {
        let patch = Patch::from_json(LATE, &confu_modules::MODULES).unwrap();
        let mut engine = Engine::with_patch(&confu_modules::MODULES, RATE as f32, 512, &patch);
        assert!(engine.latency() > 0);
        engine.follow_clock(Some(PORT));
        Self {
            engine,
            at: 5_000.0,
            pulse: 0,
            jitter,
            seed: 7,
        }
    }

    fn says(&mut self, bytes: &[u8]) {
        let frame = self.at as u64;
        self.engine.receive_midi(PORT, frame, bytes);
    }

    /// Pulses for `beats` beats at the tempo `bpm` gives each, and what
    /// `each` makes of the engine after it.
    fn beats(&mut self, beats: usize, bpm: impl Fn(f64) -> f64, mut each: impl FnMut(&Self, f64)) {
        for n in 0..beats * 24 {
            let bpm = bpm(n as f64 / 24.0);
            while (self.engine.frame() as f64) < self.at + WAY {
                self.engine.process(&mut [0.0; 128], &mut [0.0; 128]);
            }
            self.seed = self
                .seed
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            let off = f64::from(self.seed) / f64::from(u32::MAX) * 2.0 - 1.0;
            let heard = (self.at + off * self.jitter) as u64;
            self.engine.receive_midi(PORT, heard, &[0xF8]);
            each(self, bpm);
            self.at += 60.0 * RATE / (24.0 * bpm);
            self.pulse += 1;
        }
    }

    /// How far the song is ahead of the gear, as heard, in milliseconds.
    fn ahead(&self, bpm: f64) -> f64 {
        let heard = (self.engine.frame() + self.engine.latency() as u64) as f64;
        let ticks = bpm / 60.0 * PPQ / RATE;
        let gear = self.pulse as f64 * PPQ / 24.0 + (heard - self.at) * ticks;
        (self.engine.position() - gear) / ticks / RATE * 1_000.0
    }
}

/// The song's tempo stays within a tenth of a beat a minute of a clock that
/// drifts and trembles, and its beat within two milliseconds.
#[test]
fn midi_clock_in_follows_a_drifting_clock() {
    // A millisecond either way, as a busy cable has it.
    let mut gear = Gear::new(48.0);
    // A beat a minute up and down in every two hundred beats.
    let drift = |beat: f64| 120.0 + (beat / 200.0 * core::f64::consts::TAU).sin();
    gear.says(&[0xFA]);
    let (mut tempo, mut time) = (0.0_f64, 0.0_f64);
    gear.beats(300, drift, |g, bpm| {
        if g.pulse > 16 * 24 {
            tempo = tempo.max((g.engine.tempo() - bpm).abs());
            time = time.max(g.ahead(bpm).abs());
        }
    });
    assert!(gear.engine.playing() && gear.engine.led().on);
    assert!(tempo < 0.1, "{tempo} BPM off");
    assert!(time < 2.0, "{time} ms off");
}

/// A tempo turned on the gear is the song's within four beats, and the song
/// never goes back.
#[test]
fn midi_clock_in_takes_a_new_tempo_without_a_jump() {
    let mut gear = Gear::new(48.0);
    gear.says(&[0xFA]);
    gear.beats(16, |_| 120.0, |_, _| ());
    let mut before = gear.engine.position();
    gear.beats(
        16,
        |_| 97.0,
        |g, bpm| {
            let now = g.engine.position();
            assert!(
                now > before && now - before < PPQ / 8.0,
                "{before} to {now}"
            );
            before = now;
            if g.pulse > 24 * 24 {
                assert!((g.engine.tempo() - bpm).abs() < 0.3, "{}", g.engine.tempo());
                assert!(g.ahead(bpm).abs() < 5.0, "{} ms", g.ahead(bpm));
            }
        },
    );
}

/// Start plays from the top though the message was late, Stop stops, a song
/// position moves the playhead, and Continue goes on from there.
#[test]
fn midi_clock_in_starts_stops_and_finds_its_place() {
    let mut gear = Gear::new(0.0);
    // Gear at rest: its tempo is known and nothing plays.
    gear.beats(4, |_| 140.0, |_, _| ());
    assert!(!gear.engine.playing());
    assert!((gear.engine.tempo() - 140.0).abs() < 0.1);
    assert_eq!(gear.engine.led().turns, 0);

    gear.says(&[0xFA]);
    assert!(!gear.engine.playing(), "it starts on the pulse");
    gear.pulse = 0;
    let mut first = None;
    gear.beats(
        8,
        |_| 140.0,
        |g, _| {
            first.get_or_insert(g.engine.position());
        },
    );
    assert_eq!(first, Some(0.0), "no note of the first step is skipped");
    assert!(gear.ahead(140.0).abs() < 1.0, "{}", gear.ahead(140.0));
    assert_eq!(gear.engine.led().turns, 1);

    gear.says(&[0xFC]);
    assert!(!gear.engine.playing());
    assert_eq!(gear.engine.led().turns, 2);

    // Sixteenth 131: 3 and one times 128.
    gear.says(&[0xF2, 3, 1]);
    assert_eq!(gear.engine.position(), 131.0 * 240.0);
    gear.says(&[0xFB]);
    gear.pulse = 131 * 6;
    gear.beats(8, |_| 140.0, |_, _| ());
    assert!(gear.engine.playing());
    assert!(gear.ahead(140.0).abs() < 1.0, "{}", gear.ahead(140.0));
}

/// Another port's clock is nobody's; the player's own Stop holds; and the
/// song has its own tempo again, as last set, once it follows no more.
#[test]
fn midi_clock_in_leaves_the_song_its_own_tempo() {
    let mut gear = Gear::new(0.0);
    assert_eq!(gear.engine.tempo(), 100.0);
    gear.engine.receive_midi(PORT + 1, 0, &[0xFA]);
    gear.engine.receive_midi(PORT + 1, 0, &[0xF8]);
    assert!(!gear.engine.playing());

    gear.says(&[0xFA]);
    gear.beats(4, |_| 130.0, |_, _| ());
    gear.engine.stop();
    gear.beats(4, |_| 130.0, |_, _| ());
    assert!(!gear.engine.playing());

    gear.engine.set_tempo(90.0);
    assert!((gear.engine.tempo() - 130.0).abs() < 0.1, "the gear leads");
    gear.engine.follow_clock(None);
    assert_eq!(gear.engine.tempo(), 90.0);
    assert!(!gear.engine.led().on);
}
