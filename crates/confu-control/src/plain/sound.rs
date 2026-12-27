//! `doc.sound`: controls set, moved or turned by name.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use confu_json::Value;
use confu_sdk::{Curve, Unit};
use confu_song::{Command, Project};

use super::dress::Sounds;
use super::strip::{Control, Place, Strip, strips};
use super::{Edit, REVISION, each, page, pick, text, words};
use crate::envelope::Params;
use crate::error::{Code, Error};
use crate::moves::drawn;

/// The ways to turn a control, and the share of its travel each moves.
pub(crate) const TURNS: [(&str, f32); 6] = [
    ("up a little", 0.04),
    ("up", 0.1),
    ("up a lot", 0.25),
    ("down a little", -0.04),
    ("down", -0.1),
    ("down a lot", -0.25),
];

/// The edit `doc.sound` asks for.
pub(crate) fn sound(project: &Project, params: &[(String, Value)]) -> Result<Edit, Error> {
    let p = Params::new(params, &["changes", REVISION])?;
    each(
        project,
        &p,
        &["track", "control", "to", "by", "turn"],
        change,
    )
}

fn change(project: &Project, p: &Params) -> Result<(Command, String), Error> {
    let strips = strips(project);
    let strip = strip(&strips, &Params::need("track", text(p, "track")?)?)?;
    let asked = Params::need("control", text(p, "control")?)?;
    let ways = [text(p, "to")?, text(p, "by")?, text(p, "turn")?];
    if let Some(sounds) = Sounds::of(project, strip).filter(|s| s.called(&asked)) {
        let to = Params::need("to", ways[0].clone())?;
        return sounds.set(strip, &to);
    }
    let control = control(strip, &asked)?;
    let value = match &ways {
        [Some(to), None, None] => set(control, to),
        [None, Some(_), None] | [None, None, Some(_)] if matches!(control.place, Place::On(_)) => {
            Err(knobs(strip, control))
        }
        [None, Some(by), None] => moved(control, by),
        [None, None, Some(turn)] => turned(control, turn),
        _ => Err(format!(
            "Say one of `to`, `by` and `turn`. {} is at {} ({}).",
            control.name,
            control.say(control.value),
            control.range()
        )),
    };
    let value = value.map_err(|message| Error::new(Code::OutOfRange, message).at("control"))?;
    Ok((
        control.set(value),
        said(project, &strips, strip, control, value),
    ))
}

/// What there is to turn on the effect that `switch` turns on and off.
fn knobs(strip: &Strip, switch: &Control) -> String {
    let own = strip.controls.iter().filter(|c| {
        matches!((switch.place, c.place), (Place::On(a), Place::Param(b)) if a == b) && !c.rest
    });
    let own: Vec<String> = own
        .map(|c| match c.turned {
            Some((up, _)) => format!("{} (up: {up})", c.name),
            None => c.name.clone(),
        })
        .collect();
    format!(
        "{} is only on or off. Turn one of its own controls: {}.",
        switch.name,
        own.join(", ")
    )
}

/// The strip called `asked`; a group or a return also without that word.
pub(super) fn strip<'a>(strips: &'a [Strip], asked: &str) -> Result<&'a Strip, Error> {
    let names: Vec<String> = strips.iter().map(|s| s.name.clone()).collect();
    let short = |name: &str| {
        let name = name
            .strip_suffix(" group")
            .or_else(|| name.strip_suffix(" return"));
        name.is_some_and(|n| n.eq_ignore_ascii_case(asked.trim()))
    };
    match pick("track", &names, asked) {
        Ok(at) => Ok(&strips[at]),
        Err(e) => strips.iter().find(|s| short(&s.name)).ok_or(e),
    }
}

