//! Parameter modulation: automation lanes and LFOs, evaluated against the
//! transport's musical time.
//!
//! - A **lane** is a breakpoint curve over a span of ticks (a track's loop):
//!   it sets the param's normalized value. A step lock on the same param wins
//!   while it holds, as the more specific edit.
//! - An **LFO** adds `depth × shape(phase)` to the normalized value. Its
//!   phase comes from ticks: free-running from the song start, restarted each
//!   bar, or restarted by each note the slot receives.
//!
//! Values are re-evaluated every [`RATE`] samples on absolute engine frames
//! (and when a slot is loaded), then handed to the module as params, so its
//! own smoothers interpolate between them. Evaluation points never depend on
//! where blocks begin, so renders are identical at any block size. Only
//! arithmetic, no transcendental math, so native and WASM agree bit for bit.

use confu_sdk::{ModuleDescriptor, PPQ, Transport};

/// Samples between evaluations.
pub const RATE: u64 = 32;
/// Most breakpoints in a lane or an LFO shape.
pub const MAX_POINTS: usize = 64;
/// Most LFOs on one param.
pub const MAX_LFOS: usize = 4;

/// A breakpoint. `tension` bends the segment that starts here: 0 is a
/// straight line, toward 1 it rises late, toward -1 it rises early.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// Lane: ticks from the span start. Shape: phase, `0..1`.
    pub at: f64,
    /// Lane: normalized value, `0..1`. Shape: `-1..1`.
    pub value: f32,
    /// `-1..1`.
    pub tension: f32,
}

/// What restarts an LFO's phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retrigger {
    /// Runs from the song's start.
    Free,
    /// Restarts on every bar line.
    Bar,
    /// Restarts on every note the slot receives.
    Note,
}

/// A breakpoint lane over a loop.
#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    /// Loop length in ticks.
    pub span: f64,
    /// Sorted by `at`, within `0..span`.
    pub points: Vec<Point>,
}

/// A low-frequency oscillator drawn as a cyclic shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Lfo {
    /// One cycle, in ticks.
    pub period: f64,
    /// Normalized amount, `-1..1`.
    pub depth: f32,
    /// Start phase, `0..1`.
    pub phase: f64,
    /// What restarts the phase.
    pub retrigger: Retrigger,
    /// One cycle, sorted by `at` within `0..1`; wraps from the last point to
    /// the first.
    pub shape: Vec<Point>,
}

/// Everything modulating one param of a slot.
#[derive(Clone, Debug, PartialEq)]
pub struct Modulation {
    /// Param index in the module's descriptor.
    pub param: usize,
    /// Sets the value, when present.
    pub lane: Option<Lane>,
    /// Add to the value.
    pub lfos: Vec<Lfo>,
}

impl Modulation {
    /// Checks ranges and ordering, so evaluation can trust the data.
    pub fn check(&self, descriptor: &ModuleDescriptor) -> Result<(), String> {
        let name = descriptor
            .params
            .get(self.param)
            .map(|p| p.id)
            .ok_or_else(|| format!("{} has no param {}", descriptor.id, self.param))?;
        let sorted = |points: &[Point], end: f64, lo: f32| {
            points.len() <= MAX_POINTS
                && points.iter().all(|p| {
                    p.at.is_finite()
                        && (0.0..end).contains(&p.at)
                        && (lo..=1.0).contains(&p.value)
                        && (-1.0..=1.0).contains(&p.tension)
                })
                && points.windows(2).all(|w| w[0].at < w[1].at)
        };
        if let Some(lane) = &self.lane {
            // A span of zero or less has no room for a point.
            let valid = lane.span.is_finite()
                && !lane.points.is_empty()
                && sorted(&lane.points, lane.span, 0.0);
            if !valid {
                return Err(format!("lane on `{name}` is malformed"));
            }
        }
        if self.lfos.len() > MAX_LFOS {
            return Err(format!("`{name}` has more than {MAX_LFOS} LFOs"));
        }
        for lfo in &self.lfos {
            let valid = lfo.period.is_finite()
                && lfo.period > 0.0
                && (-1.0..=1.0).contains(&lfo.depth)
                && (0.0..1.0).contains(&lfo.phase)
                && !lfo.shape.is_empty()
                && sorted(&lfo.shape, 1.0, -1.0);
            if !valid {
                return Err(format!("LFO on `{name}` is malformed"));
            }
        }
        Ok(())
    }
}

/// `x` modulo `m`, in `0..m`.
fn wrap(x: f64, m: f64) -> f64 {
    let r = x - (x / m).floor() * m;
    if r >= m || r < 0.0 { 0.0 } else { r }
}

