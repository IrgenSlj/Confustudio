//! A known sound sent through the whole set: a deck on each channel of the
//! mixer to the program, the recording, the booth and the headphones, the
//! pedals on SEND / RETURN, and the edits made while it plays.

use confu_assets::{Sample, parse_key};
use confu_engine::{Engine, Patch};
use confu_modules::MODULES;
use confu_song::blend::{Slots, mixed};
use confu_song::{Block, Chain, Command, Cue, Project, SampleRef, TopologyEdit, compile};

use super::signal::{Stereo, each, noise, pedals, step, tones};

const RATES: [u32; 3] = [44_100, 48_000, 96_000];
const HEARD: usize = 12_000;
const CHANNELS: [usize; 4] = [0, 1, 2, 3];

/// A take and its bytes.
type Take = (SampleRef, Vec<u8>);

/// A take of `sound`, its digest `byte` over and over.
fn take(byte: &str, sound: &Stereo, rate: u32) -> Take {
    let mut pcm = b"CFP1".to_vec();
    for word in [rate, 2, sound[0].len() as u32] {
        pcm.extend(word.to_le_bytes());
    }
    pcm.extend(sound.iter().flatten().flat_map(|x| x.to_le_bytes()));
    let take = SampleRef {
        hash: byte.repeat(32),
        name: "Take".to_owned(),
        bytes: pcm.len(),
    };
    (take, pcm)
}

/// A set at rest: its patch, and where its modules are.
#[derive(Clone)]
struct Set {
    patch: confu_song::Patch,
    slots: Slots,
}

impl Set {
    /// `decks` play their takes on their channels, and one is paused if it is
    /// not of `playing`; the groovebox stands on a channel left free.
    fn new(decks: &[(usize, &SampleRef)], playing: usize) -> Self {
        let song = Project::factory();
        let free = CHANNELS
            .into_iter()
            .find(|c| decks.iter().all(|d| d.0 != *c));
        let (mut patch, mut slots) = mixed(compile(&song, Cue::first(&song)), free).unwrap();
        for (id, &(channel, take)) in decks.iter().enumerate() {
            let slot = slots.join(&mut patch, channel, id as u8, take).unwrap();
            let play = ("play".to_owned(), f64::from(u8::from(id < playing)));
            patch.modules[slot as usize].params.extend([play]);
        }
        patch.cue = Some((slots.mixer, "cue_l", "cue_r"));
        Self { patch, slots }
    }

    /// With `module` on SEND / RETURN of `channel`, its light on.
    fn pedal(mut self, channel: usize, module: &'static str, bypass: bool) -> Self {
        let mut rack = Project::factory();
        let block = Block::new(rack.fresh_ids().next().unwrap(), module);
        let (chain, index) = (Chain::Master, 0);
        for edit in [
            TopologyEdit::InsertBlock {
                chain,
                index,
                block,
            },
            TopologyEdit::SetBypass {
                block: block.id,
                bypass,
            },
        ] {
            Command::Topology(edit).apply(&mut rack).unwrap();
        }
        let compiled = compile(&rack, Cue::first(&rack));
        self.slots
            .insert(&mut self.patch, channel, &compiled, &[block]);
        let back = self.slots.insert.unwrap().back;
        for slot in (self.slots.strips.into_iter().flatten()).chain([back]) {
            let on = ("sr_on".to_owned(), 1.0);
            self.patch.modules[slot as usize].params.extend([on]);
        }
        self
    }

    fn mixer(mut self, params: &[(&str, f64)]) -> Self {
        let mixer = &mut self.patch.modules[self.slots.mixer as usize].params;
        mixer.extend(params.iter().map(|&(id, value)| (id.to_owned(), value)));
        self
    }