/// The control of `strip` a caller means by `asked`: by its name, by what
/// people call it, by its ID, or by the words only its name holds.
fn control<'a>(strip: &'a Strip, asked: &str) -> Result<&'a Control, Error> {
    let word = asked.trim().trim_matches(['"', '`', '\'']).to_lowercase();
    let named = |name: &str| (strip.controls.iter()).find(|c| c.name.eq_ignore_ascii_case(name));
    let by_id = || (strip.controls.iter()).find(|c| words::bare(c.is.id) == word);
    let holds = |c: &&Control| {
        let name = c.name.to_lowercase();
        !word.is_empty() && word.split_whitespace().all(|w| name.contains(w))
    };
    let found = named(&word)
        .or_else(|| words::called(&word).iter().find_map(|name| named(name)))
        .or_else(by_id);
    if let Some(found) = found {
        return Ok(found);
    }
    let near: Vec<&Control> = strip.controls.iter().filter(holds).collect();
    if let [one] = near[..] {
        return Ok(one);
    }
    let list = |of: &mut dyn Iterator<Item = &'a Control>| {
        of.map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")
    };
    let message = match near.is_empty() {
        true => format!(
            "{} has no control called {asked}. It has: {}.",
            strip.name,
            list(&mut strip.controls.iter().filter(|c| !c.rest))
        ),
        false => format!(
            "{} has several controls called {asked}: {}. Name one.",
            strip.name,
            list(&mut near.into_iter())
        ),
    };
    Err(Error::new(Code::NotFound, message).at("control"))
}

/// `text` as a place from left to right, where a control goes there: `left`,
/// `30% right`, `centre`.
fn side(control: &Control, text: &str) -> Option<f64> {
    if !control.sideways() {
        return None;
    }
    let text = text.trim().to_lowercase();
    if ["centre", "center", "middle"].contains(&text.as_str()) {
        return Some(0.0);
    }
    let (share, way) = match text.strip_suffix("left") {
        Some(share) => (share, -1.0),
        None => (text.strip_suffix("right")?, 1.0),
    };
    let share = share.trim().trim_end_matches('%');
    let share: f64 = if share.is_empty() {
        100.0
    } else {
        share.parse().ok()?
    };
    (0.0..=100.0)
        .contains(&share)
        .then_some(way * share / 100.0)
}

/// `text` in decibels as a level, for a send: it shows its level as a share.
fn level(control: &Control, text: &str) -> Option<f64> {
    if !control.name.ends_with(" Send") {
        return None;
    }
    let text = text.trim().to_lowercase().replace('−', "-");
    let db: f32 = text.strip_suffix("db")?.trim().parse().ok()?;
    Some(f64::from(confu_sdk::fader_gain(db)))
}

/// `text` as a value in the unit `control` stores, and whether it was a
/// share of what is there: `450`, `2 kHz`, `-6 dB`, `45%`.
fn number(control: &Control, text: &str) -> Result<(f64, bool), String> {
    let text = text.trim().to_lowercase().replace('−', "-");
    let end = text.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')));
    let (digits, unit) = text.split_at(end.unwrap_or(text.len()));
    let of = |unit: &str| {
        format!(
            "`{text}` does not fit {}{unit}: it goes from {}.",
            control.name,
            control.range()
        )
    };
    let n: f64 = digits.parse().map_err(|_| of(""))?;
    let scale = match (control.is.unit, unit.trim()) {
        (Unit::Percent, "%" | "percent") => 0.01,
        // Written as the share it is: 0.45 for 45%.
        (Unit::Percent, "") if digits.contains('.') && n.abs() <= 1.0 => 1.0,
        (Unit::Percent, "") => 0.01,
        (_, "%" | "percent") => return Ok((n / 100.0, true)),
        (_, "") => 1.0,
        (Unit::Hz, "hz") | (Unit::Ms, "ms") | (Unit::Db, "db") => 1.0,
        (Unit::Hz, "k" | "khz") | (Unit::Ms, "s" | "sec" | "seconds") => 1000.0,
        (Unit::Semitones, "st" | "semitone" | "semitones") => 1.0,
        (Unit::Semitones, "octave" | "octaves") => 12.0,
        (Unit::None, "bpm") if control.is.id == "tempo" => 1.0,
        (Unit::None, "s" | "sec" | "seconds") => 1.0,
        _ => return Err(of("")),
    };
    Ok((n * scale, false))
}

