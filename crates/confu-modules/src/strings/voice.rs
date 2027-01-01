//! One note: up to six players on a string each, one bow stroke or pluck.

use core::f32::consts::{FRAC_PI_4, TAU};

use confu_dsp::{math, noise::Rng};

use super::bowed::{Bowed, FARTHEST, oversampling};

/// Players at most on one note.
pub(super) const PLAYERS: usize = 6;
/// Samples between two looks at the hand: vibrato, bow and tuning.
pub(super) const CONTROL: usize = 32;
/// The bow's speed at the softest and the loudest velocity, metres a second;
/// a softer note is quieter than its bow is slow ([`SOFTEST`], of the
/// loudest), for the slowest bows hardly speak.
pub(super) const TOP: [f32; 2] = [0.12, 0.4];
const SOFTEST: f32 = 0.1;
/// How much of its speed a stroke starts with: less and high notes take
/// long to speak, more and low ones do. The rest of it takes [`RISES_MS`]:
/// Attack shapes how loud that is, not the bow, or the note would whistle.
pub(super) const STARTS: f32 = 0.25;
pub(super) const RISES_MS: f32 = 100.0;
/// The bow's nearest place to the bridge; [`FARTHEST`] is the other end.
pub(super) const NEAREST: f32 = 0.08;
/// The force at no and at full Pressure, over the least that could hold the
/// string: lighter and it whistles, heavier and it grates.
pub(super) const PRESSURE: [f32; 2] = [1.2, 1.45];

/// Where each player sits, from left to right; how far off the note they
/// play at full Drift, and how late, both of the most.
const SEATS: [f32; PLAYERS] = [0.0, -0.6, 0.6, -1.0, 1.0, -0.25];
const CENTS: f32 = 14.0;
const OFF: [f32; PLAYERS] = [0.0, -0.7, 0.6, 1.0, -0.45, 0.3];
const LATE_MS: f32 = 38.0;
const LATE: [f32; PLAYERS] = [0.0, 0.45, 0.7, 1.0, 0.25, 0.6];
/// Each hand's own vibrato, against the Speed.
const HANDS: [f32; PLAYERS] = [1.0, 0.93, 1.06, 0.97, 1.1, 0.9];
/// The deepest vibrato in cents, and when it sets in and stands.
const VIBRATO_CENTS: f32 = 45.0;
const VIBRATO_MS: [f32; 2] = [140.0, 420.0];
/// How far a finger wanders on its own, and at full Drift, in cents.
const WANDER: [f32; 2] = [1.5, 5.0];
/// The bow hair's grain, of the bow's speed.
const GRAIN: f32 = 0.04;
/// How long a pluck's finger pushes at most, how hard against a bow, and
/// the longest a plucked string rings, to -60 dB: a high one, less.
const PLUCK_MS: f32 = 0.7;
const PLUCK: f32 = 330.0;
const PLUCK_RINGS_MS: f32 = 3_500.0;
/// How fast a player joins or leaves, and a note opens.
const FADE_MS: f32 = 3.0;
/// Quieter than this a note has ended.
const SILENT: f32 = 1e-5;

/// From which harmonic on the bridge takes more: a heavier or a faster bow
/// keeps a sharper corner on the string, so it is brighter.
pub(super) fn corner(pressure: f32, velocity: f32) -> f32 {
    3.0 + 5.0 * pressure + 7.0 * velocity
}

/// Up to where in Hz a string at `hz` sounds full: a light, slow bow over
/// the fingerboard rounds its tone; a heavy, fast one by the bridge bites.
fn bite(hz: f32, pressure: f32, place: f32, velocity: f32) -> f32 {
    (5.0 * hz + 400.0) * math::exp2(2.2 * pressure + 2.1 * place + 1.2 * velocity - 1.05)
}

/// The bow's speed and the note's loudness at `velocity`, bowed `gain`
/// times as hard.
fn stroke(velocity: f32, gain: f32) -> [f32; 2] {
    let hard = (velocity * gain).min(1.0);
    let loud = SOFTEST + (1.0 - SOFTEST) * velocity;
    [TOP[0] + (TOP[1] - TOP[0]) * hard, TOP[1] * loud * gain]
}