/// Schlick's bias: a tension curve from multiplies and one divide, so it is
/// exact everywhere. `u` in `0..1`; tension 0 returns `u`.
fn bend(u: f32, tension: f32) -> f32 {
    if tension == 0.0 {
        return u;
    }
    let b = (0.5 - 0.48 * tension).clamp(0.02, 0.98);
    u / ((1.0 / b - 2.0) * (1.0 - u) + 1.0)
}

fn segment(from: Point, to_value: f32, u: f64) -> f32 {
    let t = bend(u as f32, from.tension);
    from.value + (to_value - from.value) * t
}

impl Lane {
    /// The lane's value at `tick`: holds the first value before the first
    /// point and the last value after the last one.
    pub fn at(&self, tick: f64) -> f32 {
        let x = wrap(tick, self.span);
        let points = &self.points;
        let next = points.partition_point(|p| p.at <= x);
        if next == 0 {
            return points[0].value;
        }
        let from = points[next - 1];
        match points.get(next) {
            None => from.value,
            Some(to) => segment(from, to.value, (x - from.at) / (to.at - from.at)),
        }
    }
}

impl Lfo {
    /// The shape's value at phase `p` (`0..1`), wrapping last → first.
    pub fn shape_at(&self, p: f64) -> f32 {
        let shape = &self.shape;
        let next = shape.partition_point(|q| q.at <= p);
        let (from, to, span_end) = if next == 0 {
            // Before the first point: the wrap segment from the last point.
            let last = shape[shape.len() - 1];
            (
                Point {
                    at: last.at - 1.0,
                    ..last
                },
                shape[0],
                shape[0].at,
            )
        } else if next == shape.len() {
            let first = shape[0];
            (shape[next - 1], first, first.at + 1.0)
        } else {
            (shape[next - 1], shape[next], shape[next].at)
        };
        // Checked points are strictly sorted in `0..1`, so even the wrap
        // segments are wider than zero.
        segment(from, to.value, (p - from.at) / (span_end - from.at))
    }

    /// Phase at `tick`, given the tick of the last note the slot received.
    pub fn phase_at(&self, tick: f64, note: f64) -> f64 {
        let origin = match self.retrigger {
            Retrigger::Free => 0.0,
            Retrigger::Bar => tick - wrap(tick, 4.0 * PPQ),
            Retrigger::Note => note,
        };
        wrap((tick - origin) / self.period + self.phase, 1.0)
    }
}

/// One modulated param in a running slot: the spec and its held values.
#[derive(Clone, Debug)]
pub struct Live {
    /// What modulates the param.
    pub spec: Modulation,
    /// Lane value from the last evaluation, if the param has a lane.
    lane: Option<f32>,
    /// Sum of the LFOs from the last evaluation.
    lfo: f32,
    /// The value the module saw last, for the display.
    pub shown: f32,
}

impl Live {
    /// Not yet evaluated: passes values through until [`Live::evaluate`].
    pub fn new(spec: Modulation) -> Self {
        Self {
            spec,
            lane: None,
            lfo: 0.0,
            shown: f32::NAN,
        }
    }

    /// Evaluates at `tick`; `note` is the tick of the slot's last note-on.
    pub fn evaluate(&mut self, tick: f64, note: f64) {
        self.lane = self.spec.lane.as_ref().map(|lane| lane.at(tick));
        self.lfo = self
            .spec
            .lfos
            .iter()
            .map(|lfo| lfo.depth * lfo.shape_at(lfo.phase_at(tick, note)))
            .sum();
    }

    /// The value the module sees: `base` (the param, or the step lock when
    /// `locked`) with the lane and LFOs applied. Unmodulated values pass
    /// through untouched, bit for bit.
    pub fn apply(&self, descriptor: &ModuleDescriptor, base: f32, locked: bool) -> f32 {
        let lane = if locked { None } else { self.lane };
        if lane.is_none() && self.lfo == 0.0 {
            return base;
        }
        let Some(p) = descriptor.params.get(self.spec.param) else {
            return base;
        };
        let normalized = lane.unwrap_or_else(|| p.to_normalized(base)) + self.lfo;
        p.clamp(p.from_normalized(normalized.clamp(0.0, 1.0)))
    }
}

