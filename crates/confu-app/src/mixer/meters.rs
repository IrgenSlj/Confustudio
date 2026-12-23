//! The strips' lights: how loud each channel, return and the output is
//! after its fader, from the engine's reports. A light goes up at once
//! and falls slowly, the loudest one holds a moment, and a clip stays
//! until it is cleared. Never saved, never an edit.

use confu_engine::status::{PLAYING, Status};
use confu_song::{BlockId, Project, Slot, slot_of};

/// The lights under the clip light.
pub const LEVELS: usize = 12;
/// How fast a level falls: 20 dB in 1.7 s, as programme meters do.
const FALL_DB_PER_S: f32 = 20.0 / 1.7;
/// How long the loudest light holds, in milliseconds.
const HOLD_MS: f64 = 2000.0;
/// What is quieter is silent.
const SILENT: f32 = 1e-6;

/// What a strip's lights listen to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A channel of a block that measures its own.
    Channel(BlockId, u8),
    /// What the engine puts out.
    Output,
}

#[derive(Clone, Copy, Debug, Default)]
struct Meter {
    level: f32,
    hold: f32,
    /// When the held light lets go.
    until: f64,
    /// The engine's count of clips at its last report, 0 for none.
    clips: u8,
    clipped: bool,
}

impl Meter {
    /// Takes a report: the loudest sample since the last one, and how many
    /// reports have clipped.
    fn hear(&mut self, (peak, clips): (f32, u8), fall: f32, now_ms: f64) {
        let peak = if peak.is_finite() { peak } else { 1.0 };
        let fallen = self.level * fall;
        self.level = peak.max(if fallen < SILENT { 0.0 } else { fallen });
        if peak >= self.hold {
            (self.hold, self.until) = (peak, now_ms + HOLD_MS);
        } else if now_ms >= self.until {
            self.hold = self.level;
        }
        self.clipped |= clips != 0 && clips != self.clips;
        self.clips = clips;
    }

    fn rests(&self) -> bool {
        self.level == 0.0 && self.hold == 0.0 && self.clips == 0 && !self.clipped
    }
}

/// Every meter that shows something.
#[derive(Default)]
pub struct Meters {
    meters: Vec<(Source, Meter)>,
    /// When the last report came.
    at: f64,
    playing: bool,
}

impl Meters {
    /// The engine's report on `project`, which came at `now_ms`. Play
    /// clears the clip lights.
    pub fn hear(&mut self, project: &Project, status: &Status, now_ms: f64) {
        let playing = status.flags & PLAYING != 0;
        if playing && !self.playing {
            self.clear();
        }
        self.playing = playing;
        let seconds = (now_ms - self.at).max(0.0) / 1000.0;
        let fall = 10.0_f32.powf(-FALL_DB_PER_S * seconds as f32 / 20.0);
        self.at = now_ms;

        // The blocks whose channels are strips, by their engine slots.
        let mut blocks = vec![Slot::MIXER, project.topology().bus];
        blocks.extend(project.topology().groups.iter().map(|g| g.strip.id));
        let slots: Vec<_> = blocks
            .iter()
            .map(|&block| slot_of(project, block))
            .collect();
        let levels = status.levels.as_slice().iter().filter_map(|at| {
            let slot = Some(u32::from(at.slot));
            let block = slots.iter().position(|s| *s == slot)?;
            let source = Source::Channel(blocks[block], at.channel);
            Some((source, (at.peak, at.clips)))
        });
        let output = (status.peak[0].max(status.peak[1]), status.clips);
        let heard = || levels.clone().chain([(Source::Output, output)]);
        for (source, _) in heard() {
            if !self.meters.iter().any(|(s, _)| *s == source) {
                self.meters.push((source, Meter::default()));
            }
        }
        for (source, meter) in &mut self.meters {
            let report = heard().find(|(s, _)| s == source);
            meter.hear(report.map_or((0.0, 0), |(_, r)| r), fall, now_ms);
        }
        self.meters.retain(|(_, meter)| !meter.rests());
    }

    /// Puts every clip light out: whether one was on.
    pub fn clear(&mut self) -> bool {
        let was = self.clipped();
        for (_, meter) in &mut self.meters {
            meter.clipped = false;
        }
        was
    }

    /// Whether a clip light is on.
    pub fn clipped(&self) -> bool {
        self.meters.iter().any(|(_, meter)| meter.clipped)
    }

    /// Whether a level shows, so that a report that never comes has to put
    /// it out.
    pub fn sounds(&self) -> bool {
        self.meters.iter().any(|(_, meter)| meter.hold > 0.0)
    }

    /// How loud `source` is now, as a gain.
    pub fn peak(&self, source: Source) -> f32 {
        let meter = self.meters.iter().find(|(s, _)| *s == source);
        meter.map_or(0.0, |(_, meter)| meter.level)
    }

    /// The lights of `source`. Those of an engine that no longer reports
    /// are out, but for the clip's.
    pub fn of(&self, source: Source, reports: bool) -> Lights {
        let meter = self.meters.iter().find(|(s, _)| *s == source);
        let meter = meter.map(|(_, meter)| *meter).unwrap_or_default();
        let shown = |gain: f32| if reports { place(gain) } else { 0.0 };
        Lights {
            level: shown(meter.level),
            hold: shown(meter.hold),
            clip: meter.clipped,
        }
    }
}

