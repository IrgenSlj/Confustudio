//! The metronome: a click on every beat of the bar's signature and a count-in before playback.
//!
//! The click is runtime state, never part of a song. It renders into its own
//! buffer beside the program, so it never passes the master chain and never
//! reaches a capture or an export: the host adds it to what the player hears.
//! The plain tone to tune by sounds there too.

use confu_dsp::math;
use confu_sdk::{Bar, Meter, PPQ, Signature, Transport};

/// The softest and loudest click, in dBFS.
pub const LEVEL: [f32; 2] = [-36.0, 0.0];
/// Most clicks a beat.
pub const MAX_CLICKS: u8 = 4;
/// A click between two beats against one on them: 6 dB softer.
const PART: f32 = 0.5;
/// The second mode of a struck wooden bar, free at both ends, against its
/// first.
const BAR_MODE: f32 = 2.756;
/// Below this the click is silent and stops costing anything.
const FLOOR: f32 = 1.0e-4;
/// The plain tone: its pitch, its level (-18 dBFS) and how fast it comes and
/// goes, its time constant in seconds.
const TONE_HZ: f32 = 440.0;
const TONE: f32 = 0.125_89;
const TONE_SECONDS: f32 = 0.01;

/// What a click sounds like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sound {
    /// A short sine.
    #[default]
    Beep,
    /// Higher and very short, for a dense mix.
    Tick,
    /// A struck wooden bar.
    Wood,
    /// Under the cymbals and the voice.
    Low,
}

/// How a [`Sound`] is made: two decaying sines.
struct Voice {
    /// Pitch of the bar's first beat and of the others.
    accent_hz: f32,
    beat_hz: f32,
    /// The decay's time constant.
    decay_seconds: f32,
    /// How much of the level is the bar's second mode, which decays twice
    /// as fast.
    mode: f32,
}

impl Sound {
    /// Every sound, by its code.
    pub const ALL: [Self; 4] = [Self::Beep, Self::Tick, Self::Wood, Self::Low];

    /// Its number in the protocol.
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// The sound a protocol number names.
    pub fn from_code(code: u8) -> Option<Self> {
        Self::ALL.get(usize::from(code)).copied()
    }

    const fn voice(self) -> Voice {
        let (accent_hz, beat_hz, decay_seconds, mode) = match self {
            Self::Beep => (1_760.0, 1_320.0, 0.012, 0.0),
            Self::Tick => (3_200.0, 2_400.0, 0.003, 0.0),
            Self::Wood => (1_100.0, 825.0, 0.012, 0.3),
            Self::Low => (660.0, 440.0, 0.02, 0.0),
        };
        Voice {
            accent_hz,
            beat_hz,
            decay_seconds,
            mode,
        }
    }
}

/// How the metronome clicks: the player's own, never in a song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Click {
    /// Level in dBFS, within [`LEVEL`].
    pub level: f32,
    /// What it sounds like.
    pub sound: Sound,
    /// Whether the bar's first beat clicks higher.
    pub accent: bool,
    /// Clicks a beat, `1..=MAX_CLICKS`: those between two beats are softer,
    /// and a count-in has none.
    pub clicks: u8,
}

impl Default for Click {
    /// −12 dBFS: clear over a mix without startling.
    fn default() -> Self {
        Self {
            level: -12.0,
            sound: Sound::Beep,
            accent: true,
            clicks: 1,
        }
    }
}

/// Where in a bar a click falls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Downbeat,
    Beat,
    /// Between two beats.
    Part,
}

/// A pending count-in, in engine frames.
#[derive(Clone, Copy, Debug)]
struct CountIn {
    /// Frame of the first click.
    start: u64,
    /// Beats to click before playback.
    beats: u64,
    /// Beats from one accent to the next.
    bar: u64,
    /// Exact frames per beat at the tempo when the count-in began.
    beat_frames: f64,
}

impl CountIn {
    fn beat_frame(&self, beat: u64) -> u64 {
        self.start + (beat as f64 * self.beat_frames).round() as u64
    }

    /// The frame playback starts on.
    fn end(&self) -> u64 {
        self.beat_frame(self.beats)
    }
}