/// What the instrument's controls ask of every note.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Hand {
    pub plucks: bool,
    /// `0..=1` each.
    pub pressure: f32,
    pub place: f32,
    pub drift: f32,
    pub width: f32,
    pub vibrato: f32,
    pub vibrato_hz: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
}

#[derive(Debug)]
struct Player {
    string: Bowed,
    rng: Rng,
    /// Control ticks until this player starts, and whether they did.
    waits: u32,
    plays: bool,
    speed: f32,
    /// How far the note has opened, `0..=1`.
    opens: f32,
    grain: f32,
    wander: f32,
    sway: f32,
    /// How far into its push a pluck is, `0..=1`.
    pluck: f32,
    tone: f32,
    gain: f32,
    goal: f32,
    pan: [f32; 2],
}

#[derive(Debug)]
pub(super) struct Voice {
    players: [Player; PLAYERS],
    playing: usize,
    rate: f32,
    over: usize,
    clock: usize,
    ticks: u32,
    pitch: f32,
    sounding: f32,
    glide: f32,
    velocity: f32,
    held: bool,
    plucks: bool,
    /// Expression as asked, and as the note follows it.
    pub bend: [f32; 2],
    pub gain: [f32; 2],
    pub press: [f32; 2],
    top: f32,
    aloud: f32,
    loud: f32,
    rises: f32,
    opens: f32,
    force: f32,
    rings: f32,
    /// Of each new sample, what the tone lets through: see [`bite`].
    bites: f32,
    push: [f32; 2],
    /// The note opens and shuts without a click; `next` waits for it to.
    open: f32,
    next: Option<Note>,
    level: f32,
    seed: u32,
}

/// A note to start: its pitch, the one it slides from, and how it plays.
#[derive(Clone, Copy, Debug)]
pub(super) struct Note {
    pub pitch: f32,
    pub from: f32,
    pub glide_ms: f32,
    pub velocity: f32,
    pub players: usize,
}

impl Voice {
    pub fn new(seed: u32) -> Self {
        let player = |k: usize| Player {
            string: Bowed::default(),
            rng: Rng::new(seed * PLAYERS as u32 + k as u32 + 1),
            waits: 0,
            plays: false,
            speed: 0.0,
            opens: 0.0,
            grain: 0.0,
            wander: 0.0,
            sway: 0.0,
            pluck: 1.0,
            tone: 0.0,
            gain: 0.0,
            goal: 0.0,
            pan: [1.0; 2],
        };
        Self {
            players: core::array::from_fn(player),
            playing: 0,
            rate: 48_000.0,
            over: 2,
            clock: 0,
            ticks: 0,
            pitch: 0.0,
            sounding: 0.0,
            glide: 0.0,
            velocity: 0.0,
            held: false,
            plucks: false,
            bend: [0.0; 2],
            gain: [1.0; 2],
            press: [0.0; 2],
            top: 0.0,
            aloud: 0.0,
            loud: 0.0,
            rises: 0.0,
            opens: 0.0,
            force: 0.0,
            rings: 1.0,
            bites: 1.0,
            push: [0.0; 2],
            open: 0.0,
            next: None,
            level: 0.0,
            seed,
        }
    }

    pub fn prepare(&mut self, rate: f32) {
        self.rate = rate;
        self.rises = 1.0 - math::exp(-1000.0 / (RISES_MS * rate));
        self.over = oversampling(rate);
        for player in &mut self.players {
            player.string.prepare(rate * self.over as f32);
        }
    }

    /// Silent, and the same as when new, so every render is.
    pub fn reset(&mut self) {
        self.stop();
        for (k, player) in self.players.iter_mut().enumerate() {
            player.rng = Rng::new(self.seed * PLAYERS as u32 + k as u32 + 1);
            (player.grain, player.wander) = (0.0, 0.0);
        }
    }