/// What `to` sets `control` to.
fn set(control: &Control, to: &str) -> Result<f64, String> {
    let word = to.trim().to_lowercase();
    let (min, max) = (f64::from(control.is.min), f64::from(control.is.max));
    let out = || {
        format!(
            "{} cannot be {to}: it is {}.",
            control.name,
            control.range()
        )
    };
    if control.switches() {
        return match word.as_str() {
            "on" | "true" | "yes" | "1" | "muted" => Ok(1.0),
            "off" | "false" | "no" | "0" | "unmuted" => Ok(0.0),
            _ => Err(out()),
        };
    }
    if let Curve::Stepped(steps) = control.is.curve
        && !control.is.labels.is_empty()
    {
        let at = control
            .is
            .labels
            .iter()
            .position(|l| l.to_lowercase() == word);
        let at = at.ok_or_else(out)?;
        return Ok(min + (max - min) * at as f64 / f64::from(steps.max(2) - 1));
    }
    if word == "off" && control.is.curve == Curve::Fader {
        return Ok(min);
    }
    let (value, share) = match side(control, to).or_else(|| level(control, to)) {
        Some(value) => (value, false),
        None => number(control, to)?,
    };
    let inside = !share && (min..=max).contains(&value);
    inside.then_some(value).ok_or_else(out)
}

/// Where `by` moves `control`, as far as it goes.
fn moved(control: &Control, by: &str) -> Result<f64, String> {
    if control.switches() || !control.is.labels.is_empty() {
        return Err(format!(
            "{} is {}: give `to`.",
            control.name,
            control.range()
        ));
    }
    let level = level(control, by);
    if level.is_some() && control.value <= 0.0 {
        return Err(format!("{} is at 0%: give `to`.", control.name));
    }
    let given = match (level, side(control, by)) {
        (Some(times), _) => (times - 1.0, true),
        (_, Some(way)) => (way, false),
        _ => number(control, by)?,
    };
    let value = match given {
        (_, true) if control.sideways() => {
            return Err("Say which way: `10% left` or `10% right`.".into());
        }
        (share, true) if matches!(control.is.unit, Unit::Db | Unit::Semitones) => {
            let unit = control.is.unit.as_str();
            let share = super::strip::short(share * 100.0);
            return Err(format!(
                "{} is in {unit}: move it by some {unit}, not {share}%.",
                control.name
            ));
        }
        (share, true) => tidy(control, control.value * (1.0 + share)),
        (by, false) => control.value + by,
    };
    Ok(value.clamp(f64::from(control.is.min), f64::from(control.is.max)))
}

/// Where turning `control` takes it.
fn turned(control: &Control, turn: &str) -> Result<f64, String> {
    if control.switches() {
        return Err(format!("{} is only on or off: give `to`.", control.name));
    }
    let word = turn.trim().to_lowercase();
    let way = TURNS.iter().find(|(name, _)| *name == word);
    let (_, share) = way.ok_or_else(|| {
        let ways: Vec<&str> = TURNS.iter().map(|(name, _)| *name).collect();
        format!("`turn` is one of {}.", ways.join(", "))
    })?;
    let share = match control.is.curve {
        // At least one position.
        Curve::Stepped(steps) => {
            share.signum() * share.abs().max(1.0 / f32::from(steps.max(2) - 1))
        }
        _ => *share,
    };
    let travel = control.is.to_normalized(control.value as f32) + share;
    Ok(tidy(control, f64::from(control.is.from_normalized(travel))))
}

/// `value` with no more digits than it is shown with, inside the range.
fn tidy(control: &Control, value: f64) -> f64 {
    let scale = if control.is.unit == Unit::Percent {
        100.0
    } else {
        1.0
    };
    let shown = super::strip::short(value * scale)
        .parse()
        .unwrap_or(value * scale);
    (shown / scale).clamp(f64::from(control.is.min), f64::from(control.is.max))
}

