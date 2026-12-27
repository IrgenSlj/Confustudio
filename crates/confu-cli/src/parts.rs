//! Master and source measurements on the same timeline as export.

use std::ops::Range;

use confu_json::Value;
use confu_render::Mixdown;
use confu_render::loudness::{Meter, Reading};
use confu_sdk::TapPoint;
use confu_song::{Project, Stem, Tap};

use crate::jobs::tenths;

/// One aligned stereo signal, of which only a window is measured.
pub(crate) struct Signal {
    meter: Box<Meter>,
    peak: f32,
    squares: f64,
    heard: usize,
    measured: usize,
}

impl Signal {
    pub(crate) fn new(rate: f64) -> Self {
        Self {
            meter: Box::new(Meter::new(rate)),
            peak: 0.0,
            squares: 0.0,
            heard: 0,
            measured: 0,
        }
    }

    pub(crate) fn hear(&mut self, left: &[f32], right: &[f32], window: &Range<usize>) {
        let start = self.heard.max(window.start);
        let end = (self.heard + left.len()).min(window.end);
        if start < end {
            let range = start - self.heard..end - self.heard;
            let (left, right) = (&left[range.clone()], &right[range]);
            self.meter.process(left, right);
            self.measured += left.len();
            for x in left.iter().chain(right) {
                self.peak = self.peak.max(x.abs());
                self.squares += f64::from(*x) * f64::from(*x);
            }
        }
        self.heard += left.len();
    }

    fn peak_db(&self) -> f64 {
        20.0 * f64::from(self.peak.max(1e-10)).log10()
    }

    fn loudness(&self, reading: Reading) -> (Value, Value) {
        let (value, status) = match reading {
            Reading::Measured(value) => (tenths(value), "measured"),
            Reading::InsufficientWindow => (Value::Null, "insufficient_window"),
            Reading::BelowGate if self.peak == 0.0 => (Value::Null, "silence"),
            Reading::BelowGate => (Value::Null, "below_gate"),
        };
        (value, Value::from(status))
    }

    pub(crate) fn report(&self) -> [(&'static str, Value); 8] {
        let (integrated, integrated_status) = self.loudness(self.meter.integrated_reading());
        let (short, short_status) = self.loudness(self.meter.max_short_term_reading());
        let (range, range_status) = self.loudness(self.meter.range_reading());
        let mean = self.squares / (2 * self.measured).max(1) as f64;
        let rms = 10.0 * mean.max(1e-20).log10();
        [
            ("integratedLufs", integrated),
            ("maxShortTermLufs", short),
            ("rangeLu", range),
            (
                "loudnessStatus",
                object([
                    ("integratedLufs", integrated_status),
                    ("maxShortTermLufs", short_status),
                    ("rangeLu", range_status),
                ]),
            ),
            ("truePeakDb", tenths(self.meter.true_peak())),
            ("peakDb", tenths(self.peak_db())),
            ("rmsDb", tenths(rms)),
            ("crestDb", tenths(self.peak_db() - rms)),
        ]
    }
}

/// Same taps and order as the exported stems, with each source listed once.
pub(crate) struct Parts {
    pub(crate) points: Vec<TapPoint>,
    sources: Vec<(Stem, Signal)>,
}

impl Parts {
    pub(crate) fn of(project: &Project, rate: f64) -> Self {
        let (points, sources) = project
            .stems()
            .into_iter()
            .filter_map(|stem| Some((stem.tap.point(project)?, (stem, Signal::new(rate)))))
            .unzip();
        Self { points, sources }
    }

    pub(crate) fn hear(&mut self, mix: &Mixdown, window: &Range<usize>) {
        for (index, (_, signal)) in self.sources.iter_mut().enumerate() {
            if let Some([left, right]) = mix.stem(index) {
                signal.hear(left, right, window);
            }
        }
    }

    pub(crate) fn levels(&self, project: &Project) -> Value {
        let topology = project.topology();
        Value::Array(
            self.sources
                .iter()
                .map(|(stem, signal)| {
                    let (tap, index) = match stem.tap {
                        Tap::Post(channel) => ("post", channel),
                        Tap::Group(group) => ("group", group),
                        Tap::Return(send) => ("return", send),
                        _ => unreachable!("stems are post-fader channels, groups and returns"),
                    };
                    let tracks = project
                        .tracks()
                        .iter()
                        .filter(|track| {
                            let Some(voice) = topology.voice(track.target) else {
                                return false;
                            };
                            match stem.tap {
                                Tap::Post(channel) => voice.channel == channel,
                                Tap::Group(group) => {
                                    voice.group == Some(topology.groups[group].strip.id)
                                }
                                _ => false,
                            }
                        })
                        .map(|track| {
                            object([
                                ("track", Value::from(f64::from(track.seq))),
                                ("name", Value::from(track.name.as_str())),
                            ])
                        })
                        .collect();
                    let (integrated, status) = signal.loudness(signal.meter.integrated_reading());
                    object([
                        ("tap", Value::from(tap)),
                        ("index", Value::from(index as f64)),
                        ("name", Value::from(stem.name.as_str())),
                        ("tracks", Value::Array(tracks)),
                        ("integratedLufs", integrated),
                        ("integratedLufsStatus", status),
                        ("peakDb", tenths(signal.peak_db())),
                    ])
                })
                .collect(),
        )
    }
}

fn object<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Object(fields.map(|(key, value)| (key.to_string(), value)).into())
}
