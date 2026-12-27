//! `doc.look`: the project as a page of text. Without a name, the song: its
//! tracks and its sections. With one, a pattern's hits, or what can be set
//! on a track.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use confu_json::Value;
use confu_song::{Block, BlockId, FILL, PatternId, Project, Row, Shape, Song, Track, TrackKind};

use super::sound::strip;
use super::strip::{Control, Place, Strip, kinds, pads, return_name, short, strips};
use super::{labels, patterns, pick, steps, text, tracks};
use crate::envelope::Params;
use crate::error::Error;

/// The page `doc.look` asks for, of `project` at `revision`.
pub(crate) fn look(
    project: &Project,
    revision: u64,
    params: &[(String, Value)],
) -> Result<String, Error> {
    let p = Params::new(params, &["pattern", "track"])?;
    // An empty name is none: some callers fill in every field.
    let given = |key| Ok(text(&p, key)?.filter(|name| !name.trim().is_empty()));
    match (given("pattern")?, given("track")?) {
        (None, None) => Ok(song(project)),
        (None, Some(track)) => sound(project, revision, &track),
        (Some(pattern), track) => hits(project, &pattern, track.as_deref()),
    }
}

/// The song's sections as pages name them: by their patterns, the second
/// of two alike as `Groove (2)`.
pub(super) fn sections(project: &Project, song: &Song) -> Vec<String> {
    let name = |id: PatternId| project.pattern(id).map_or("?", |p| p.name.as_str());
    labels(song.rows.iter().map(|row| name(row.pattern)))
}

/// The steps in a bar of `row`.
fn bar(song: &Song, row: &Row) -> usize {
    usize::from(row.signature.unwrap_or(song.signature).eighths()) * 2
}

/// How many steps of `pattern` the song gets through where it plays it
/// longest; none where it never does.
pub(super) fn heard(song: &Song, track: BlockId, pattern: PatternId) -> Option<usize> {
    let rows = song.rows.iter().filter(|row| row.plays(track) == pattern);
    rows.map(|row| bar(song, row) * row.bars as usize).max()
}

/// `blocks` as a chain in words, `none` when there are none.
fn chain(blocks: &[Block], none: &str) -> String {
    if blocks.is_empty() {
        return none.to_string();
    }
    let off = |b: &Block| if b.bypass { " (off)" } else { "" };
    let names: Vec<String> = (kinds(blocks).iter().zip(blocks))
        .map(|(kind, b)| format!("{kind}{}", off(b)))
        .collect();
    names.join(" > ")
}

/// A control by its strip and its name: `Acid Cutoff`.
fn named(project: &Project, strips: &[Strip], block: BlockId, param: &str) -> String {
    let here = |c: &&Control| c.place == Place::Param(block) && c.is.id == param;
    let found = strips.iter().find_map(|s| {
        let control = s.controls.iter().find(here)?;
        Some(format!("{} {}", s.name, control.name))
    });
    let modulator = || {
        let module = project.block_descriptor(block)?;
        let is = module.params.iter().find(|is| is.id == param)?;
        Some(format!("{} {}", super::strip::kind(module.id), is.name))
    };
    let fill = || (param == FILL).then(|| "Fill".to_string());
    found
        .or_else(modulator)
        .or_else(fill)
        .unwrap_or_else(|| param.to_string())
}

fn song(project: &Project) -> String {
    let Some(song) = project.songs().first() else {
        return "The project has no song.".to_string();
    };
    let (strips, names, topology) = (strips(project), tracks(project), project.topology());
    let sections = sections(project, song);
    let bars: u32 = song.rows.iter().map(|row| row.bars).sum();
    let steps: usize = (song.rows.iter())
        .map(|row| bar(song, row) * row.bars as usize)
        .sum();
    let seconds = (steps as f64 / 4.0 * 60.0 / song.tempo) as u32;
    let mut page = format!("{}: {} bpm", song.name, short(song.tempo));
    if let Some(scale) = song.scale.filter(|s| s.shape != Shape::default()) {
        let at = Shape::ALL.iter().position(|&s| s == scale.shape);
        let shape = Shape::NAMES[at.unwrap_or(0)];
        page += &format!(", {} {shape}", steps::LETTERS[usize::from(scale.key) % 12]);
    }
    page += &format!(
        ", {}/{}, swing {}%, {bars} bars ({}:{:02}), {} sections, {} tracks\n",
        song.signature.beats(),
        song.signature.unit(),
        short(song.swing * 100.0),
        seconds / 60,
        seconds % 60,
        sections.len(),
        names.len()
    );

    page += "\nTracks (volume, instrument, effects in order, group)\n";
    for (track, strip) in project.tracks().iter().zip(&strips) {
        page += &track_line(project, track, strip);
    }
    for (group, strip) in topology.groups.iter().zip(&strips[names.len()..]) {
        let effects = chain(&group.effects, "no effects");
        page += &format!("{}: {}{effects}\n", strip.name, volume(strip));
    }
    let returns: Vec<String> = (topology.returns.iter())
        .filter_map(|r| return_name(project, r.send))
        .collect();
    if !returns.is_empty() {
        page += &format!("Returns every track can send to: {}\n", returns.join(", "));
    }
    page += &format!("Master: {}\n", chain(&topology.master, "no effects"));
    let mut moved: Vec<String> = Vec::new();
    for route in &topology.routes {
        let to = named(project, &strips, route.to, &route.param);
        if !moved.contains(&to) {
            moved.push(to);
        }
    }
    if !moved.is_empty() {
        page += &format!("Modulators move: {}\n", moved.join(", "));
    }

    page += &section_lines(project, song, &strips, &names, &sections);
    let others: Vec<&str> = project.songs()[1..]
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    if !others.is_empty() {
        page += &format!(
            "Other songs, which this page is not about: {}\n",
            others.join(", ")
        );
    }
    page
}