    fn start(&self, takes: &[Take], rate: u32) -> Engine {
        let patch = Patch::from_json(&self.patch.to_json(), &MODULES).unwrap();
        let mut engine = Engine::with_patch(&MODULES, rate as f32, 128, &patch);
        for (take, pcm) in takes {
            if self.patch.assets.contains_key(&take.hash) {
                let sample = Sample::from_canonical(pcm).unwrap();
                assert!(engine.install_sample(parse_key(&take.hash).unwrap(), sample));
            }
        }
        engine
    }

    /// What `engine`, which plays this set, goes on with.
    fn becomes(&self, engine: &mut Engine, next: &Self) {
        let mut carry = self.patch.carry(&next.patch);
        self.slots
            .carry(&self.patch, next.slots, &next.patch, &mut carry);
        let live = next.patch.to_live_value(&carry).to_string();
        engine.load(&Patch::from_json(&live, &MODULES).unwrap());
    }
}

/// Program, cue and recording.
fn run(engine: &mut Engine, frames: usize) -> [Stereo; 3] {
    let mut heard: [Stereo; 3] = Default::default();
    for _ in 0..frames / 128 {
        let mut buses = [[[0.0; 128]; 2]; 3];
        let [[l, r], [cl, cr], [rl, rr]] = &mut buses;
        engine.process_buses([l, r], [cl, cr], [rl, rr]);
        for (heard, bus) in heard.iter_mut().flatten().zip(buses.iter().flatten()) {
            heard.extend(bus);
        }
    }
    heard
}

/// Whether `heard` is `sound` times `gain`, bit for bit, at one delay of at
/// most `latest` frames on both sides.
fn is(heard: &Stereo, sound: &Stereo, gain: f32, latest: usize) -> bool {
    (0..=latest).any(|late| {
        heard.iter().zip(sound).all(|(heard, sound)| {
            let early = heard[..late].iter().all(|x| *x == 0.0);
            let same = |(h, s): (&f32, &f32)| *h == s * gain;
            early && heard[late..].iter().zip(sound).all(same)
        })
    })
}