/// A strip's lights: the level and the held one from 0 at the foot to 1
/// at 0 dBFS, the loudest a file or a converter takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lights {
    level: f32,
    hold: f32,
    /// The clip light, over the others.
    pub clip: bool,
}

impl Lights {
    /// Whether level light `n`, from 1 at the foot to [`LEVELS`], is on.
    pub fn on(self, n: usize) -> bool {
        let reach = |at: f32| at * LEVELS as f32 + 1e-3;
        reach(self.level) >= n as f32 || reach(self.hold) as usize == n
    }
}

/// Whether light `n` is over -6 dBFS, where a mix runs out of room.
pub fn warns(n: usize) -> bool {
    n as f32 / LEVELS as f32 > scale(-6.0)
}

/// Whether light `n` is the one nearest -18 dBFS, the level to mix at.
pub fn aims(n: usize) -> bool {
    (scale(-18.0) * LEVELS as f32).round() as usize == n
}

/// Where a level's light is, from its gain.
fn place(gain: f32) -> f32 {
    if gain > 0.0 {
        scale(20.0 * gain.log10())
    } else {
        0.0
    }
}

/// The scale: the top 12 dB take 40 % of it, the next 18 dB 35 % and the
/// 30 below them the rest, so most of the lights are where one mixes.
fn scale(db: f32) -> f32 {
    if db >= -12.0 {
        0.6 + 0.4 * (1.0 + db.min(0.0) / 12.0)
    } else if db >= -30.0 {
        0.25 + 0.35 * (1.0 + (db + 12.0) / 18.0)
    } else {
        (0.25 * (1.0 + (db + 30.0) / 30.0)).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KICK: Source = Source::Channel(Slot::MIXER, 0);

    /// The meters after `reports` of the kick's channel: its peak in dBFS,
    /// its count of clips, and when each came.
    fn heard(reports: &[(f32, u8, f64)]) -> Meters {
        let project = Project::legacy_factory();
        let slot = slot_of(&project, Slot::MIXER).expect("a mixer") as u16;
        let mut meters = Meters::default();
        for &(db, clips, at) in reports {
            let mut status = Status::default();
            let peak = 10.0_f32.powf(db / 20.0);
            assert!(status.levels.push(confu_engine::status::Level {
                slot,
                channel: 0,
                clips,
                peak,
            }));
            meters.hear(&project, &status, at);
        }
        meters
    }

    fn lit(meters: &Meters) -> Vec<usize> {
        let lights = meters.of(KICK, true);
        (1..=LEVELS).filter(|&n| lights.on(n)).collect()
    }

    #[test]
    fn the_lights_follow_the_scale() {
        let top = |db| lit(&heard(&[(db, 0, 0.0)])).len();
        let at = [0.0, -3.0, -6.0, -12.0, -18.0, -30.0, -60.0];
        assert_eq!(at.map(top), [12, 10, 9, 7, 5, 3, 0]);
        let of = |test: fn(usize) -> bool| (1..=LEVELS).filter(|&n| test(n)).collect::<Vec<_>>();
        assert_eq!((of(warns), of(aims)), (vec![10, 11, 12], vec![6]));
    }

    #[test]
    fn a_level_falls_and_its_loudest_light_holds_a_moment() {
        let quiet = f32::NEG_INFINITY;
        let mut reports = vec![(-6.0, 0, 0.0), (quiet, 0, 1700.0)];
        let nine = (1..=9).collect::<Vec<_>>();
        assert_eq!(lit(&heard(&reports[..1])), nine);
        // 20 dB down after 1.7 s, at -26 dBFS, the ninth still held.
        assert_eq!(lit(&heard(&reports)), [1, 2, 3, 9]);
        reports.push((quiet, 0, 2000.0));
        assert_eq!(lit(&heard(&reports)), [1, 2, 3], "let go after 2 s");
        reports.push((quiet, 0, 60_000.0));
        assert!(heard(&reports).meters.is_empty(), "nothing kept");
    }

    #[test]
    fn a_clip_light_stays_until_it_is_cleared() {
        let mut meters = heard(&[(1.0, 1, 0.0), (-60.0, 1, 5000.0)]);
        assert!(meters.of(KICK, true).clip);
        assert!(meters.of(KICK, false).clip, "with the engine stopped");
        assert!(!meters.of(Source::Output, true).clip);
        assert!(meters.clear() && !meters.clipped() && !meters.clear());
        let again = heard(&[(1.0, 1, 0.0), (-60.0, 0, 1.0), (1.0, 1, 2.0)]);
        assert!(again.clipped(), "a new engine counts from none");
    }

    #[test]
    fn play_clears_the_clip_lights_and_stop_does_not() {
        let project = Project::legacy_factory();
        let mut meters = Meters::default();
        let mut hear = |flags, clips| {
            let status = Status {
                flags,
                clips,
                ..Status::default()
            };
            meters.hear(&project, &status, 0.0);
            meters.clipped()
        };
        assert!(hear(PLAYING, 1) && hear(0, 1));
        assert!(!hear(PLAYING, 1), "play clears it");
        assert!(hear(PLAYING, 2), "and a new clip lights it");
    }
}
