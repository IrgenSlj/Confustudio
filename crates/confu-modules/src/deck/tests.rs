use super::*;

mod beats;
mod jog;
mod pages;
mod shared;

use confu_sdk::track::Point;
use confu_sdk::{EventQueue, Transport};

const RATE_HZ: u32 = 48_000;
const HZ: f32 = RATE_HZ as f32;
const LONG: u32 = 192_000;
const BLOCK: usize = 128;
/// Half a second.
const BLOCKS_HALF: usize = 24_000 / BLOCK;

/// A deck on a slow swell of two sines, which no step of a sample exceeds
/// [`STEP`] in, playing past its fade in.
struct Player {
    deck: Deck,
    params: [f32; 10],
    /// The song beside it, and the frames of a block.
    song: Transport,
    size: usize,
    last: Option<f32>,
    /// How many times the steepest step a hand or SEARCH may make.
    steep: f32,
    /// What the deck that leads says, block by block, and what it says.
    led: Vec<[[f32; BLOCK]; 2]>,
    says: Vec<[[f32; BLOCK]; 2]>,
}

/// The source's steepest step, the two heads of a fade a unit apart at most.
const STEP: f32 = 0.013 + 1.0 / 240.0;

/// The digest the takes here go by.
const KEY: Key = [0xb0; 32];

impl Player {
    fn new() -> Self {
        Self::with(LONG, |deck, pcm| {
            deck.bind_sample(&KEY, Arc::new(Sample::from_canonical(pcm).unwrap()));
        })
    }

    /// On what `bind` makes of the canonical bytes of the source, `long`
    /// frames of it.
    fn with(long: u32, bind: impl FnOnce(&mut Deck, &[u8])) -> Self {
        let mut pcm = b"CFP1".to_vec();
        for word in [RATE_HZ, 1, long] {
            pcm.extend_from_slice(&word.to_le_bytes());
        }
        for i in 0..long {
            let t = i as f32 / RATE_HZ as f32 * std::f32::consts::TAU;
            let x = 0.25 * (t * 101.0).sin() + 0.25 * (t * 3.3).sin();
            pcm.extend_from_slice(&x.to_le_bytes());
        }
        let mut deck = Deck::default();
        deck.prepare(&PrepareContext {
            sample_rate: RATE_HZ as f32,
            max_block: BLOCK,
        });
        let params = [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0];
        deck.reset(&params);
        bind(&mut deck, &pcm);
        let mut player = Self {
            deck,
            params,
            song: Transport::default(),
            size: BLOCK,
            last: None,
            steep: 1.0,
            led: Vec::new(),
            says: Vec::new(),
        };
        player.run(4);
        player
    }

    /// Renders `blocks`, no step in them or before them a click.
    fn run(&mut self, blocks: usize) -> Vec<f32> {
        let mut all = Vec::new();
        for _ in 0..blocks {
            let mut out = [[0.0; BLOCK]; 4];
            let [l, r, tempo, beat] = &mut out;
            let led = (!self.led.is_empty()).then(|| self.led.remove(0));
            self.deck.process(&mut ProcessContext {
                frames: self.size,
                params: &self.params,
                events: &[],
                events_out: &mut EventQueue::for_block(BLOCK),
                transport: &self.song,
                connected_inputs: if led.is_some() { 3 } else { 0 },
                inputs: &led.unwrap_or([[0.0; BLOCK]; 2]).each_ref().map(|b| &b[..]),
                outputs: &mut [l, r, tempo, beat],
            });
            self.says.push([out[2], out[3]]);
            self.song.frame += self.size as u64;
            all.extend(&out[0][..self.size]);
        }
        for &x in &all {
            let step = (x - self.last.unwrap_or(x)).abs();
            assert!(step < STEP * self.steep, "a click of {step}");
            self.last = Some(x);
        }
        all
    }

    fn press(&mut self, offset: usize, data: &[f32]) {
        assert!(self.deck.write_data(offset, data), "{offset} {data:?}");
    }

    fn track(&self) -> Track {
        self.deck.track().unwrap()
    }

    fn frame(&self) -> f32 {
        self.track().head as f32
    }

    /// Its frame, then the loop's start and length while it loops.
    fn looped(&self) -> (u32, Option<(u32, u32)>) {
        let track = self.track();
        let round = track.round.filter(|_| track.looping);
        (track.head, round.map(|r| (r.at, r.length)))
    }
}

#[test]
fn pl1_core_a_cue_takes_the_place_the_deck_is_at() {
    let mut p = Player::new();
    p.press(MARK, &[0.0]);
    p.run(10);
    p.press(MARK, &[3.0]);
    p.run(20);
    p.press(GO, &[3.0, 0.0]);
    p.run(2);
    assert_eq!(p.frame(), (4 + 10 + 2) as f32 * 128.0);
    let set = |at| Some(Point { at, length: 0 });
    assert_eq!(p.track().cues[..4], [set(512), None, None, set(1792)]);
    assert!(!p.deck.write_data(GO, &[5.0, 0.0]), "an empty cue");
    p.press(RESTORE, &[5.0, 90_000.0, 0.0]);
    p.press(GO, &[5.0, 0.0]);
    p.run(1);
    assert_eq!(p.frame(), 90_128.0);
    p.press(RESTORE, &[5.0, -1.0, 0.0]);
    assert!(!p.deck.write_data(GO, &[5.0, 0.0]));
}

