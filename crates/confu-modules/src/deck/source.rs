//! What a deck plays: a recording that is resident, or one that comes in
//! pages while it plays.

use std::sync::Arc;

use confu_assets::pages::Pages;
use confu_assets::{Header, Sample};
use confu_dsp::smooth::LinearRamp;

use super::playhead::{along, whole};

pub(super) enum Source {
    Whole(Arc<Sample>),
    Paged(Box<Pages>),
}

impl Source {
    pub fn header(&self) -> Header {
        match self {
            Self::Whole(sample) => sample.header(),
            Self::Paged(pages) => pages.header(),
        }
    }

    /// Whether what a head at `at` reads is there.
    pub fn has(&self, at: u64) -> bool {
        match self {
            Self::Whole(_) => true,
            Self::Paged(pages) => pages.has(pages.page(whole(at))),
        }
    }

    /// The gate of a head at `at` that will have gone `ahead` when a fade is
    /// over: closed by the time it comes to a page that is not there, and
    /// opening once the page is. A loop's turn does not spare it the page past
    /// its end, which the head left there fades out on.
    pub fn opens(&self, gate: &mut LinearRamp, at: u64, ahead: i64, end: u64) -> f32 {
        if let Self::Whole(_) = self {
            return 1.0;
        }
        let here = self.has(at);
        if !here {
            gate.reset(0.0);
        }
        let open = here && self.has(along(at, ahead, end));
        gate.set_target(if open { 1.0 } else { 0.0 });
        gate.tick()
    }

    /// What a head at `at` reads, and where in it that is; none while it is
    /// not there.
    pub fn around(&self, at: u64) -> Option<([&[f32]; 2], u64)> {
        match self {
            Self::Whole(sample) => Some(([sample.channel(0), sample.channel(1)], at)),
            Self::Paged(pages) => {
                let (pcm, frame) = pages.around(whole(at))?;
                Some((pcm, u64::from(frame) << 32 | u64::from(at as u32)))
            }
        }
    }
}
