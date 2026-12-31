//! Parameter modulation: automation lanes, and the outputs of modulators,
//! evaluated against the transport's musical time.
//!
//! - A **lane** is a breakpoint curve over one pattern's loop, in steps from
//!   the loop's start: it sets the param's normalized value. The sequencer
//!   that plays the slot picks the lane by the pattern it plays and places it
//!   ([`confu_sdk::Module::loop_at`]), so a lane follows its pattern through
//!   switches, songs and rate changes. While the playing pattern has no lane,
//!   or its lane has let go, the param is left alone. A step lock on the same param wins while it
//!   holds, as the more specific edit, and so does the player's hand on the
//!   control: the lane waits till it is told to go on
//!   ([`crate::Engine::hand_param`]).
//! - A **source** adds `amount × output` to the normalized value: a control
//!   output of another slot, a modulator, which runs first in the same block.
//! - A **push** is the player's hand on the param, live and never saved: an
//!   offset added on top of the rest until it lets go ([`Pushes`]).
//!
//! Values are re-evaluated on the [`CONTROL_GRID`](confu_sdk::CONTROL_GRID)
//! (and when a slot is loaded), then handed to the module as params, so its
//! own smoothers interpolate between them. Evaluation points never depend on
//! where blocks begin, so renders are identical at any block size.

pub use confu_sdk::curve::Point;
use confu_sdk::curve::{drawn, held_at};
use confu_sdk::{ModuleDescriptor, Over, ParamDescriptor, Section};

/// Most breakpoints in a lane.
pub const MAX_POINTS: usize = 256;
/// Most sources on one param.
pub const MAX_SOURCES: usize = 8;
/// Most lanes on a param: one per section of the song and per pattern.
pub const MAX_LANES: usize = 2 * (u8::MAX as usize + 1);
/// Most params of a slot the player pushes at once.
pub const MAX_PUSHES: usize = 4;

/// A breakpoint lane over one pattern's loop, or a section of the song.
#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    /// The pattern it automates, or the section's row.
    pub pattern: u8,
    /// What it is drawn over.
    pub over: Over,
    /// The slot of the sequencer that picks and places it, if not the
    /// modulation's own: a mix has none, and follows a track of each pattern.
    pub seq: Option<usize>,
    /// The steps it goes round in, from the loop's start, if not the whole.
    pub every: Option<u8>,
    /// Sorted by `at`, at or after the loop's or the section's start.
    pub points: Vec<Point>,
}

/// A modulator's output, added to a param.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Source {
    /// The slot whose output it is.
    pub slot: usize,
    /// The control output.
    pub port: usize,
    /// How much of the param's range a full output moves it, `-1..1`.
    pub amount: f32,
}

/// Everything modulating one param of a slot.
#[derive(Clone, Debug, PartialEq)]
pub struct Modulation {
    /// Param index in the module's descriptor.
    pub param: usize,
    /// The slot of the sequencer that plays this one, which picks and places
    /// the lanes; needed by lanes that name none themselves.
    pub seq: Option<usize>,
    /// Set the value while their section or pattern plays: the sections'
    /// first, which play over the patterns', each sorted, at most one each.
    pub lanes: Vec<Lane>,
    /// Add to the value.
    pub sources: Vec<Source>,
}

impl Modulation {
    /// Checks ranges and ordering, so evaluation can trust the data.
    pub fn check(&self, descriptor: &ModuleDescriptor) -> Result<(), String> {
        let name = descriptor
            .params
            .get(self.param)
            .map(|p| p.id)
            .ok_or_else(|| format!("{} has no param {}", descriptor.id, self.param))?;
        if self.seq.is_none() && self.lanes.iter().any(|l| l.seq.is_none()) {
            return Err(format!("lanes on `{name}` have no sequencer"));
        }
        let place = |lane: &Lane| (lane.over != Over::Section, lane.pattern);
        if !self.lanes.windows(2).all(|w| place(&w[0]) < place(&w[1])) {
            return Err(format!(
                "lanes on `{name}` are not one per section and pattern in order"
            ));
        }
        for lane in &self.lanes {
            let some = (1..=MAX_POINTS).contains(&lane.points.len());
            if !some || lane.every == Some(0) || !drawn(&lane.points) {
                return Err(format!("lane on `{name}` is malformed"));
            }
        }
        if self.sources.len() > MAX_SOURCES {
            return Err(format!("`{name}` has more than {MAX_SOURCES} sources"));
        }
        let within = |s: &Source| (-1.0..=1.0).contains(&s.amount);
        if !self.sources.iter().all(within) {
            return Err(format!("a source of `{name}` is out of range"));
        }
        Ok(())
    }
}

