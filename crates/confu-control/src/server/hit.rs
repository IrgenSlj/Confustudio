//! Resolve a musical position once against a revision. The result is a
//! normal command batch that both transports can preview, apply and undo.

use alloc::format;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_song::{Command, Pages, PatternId, Project, Song, Track};

use super::{Server, object, preview_batch};
use crate::envelope::Params;
use crate::error::join;
use crate::{Code, Error};

fn number(n: usize) -> Value {
    Value::from(n as f64)
}

fn id(n: u32) -> Value {
    Value::from(f64::from(n))
}

/// A name must identify just one object. Numeric selectors are stable IDs.
fn choose<'a, T>(
    p: &Params,
    field: &str,
    items: impl Iterator<Item = &'a T>,
    key: impl Fn(&T) -> u32,
    name: impl Fn(&T) -> &str,
) -> Result<&'a T, Error> {
    let selector = Params::need(field, p.get(field))?;
    if matches!(selector, Value::String(_)) {
        p.string(field)?;
    } else {
        p.integer(field, u64::from(u32::MAX))?;
    }
    let matches = |item: &&T| match selector {
        Value::String(s) => name(item) == s,
        _ => id(key(item)) == *selector,
    };
    let items: Vec<_> = items.collect();
    let mut found = items.iter().copied().filter(matches);
    let error = match (found.next(), found.next()) {
        (Some(item), None) => return Ok(item),
        (Some(_), Some(_)) => Error::params(field, "duplicate name, choose an ID"),
        _ => Error::new(Code::NotFound, "choose an existing name or ID").at(field),
    };
    let choices = items
        .into_iter()
        .filter(|item| error.code == Code::NotFound || matches(item))
        .map(|item| {
            object(vec![
                ("id", id(key(item))),
                ("name", Value::from(name(item))),
            ])
        })
        .collect();
    Err(error.detail("choices", Value::Array(choices)))
}

fn position(p: &Params, key: &str, max: usize, default: Option<usize>) -> Result<usize, Error> {
    let value = p.integer(key, max as u64)?.map(|v| v as usize).or(default);
    match value {
        Some(0) => Err(Error::new(Code::OutOfRange, "count from one").at(key)),
        Some(n) => Ok(n),
        None => Err(Error::params(
            key,
            format!("choose a position from 1 to {max}"),
        )),
    }
}

struct Target<'a> {
    song: &'a Song,
    track: &'a Track,
    row: usize,
    bar: usize,
    step: usize,
    source: PatternId,
    index: usize,
    uses: usize,
    isolate: bool,
}

