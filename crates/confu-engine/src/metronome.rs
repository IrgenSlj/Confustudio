//! The metronome: a click on every beat of the bar's signature and a count-in before playback.
//!
//! The click is runtime state, never part of a song. It renders into its own
//! buffer beside the program, so it never passes the master chain and never
//! reaches a capture or an export: the host adds it to what the player hears.

use confu_dsp::math;
use confu_sdk::{Bar, Meter, PPQ, Signature, Transport};

/// Click level: −12 dBFS, clear over a mix without startling.
const LEVEL: f32 = 0.25;
/// Pitch of the bar's first beat and of the others.
const ACCENT_HZ: f32 = 1_760.0;
const BEAT_HZ: f32 = 1_320.0;
/// The click's decay time constant.
const DECAY_SECONDS: f32 = 0.012;
/// Below this the click is silent and stops costing anything.
const FLOOR: f32 = 1.0e-4;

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
    /// Frames each click waits, so it sounds with the program's latent
    /// audio (B5).
    pub late: u64,
    count_in: Option<CountIn>,
    /// The frame the last count-in started playback on.
    last_start: Option<u64>,
    buffer: Vec<f32>,
    sample_rate: f32,
    phase: f32,
    step: f32,
    envelope: f32,
    decay: f32,
}

impl Metronome {
    /// A silent metronome for blocks up to `max_block` frames.
    pub fn new(sample_rate: f32, max_block: usize) -> Self {
        Self {
            enabled: false,
            late: 0,
            count_in: None,
            last_start: None,
            buffer: vec![0.0; max_block.max(1)],
            sample_rate,
            phase: 0.0,
            step: 0.0,
            envelope: 0.0,
            decay: math::exp(-1.0 / (DECAY_SECONDS * sample_rate)),
        }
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

    fn trigger(&mut self, accent: bool) {
        let hz = if accent { ACCENT_HZ } else { BEAT_HZ };
        self.step = hz / self.sample_rate;
        self.phase = 0.0;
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
            while let Some((at, accent)) = next
                && at <= now
            {
                self.trigger(accent);
                next = self.next_beat(at + 1, end, transport, meter);
            }
            self.buffer[offset + i] = if self.envelope > FLOOR {
                let y = LEVEL * self.envelope * math::sin(math::TAU * self.phase);
                self.phase += self.step;
                if self.phase >= 1.0 {
                    self.phase -= 1.0;
                }
                self.envelope *= self.decay;
                y
            } else {
                self.envelope = 0.0;
                0.0
            };
        }
    }

    /// The first beat at or after `from`, with its accent; `None` when
    /// there is none before `end` (a count-in may return a later one).
    fn next_beat(
        &self,
        from: u64,
        end: u64,
        transport: &Transport,
        meter: &Meter,
    ) -> Option<(u64, bool)> {
        if let Some(c) = self.count_in {
            let beat = (0..c.beats).find(|&b| c.beat_frame(b) >= from)?;
            return Some((c.beat_frame(beat), beat.is_multiple_of(c.bar)));
        }
        if !self.enabled || !transport.playing {
            return None;
        }
        // A beat belongs to the frame at or after it, so the search starts
        // at the tick of the frame before `from`: a beat between that and
        // `from` plays at `from`. Beat lines before the anchor would clamp
        // onto it: a seek into the middle of a beat waits for the next one.
        let before = transport.tick_at(from.saturating_sub(1));
        let mut bar = meter.bar_at(before);
        let step = |bar: &Bar| bar.signature.beat_ticks();
        let mut beat = ((before - bar.start) / step(&bar)).ceil();
        loop {
            if beat >= f64::from(bar.signature.beats()) {
                bar = meter.bar_at(bar.end());
                beat = 0.0;
            }
            let tick = bar.start + beat * step(&bar);
            if tick >= transport.anchor_tick {
                let at = transport.frame_of(tick);
                if at >= end {
                    return None;
                }
                if at >= from {
                    return Some((at, beat == 0.0));
                }
            }
            beat += 1.0;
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
        assert!(first <= LEVEL && first > 0.9 * LEVEL, "{first}");
        assert!(
            (second / first - (-10.0f32 / 12.0).exp()).abs() < 0.05,
            "{second}"
        );
    }

    #[test]
    fn a_click_ends_at_its_floor() {
        let mut m = Metronome::new(48_000.0, 128);
        m.envelope = FLOOR;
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
            while let Some((at, accent)) = m.next_beat(from, 20 * 12_000, &t, meter) {
                heard.push((at / 12_000, accent));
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