#[test]
fn pl1_core_a_loop_turns_on_its_length_exactly() {
    let mut p = Player::new();
    let from = p.frame();
    p.press(LOOP, &[6_000.0 / HZ]);
    // Three rounds of 6,000 frames, whatever the blocks.
    p.run(141);
    assert_eq!(p.frame(), from + (141.0 * 128.0) % 6_000.0);
    // Twice as long keeps its start; leaving it plays on.
    p.press(LOOP, &[1.0, 2.0]);
    assert_eq!(p.looped().1, Some((from as u32, 12_000)));
    p.run(100);
    p.press(LOOP_EXIT, &[0.0]);
    let at = p.frame();
    p.run(200);
    assert_eq!(p.frame(), at + 200.0 * 128.0);
    p.press(LOOP_EXIT, &[0.0]);
    p.run(4);
    assert_eq!(p.frame(), from + 4.0 * 128.0);
    // Half as long, a head past its new end keeps its place in the beat.
    p.run(60);
    let at = p.looped().0;
    p.press(LOOP, &[1.0, 0.5]);
    p.run(1);
    assert_eq!(p.looped(), (at - 6_000 + 128, Some((from as u32, 6_000))));
    p.press(LOOP, &[1.0, 0.25]);
    assert!(!p.deck.write_data(LOOP, &[1.0, 0.5]), "too short to fade");
    assert_eq!(p.looped().1, Some((from as u32, 1_500)));
    p.press(LOOP_EXIT, &[0.0]);
    assert!(!p.deck.write_data(LOOP, &[100.0 / HZ]), "too short to fade");
}

#[test]
fn pl1_core_an_end_of_a_loop_moves_and_never_passes_the_other() {
    let mut p = Player::new();
    assert!(!p.deck.write_data(TRIM, &[0.1, 1.0]), "no loop plays");
    p.press(LOOP, &[6_000.0 / HZ]);
    p.press(TRIM, &[240.0 / HZ, 1.0]);
    p.press(TRIM, &[-120.0 / HZ, 0.0]);
    assert_eq!(p.looped().1, Some((512 - 120, 6_360)));
    p.run(200);
    let (at, _) = p.looped();
    assert!((392..392 + 6_360).contains(&at), "{at}");
    p.press(TRIM, &[-1.0, 0.0]);
    assert_eq!(p.looped().1, Some((0, 6_752)));
    p.press(TRIM, &[-1.0, 1.0]);
    assert_eq!(p.looped().1, Some((0, 1_024)));
    p.press(TRIM, &[1.0, 0.0]);
    assert_eq!(p.looped().1, Some((0, 1_024)));
}

#[test]
fn pl1_core_out_with_no_start_plays_the_last_loop() {
    let mut p = Player::new();
    p.press(LOOP_IN, &[0.0]);
    p.run(50);
    p.press(LOOP_OUT, &[0.0]);
    // In a loop IN marks nothing and OUT closes nothing.
    assert!(!p.deck.write_data(LOOP_IN, &[0.0]));
    assert!(!p.deck.write_data(LOOP_OUT, &[0.0]));
    p.press(LOOP_EXIT, &[0.0]);
    p.run(100);
    // The start was that loop's: OUT does not loop from it to here.
    p.press(LOOP_OUT, &[0.0]);
    p.run(2);
    assert_eq!(p.looped(), (512 + 2 * 128, Some((512, 6_400))));
    // A new start is a new loop's.
    p.press(LOOP_EXIT, &[0.0]);
    p.run(100);
    let from = p.track().head;
    p.press(LOOP_IN, &[0.0]);
    p.run(10);
    p.press(LOOP_OUT, &[0.0]);
    assert_eq!(p.looped().1, Some((from, 1_280)));
}

#[test]
fn pl1_core_in_and_out_loop_what_was_heard_between_them() {
    let mut p = Player::new();
    assert!(!p.deck.write_data(LOOP_OUT, &[0.0]), "no start yet");
    p.press(LOOP_IN, &[0.0]);
    p.run(50);
    p.press(LOOP_OUT, &[0.0]);
    p.run(60);
    assert_eq!(p.looped(), (512 + 1280, Some((512, 6400))));
    // The cue set in a loop starts that loop again.
    p.press(MARK, &[8.0]);
    p.press(LOOP_EXIT, &[0.0]);
    p.run(100);
    p.press(GO, &[8.0, 0.0]);
    p.run(51);
    assert_eq!(p.looped(), (512 + 128, Some((512, 6400))));
}

