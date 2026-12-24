//! How loud each track is in the mix: its channel after its fader, pan and
//! mute, measured beside the whole.

use confu_json::Value;
use confu_render::Mixdown;
use confu_render::loudness::Meter;
use confu_sdk::TapPoint;
use confu_song::{Project, Tap, Track};

use crate::jobs::tenths;

/// The channels that tracks play on, and what was heard of each.
pub(crate) struct Parts {
    channels: Vec<usize>,
    /// Where the engine keeps each, in the same order.
    pub(crate) points: Vec<TapPoint>,
    heard: Vec<(Box<Meter>, f32)>,
}

impl Parts {
    pub(crate) fn of(project: &Project, sample_rate: f64) -> Self {
        let mut channels: Vec<_> = (project.tracks().iter())
            .filter_map(|track| channel(project, track))
            .collect();
        channels.sort_unstable();
        channels.dedup();
        let (channels, points): (Vec<_>, Vec<_>) = (channels.into_iter())
            .filter_map(|channel| Some((channel, Tap::Post(channel).point(project)?)))
            .unzip();
        let heard = (channels.iter())
            .map(|_| (Box::new(Meter::new(sample_rate)), 0.0))
            .collect();
        Self {
            channels,
            points,
            heard,
        }
    }

    /// Takes in what each channel played in the last stretch of `mix`.
    pub(crate) fn hear(&mut self, mix: &Mixdown) {
        for (i, (meter, peak)) in self.heard.iter_mut().enumerate() {
            if let Some(sound) = mix.tapped(i) {
                meter.process(sound.left, sound.right);
                *peak = (sound.left.iter().chain(sound.right)).fold(*peak, |p, x| p.max(x.abs()));
            }
        }
    }

    /// Each track's level. Tracks on one channel have one level.
    pub(crate) fn levels(&self, project: &Project) -> Value {
        let level = |track: &Track| {
            let channel = channel(project, track)?;
            let (meter, peak) = &self.heard[self.channels.binary_search(&channel).ok()?];
            let peak = 20.0 * f64::from(peak.max(1e-10)).log10();
            let fields = [
                ("track", Value::from(f64::from(track.seq))),
                ("name", Value::from(track.name.as_str())),
                ("integratedLufs", tenths(meter.integrated())),
                ("peakDb", tenths(peak)),
            ];
            Some(Value::Object(
                fields.map(|(name, value)| (name.to_string(), value)).into(),
            ))
        };
        Value::Array(project.tracks().iter().filter_map(level).collect())
    }
}

/// The mixer channel `track` plays on.
fn channel(project: &Project, track: &Track) -> Option<usize> {
    (project.topology().voice(track.target)).map(|voice| voice.channel)
}