/// What setting `control` of `strip` to `value` did, in words.
fn said(
    project: &Project,
    strips: &[Strip],
    strip: &Strip,
    control: &Control,
    value: f64,
) -> String {
    let head = format!("{} {}", strip.name, control.name);
    let (was, now) = (control.say(control.value), control.say(value));
    let mut said = match (value == control.value, control.turned) {
        (true, _) => format!("{head}: is {now} already."),
        (_, None) => format!("{head}: was {was}, now {now}."),
        (_, Some((up, down))) => {
            let way = if value > control.value { up } else { down };
            format!("{head}: was {was}, now {now} ({way}).")
        }
    };
    let Place::Param(block) = control.place else {
        return said;
    };
    let mut moved: Vec<String> = Vec::new();
    for by in &drawn(project, block, control.is.id) {
        moved.extend(page::drawn_at(project, by).filter(|name| !moved.contains(name)));
    }
    if !moved.is_empty() {
        said += &format!(" Its own curve still moves it in {}.", moved.join(", "));
    }
    let mut routes = project.topology().routes.iter();
    if routes.any(|r| r.to == block && r.param == control.is.id) {
        said += " A modulator moves it too.";
    }
    let same = |c: &Control| c.place == control.place && c.is.id == control.is.id;
    let shared: Vec<&str> = (strips.iter())
        .filter(|s| s.name != strip.name && s.controls.iter().any(same))
        .map(|s| s.name.as_str())
        .collect();
    if !shared.is_empty() {
        said += &format!(" It is the same control for {}.", shared.join(", "));
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(track: &str, name: &str, way: (&str, &str)) -> Result<f64, String> {
        let project = Project::trailer();
        let strips = strips(&project);
        let strip = strip(&strips, track).map_err(|e| e.message)?;
        let control = control(strip, name).map_err(|e| e.message)?;
        match way {
            ("to", v) => set(control, v),
            ("by", v) => moved(control, v),
            (_, v) => turned(control, v),
        }
    }

    #[test]
    fn values_read_as_people_write_them() {
        for (track, name, to, right) in [
            ("Acid", "Cutoff", "2 kHz", 2000.0),
            ("acid", "cutoff", "450", 450.0),
            ("Acid", "Resonance", "45%", 0.45),
            ("Acid", "Resonance", "45", 0.45),
            ("Acid", "Resonance", "0.45", 0.45),
            ("Acid", "Waveform", "square", 1.0),
            ("Bass", "loudness", "-6 dB", -6.0),
            ("Bass", "Mute", "on", 1.0),
            ("Song", "bpm", "140", 140.0),
        ] {
            assert_eq!(
                value(track, name, ("to", to)),
                Ok(right),
                "{track} {name} {to}"
            );
        }
    }

    #[test]
    fn a_value_that_does_not_fit_says_what_does() {
        for (name, way) in [
            ("Cutoff", ("to", "9 dB")),
            ("Cutoff", ("to", "50%")),
            ("Cutoff", ("to", "99999")),
            ("Volume", ("by", "20%")),
            ("Mute", ("turn", "up")),
            ("Waveform", ("to", "round")),
            ("Cutoff", ("turn", "sideways")),
        ] {
            let told = value("Acid", name, way).unwrap_err();
            assert!(told.ends_with('.') && told.len() > 20, "{told}");
        }
    }

    #[test]
    fn every_control_turns_up_and_down_inside_its_range() {
        let project = Project::trailer();
        for strip in strips(&project) {
            for c in strip.controls.iter().filter(|c| !c.switches()) {
                let (up, down) = (turned(c, "up").unwrap(), turned(c, "down").unwrap());
                let name = format!("{} {}", strip.name, c.name);
                assert!(
                    down <= c.value && c.value <= up && down < up,
                    "{name}: {down} {} {up}",
                    c.value
                );
            }
        }
    }
}