#[test]
fn pl1_core_a_beat_jump_keeps_its_loop_and_stops_at_the_ends() {
    let mut p = Player::new();
    p.press(JUMP, &[24_000.0 / HZ]);
    p.run(1);
    assert_eq!(p.frame(), 24_640.0);
    p.press(LOOP, &[6_000.0 / HZ]);
    p.run(10);
    p.press(JUMP, &[-12_000.0 / HZ]);
    p.run(2);
    assert_eq!(p.looped(), (12_640 + 1_536, Some((12_640, 6_000))));
    p.press(LOOP_EXIT, &[0.0]);
    p.press(JUMP, &[-100_000.0 / HZ]);
    p.run(1);
    assert_eq!(p.frame(), 128.0);
}

/// Loops, jumps and a held cue under slip, at three speeds: let go, the deck
/// plays what it would have played, to the bit.
#[test]
fn pl1_core_slip_returns_where_the_track_would_be() {
    for speed in [1.0, 0.94, 1.37] {
        let mut slipped = Player::new();
        let mut plain = Player::new();
        for p in [&mut slipped, &mut plain] {
            p.params[RATE] = speed;
        }
        slipped.params[SLIP] = 1.0;
        slipped.press(RESTORE, &[2.0, 60_000.0, 0.0]);
        let both = |a: &mut Player, b: &mut Player, n| (a.run(n), b.run(n));
        both(&mut slipped, &mut plain, 7);

        slipped.press(LOOP, &[3_000.0 / HZ]);
        both(&mut slipped, &mut plain, 80);
        slipped.press(JUMP, &[1_500.0 / HZ]);
        let (a, b) = both(&mut slipped, &mut plain, 30);
        assert_ne!(a, b, "away from its track");
        slipped.press(LOOP_EXIT, &[0.0]);
        both(&mut slipped, &mut plain, 4);
        let (a, b) = both(&mut slipped, &mut plain, 20);
        assert_eq!(a, b, "back after a loop at {speed}");

        // Let go in the middle of the cue's own fade.
        slipped.press(GO, &[2.0, 1.0]);
        both(&mut slipped, &mut plain, 1);
        slipped.press(RELEASE, &[0.0]);
        both(&mut slipped, &mut plain, 5);
        let (a, b) = both(&mut slipped, &mut plain, 20);
        assert_eq!(a, b, "back after a cue at {speed}");
    }
}

#[test]
fn pl1_core_a_loop_wakes_a_deck_that_ended() {
    let mut p = Player::new();
    p.press(SEEK, &[(LONG - 4_000) as f32]);
    p.run(1);
    p.press(LOOP_IN, &[0.0]);
    p.run(40);
    assert!(p.deck.at_rest(), "ended");
    p.press(LOOP_OUT, &[0.0]);
    assert!(!p.deck.at_rest());
    p.run(1);
    assert!(p.frame() < LONG as f32);
}

#[test]
fn pl1_core_a_jump_on_purpose_makes_a_new_track_place_under_slip() {
    let mut p = Player::new();
    p.params[SLIP] = 1.0;
    p.press(RESTORE, &[1.0, 100_000.0, 0.0]);
    p.run(1);
    p.press(LOOP, &[3_000.0 / HZ]);
    p.run(10);
    p.press(GO, &[1.0, 0.0]);
    p.run(10);
    // The next loop returns to the track from the cue, not the old one.
    p.press(LOOP, &[3_000.0 / HZ]);
    p.run(40);
    p.press(LOOP_EXIT, &[0.0]);
    p.run(1);
    assert_eq!(p.frame(), 100_000.0 + 51.0 * 128.0);
}

#[test]
fn pl1_core_a_pause_runs_down_like_the_tape_unless_it_jumps() {
    let mut p = Player::new();
    p.params[BRAKE] = 500.0;
    let from = p.frame();
    p.params[PLAY] = 0.0;
    p.run(BLOCKS_HALF + 2);
    // Speed falls in a straight line, so it covers half the way.
    let run = p.frame() - from;
    assert!((run - 12_000.0).abs() < 32.0, "{run}");
    assert!(p.deck.at_rest());
    // PLAY on the way down brings it back up to speed, with no click.
    p.params[PLAY] = 1.0;
    p.run(4);
    p.params[PLAY] = 0.0;
    p.run(BLOCKS_HALF / 2);
    p.params[PLAY] = 1.0;
    p.run(4);
    let from = p.frame();
    p.run(1);
    assert_eq!(p.frame(), from + BLOCK as f32);
    // CUE is at once, also on the way down.
    p.press(MARK, &[0.0]);
    for late in [0, 8] {
        p.params[PLAY] = 0.0;
        p.run(late);
        p.press(GO, &[0.0, 0.0]);
        p.run(4);
        assert!(p.deck.at_rest(), "{late}");
        p.params[PLAY] = 1.0;
        p.run(4);
    }
}
