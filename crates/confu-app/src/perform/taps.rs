//! Tap tempo: the tempo a run of taps keeps, whatever single taps do.

/// The taps a run looks back over, and the fewest gaps of one beat that
/// make a tempo: four taps in time.
const MOST: usize = 8;
const LEAST: usize = 3;
/// A longer wait than this starts a new run, in milliseconds.
const REST_MS: f64 = 2000.0;
/// How far off the beat a tap may be, in beats, and still count.
const OFF: f64 = 0.2;

/// The taps of the run under way, by when they came.
#[derive(Debug, Default)]
pub struct Taps(Vec<f64>);

impl Taps {
    /// Takes a tap at `now_ms`: the beats a minute the run keeps, once it
    /// has taps enough.
    pub fn tap(&mut self, now_ms: f64) -> Option<f64> {
        if (self.0.last()).is_some_and(|last| !(0.0..=REST_MS).contains(&(now_ms - last))) {
            self.0.clear();
        }
        self.0.push(now_ms);
        let over = self.0.len().saturating_sub(MOST);
        self.0.drain(..over);
        beat(&self.0).map(|ms| 60_000.0 / ms)
    }
}

/// The beat `taps` keep, in milliseconds: the average over the most taps
/// that lie whole beats apart. A tap far off those counts for nothing, so
/// one too many or one missed changes nothing. Gaps of one beat are what
/// tell the beat from its half.
fn beat(taps: &[f64]) -> Option<f64> {
    let mut gaps: Vec<f64> = taps.windows(2).map(|t| t[1] - t[0]).collect();
    confu_json::few::sort_by(&mut gaps, f64::total_cmp);
    let about = *gaps.get(gaps.len() / 2)?;
    if about <= 0.0 {
        return None;
    }
    let run = |first: usize| {
        let (mut last, mut beats, mut single) = (taps[first], 0.0, 0);
        for &tap in &taps[first + 1..] {
            let gone = (tap - last) / about;
            let whole = gone.round();
            if whole >= 1.0 && (gone - whole).abs() <= OFF {
                beats += whole;
                single += usize::from(whole == 1.0);
                last = tap;
            }
        }
        (single, (last - taps[first]) / beats)
    };
    let (single, beat) = (0..taps.len()).map(run).max_by_key(|run| run.0)?;
    (single >= LEAST).then_some(beat)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempo(taps: &[f64]) -> Option<i64> {
        let mut run = Taps::default();
        let last = taps.iter().map(|&at| run.tap(at)).last()?;
        last.map(|bpm| bpm.round() as i64)
    }

    #[test]
    fn four_taps_average_and_a_stray_one_counts_for_nothing() {
        assert_eq!(tempo(&[0.0, 500.0, 1000.0]), None, "three are too few");
        assert_eq!(tempo(&[0.0, 500.0, 1000.0, 1500.0]), Some(120));
        assert_eq!(tempo(&[0.0, 490.0, 1010.0, 1500.0]), Some(120), "a hand's");
        assert_eq!(tempo(&[0.0, 500.0, 730.0, 1000.0, 1500.0]), Some(120));
        assert_eq!(tempo(&[230.0, 500.0, 1000.0, 1500.0, 2000.0]), Some(120));
        assert_eq!(tempo(&[0.0, 500.0, 1500.0, 2000.0, 2500.0]), Some(120));
        assert_eq!(tempo(&[0.0, 500.0, 730.0, 1000.0]), None, "three in time");
    }

    #[test]
    fn a_long_wait_starts_a_new_run() {
        let slow = [0.0, 500.0, 1000.0, 1500.0, 9000.0, 10_000.0, 11_000.0];
        assert_eq!(tempo(&slow), None);
        assert_eq!(tempo(&[&slow[..], &[12_000.0]].concat()), Some(60));
        assert_eq!(tempo(&[5.0; 6]), None, "all at once");
    }
}