/// Click synthesis and count-in state. Allocates its buffer once.
#[derive(Debug)]
pub struct Metronome {
    /// Click on every beat while playing.
    pub enabled: bool,
    /// Sound the plain tone.
    pub tone: bool,
    /// Frames each click waits, so it sounds with the program's latent
    /// audio (B5).
    pub late: u64,
    count_in: Option<CountIn>,
    /// The frame the last count-in started playback on.
    last_start: Option<u64>,
    buffer: Vec<f32>,
    sample_rate: f32,
    click: Click,
    /// The click's level as a gain.
    gain: f32,
    /// The click sounding now: its phases, from 0 to 1, and their steps for
    /// its two sines, the share of the second, and its envelope.
    phase: f32,
    step: f32,
    mode_phase: f32,
    mode: f32,
    envelope: f32,
    decay: f32,
    /// The tone's phase, from 0 to 1, and its level now.
    tone_phase: f64,
    tone_level: f32,
}

impl Metronome {
    /// A silent metronome for blocks up to `max_block` frames.
    pub fn new(sample_rate: f32, max_block: usize) -> Self {
        Self {
            enabled: false,
            tone: false,
            late: 0,
            count_in: None,
            last_start: None,
            buffer: vec![0.0; max_block.max(1)],
            sample_rate,
            click: Click::default(),
            gain: math::db_to_gain(Click::default().level),
            phase: 0.0,
            step: 0.0,
            mode_phase: 0.0,
            mode: 0.0,
            envelope: 0.0,
            decay: 0.0,
            tone_phase: 0.0,
            tone_level: 0.0,
        }
    }

    /// How it clicks.
    pub fn click(&self) -> Click {
        self.click
    }

    /// Sets how it clicks, from the next click on. Values out of range
    /// become the nearest in it.
    pub fn set(&mut self, click: Click) {
        let level = if click.level.is_nan() {
            Click::default().level
        } else {
            click.level.clamp(LEVEL[0], LEVEL[1])
        };
        self.click = Click {
            level,
            clicks: click.clicks.clamp(1, MAX_CLICKS),
            ..click
        };
    }

    /// Starts a count-in of `beats` of `signature` at `tempo` from engine
    /// frame `frame`.
    pub fn count_in(&mut self, frame: u64, beats: u64, tempo: f64, signature: Signature) {
        let beat = signature.beat_ticks() / PPQ;
        self.count_in = (beats > 0).then(|| CountIn {
            start: frame,
            beats,
            bar: signature.beats().into(),
            beat_frames: 60.0 / tempo * f64::from(self.sample_rate) * beat,
        });
    }

    /// Cancels a pending count-in.
    pub fn cancel(&mut self) {
        self.count_in = None;
    }

    /// `true` while a count-in is running.
    pub fn counting(&self) -> bool {
        self.count_in.is_some()
    }

    /// Frames from `frame` until the count-in ends, if one is running.
    pub fn frames_left(&self, frame: u64) -> Option<u64> {
        self.count_in.map(|c| c.end().saturating_sub(frame))
    }

    /// Ends a count-in that reached its last frame. Returns `true` once,
    /// on the frame playback must start.
    pub fn finish(&mut self, frame: u64) -> bool {
        if let Some(c) = self.count_in
            && frame >= c.end()
        {
            self.count_in = None;
            self.last_start = Some(c.end());
            return true;
        }
        false
    }

    /// The frame the most recent count-in started playback on.
    pub fn last_start(&self) -> Option<u64> {
        self.last_start
    }

    /// The click for the most recent block.
    pub fn buffer(&self) -> &[f32] {
        &self.buffer
    }

    fn trigger(&mut self, place: Place) {
        let voice = self.click.sound.voice();
        let accent = place == Place::Downbeat && self.click.accent;
        let hz = if accent {
            voice.accent_hz
        } else {
            voice.beat_hz
        };
        let part = if place == Place::Part { PART } else { 1.0 };
        self.gain = part * math::db_to_gain(self.click.level);
        self.decay = math::exp(-1.0 / (voice.decay_seconds * self.sample_rate));
        self.step = hz / self.sample_rate;
        self.mode = voice.mode;
        (self.phase, self.mode_phase) = (0.0, 0.0);
        self.envelope = 1.0;
    }