impl Lane {
    /// The lane's value `x` steps into its loop: holds the first value
    /// before the first point and the last value after the last one, and none
    /// where a point has let go.
    pub fn at(&self, x: f64) -> Option<f32> {
        let x = self.every.map_or(x, |steps| x % f64::from(steps));
        held_at(&self.points, x)
    }
}

/// What modulates a param at one moment.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Now {
    /// The lane's value, if the playing pattern has one.
    lane: Option<f32>,
    /// Sum of the sources.
    added: f32,
}

/// One modulated param in a running slot: the spec and its held values.
#[derive(Clone, Debug)]
pub struct Live {
    /// What modulates the param.
    pub spec: Modulation,
    /// What the last evaluation gave.
    pub(crate) now: Now,
    /// The value the module saw last, for the display.
    pub shown: f32,
}

impl Live {
    /// Not yet evaluated: passes values through until evaluated.
    pub fn new(spec: Modulation) -> Self {
        Self {
            spec,
            now: Now::default(),
            shown: f32::NAN,
        }
    }

    /// What modulates the param: `place` is the pattern the sequencer in a
    /// slot plays and the steps since its loop began, `section` where it is in
    /// the song, `output` what a source puts out then.
    pub(crate) fn at(
        &self,
        place: impl Fn(usize) -> Option<(u8, f64)>,
        section: impl Fn(usize) -> Option<Section>,
        output: impl Fn(&Source) -> f32,
    ) -> Now {
        // Neighbouring lanes mostly share a sequencer: it is asked once.
        let (mut asked, mut sung) = ((None, None), (None, None));
        // Where a section's curve has let go, the pattern's plays on.
        let playing = self.spec.lanes.iter().find_map(|lane| {
            let seq = lane.seq.or(self.spec.seq);
            if lane.over != Over::Section && asked.0 != seq {
                asked = (seq, seq.and_then(&place));
            }
            if lane.over != Over::Pattern && sung.0 != seq {
                sung = (seq, seq.and_then(&section));
            }
            let (playing, x) = match (lane.over, sung.1) {
                (Over::Section, section) => section.map(|s: Section| (s.row, s.at))?,
                (Over::Shared, Some(s)) => (s.pattern, s.step),
                _ => asked.1?,
            };
            (playing == lane.pattern).then(|| lane.at(x)).flatten()
        });
        let sources = self.spec.sources.iter();
        Now {
            lane: playing,
            added: sources.map(|s| s.amount * output(s)).sum(),
        }
    }

    /// The value the module sees: `base` (the param or its step lock) with
    /// everything that modulates it applied, all but the lane when it
    /// `waits`, and `pushed` on top. Unmodulated values pass through
    /// untouched, bit for bit.
    pub fn apply(&self, descriptor: &ModuleDescriptor, base: f32, waits: bool, pushed: f32) -> f32 {
        self.moved(self.now, descriptor, base, waits, pushed)
    }

    /// [`Live::apply`] with what modulates it `now`.
    pub(crate) fn moved(
        &self,
        now: Now,
        descriptor: &ModuleDescriptor,
        base: f32,
        waits: bool,
        pushed: f32,
    ) -> f32 {
        let lane = if waits { None } else { now.lane };
        match descriptor.params.get(self.spec.param) {
            Some(p) => moved(p, base, lane, now.added + pushed),
            None => base,
        }
    }
}

/// `base`, or the `lane` that sets it, moved by `added` of the param's
/// range; `base` itself, bit for bit, when nothing does.
fn moved(p: &ParamDescriptor, base: f32, lane: Option<f32>, added: f32) -> f32 {
    if lane.is_none() && added == 0.0 {
        return base;
    }
    let normalized = lane.unwrap_or_else(|| p.to_normalized(base)) + added;
    p.clamp(p.from_normalized(normalized.clamp(0.0, 1.0)))
}