/// A strip's volume, and whether it is muted or solo.
fn volume(strip: &Strip) -> String {
    let named = |name: &str| strip.controls.iter().find(|c| c.name == name);
    let on = |name: &str| named(name).is_some_and(|c| c.value > 0.5);
    let volume = named("Volume").map(|c| c.say(c.value)).unwrap_or_default();
    let mute = if on("Mute") { "muted, " } else { "" };
    let solo = if on("Solo") { "solo, " } else { "" };
    format!("{volume}, {mute}{solo}")
}

fn track_line(project: &Project, track: &Track, strip: &Strip) -> String {
    let topology = project.topology();
    let Some(voice) = topology.voice(track.target) else {
        return String::new();
    };
    let group = match voice.group.and_then(|g| topology.group(g)) {
        Some(group) => format!("group {}", group.name),
        None => "no group".to_string(),
    };
    format!(
        "{}: {}{}, {}, {group}\n",
        strip.name,
        volume(strip),
        kinds(core::slice::from_ref(&voice.instrument))[0],
        chain(&voice.effects, "no effects")
    )
}

/// The song's sections, a line each, and the patterns none of them plays.
fn section_lines(
    project: &Project,
    song: &Song,
    strips: &[Strip],
    names: &[String],
    sections: &[String],
) -> String {
    let mut page = String::new();
    if song.rows.is_empty() {
        page += &format!(
            "\nNo sections yet: one pattern loops. Patterns: {}\n",
            patterns(project).join(", ")
        );
    } else {
        page += "\nSections\n";
        let mut at = 1;
        for (i, (row, name)) in song.rows.iter().zip(sections).enumerate() {
            page += &format!(
                "{} {name}: bars {at}-{} ({}",
                i + 1,
                at + row.bars - 1,
                row.bars
            );
            if let Some(own) = row.signature.filter(|&own| own != song.signature) {
                page += &format!(" of {}/{}", own.beats(), own.unit());
            }
            page += "), plays ";
            page += &plays(project, row, names);
            let curves = [
                Some(&row.curves),
                project.pattern(row.pattern).map(|p| &p.curves),
            ];
            let mut drawn: Vec<String> = Vec::new();
            for (&block, params) in curves.into_iter().flatten().flatten() {
                for param in params.keys() {
                    let name = named(project, strips, block, param);
                    if !drawn.contains(&name) {
                        drawn.push(name);
                    }
                }
            }
            if !drawn.is_empty() {
                page += &format!("; moves {}", drawn.join(", "));
            }
            page.push('\n');
            at += row.bars;
        }
        let played = |id: PatternId| {
            (song.rows.iter()).any(|r| r.pattern == id || r.tracks.values().any(|&p| p == id))
        };
        let spare: Vec<String> = (project.patterns().iter().zip(patterns(project)))
            .filter(|(p, _)| !played(p.id))
            .map(|(_, name)| name)
            .collect();
        if !spare.is_empty() {
            page += &format!("Patterns the song does not play: {}\n", spare.join(", "));
        }
    }
    page
}

/// The tracks with something to play in `row`, and those that play another
/// pattern there.
fn plays(project: &Project, row: &Row, names: &[String]) -> String {
    let sounds = |t: &Track| {
        let sequence = project.sequence(t.seq, row.plays(t.seq));
        sequence.is_some_and(|s| s.steps.iter().take(s.length as usize).any(Option::is_some))
    };
    let playing: Vec<String> = (project.tracks().iter().zip(names))
        .filter(|(t, _)| sounds(t))
        .map(|(t, name)| {
            let own = row.tracks.get(&t.seq).filter(|&&p| p != row.pattern);
            match own.and_then(|&p| project.pattern(p)) {
                Some(other) => format!("{name} (from {})", other.name),
                None => name.clone(),
            }
        })
        .collect();
    match playing.is_empty() {
        true => "nothing".to_string(),
        false => playing.join(", "),
    }
}