    /// Renders the click for `n` frames that started at engine `frame` into
    /// the buffer from `offset` (wrapping to the start when they would not
    /// fit). `transport` and `meter` are the state those frames played with.
    /// Each click sounds [`Metronome::late`] frames after its beat. Never
    /// allocates.
    pub fn render(
        &mut self,
        frame: u64,
        n: usize,
        offset: usize,
        transport: &Transport,
        meter: &Meter,
    ) {
        let offset = if offset + n <= self.buffer.len() {
            offset
        } else {
            0
        };
        self.click_on(frame, n, offset, transport, meter);
        self.sound_tone(offset, n);
    }

    /// Adds the plain tone to what clicks, coming and going without a step.
    fn sound_tone(&mut self, offset: usize, n: usize) {
        let to = if self.tone { TONE } else { 0.0 };
        if to == 0.0 && self.tone_level == 0.0 {
            return;
        }
        let keep = math::exp(-1.0 / (TONE_SECONDS * self.sample_rate));
        let step = f64::from(TONE_HZ) / f64::from(self.sample_rate);
        for x in &mut self.buffer[offset..offset + n] {
            self.tone_level = to + keep * (self.tone_level - to);
            *x += self.tone_level * math::sin(math::TAU * self.tone_phase as f32);
            self.tone_phase = (self.tone_phase + step).fract();
        }
        if to == 0.0 && self.tone_level < FLOOR * TONE {
            (self.tone_level, self.tone_phase) = (0.0, 0.0);
        }
    }

    /// Renders what clicks into the buffer's `n` frames from `offset`.
    fn click_on(
        &mut self,
        frame: u64,
        n: usize,
        offset: usize,
        transport: &Transport,
        meter: &Meter,
    ) {
        // Frames before the engine's first, `late` back, are silence.
        let skip = usize::try_from(self.late.saturating_sub(frame)).map_or(n, |s| s.min(n));
        self.buffer[offset..offset + skip].fill(0.0);
        if skip == n {
            return;
        }
        let (frame, n, offset) = (frame + skip as u64 - self.late, n - skip, offset + skip);
        let end = frame + n as u64;
        let mut next = self.next_beat(frame, end, transport, meter);
        for i in 0..n {
            let now = frame + i as u64;
            while let Some((at, place)) = next
                && at <= now
            {
                self.trigger(place);
                next = self.next_beat(at + 1, end, transport, meter);
            }
            self.buffer[offset + i] = if self.envelope > FLOOR {
                let sine = |phase: f32| math::sin(math::TAU * phase);
                let first = (1.0 - self.mode) * sine(self.phase);
                let second = self.mode * self.envelope * sine(self.mode_phase);
                let y = self.gain * self.envelope * (first + second);
                self.phase = (self.phase + self.step).fract();
                self.mode_phase = (self.mode_phase + BAR_MODE * self.step).fract();
                self.envelope *= self.decay;
                y
            } else {
                self.envelope = 0.0;
                0.0
            };
        }
    }

