//! A control's travel, `0..=1`, and its value in its own unit, in double
//! precision: a curve is saved in units and played in travel, and what it
//! plays must not change by a bit on the way.

use alloc::format;

use confu_sdk::{Curve, FADER_LAW, FADER_OFF_DB, ParamDescriptor, Unit};

/// Fader travel where the law sits at unity.
const UNITY: f64 = 0.75;

/// `x` on the line through `law`'s points, read `from` one side `to` the
/// other.
fn along(x: f64, from: fn((f32, f32)) -> f32, to: fn((f32, f32)) -> f32) -> f64 {
    let ends = (FADER_LAW.windows(2))
        .find(|ends| x <= from(ends[1]).into())
        .unwrap_or(&FADER_LAW[FADER_LAW.len() - 2..]);
    let [x0, x1] = [ends[0], ends[1]].map(|p| f64::from(from(p)));
    let [y0, y1] = [ends[0], ends[1]].map(|p| f64::from(to(p)));
    y0 + (x - x0) / (x1 - x0) * (y1 - y0)
}

fn decibels(travel: f64) -> f64 {
    along(travel, |p| p.0, |p| p.1)
}

fn place(db: f64) -> f64 {
    along(db, |p| p.1, |p| p.0)
}

/// Where the control stands at `value`.
#[must_use]
pub fn travel(p: &ParamDescriptor, value: f64) -> f64 {
    let (min, max) = (f64::from(p.min), f64::from(p.max));
    let v = value.clamp(min, max);
    let travel = match p.curve {
        Curve::Linear | Curve::Stepped(_) => (v - min) / (max - min),
        Curve::Exponential => libm::log(v / min) / libm::log(max / min),
        Curve::Cubic => libm::cbrt((v - min) / (max - min)),
        Curve::Fader if p.unit == Unit::Db => place(v),
        Curve::Fader if v <= 0.0 => 0.0,
        Curve::Fader => place(20.0 * libm::log10(v / max)) / UNITY,
    };
    travel.clamp(0.0, 1.0)
}

/// The value of the control at `travel`.
#[must_use]
pub fn value(p: &ParamDescriptor, travel: f64) -> f64 {
    let (min, max) = (f64::from(p.min), f64::from(p.max));
    let t = travel.clamp(0.0, 1.0);
    let value = match p.curve {
        Curve::Linear => min + t * (max - min),
        Curve::Exponential => min * libm::pow(max / min, t),
        Curve::Cubic => min + t * t * t * (max - min),
        Curve::Fader if p.unit == Unit::Db => decibels(t),
        Curve::Fader => match decibels(t * UNITY) {
            db if db <= FADER_OFF_DB.into() => 0.0,
            db => max * libm::pow(10.0, db / 20.0),
        },
        Curve::Stepped(steps) => {
            let last = f64::from(steps.max(2) - 1);
            min + libm::round(t * last) / last * (max - min)
        }
    };
    value.clamp(min, max)
}

/// [`value`] with as few digits as still play the same: read back, its
/// travel is `travel` to the bit that the engine sees.
#[must_use]
pub fn plain(p: &ParamDescriptor, at: f64) -> f64 {
    let exact = value(p, at);
    let heard = travel(p, exact) as f32;
    (0..16)
        .filter_map(|digits| format!("{exact:.digits$e}").parse().ok())
        .filter(|&short: &f64| (p.min..=p.max).contains(&(short as f32)))
        .find(|&short| travel(p, short) as f32 == heard)
        .unwrap_or(exact)
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_sdk::ModuleFactory;

    /// Every control of every module, from end to end: a place saved in its
    /// unit comes back to the bit.
    #[test]
    fn automation_units_play_the_same_travel_to_the_bit() {
        let modules = &confu_modules::MODULES;
        let all = modules.descriptors().iter().flat_map(|d| d.params);
        let mut seen = 0;
        for p in all.filter(|p| p.max > p.min) {
            let steps = match p.curve {
                Curve::Stepped(steps) => u32::from(steps.max(2)) - 1,
                _ => 997,
            };
            for i in 0..=steps {
                let at = f64::from(i as f32 / steps as f32);
                let kept = plain(p, at);
                assert!((p.min..=p.max).contains(&(kept as f32)), "{}", p.id);
                assert_eq!(travel(p, kept) as f32, at as f32, "{} at {at}", p.id);
                // The same law as the knob's own.
                let own = f64::from(p.from_normalized(at as f32));
                let span = f64::from(p.max - p.min);
                assert!((kept - own).abs() <= span * 1e-5, "{}: {kept} {own}", p.id);
            }
            seen += 1;
        }
        assert!(seen > 700, "{seen} controls");
    }
}