impl<'a> Target<'a> {
    fn resolve(project: &'a Project, p: &Params) -> Result<Self, Error> {
        let song = choose(p, "song", project.songs().iter(), |s| s.id.0, |s| &s.name)?;
        let track = choose(p, "track", project.tracks().iter(), |t| t.seq, |t| &t.name)?;
        let sections = project
            .patterns()
            .iter()
            .filter(|pat| song.rows.iter().any(|r| r.pattern == pat.id));
        let section = choose(p, "section", sections, |pat| pat.id.0, |pat| &pat.name)?;
        let rows: Vec<_> = song
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.pattern == section.id)
            .collect();
        let occurrence = position(p, "occurrence", rows.len(), (rows.len() == 1).then_some(1))
            .map_err(|e| {
                e.detail(
                    "rows",
                    Value::Array(rows.iter().map(|(i, _)| number(i + 1)).collect()),
                )
            })?;
        let (row, selected) = rows[occurrence - 1];
        let width = Pages::of(selected.signature.unwrap_or(song.signature)).bar();
        let bar = position(p, "bar", selected.bars as usize, Some(1))?;
        let step = position(p, "step", width, None)?;
        let source = selected.plays(track.seq);
        let length = project
            .sequence(track.seq, source)
            .expect("row's sequence")
            .length as usize;
        let index = ((bar - 1) * width + step - 1) % length;
        let isolated = match p.string("scope")? {
            Some("occurrence") => true,
            Some("pattern") => false,
            _ => return Err(Error::params("scope", "choose occurrence or pattern")),
        };
        if isolated && index + length < width * selected.bars as usize {
            return Err(Error::new(
                Code::Disabled,
                "this step repeats within the section, so one hit cannot be isolated",
            )
            .at("scope"));
        }
        let uses = project
            .songs()
            .iter()
            .flat_map(|s| &s.rows)
            .filter(|r| r.plays(track.seq) == source)
            .count();
        Ok(Self {
            song,
            track,
            row,
            bar,
            step,
            source,
            index,
            uses,
            isolate: isolated && uses > 1,
        })
    }

    fn step_value(&self, project: &Project, pattern: PatternId) -> Value {
        let lane = project
            .sequence(self.track.seq, pattern)
            .expect("resolved sequence");
        lane.steps[self.index]
            .as_ref()
            .map_or(Value::Null, confu_song::Step::to_value)
    }

    fn edit(&self, pattern: PatternId, edit: &Value) -> Value {
        object(vec![
            ("type", Value::from("editStep")),
            ("track", id(self.track.seq)),
            ("pattern", id(pattern.0)),
            ("step", number(self.index)),
            ("edit", edit.clone()),
        ])
    }

    fn batch(&self, project: &Project, edit: &Value) -> Result<(PatternId, Vec<Value>), Error> {
        let mut commands = Vec::new();
        let mut pattern = self.source;
        if self.isolate {
            // A no-op on a shared step must not create a pattern or redirect a row.
            let mut probe = project.clone();
            let command = Command::from_value(&self.edit(pattern, edit))
                .map_err(|e| Error::project(e, "hit"))?;
            command
                .admit(&mut probe)
                .map_err(|e| Error::project(e, "hit"))?;
            if probe != *project {
                pattern = project.fresh_pattern_id().ok_or_else(|| {
                    Error::new(Code::Disabled, "no room to isolate this occurrence").at("hit.scope")
                })?;
                let name = (1..=project.patterns().len() + 1)
                    .map(|n| format!("Take {n}"))
                    .find(|name| project.patterns().iter().all(|p| p.name != *name))
                    .expect("one more candidate than existing names");
                commands.push(
                    Command::AddPattern {
                        pattern,
                        name,
                        copy: Some(self.source),
                        at: project.patterns().len(),
                    }
                    .to_value(),
                );
                let mut rows = self.song.rows.clone();
                rows[self.row].tracks.insert(self.track.seq, pattern);
                commands.push(explicit_rows(
                    Command::SetRows {
                        song: self.song.id,
                        rows,
                    }
                    .to_value(),
                ));
            }
        }
        commands.push(self.edit(pattern, edit));
        Ok((pattern, commands))
    }

    /// Saved sources on this track in precedence order. A captured scene
    /// is a possibility, not evidence of the current live fader state.
    fn sources(&self, project: &Project, pattern: PatternId) -> Value {
        let row = &self.song.rows[self.row];
        let played = project.pattern(pattern).expect("played pattern");
        let step = played.tracks[&self.track.seq].steps[self.index].as_ref();
        let mut sources = Vec::new();
        let mut add = |by: &str, block, param: &str, extra: Option<(&'static str, Value)>| {
            if project.owns(self.track, block, param) {
                let mut fields = vec![
                    ("by", Value::from(by)),
                    ("block", id(block)),
                    ("param", Value::from(param)),
                ];
                fields.extend(extra);
                sources.push(object(fields));
            }
        };
        if let Some(step) = step {
            for (param, value) in &step.locks {
                add(
                    "lock",
                    self.track.target,
                    param,
                    Some(("value", Value::from(*value))),
                );
            }
        }
        for (by, curves) in [("section", &row.curves), ("pattern", &played.curves)] {
            for (&block, params) in curves {
                for param in params.keys() {
                    add(by, block, param, None);
                }
            }
        }
        for (i, scene) in project.scenes().iter().enumerate() {
            for (&block, params) in &scene.params {
                for param in params.keys() {
                    add("scene", block, param, Some(("scene", number(i))));
                }
            }
        }
        for route in &project.topology().routes {
            add(
                "modulator",
                route.to,
                &route.param,
                Some(("from", id(route.from))),
            );
        }
        Value::Array(sources)
    }

    fn describe(&self, project: &Project, scratch: &Project, pattern: PatternId) -> Value {
        let row = &self.song.rows[self.row];
        let first = 1 + self.song.rows[..self.row]
            .iter()
            .map(|r| r.bars)
            .sum::<u32>();
        let meter = row.signature.unwrap_or(self.song.signature);
        let voice = project.topology().voice(self.track.target);
        object(vec![
            ("song", id(self.song.id.0)),
            ("track", id(self.track.seq)),
            ("instrument", id(self.track.target)),
            (
                "channel",
                voice.map_or(Value::Null, |v| number(v.channel + 1)),
            ),
            ("section", id(row.pattern.0)),
            ("row", number(self.row + 1)),
            ("firstBar", id(first)),
            ("bars", id(row.bars)),
            ("meter", Value::from(meter.to_string())),
            ("bar", number(self.bar)),
            ("step", number(self.step)),
            ("grid", Value::from("1/16")),
            ("sourcePattern", id(self.source.0)),
            ("pattern", id(pattern.0)),
            ("uses", number(self.uses)),
            ("sources", self.sources(scratch, pattern)),
            ("before", self.step_value(project, self.source)),
            ("after", self.step_value(scratch, pattern)),
        ])
    }
}

/// The command writer omits empty maps. The protocol asks for them explicitly
/// so a client cannot silently erase another section's overrides or curves.
fn explicit_rows(mut command: Value) -> Value {
    if let Value::Object(fields) = &mut command
        && let Some((_, Value::Array(rows))) = fields.iter_mut().find(|(k, _)| k == "rows")
    {
        for row in rows {
            if let Value::Object(fields) = row {
                for key in ["tracks", "curves"] {
                    if !fields.iter().any(|(k, _)| k == key) {
                        fields.push((key.to_string(), Value::Object(Vec::new())));
                    }
                }
            }
        }
    }
    command
}

pub(super) fn preview(project: &Project, revision: u64, hit: &Value) -> Result<Value, Error> {
    let resolve = || {
        let p = Params::new(
            hit.as_object()
                .ok_or_else(|| Error::params("", "an object"))?,
            &[
                "expectedRevision",
                "song",
                "track",
                "section",
                "occurrence",
                "bar",
                "step",
                "scope",
                "edit",
            ],
        )?;
        if p.revision()? != revision {
            return Err(Error::stale(revision));
        }
        let target = Target::resolve(project, &p)?;
        let edit = Params::need("edit", p.get("edit"))?;
        Ok((target, edit))
    };
    let (target, edit) = resolve().map_err(|mut e| {
        e.path = join("hit", &e.path);
        e
    })?;
    let (pattern, values) = target.batch(project, edit)?;
    let fields = vec![
        ("expectedRevision".to_string(), Value::from(revision as f64)),
        ("commands".to_string(), Value::Array(values)),
    ];
    let mut scratch = project.clone();
    preview_batch(
        project,
        &mut scratch,
        &Params::new(&fields, &["expectedRevision", "commands"])?,
    )?;
    let mut result = Server::changes(project, &scratch, revision);
    result.push(("target", target.describe(project, &scratch, pattern)));
    result.push(("batch", Value::Object(fields)));
    Ok(object(result))
}