    pub fn active(&self) -> bool {
        self.playing > 0
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    pub fn hz(&self) -> f32 {
        math::pitch_to_hz(self.sounding + self.bend[1])
    }

    pub fn stop(&mut self) {
        self.playing = 0;
        self.level = 0.0;
        self.next = None;
    }

    /// Starts `note`, once the one that sounds here has shut.
    pub fn play(&mut self, note: Note, hand: &Hand) {
        self.held = true;
        if self.active() && self.open > 0.0 {
            self.next = Some(note);
        } else {
            self.start(note, hand);
        }
    }

    /// Lifts the bow, or the finger off a plucked string.
    pub fn release(&mut self) {
        self.held = false;
    }

    /// Starts `note` now, over whatever sounded.
    pub fn start(&mut self, note: Note, hand: &Hand) {
        self.next = None;
        self.pitch = note.pitch;
        self.sounding = note.from;
        let ticks = note.glide_ms * 0.001 * self.rate / CONTROL as f32;
        self.glide = (note.pitch - note.from).abs() / ticks.max(1.0);
        self.velocity = note.velocity;
        self.plucks = hand.plucks;
        (self.bend, self.gain, self.press) = ([0.0; 2], [1.0; 2], [0.0; 2]);
        (self.clock, self.ticks) = (0, 0);
        (self.open, self.level) = (0.0, 1.0);
        self.loud = stroke(note.velocity, 1.0)[1];
        self.playing = note.players.clamp(1, PLAYERS);
        let late = LATE_MS * hand.drift * 0.001 * self.rate / CONTROL as f32;
        let gain = 1.0 / math::sqrt(self.playing as f32);
        for (k, player) in self.players[..self.playing].iter_mut().enumerate() {
            player.waits = (late * LATE[k]) as u32;
            (player.plays, player.tone) = (false, 0.0);
            player.sway = if k == 0 { 0.0 } else { player.rng.next_unit() };
            (player.gain, player.goal) = (gain, gain);
        }
    }

    /// The players on the note, not counting those who are leaving it.
    pub fn seated(&self) -> usize {
        let players = &self.players[..self.playing];
        players.iter().filter(|p| p.goal > 0.0).count()
    }

    /// Leaves at most `players` on the note: the others stop.
    pub fn share(&mut self, players: usize) {
        if let Some(note) = &mut self.next {
            note.players = note.players.min(players);
        }
        if self.seated() > players {
            let gain = 1.0 / math::sqrt(players as f32);
            for (k, player) in self.players[..self.playing].iter_mut().enumerate() {
                player.goal = if k < players { gain } else { 0.0 };
            }
        }
    }

    /// The hand moves: every [`CONTROL`] samples, and as a note starts.
    fn look(&mut self, hand: &Hand, follow: f32) {
        let ms = self.ticks as f32 * CONTROL as f32 * 1000.0 / self.rate;
        self.ticks = self.ticks.saturating_add(1);
        for x in [&mut self.bend, &mut self.gain, &mut self.press] {
            let gap = x[0] - x[1];
            x[1] = if gap.abs() < 1e-5 {
                x[0]
            } else {
                x[1] + gap * follow
            };
        }
        let gap = self.pitch - self.sounding;
        self.sounding = if gap.abs() <= self.glide {
            self.pitch
        } else {
            self.sounding + self.glide.copysign(gap)
        };

        let pressure = (hand.pressure + self.press[1]).clamp(0.0, 1.0);
        let place = FARTHEST + (NEAREST - FARTHEST) * hand.place;
        let second = self.rate;
        [self.top, self.aloud] = stroke(self.velocity, self.gain[1]);
        let hard = (self.velocity * self.gain[1]).min(1.0);
        // Nothing holds a plucked string's corner back.
        let corner = corner(pressure, hard) * if self.plucks { 2.0 } else { 1.0 };
        let bows = self.held && !self.plucks;
        // Attack is until the note is nearly all there.
        self.opens = if self.plucks {
            1.0
        } else {
            1.0 - math::exp(-2500.0 / (hand.attack_ms * second))
        };
        self.force = (PRESSURE[0] + (PRESSURE[1] - PRESSURE[0]) * pressure) / place;

        let hz = self.hz();
        self.bites = 1.0 - math::exp(-TAU * bite(hz, pressure, hand.place, hard) / self.rate);
        let rings_ms = if !self.held {
            hand.release_ms
        } else if self.plucks {
            PLUCK_RINGS_MS
        } else {
            f32::INFINITY
        };
        // -60 dB is ten halvings.
        self.rings = math::exp2(-10_000.0 / (rings_ms * hz));

        let shake = ((ms - VIBRATO_MS[0]) / (VIBRATO_MS[1] - VIBRATO_MS[0])).clamp(0.0, 1.0);
        let shake = shake * VIBRATO_CENTS * hand.vibrato * hand.vibrato;
        let turn = hand.vibrato_hz * CONTROL as f32 / second;
        let wander = WANDER[0] + (WANDER[1] - WANDER[0]) * hand.drift;
        // A soft pluck is a rounder one.
        let pluck_ms = PLUCK_MS * (1.0 - 0.65 * hard);
        let step = 1000.0 / (pluck_ms * second);
        self.push = [step, PLUCK * self.aloud * step];
        for (k, player) in self.players[..self.playing].iter_mut().enumerate() {
            player.sway += turn * HANDS[k];
            player.sway -= libm::floorf(player.sway);
            // A slow walk of about one unit.
            player.wander += 0.004 * (player.rng.next_bipolar() * 38.0 - player.wander);
            let cents = shake * math::sin(TAU * player.sway)
                + wander * player.wander
                + CENTS * hand.drift * OFF[k];
            let angle = FRAC_PI_4 * (1.0 + SEATS[k] * hand.width);
            player.pan = [math::cos(angle), math::sin(angle)];
            let hz = hz * math::exp2(cents / 1200.0);
            if player.plays {
                let samples = CONTROL * self.over;
                player.string.tune(hz, place, corner, bows, samples);
            } else if player.waits > 0 {
                player.waits -= 1;
            } else {
                player.plays = true;
                (player.speed, player.opens) = (STARTS * self.top, 0.0);
                player.string.tune(hz, place, corner, bows, 0);
                if self.plucks {
                    player.string.stop();
                    player.pluck = 0.0;
                } else {
                    player.string.start(player.speed);
                    player.pluck = 1.0;
                }
            }
        }
    }

    /// One sample, left and right.
    #[inline]
    pub fn tick(&mut self, hand: &Hand, follow: f32) -> [f32; 2] {
        if self.clock == 0 {
            self.look(hand, follow);
        }
        self.clock = (self.clock + 1) % CONTROL;
        let fade = 1000.0 / (FADE_MS * self.rate);
        self.loud += (self.aloud - self.loud) * fade;
        let bows = self.held && !self.plucks;
        let mut out = [0.0; 2];
        for player in &mut self.players[..self.playing] {
            if !player.plays || (player.gain == 0.0 && player.goal == 0.0) {
                continue;
            }
            player.gain += (player.goal - player.gain).clamp(-fade, fade);
            player.speed += (self.top - player.speed) * self.rises;
            player.opens += (1.0 - player.opens) * self.opens;
            player.grain += 0.4 * (player.rng.next_bipolar() - player.grain);
            let speed = player.speed * (1.0 + GRAIN * player.grain);
            let force = if bows { self.force * speed } else { 0.0 };
            let push = if player.pluck < 1.0 {
                player.pluck += self.push[0];
                let x = player.pluck.min(1.0);
                self.push[1] * x * x * (1.0 - x) * (1.0 - x) * 30.0 / self.over as f32
            } else {
                0.0
            };
            let mut sum = 0.0;
            for _ in 0..self.over {
                sum += player.string.tick(speed, force, push, self.rings);
            }
            let loud = if self.plucks {
                1.0
            } else {
                player.opens * self.loud / player.speed
            };
            let x = sum * loud / self.over as f32;
            player.tone += self.bites * (x - player.tone);
            let x = player.tone * player.gain;
            out[0] += x * player.pan[0];
            out[1] += x * player.pan[1];
        }
        let target = if self.next.is_some() { 0.0 } else { 1.0 };
        self.open += (target - self.open).clamp(-fade, fade);
        self.level = (self.level * 0.9995).max(out[0].abs().max(out[1].abs()));
        let out = out.map(|x| x * self.open);
        if let Some(note) = self.next.filter(|_| self.open == 0.0) {
            self.start(note, hand);
        } else if self.level < SILENT {
            self.stop();
        }
        out
    }
}