/// What the player's hands add to a slot's params now, by param index.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pushes([Option<(usize, f32)>; MAX_PUSHES]);

impl Pushes {
    /// Adds `offset` of its range, `-1..=1`, to `param` until told
    /// otherwise; 0 lets go. Returns false when [`MAX_PUSHES`] others are
    /// pushed or the offset is no number.
    pub fn set(&mut self, param: usize, offset: f32) -> bool {
        if offset.is_nan() {
            return false;
        }
        let holds = |p: &Option<(usize, f32)>| p.is_some_and(|(at, _)| at == param);
        let at =
            (self.0.iter().position(holds)).or_else(|| self.0.iter().position(Option::is_none));
        let push = (offset != 0.0).then(|| (param, offset.clamp(-1.0, 1.0)));
        match at {
            Some(at) => self.0[at] = push,
            None => return push.is_none(),
        }
        true
    }

    /// Whether nothing is pushed.
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }

    /// What `param` is pushed by.
    pub fn of(&self, param: usize) -> f32 {
        let mut pushes = self.0.iter().flatten();
        pushes.find(|p| p.0 == param).map_or(0.0, |p| p.1)
    }

    /// Moves the params in `effective` that none of `modulation` covers.
    pub fn apply(&self, descriptor: &ModuleDescriptor, modulation: &[Live], effective: &mut [f32]) {
        for &(k, offset) in self.0.iter().flatten() {
            if modulation.iter().all(|live| live.spec.param != k)
                && let (Some(p), Some(value)) = (descriptor.params.get(k), effective.get_mut(k))
            {
                *value = moved(p, *value, None, offset);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn point(at: f64, value: f32, tension: f32) -> Point {
        Point { at, value, tension }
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
        let lane = |pattern| Lane {
            pattern,
            over: Over::Pattern,
            seq: None,
            every: None,
            points: points(64.0, 0.0),
        };
        let edge = Modulation {
            param: descriptor.params.len() - 1,
            seq: Some(0),
            lanes: vec![lane(0), lane(u8::MAX)],
            sources: [-1.0, 1.0]
                .repeat(MAX_SOURCES / 2)
                .into_iter()
                .map(|amount| Source {
                    slot: 0,
                    port: 0,
                    amount,
                })
                .collect(),
        };
        assert_eq!(edge.check(descriptor), Ok(()));
        type Break = (&'static str, fn(&mut Modulation));
        let past: [Break; 17] = [
            ("param", |m| m.param += 1),
            ("lanes without a sequencer", |m| m.seq = None),
            ("two lanes on a pattern", |m| m.lanes[1].pattern = 0),
            ("lanes out of order", |m| m.lanes.swap(0, 1)),
            ("no points", |m| m.lanes[1].points.clear()),
            ("a point too many", |m| {
                m.lanes[1].points.push(point(63.5, 1.0, 0.0));
            }),
            ("at infinity", |m| m.lanes[1].points[63].at = f64::INFINITY),
            ("before the start", |m| m.lanes[1].points[0].at = -1.0),
            ("at NaN", |m| m.lanes[1].points[0].at = f64::NAN),
            ("value below", |m| m.lanes[1].points[0].value = -0.01),
            ("value above", |m| m.lanes[1].points[63].value = 1.01),
            ("tension below", |m| m.lanes[1].points[0].tension = -1.01),
            ("tension above", |m| m.lanes[1].points[63].tension = 1.01),
            ("two at once", |m| {
                let points = &mut m.lanes[1].points;
                points[1].at = points[0].at;
            }),
            ("a source too many", |m| m.sources.push(m.sources[0])),
            ("amount below", |m| m.sources[0].amount = -1.01),
            ("amount above", |m| m.sources[1].amount = 1.01),
        ];
        for (name, break_it) in past {
            let mut m = edge.clone();
            break_it(&mut m);
            assert!(m.check(descriptor).is_err(), "{name}");
        }
    }

    #[test]
    fn a_lane_interpolates_and_holds() {
        let lane = Lane {
            pattern: 0,
            over: Over::Pattern,
            seq: None,
            every: None,
            points: vec![point(4.0, 0.2, 0.0), point(8.0, 0.8, 0.0)],
        };
        assert_eq!(lane.at(0.0), Some(0.2), "holds the first value before it");
        assert_eq!(lane.at(6.0), Some(0.5));
        assert_eq!(lane.at(12.5), Some(0.8), "holds the last value after it");
        // On a point's step the lane reads the point itself, not the end of
        // the segment before it, which can round a step away.
        let lane = Lane {
            pattern: 0,
            over: Over::Pattern,
            seq: None,
            every: None,
            points: vec![
                point(0.0, 0.15, 0.0),
                point(4.0, 0.7, 0.0),
                point(8.0, 0.15, 0.0),
            ],
        };
        assert_eq!(lane.at(4.0), Some(0.7));
        // Round every six steps, it starts over.
        let round = Lane {
            every: Some(6),
            ..lane
        };
        for x in [0.0, 1.5, 4.0, 5.75] {
            assert_eq!(round.at(x + 6.0), round.at(x));
            assert_eq!(round.at(x + 60.0), round.at(x));
        }
        assert_ne!(round.at(8.0), Some(0.15), "past its end never plays");
    }

    #[test]
    fn pattern_c11_the_playing_pattern_picks_its_lane_and_others_pass_through() {
        use confu_sdk::ModuleFactory;
        let osc = confu_modules::MODULES
            .descriptors()
            .iter()
            .find(|d| d.id == "confu.osc")
            .unwrap();
        let level = osc.param_index("level").unwrap();
        let p = &osc.params[level];
        let flat = |pattern, value| Lane {
            pattern,
            over: Over::Pattern,
            seq: None,
            every: None,
            points: vec![point(0.0, value, 0.0)],
        };
        let mut live = Live::new(Modulation {
            param: level,
            seq: Some(0),
            lanes: vec![flat(2, 0.25), flat(9, 0.75), flat(200, 1.0)],
            sources: Vec::new(),
        });
        let base = p.from_normalized(0.5);
        for (place, want) in [
            (Some((2, 3.5)), Some(0.25)),
            (Some((9, 0.0)), Some(0.75)),
            (Some((200, 63.0)), Some(1.0)),
            (Some((3, 1.0)), None),
            (Some((0, 1.0)), None),
            (Some((255, 1.0)), None),
            (None, None),
        ] {
            live.now = live.at(|_| place, |_| None, |_| 0.0);
            let want = want.map_or(base, |v| p.clamp(p.from_normalized(v)));
            assert_eq!(live.apply(osc, base, false, 0.0), want, "{place:?}");
        }
        // A lock wins over the lane.
        live.now = live.at(|_| Some((2, 0.0)), |_| None, |_| 0.0);
        assert_eq!(live.apply(osc, base, true, 0.0), base);
    }

    /// A section's curve plays over its pattern's, which goes on where it
    /// lets go; a shared one follows the pattern the section gives.
    #[test]
    fn a_sections_lane_plays_over_the_patterns() {
        let lane = |over, pattern, points| Lane {
            pattern,
            over,
            seq: None,
            every: None,
            points,
        };
        let flat = |value| vec![point(0.0, value, 0.0)];
        let go = Point {
            tension: 3.0,
            ..point(8.0, 0.9, 0.0)
        };
        let live = |lanes| {
            Live::new(Modulation {
                param: 0,
                seq: Some(0),
                lanes,
                sources: Vec::new(),
            })
        };
        let section = |row, at| {
            Some(Section {
                row,
                at,
                pattern: 4,
                step: 0.0,
            })
        };
        let owned = live(vec![
            lane(Over::Section, 1, vec![point(0.0, 0.9, 0.0), go]),
            lane(Over::Pattern, 4, flat(0.1)),
            lane(Over::Pattern, 7, flat(0.2)),
        ]);
        let shared = live(vec![
            lane(Over::Shared, 4, flat(0.3)),
            lane(Over::Shared, 7, flat(0.4)),
        ]);
        let at = |live: &Live, section| live.at(|_| Some((7, 0.0)), |_| section, |_| 0.0).lane;
        assert_eq!(at(&owned, section(1, 2.0)), Some(0.9), "the section's");
        assert_eq!(at(&owned, section(1, 9.0)), Some(0.2), "it let go");
        assert_eq!(at(&owned, section(0, 2.0)), Some(0.2), "another section");
        assert_eq!(at(&owned, None), Some(0.2), "no song");
        assert_eq!(at(&shared, section(1, 2.0)), Some(0.3), "what it gives");
        assert_eq!(at(&shared, None), Some(0.4), "the sequencer's own");
    }

    #[test]
    fn sources_add_to_the_value_and_nothing_else_touches_it() {
        use confu_sdk::ModuleFactory;
        let osc = confu_modules::MODULES
            .descriptors()
            .iter()
            .find(|d| d.id == "confu.osc")
            .unwrap();
        let freq = &osc.params[0];
        let mut live = Live::new(Modulation {
            param: 0,
            seq: None,
            lanes: Vec::new(),
            sources: [(2, 0.5), (3, -0.25)]
                .map(|(slot, amount)| Source {
                    slot,
                    port: 0,
                    amount,
                })
                .to_vec(),
        });
        // Unmodulated, a value that a trip through the normalized range
        // would move keeps every bit.
        let base = 317.162_87;
        assert_ne!(freq.from_normalized(freq.to_normalized(base)), base);
        assert_eq!(live.apply(osc, base, false, 0.0), base);
        // Half of one full output less a quarter of the other: a quarter of
        // the range up from the middle.
        live.now = live.at(|_| None, |_| None, |_| 1.0);
        let middle = freq.from_normalized(0.5);
        let want = freq.from_normalized(0.75);
        assert!((live.apply(osc, middle, false, 0.0) - want).abs() < 1e-3 * want);
    }

    #[test]
    fn a_push_is_let_go_of_and_a_fifth_waits_for_room() {
        let mut pushes = Pushes::default();
        for k in 0..MAX_PUSHES {
            assert!(pushes.set(k, 0.25));
        }
        assert!(!pushes.set(MAX_PUSHES, 0.25), "no room");
        assert!(pushes.set(MAX_PUSHES, 0.0), "nothing to let go of");
        assert!(pushes.set(1, 7.0), "the same one again");
        assert_eq!((pushes.of(1), pushes.of(MAX_PUSHES)), (1.0, 0.0));
        assert!(!pushes.set(1, f32::NAN));
        assert_eq!(pushes.of(1), 1.0);
        assert!(pushes.set(1, 0.0) && pushes.set(MAX_PUSHES, -0.25));
        assert_eq!((pushes.of(1), pushes.of(MAX_PUSHES)), (0.0, -0.25));
        assert!(!pushes.is_empty());
        for k in 0..=MAX_PUSHES {
            assert!(pushes.set(k, 0.0));
        }
        assert!(pushes.is_empty());
    }

    /// Lanes that share a sequencer ask it once a time, whatever they are
    /// drawn over, and a param has room for one of every pattern and section.
    #[test]
    fn neighbouring_lanes_ask_their_sequencer_once() {
        use core::cell::Cell;
        let lane = |pattern, over| Lane {
            pattern,
            over,
            seq: None,
            every: None,
            points: vec![point(0.0, 0.5, 0.0)],
        };
        let asked = |over| {
            let live = Live::new(Modulation {
                param: 0,
                seq: Some(3),
                lanes: (0..4).map(|pattern| lane(pattern, over)).collect(),
                sources: Vec::new(),
            });
            let (places, sections) = (Cell::new(0), Cell::new(0));
            live.at(
                |seq| {
                    assert_eq!(seq, 3);
                    places.set(places.get() + 1);
                    None
                },
                |seq| {
                    assert_eq!(seq, 3);
                    sections.set(sections.get() + 1);
                    None
                },
                |_| 0.0,
            );
            (places.get(), sections.get())
        };
        assert_eq!(asked(Over::Pattern), (1, 0));
        assert_eq!(asked(Over::Section), (0, 1));
        assert_eq!(asked(Over::Shared), (1, 1));
        assert_eq!(MAX_LANES, 512, "one of each of 256 patterns and sections");
    }
}