fn hits(project: &Project, pattern: &str, track: Option<&str>) -> Result<String, Error> {
    let pattern_names = patterns(project);
    let at = pick("pattern", &pattern_names, pattern)?;
    let (pattern, name) = (&project.patterns()[at], &pattern_names[at]);
    let names = tracks(project);
    let only = track.map(|t| pick("track", &names, t)).transpose()?;
    let Some(song) = project.songs().first() else {
        return Ok(String::new());
    };
    let own = song.signature_of(pattern.id);
    let mut page = format!(
        "Pattern {name}. A bar is {} steps, a beat {}; steps count from 1.",
        usize::from(own.eighths()) * 2,
        16 / own.unit()
    );
    let labels = sections(project, song);
    let played: Vec<String> = (song.rows.iter().zip(&labels).enumerate())
        .filter(|(_, (row, _))| row.pattern == pattern.id)
        .map(|(i, (row, label))| {
            let bars = if row.bars == 1 { "bar" } else { "bars" };
            format!("{} {label} ({} {bars})", i + 1, row.bars)
        })
        .collect();
    page += &match played.is_empty() {
        true => " No section plays it.\n".to_string(),
        false => format!(" Played in: {}.\n", played.join(", ")),
    };
    let mut silent: Vec<&str> = Vec::new();
    for (i, (track, name)) in project.tracks().iter().zip(&names).enumerate() {
        let Some(sequence) = pattern.sequence(track.seq) else {
            continue;
        };
        if only.is_some_and(|only| only != i) {
            continue;
        }
        let written = steps::written(project, track, sequence);
        if written.is_empty() && only.is_none() {
            silent.push(name);
            continue;
        }
        let written = if written.is_empty() {
            "silent"
        } else {
            &written
        };
        page += &format!("{name}, {} steps: {written}\n", sequence.length);
    }
    if !silent.is_empty() {
        page += &format!("Silent: {}\n", silent.join(", "));
    }
    Ok(page)
}

fn sound(project: &Project, revision: u64, track: &str) -> Result<String, Error> {
    let strips = strips(project);
    let strip = strip(&strips, track)?;
    let mut page = format!(
        "{}. Its controls, each with its value and range:\n",
        strip.name
    );
    for control in strip.controls.iter().filter(|c| !c.rest) {
        page += &format!(
            "{}: {} ({})\n",
            control.name,
            control.say(control.value),
            control.range()
        );
    }
    let rest: Vec<&str> = (strip.controls.iter())
        .filter(|c| c.rest)
        .map(|c| c.name.as_str())
        .collect();
    if !rest.is_empty() {
        page += &format!("Also here, left as they came: {}\n", rest.join(", "));
    }
    let names = tracks(project);
    let at = names.iter().position(|n| *n == strip.name);
    let Some(track) = at.map(|at| &project.tracks()[at]) else {
        return Ok(page);
    };
    let others: Vec<&str> = (project.tracks().iter().zip(&names))
        .filter(|(t, name)| t.target == track.target && **name != strip.name)
        .map(|(_, name)| name.as_str())
        .collect();
    if !others.is_empty() {
        page += &format!(
            "It shares its instrument, effects and volume with {}.\n",
            others.join(", ")
        );
    }
    let pads = pads(project, track);
    if !pads.is_empty() && matches!(track.kind, TrackKind::Kit) {
        page += &format!("Its sounds, for `hits`: {}\n", pads.join(", "));
    }
    if let Some(voice) = project.topology().voice(track.target) {
        let effects = voice
            .effects
            .iter()
            .map(|e| format!(", {} {}", e.module, e.id));
        page += &format!(
            "For `apply`: track {}, mixer {} ch{}_, blocks {} {}{}, revision {revision}\n",
            track.seq,
            project.topology().mixer,
            voice.channel + 1,
            voice.instrument.module,
            voice.instrument.id,
            effects.collect::<String>()
        );
    }
    Ok(page)
}

/// Where `by`, an entry of what draws a control, draws it: the names of its
/// pattern or its section.
pub(super) fn drawn_at(project: &Project, by: &Value) -> Option<String> {
    let number = |v: &Value, key: &str| v.get(key).and_then(Value::as_f64);
    let over = by.get("over").unwrap_or(by);
    if let Some(row) = number(over, "row") {
        let song = project.songs().first()?;
        if number(over, "song") != Some(f64::from(song.id.0)) {
            return None;
        }
        return sections(project, song).into_iter().nth(row as usize);
    }
    let id = number(over, "pattern")?;
    let at = (project.patterns().iter()).position(|p| f64::from(p.id.0) == id)?;
    patterns(project).into_iter().nth(at)
}