    /// The first click at or after `from`, with its place; `None` when
    /// there is none before `end` (a count-in may return a later one).
    fn next_beat(
        &self,
        from: u64,
        end: u64,
        transport: &Transport,
        meter: &Meter,
    ) -> Option<(u64, Place)> {
        if let Some(c) = self.count_in {
            let beat = (0..c.beats).find(|&b| c.beat_frame(b) >= from)?;
            let place = if beat.is_multiple_of(c.bar) {
                Place::Downbeat
            } else {
                Place::Beat
            };
            return Some((c.beat_frame(beat), place));
        }
        if !self.enabled || !transport.playing {
            return None;
        }
        // A click belongs to the frame at or after it, so the search starts
        // at the tick of the frame before `from`: a click between that and
        // `from` plays at `from`. Clicks before the anchor would clamp
        // onto it: a seek between two waits for the next one.
        let before = transport.tick_at(from.saturating_sub(1));
        let mut bar = meter.bar_at(before);
        let clicks = f64::from(self.click.clicks);
        let step = |bar: &Bar| bar.signature.beat_ticks() / clicks;
        let mut click = ((before - bar.start) / step(&bar)).ceil();
        loop {
            if click >= f64::from(bar.signature.beats()) * clicks {
                bar = meter.bar_at(bar.end());
                click = 0.0;
            }
            let tick = bar.start + click * step(&bar);
            if tick >= transport.anchor_tick {
                let at = transport.frame_of(tick);
                if at >= end {
                    return None;
                }
                if at >= from {
                    let place = if click == 0.0 {
                        Place::Downbeat
                    } else if click % clicks == 0.0 {
                        Place::Beat
                    } else {
                        Place::Part
                    };
                    return Some((at, place));
                }
            }
            click += 1.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn onsets(m: &mut Metronome, transport: &mut Transport, frames: u64) -> Vec<u64> {
        onsets_in(m, transport, frames, 128)
    }

    fn onsets_in(
        m: &mut Metronome,
        transport: &mut Transport,
        frames: u64,
        block: usize,
    ) -> Vec<u64> {
        let mut out = Vec::new();
        let mut was = 0.0_f32;
        for start in (0..frames).step_by(block) {
            transport.frame = start;
            m.render(start, block, 0, transport, &Meter::default());
            for (i, &x) in m.buffer()[..block].iter().enumerate() {
                // A click starts at phase zero: its second sample rises.
                if was == 0.0 && x != 0.0 {
                    out.push(start + i as u64 - 1);
                }
                was = x;
            }
        }
        out
    }

    #[test]
    fn studio_tuner_the_plain_tone_is_an_a_at_440_and_goes_without_a_step() {
        let mut m = Metronome::new(48_000.0, 128);
        let heard = |m: &mut Metronome, blocks: u64| -> Vec<f32> {
            let still = Transport::default();
            let block = |_| {
                m.render(1_000, 128, 0, &still, &Meter::default());
                m.buffer().to_vec()
            };
            (0..blocks).flat_map(block).collect()
        };
        assert!(heard(&mut m, 4).iter().all(|&x| x == 0.0), "off");
        m.tone = true;
        let on = heard(&mut m, 375);
        let rises = on.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        assert!((439..=440).contains(&rises), "{rises} waves in a second");
        let loud = on.iter().fold(0.0_f32, |a, x| a.max(x.abs()));
        assert!((0.12..0.127).contains(&loud), "{loud}");
        m.tone = false;
        let off = heard(&mut m, 75);
        let whole = [&on[on.len() - 1..], &off].concat();
        // A 440 Hz wave at that level moves 0.0073 a frame at most.
        assert!(whole.windows(2).all(|w| (w[1] - w[0]).abs() < 0.008));
        assert!(off[off.len() - 128..].iter().all(|&x| x == 0.0), "silent");
    }

    #[test]
    fn clicks_land_on_every_beat_of_the_anchored_clock() {
        let mut m = Metronome::new(48_000.0, 128);
        m.enabled = true;
        let mut t = Transport {
            playing: true,
            tempo: 120.0,
            ..Transport::default()
        };
        // 120 BPM at 48 kHz: a beat every 24000 frames.
        assert_eq!(
            onsets(&mut m, &mut t, 100_000),
            [0, 24_000, 48_000, 72_000, 96_000]
        );
    }

    #[test]
    fn a_beat_between_frames_clicks_once_at_any_block_size() {
        // 123 BPM at 48 kHz: beats fall between frames, and with one-frame
        // blocks every beat is on a block edge.
        for block in [1, 7, 128] {
            let mut m = Metronome::new(48_000.0, 128);
            m.enabled = true;
            let mut t = Transport {
                playing: true,
                tempo: 123.0,
                ..Transport::default()
            };
            let want: Vec<u64> = (0..9).map(|k| t.frame_of(f64::from(k) * PPQ)).collect();
            assert_eq!(
                onsets_in(&mut m, &mut t, 200_000, block),
                want,
                "block {block}"
            );
        }
    }

    #[test]
    fn metronome_splits_each_beat_on_its_exact_frame_at_any_tempo() {
        for tempo in [61.0, 123.0, 240.0] {
            for clicks in 1..=MAX_CLICKS {
                let mut m = Metronome::new(48_000.0, 128);
                m.enabled = true;
                m.set(Click {
                    clicks,
                    ..Click::default()
                });
                let mut t = Transport {
                    playing: true,
                    tempo,
                    ..Transport::default()
                };
                let part = PPQ / f64::from(clicks);
                let want: Vec<u64> = (0..)
                    .map(|k| t.frame_of(f64::from(k) * part))
                    .take_while(|&at| at < 95_000)
                    .collect();
                let got = onsets(&mut m, &mut t, 96_000);
                assert_eq!(got[..want.len()], want, "{tempo} BPM, {clicks} a beat");
            }
        }
    }

    /// The loudest sample and the cycles of the click at `frame`.
    fn heard(m: &mut Metronome, frame: u64) -> (f32, usize) {
        let t = Transport {
            playing: true,
            ..Transport::default()
        };
        m.render(frame, 480, 0, &t, &Meter::default());
        let b = m.buffer();
        let cycles = b.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        (b.iter().fold(0.0, |p: f32, x| p.max(x.abs())), cycles)
    }

    #[test]
    fn metronome_accents_the_downbeat_only_and_softens_the_parts() {
        let mut m = Metronome::new(48_000.0, 480);
        m.enabled = true;
        let mut click = Click {
            clicks: 2,
            ..Click::default()
        };
        m.set(click);
        // At 120 BPM a beat is 24,000 frames and half of one 12,000.
        let [down, part, beat, bar] = [0, 12_000, 24_000, 96_000].map(|at| heard(&mut m, at));
        assert_eq!((down.1, part.1, beat.1, bar.1), (18, 14, 14, 18));
        assert!((part.0 / beat.0 - PART).abs() < 1e-3);
        click.accent = false;
        m.set(click);
        assert_eq!(heard(&mut m, 96_000).1, 14, "no accent");
    }

    #[test]
    fn metronome_sounds_differ_and_none_passes_its_level() {
        let mut heads = Vec::new();
        for sound in Sound::ALL {
            for level in LEVEL {
                let mut m = Metronome::new(48_000.0, 480);
                m.enabled = true;
                m.set(Click {
                    level,
                    sound,
                    ..Click::default()
                });
                let (peak, _) = heard(&mut m, 0);
                let gain = math::db_to_gain(level);
                assert!(
                    peak <= gain && peak > 0.6 * gain,
                    "{sound:?} at {level} dB: {peak}"
                );
                heads.push(
                    m.buffer()[..32]
                        .iter()
                        .map(|x| x / gain)
                        .collect::<Vec<_>>(),
                );
            }
            assert_eq!(Sound::from_code(sound.code()), Some(sound));
        }
        assert_eq!(Sound::from_code(Sound::ALL.len() as u8), None);
        for (i, a) in heads.iter().step_by(2).enumerate() {
            for b in heads.iter().step_by(2).skip(i + 1) {
                assert!(a.iter().zip(b).any(|(a, b)| (a - b).abs() > 0.05));
            }
        }
        // Out of range from a host: the nearest that plays.
        let mut m = Metronome::new(48_000.0, 128);
        m.set(Click {
            level: 40.0,
            clicks: 0,
            ..Click::default()
        });
        assert_eq!((m.click.level, m.click.clicks), (LEVEL[1], 1));
        m.set(Click {
            level: f32::NAN,
            clicks: 200,
            ..Click::default()
        });
        assert_eq!(
            (m.click.level, m.click.clicks),
            (Click::default().level, MAX_CLICKS)
        );
    }

    #[test]
    fn metronome_wood_rings_in_the_two_modes_of_a_struck_bar() {
        let mut m = Metronome::new(48_000.0, 480);
        m.enabled = true;
        m.set(Click {
            level: 0.0,
            sound: Sound::Wood,
            ..Click::default()
        });
        heard(&mut m, 0);
        for (n, &x) in m.buffer().iter().enumerate() {
            let t = n as f64 / 48_000.0;
            let fall = (-t / 0.012).exp();
            let mode = |hz: f64| (std::f64::consts::TAU * hz * t).sin();
            let want = fall * (0.7 * mode(1_100.0) + 0.3 * fall * mode(1_100.0 * 2.756));
            assert!(
                (f64::from(x) - want).abs() < 1e-3,
                "sample {n}: {x}, not {want}"
            );
        }
    }

    #[test]
    fn a_count_in_clicks_its_beats_and_reports_the_start() {
        let mut m = Metronome::new(48_000.0, 128);
        m.count_in(1_000, 4, 120.0, Signature::COMMON);
        let mut t = Transport::default();
        assert_eq!(
            onsets(&mut m, &mut t, 96_000),
            [1_000, 25_000, 49_000, 73_000]
        );
        assert_eq!(m.frames_left(1_000), Some(96_000));
        assert!(!m.finish(96_999));
        assert!(m.finish(97_000));
        assert!(!m.counting());
    }

    #[test]
    fn a_count_in_of_no_beats_is_none() {
        let mut m = Metronome::new(48_000.0, 128);
        m.count_in(1_000, 0, 120.0, Signature::COMMON);
        assert!(!m.counting());
        assert_eq!(m.frames_left(1_000), None);
        assert!(!m.finish(1_000));
    }

    #[test]
    fn the_downbeat_clicks_higher_than_the_other_beats() {
        // Rising zero crossings in the first 10 ms of each click count its
        // cycles: 17.6 for the downbeat, 13.2 for the others.
        let mut m = Metronome::new(48_000.0, 480);
        m.count_in(0, 2, 120.0, Signature::COMMON);
        let t = Transport::default();
        let mut cycles = Vec::new();
        for start in [0, 24_000] {
            m.render(start, 480, 0, &t, &Meter::default());
            let b = m.buffer();
            cycles.push(b.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count());
        }
        assert_eq!(cycles, [18, 14]);
    }

    #[test]
    fn a_block_that_just_fits_renders_where_asked() {
        let mut m = Metronome::new(48_000.0, 128);
        m.count_in(0, 1, 120.0, Signature::COMMON);
        let t = Transport::default();
        m.render(0, 64, 64, &t, &Meter::default());
        assert!(m.buffer()[..64].iter().all(|&x| x == 0.0));
        assert!(m.buffer()[65] > 0.0);
        // One frame more would not fit: it wraps to the start.
        m.count_in(0, 1, 120.0, Signature::COMMON);
        m.buffer.fill(0.0);
        m.render(0, 65, 64, &t, &Meter::default());
        assert!(m.buffer()[1] > 0.0);
    }

    #[test]
    fn a_click_starts_at_its_level_and_decays() {
        let mut m = Metronome::new(48_000.0, 480);
        m.count_in(0, 1, 120.0, Signature::COMMON);
        let peak = |b: &[f32]| b.iter().fold(0.0f32, |p, x| p.max(x.abs()));
        let t = Transport::default();
        m.render(0, 480, 0, &t, &Meter::default());
        let first = peak(m.buffer());
        m.render(480, 480, 0, &t, &Meter::default());
        let second = peak(m.buffer());
        // The phase wraps, keeping its precision.
        assert!((0.0..1.0).contains(&m.phase));
        // 12 ms decay: 10 ms later the click is down by e^(-10/12).
        assert!(first <= m.gain && first > 0.9 * m.gain, "{first}");
        assert!(
            (second / first - (-10.0f32 / 12.0).exp()).abs() < 0.05,
            "{second}"
        );
    }

    #[test]
    fn a_click_ends_at_its_floor() {
        let mut m = Metronome::new(48_000.0, 128);
        (m.envelope, m.decay) = (FLOOR, 0.5);
        m.render(0, 1, 0, &Transport::default(), &Meter::default());
        assert_eq!((m.buffer()[0], m.envelope), (0.0, 0.0));
    }

    #[test]
    fn silent_when_off_or_stopped() {
        let mut m = Metronome::new(48_000.0, 128);
        let mut t = Transport {
            playing: true,
            ..Transport::default()
        };
        assert!(onsets(&mut m, &mut t, 50_000).is_empty());
        m.enabled = true;
        t.playing = false;
        assert!(onsets(&mut m, &mut t, 50_000).is_empty());
    }

    #[test]
    fn time_signature_clicks_its_own_beats_and_accents_its_bars() {
        let of = |beats, unit| Signature::new(beats, unit).expect("a signature");
        let mut m = Metronome::new(48_000.0, 128);
        m.enabled = true;
        let t = Transport {
            playing: true,
            ..Transport::default()
        };
        // At 120 BPM an eighth is 12000 frames.
        let clicks = |meter: &Meter| {
            let mut from = 0;
            let mut heard = Vec::new();
            while let Some((at, place)) = m.next_beat(from, 20 * 12_000, &t, meter) {
                heard.push((at / 12_000, place == Place::Downbeat));
                from = at + 1;
            }
            heard
        };
        // A bar of 5/8 in eighths, then one of 3/4 in quarters.
        let bars = |i| [0, 5, 11, 16].contains(&i);
        let mixed = Meter::new([(1, of(5, 8)), (1, of(3, 4))]);
        let at = [0, 1, 2, 3, 4, 5, 7, 9, 11, 12, 13, 14, 15, 16, 18];
        assert_eq!(clicks(&mixed), at.map(|i| (i, bars(i))));
    }
}
