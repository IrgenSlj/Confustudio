//! A whole piece of music rendered a stretch at a time, so that whoever
//! asks can write, measure, show progress and stop between two of them.

use confu_assets::{Key, Sample};
use confu_engine::{DEFAULT_MAX_BLOCK, Engine, Patch, Tapped};
use confu_sdk::TapPoint;

/// A patch played from its start, stopped, and left to ring. The engine is
/// the live one and gives the same bits (B12); what its slowest path lags is
/// left out, so the first beat is the first sample.
pub struct Mixdown {
    engine: Engine,
    /// Frames to leave out, to play and to give, all still to come.
    skip: usize,
    play: usize,
    left: usize,
    frames: usize,
    /// Frames the engine ran, and had run before the last stretch.
    ran: usize,
    before: usize,
}

impl Mixdown {
    /// `play` frames of `patch` at `sample_rate`, and `tail` frames after
    /// the stop.
    pub fn new(patch: &Patch, sample_rate: u32, play: usize, tail: usize) -> Self {
        let mut engine = Engine::with_patch(
            &confu_modules::MODULES,
            sample_rate as f32,
            DEFAULT_MAX_BLOCK,
            patch,
        );
        engine.reset();
        engine.play();
        Self {
            skip: engine.latency(),
            engine,
            play,
            left: play + tail,
            frames: play + tail,
            ran: 0,
            before: 0,
        }
    }

    /// Gives the engine the recordings the patch plays. Before the first
    /// stretch.
    ///
    /// # Errors
    /// They do not fit the engine, or the patch plays more than these.
    pub fn playing(mut self, samples: Vec<(Key, Sample)>) -> Result<Self, String> {
        for (key, sample) in samples {
            if !self.engine.install_sample(key, sample) {
                return Err("the song's recordings do not fit the engine".into());
            }
        }
        match self.engine.missing_samples() {
            0 => Ok(self),
            n => Err(format!("{n} of the song's recordings are not in its file")),
        }
    }

    /// Listens at `points` too: [`Mixdown::tapped`] gives what each played
    /// during a stretch of up to `stretch` frames. Before the first.
    #[must_use]
    pub fn listening(mut self, points: &[TapPoint], stretch: usize) -> Self {
        self.engine.tap(points, self.skip + stretch);
        self
    }

    /// What the point `index` played while the last stretch was rendered.
    /// The first holds what the master's lag leaves out as well.
    pub fn tapped(&self, index: usize) -> Option<Tapped<'_>> {
        self.engine.tapped(index)
    }

    /// The same in the mix's own time: its first frame, over all stretches,
    /// is the mix's first, and it gives as many. A place before the master
    /// is heard sooner than the mix, so its stretches come ahead.
    pub fn stem(&self, index: usize) -> Option<[&[f32]; 2]> {
        let sound = self.engine.tapped(index)?;
        let from = sound.late.saturating_sub(self.before);
        let to = (self.frames + sound.late).saturating_sub(self.before);
        let to = to.min(sound.left.len());
        Some([sound.left, sound.right].map(|side| side.get(from..to).unwrap_or(&[])))
    }

    /// The frames it gives in all.
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// How far it is, 0 to 1.
    pub fn progress(&self) -> f64 {
        1.0 - self.left as f64 / self.frames.max(1) as f64
    }

    /// Renders the next frames into equally long sides and says how many;
    /// 0 once it is done.
    pub fn next(&mut self, left: &mut [f32], right: &mut [f32]) -> usize {
        self.engine.clear_taps();
        self.before = self.ran;
        while self.skip > 0 {
            let n = self.skip.min(left.len());
            self.run(&mut left[..n], &mut right[..n]);
            self.skip -= n;
        }
        let n = self.left.min(left.len());
        self.run(&mut left[..n], &mut right[..n]);
        self.left -= n;
        n
    }

    /// Runs the engine, which stops on its exact frame.
    fn run(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.ran += left.len();
        let n = self.play.min(left.len());
        let ((l, l_after), (r, r_after)) = (left.split_at_mut(n), right.split_at_mut(n));
        self.engine.process(l, r);
        self.play -= n;
        if self.play == 0 {
            self.engine.stop();
        }
        self.engine.process(l_after, r_after);
    }
}