#[test]
fn signal_set_every_channel_reaches_each_output_and_no_other() {
    let wrong = each(&RATES, |rate| {
        let mut wrong = Vec::new();
        let takes = [take("d1", &noise(), rate)];
        for channel in CHANNELS {
            let set = Set::new(&[(channel, &takes[0].0)], 1);
            let mut alone = set.clone();
            alone.patch.output = (set.slots.deck(0).unwrap(), "l", "r");
            let sound = run(&mut alone.start(&takes, rate), HEARD)[0].clone();
            let ch = |of: &str| format!("ch{}_{of}", channel + 1);
            let (fader, cue, assign) = (ch("fader"), ch("cue"), ch("mute"));
            // The settings, and what the program and the cue are to have.
            for (what, params, gains) in [
                ("at rest", vec![], [1.0, 0.0]),
                ("cued", vec![(&*cue, 1.0)], [1.0, 1.0]),
                ("closed", vec![(&*cue, 1.0), (&*fader, 0.0)], [0.0, 1.0]),
                ("muted", vec![(&*cue, 1.0), (&*assign, 1.0)], [0.0, 1.0]),
            ] {
                let mut engine = set.clone().mixer(&params).start(&takes, rate);
                let latest = engine.latency();
                let [program, cue, recording] = run(&mut engine, HEARD);
                for (bus, heard, gain) in [
                    ("program", &program, gains[0]),
                    ("cue", &cue, gains[1]),
                    ("recording", &recording, gains[0]),
                ] {
                    if !is(heard, &sound, gain, latest) {
                        wrong.push(format!("{rate} Hz, channel {channel} {what}: {bus}"));
                    }
                }
            }
            // The booth and the headphones, in place of the cue.
            for (ports, params) in [
                (["booth_l", "booth_r"], vec![]),
                (
                    ["phones_l", "phones_r"],
                    vec![(&*cue, 1.0), ("phones_level", 1.0), ("phones_mixing", 0.0)],
                ),
            ] {
                let mut set = set.clone().mixer(&params);
                set.patch.cue = Some((set.slots.mixer, ports[0], ports[1]));
                let mut engine = set.start(&takes, rate);
                let latest = engine.latency();
                if !is(&run(&mut engine, HEARD)[1], &sound, 1.0, latest) {
                    wrong.push(format!("{rate} Hz, channel {channel}: {}", ports[0]));
                }
            }
            // A pedal that is off, on SEND / RETURN.
            let mut engine = (set.pedal(channel, "confu.eq", true)).start(&takes, rate);
            let latest = engine.latency();
            if !is(&run(&mut engine, HEARD)[0], &sound, 1.0, latest) {
                wrong.push(format!("{rate} Hz, channel {channel}: SEND / RETURN"));
            }
        }
        wrong
    });
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A take loaded on a free channel, not yet playing, is not heard: what plays
/// stays the same to the bit on every output.
#[test]
fn signal_set_a_paused_deck_joins_unheard() {
    let takes = [("d1", noise()), ("d2", tones())].map(|(byte, sound)| take(byte, &sound, 48_000));
    let cue = [("ch2_cue", 1.0)];
    let one = Set::new(&[(1, &takes[0].0)], 1).mixer(&cue);
    let two = Set::new(&[(1, &takes[0].0), (3, &takes[1].0)], 1).mixer(&cue);
    let mut engines = [one.start(&takes, 48_000), one.start(&takes, 48_000)];
    for engine in &mut engines {
        run(engine, 9_600);
    }
    one.becomes(&mut engines[1], &two);
    let [alone, joined] = engines.each_mut().map(|engine| run(engine, 9_600));
    assert!(alone == joined);
}

/// A deck that takes the lead brings the others its tempo and no sound: those
/// that do not follow play on, the same to the bit.
#[test]
fn signal_set_a_deck_takes_the_lead_unheard() {
    let takes = [("d1", noise()), ("d2", tones())].map(|(byte, sound)| take(byte, &sound, 48_000));
    let apart = Set::new(&[(1, &takes[0].0), (2, &takes[1].0)], 2);
    let mut led = apart.clone();
    led.slots.lead(&mut led.patch, 0);
    let leader = apart.slots.deck(0).unwrap() as usize;
    let mut engines = [apart.start(&takes, 48_000), apart.start(&takes, 48_000)];
    for engine in &mut engines {
        assert!(engine.set_param_by_id(leader, "master", 1.0));
        run(engine, 9_600);
    }
    apart.becomes(&mut engines[1], &led);
    let [before, after] = engines.each_mut().map(|engine| run(engine, 9_600));
    assert!(before == after);
}

/// Any pedal comes to SEND / RETURN of a playing channel, and goes, without a
/// click in the program or the headphones.
#[test]
fn signal_set_a_live_edit_never_clicks() {
    let takes = [take("d1", &tones(), 48_000)];
    let plain = Set::new(&[(1, &takes[0].0)], 1).mixer(&[("ch2_cue", 1.0)]);
    let wrong = each(&pedals(), |module| {
        let on = plain.clone().pedal(1, module, false);
        let mut wrong = Vec::new();
        for (from, to, way) in [(&plain, &on, "comes"), (&on, &plain, "goes")] {
            for at in [9_088, 9_216, 10_240] {
                let mut engine = from.start(&takes, 48_000);
                let mut heard = run(&mut engine, at);
                from.becomes(&mut engine, to);
                let after = run(&mut engine, 9_088);
                for (side, more) in heard.iter_mut().flatten().zip(after.iter().flatten()) {
                    side.extend(more);
                }
                for (bus, heard) in ["program", "cue"].iter().zip(&heard) {
                    let own = step(heard, at - 4_000, 3_999).max(step(heard, at + 4_000, 5_000));
                    let jump = step(heard, at - 1, 4_000) - own;
                    if jump > 0.025 {
                        wrong.push(format!("{module} {way} at {at}: {bus} {jump}"));
                    }
                }
            }
        }
        wrong
    });
    assert!(wrong.is_empty(), "{wrong:#?}");
}