/// The tick a slot evaluates at: the playhead while playing, the parked
/// position while stopped.
pub fn tick_of(transport: &Transport, frame: u64) -> f64 {
    if transport.playing {
        transport.tick_at(frame)
    } else {
        transport.anchor_tick
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn point(at: f64, value: f32, tension: f32) -> Point {
        Point { at, value, tension }
    }

    #[test]
    fn wrap_stays_below_its_modulus() {
        // A tiny negative tick rounds up to the modulus itself.
        for (x, m) in [
            (-1e-300, 3840.0),
            (-1e-17, 1.0),
            (7680.0, 3840.0),
            (-0.25, 1.0),
        ] {
            let r = wrap(x, m);
            assert!((0.0..m).contains(&r), "{x} mod {m} = {r}");
        }
        assert_eq!(wrap(-0.25, 1.0), 0.75);
    }

    #[test]
    fn the_check_takes_every_edge_and_refuses_one_step_past() {
        use confu_sdk::ModuleFactory;
        let descriptor = confu_modules::MODULES
            .descriptors()
            .iter()
            .find(|d| !d.params.is_empty())
            .unwrap();
        // Every count, range and order at its limit.
        let points = |end: f64, lo: f32| -> Vec<Point> {
            (0..MAX_POINTS)
                .map(|i| {
                    let u = i as f32 / (MAX_POINTS - 1) as f32;
                    let at = end * i as f64 / MAX_POINTS as f64;
                    point(at, lo + (1.0 - lo) * u, 2.0 * u - 1.0)
                })
                .collect()
        };
        let lfo = |depth: f32| Lfo {
            period: 96.0,
            depth,
            phase: 0.0,
            retrigger: Retrigger::Free,
            shape: points(1.0, -1.0),
        };
        let edge = Modulation {
            param: descriptor.params.len() - 1,
            lane: Some(Lane {
                span: 3840.0,
                points: points(3840.0, 0.0),
            }),
            lfos: vec![lfo(-1.0), lfo(1.0), lfo(0.0), lfo(1.0)],
        };
        assert_eq!(edge.lfos.len(), MAX_LFOS);
        assert_eq!(edge.check(descriptor), Ok(()));
        type Break = (&'static str, fn(&mut Modulation));
        let past: [Break; 26] = [
            ("param", |m| m.param += 1),
            ("span zero", |m| m.lane.as_mut().unwrap().span = 0.0),
            ("span infinite", |m| {
                m.lane.as_mut().unwrap().span = f64::INFINITY
            }),
            ("no points", |m| m.lane.as_mut().unwrap().points.clear()),
            ("a point too many", |m| {
                let points = &mut m.lane.as_mut().unwrap().points;
                points.push(point(3839.5, 1.0, 0.0));
            }),
            ("at the end", |m| {
                m.lane.as_mut().unwrap().points[63].at = 3840.0
            }),
            ("before the start", |m| {
                m.lane.as_mut().unwrap().points[0].at = -1.0
            }),
            ("at NaN", |m| {
                m.lane.as_mut().unwrap().points[0].at = f64::NAN
            }),
            ("value below", |m| {
                m.lane.as_mut().unwrap().points[0].value = -0.01
            }),
            ("value above", |m| {
                m.lane.as_mut().unwrap().points[63].value = 1.01
            }),
            ("tension below", |m| {
                m.lane.as_mut().unwrap().points[0].tension = -1.01
            }),
            ("tension above", |m| {
                m.lane.as_mut().unwrap().points[63].tension = 1.01
            }),
            ("two at once", |m| {
                let points = &mut m.lane.as_mut().unwrap().points;
                points[1].at = points[0].at;
            }),
            ("an LFO too many", |m| m.lfos.push(m.lfos[0].clone())),
            ("period zero", |m| m.lfos[0].period = 0.0),
            ("period infinite", |m| m.lfos[0].period = f64::INFINITY),
            ("depth below", |m| m.lfos[0].depth = -1.01),
            ("depth above", |m| m.lfos[1].depth = 1.01),
            ("phase a cycle", |m| m.lfos[0].phase = 1.0),
            ("phase below", |m| m.lfos[0].phase = -0.01),
            ("no shape", |m| m.lfos[0].shape.clear()),
            ("shape below", |m| m.lfos[0].shape[0].value = -1.01),
            ("shape above", |m| m.lfos[0].shape[63].value = 1.01),
            ("shape at a cycle", |m| m.lfos[0].shape[63].at = 1.0),
            ("shape out of order", |m| m.lfos[0].shape.swap(0, 1)),
            ("a shape point too many", |m| {
                m.lfos[0].shape.push(point(0.999, 0.0, 0.0))
            }),
        ];
        for (name, break_it) in past {
            let mut m = edge.clone();
            break_it(&mut m);
            assert!(m.check(descriptor).is_err(), "{name}");
        }
    }

    #[test]
    fn a_lane_interpolates_holds_and_loops() {
        let lane = Lane {
            span: 3840.0,
            points: vec![point(960.0, 0.2, 0.0), point(1920.0, 0.8, 0.0)],
        };
        assert_eq!(lane.at(0.0), 0.2, "holds the first value before it");
        assert_eq!(lane.at(1440.0), 0.5);
        assert_eq!(lane.at(3000.0), 0.8, "holds the last value after it");
        assert_eq!(lane.at(3840.0 + 1440.0), 0.5, "loops over its span");
        // On a point's tick the lane reads the point itself, not the end of
        // the segment before it, which can round a step away.
        let lane = Lane {
            span: 3840.0,
            points: vec![
                point(0.0, 0.15, 0.0),
                point(960.0, 0.7, 0.0),
                point(1920.0, 0.15, 0.0),
            ],
        };
        assert_eq!(lane.at(960.0), 0.7);
    }

    #[test]
    fn tension_bends_without_moving_the_ends() {
        for t in [-1.0, -0.5, 0.5, 1.0] {
            assert_eq!(bend(0.0, t), 0.0);
            assert!((bend(1.0, t) - 1.0).abs() < 1e-6);
        }
        assert!(bend(0.5, 0.8) < 0.5, "positive tension rises late");
        assert!(bend(0.5, -0.8) > 0.5, "negative tension rises early");
        // The bias curve passes through its bias at the midpoint.
        for t in [-1.0, -0.25, 0.25, 1.0] {
            assert!((bend(0.5, t) - (0.5 - 0.48 * t)).abs() < 1e-6, "{t}");
        }
    }

    #[test]
    fn lfos_add_to_the_value_and_nothing_else_touches_it() {
        use confu_sdk::ModuleFactory;
        let osc = confu_modules::MODULES
            .descriptors()
            .iter()
            .find(|d| d.id == "confu.osc")
            .unwrap();
        let freq = &osc.params[0];
        let mut live = Live::new(Modulation {
            param: 0,
            lane: None,
            lfos: vec![Lfo {
                period: 3840.0,
                depth: 0.5,
                phase: 0.0,
                retrigger: Retrigger::Free,
                shape: vec![point(0.0, 0.5, 0.0)],
            }],
        });
        // Unmodulated, a value that a trip through the normalized range
        // would move keeps every bit.
        let base = 317.162_87;
        assert_ne!(freq.from_normalized(freq.to_normalized(base)), base);
        assert_eq!(live.apply(osc, base, false), base);
        // A quarter of the range up from the middle.
        live.evaluate(0.0, 0.0);
        let middle = freq.from_normalized(0.5);
        let want = freq.from_normalized(0.75);
        assert!((live.apply(osc, middle, false) - want).abs() < 1e-3 * want);
    }

    #[test]
    fn an_lfo_wraps_its_shape_and_follows_its_retrigger() {
        // A triangle: 0 → 1 → 0 → -1 → 0 over one bar.
        let lfo = |retrigger| Lfo {
            period: 3840.0,
            depth: 1.0,
            phase: 0.0,
            retrigger,
            shape: vec![
                point(0.0, 0.0, 0.0),
                point(0.25, 1.0, 0.0),
                point(0.75, -1.0, 0.0),
            ],
        };
        let free = lfo(Retrigger::Free);
        assert_eq!(free.shape_at(0.25), 1.0);
        assert_eq!(free.shape_at(0.5), 0.0);
        assert_eq!(
            free.shape_at(0.875),
            -0.5,
            "wraps from the last point to the first"
        );
        assert_eq!(free.phase_at(960.0, 0.0), 0.25);
        // Before a first point past phase 0, the wrap segment runs on.
        let late = Lfo {
            shape: vec![point(0.25, 1.0, 0.0), point(0.75, -1.0, 0.0)],
            ..lfo(Retrigger::Free)
        };
        assert_eq!(late.shape_at(0.0), 0.0);
        assert_eq!(late.shape_at(0.125), 0.5);
        // On a point the shape reads the point, not a rounded segment end.
        let step = Lfo {
            shape: vec![point(0.0, 0.15, 0.0), point(0.5, 0.7, 0.0)],
            ..lfo(Retrigger::Free)
        };
        assert_eq!(step.shape_at(0.5), 0.7);
        let ahead = Lfo {
            phase: 0.25,
            ..lfo(Retrigger::Free)
        };
        assert_eq!(ahead.phase_at(0.0, 0.0), 0.25, "the phase offset leads");
        // Depth scales the shape: half depth where the shape is at half.
        let mut live = Live::new(Modulation {
            param: 0,
            lane: None,
            lfos: vec![Lfo {
                depth: 0.5,
                ..lfo(Retrigger::Free)
            }],
        });
        live.evaluate(480.0, 0.0);
        assert_eq!(live.lfo, 0.25);
        let note = lfo(Retrigger::Note);
        assert_eq!(note.phase_at(1000.0, 1000.0), 0.0, "a note restarts it");
        let bar = lfo(Retrigger::Bar);
        assert_eq!(bar.phase_at(3840.0 + 960.0, 0.0), 0.25);
    }
}
