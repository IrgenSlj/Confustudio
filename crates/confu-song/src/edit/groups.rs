//! Edits of groups: a bus with its own strip and inserts, and the tracks that
//! feed it, kept side by side.

use alloc::format;
use alloc::vec::Vec;

use super::params::forget_params;
use super::tracks::{lane_at, voice_mut};
use super::{invalid, not_found};
use crate::project::{Project, Track};
use crate::{Block, BlockId, Group, ProjectError};

type Done = Result<(), ProjectError>;

pub(super) fn group(project: &mut Project, tracks: &[BlockId], strip: BlockId, name: &str) -> Done {
    if tracks.is_empty() {
        return Err(invalid("a group needs at least one track".into()));
    }
    let mut voices = Vec::new();
    for &id in tracks {
        voices.push(project.tracks[lane_at(project, id)?].target);
    }
    project.topology.groups.push(Group {
        strip: Block::new(strip, confu_modules::group::DESCRIPTOR.id),
        name: name.into(),
        effects: Vec::new(),
        swing: 0.0,
    });
    for voice in &mut project.topology.voices {
        if voices.contains(&voice.instrument.id) {
            voice.group = Some(strip);
        }
    }
    gather(project, strip);
    Ok(())
}

pub(super) fn ungroup(project: &mut Project, strip: BlockId) -> Done {
    let index =
        (project.topology.bus_of(strip)).ok_or_else(|| not_found(format!("no group {strip}")))?;
    let group = project.topology.groups.remove(index);
    for voice in &mut project.topology.voices {
        if voice.group == Some(strip) {
            voice.group = None;
        }
    }
    forget_params(project, strip);
    for effect in group.effects {
        forget_params(project, effect.id);
    }
    Ok(())
}

/// Puts a track's voice in a group, or in none.
pub(super) fn set_of(project: &mut Project, track: BlockId, group: Option<BlockId>) -> Done {
    let target = project.tracks[lane_at(project, track)?].target;
    if let Some(group) = group
        && project.topology.group(group).is_none()
    {
        return Err(not_found(format!("no group {group}")));
    }
    voice_mut(project, target)?.group = group;
    Ok(())
}

/// Moves a group's tracks past their neighbour: one track, or a whole group.
pub(super) fn shift(project: &mut Project, group: BlockId, step: i32) -> Done {
    let (start, end) = run(project, group)?;
    // The neighbour's group as far as it lies together here: another part of
    // it may lie elsewhere.
    let same = |at: &usize, near: usize| {
        *at == near || group_of(project, near).is_some_and(|g| group_of(project, *at) == Some(g))
    };
    let at = match step {
        -1 if start > 0 => {
            let part = (0..start).rev().take_while(|at| same(at, start - 1));
            start - part.count()
        }
        1 if end < project.tracks.len() => {
            let part = (end..project.tracks.len()).take_while(|at| same(at, end));
            start + part.count()
        }
        -1 | 1 => return Err(invalid(format!("group {group} is at the edge"))),
        _ => return Err(invalid(format!("group step {step} is not -1 or 1"))),
    };
    let members: Vec<Track> = project.tracks.drain(start..end).collect();
    project.tracks.splice(at..at, members);
    Ok(())
}

pub(super) fn resize(project: &mut Project, group: BlockId, grow: bool) -> Done {
    let (start, end) = run(project, group)?;
    if grow {
        let next = (project.tracks.get(end))
            .ok_or_else(|| not_found(format!("no track right of group {group}")))?;
        if group_of(project, end).is_some() {
            return Err(invalid(format!("track {} is in another group", next.seq)));
        }
        voice_mut(project, next.target)?.group = Some(group);
    } else {
        if end - start < 2 {
            return Err(invalid(format!("group {group} has one track left")));
        }
        voice_mut(project, project.tracks[end - 1].target)?.group = None;
    }
    gather(project, group);
    Ok(())
}

pub(super) fn rename(project: &mut Project, group: BlockId, name: &str) -> Done {
    (project.topology.groups.iter_mut())
        .find(|g| g.strip.id == group)
        .ok_or_else(|| not_found(format!("no group {group}")))?
        .name = name.into();
    Ok(())
}

/// Moves every track of a group next to the first of them, keeping order.
fn gather(project: &mut Project, strip: BlockId) {
    let member = |project: &Project, track: &Track| {
        project
            .topology
            .voice(track.target)
            .is_some_and(|voice| voice.group == Some(strip))
    };
    let Some(first) = project.tracks.iter().position(|t| member(project, t)) else {
        return;
    };
    let (members, rest): (Vec<_>, Vec<_>) = core::mem::take(&mut project.tracks)
        .into_iter()
        .enumerate()
        .partition(|(_, t)| member(project, t));
    let before = rest.iter().filter(|(i, _)| *i < first).count();
    let mut rest: Vec<Track> = rest.into_iter().map(|(_, t)| t).collect();
    rest.splice(before..before, members.into_iter().map(|(_, t)| t));
    project.tracks = rest;
}

/// The group a track (by position) belongs to.
fn group_of(project: &Project, at: usize) -> Option<BlockId> {
    project
        .topology
        .voice(project.tracks.get(at)?.target)?
        .group
}

/// A group's tracks as a range of positions; they are kept together.
fn run(project: &Project, group: BlockId) -> Result<(usize, usize), ProjectError> {
    if project.topology.group(group).is_none() {
        return Err(not_found(format!("no group {group}")));
    }
    let start = (0..project.tracks.len())
        .find(|&at| group_of(project, at) == Some(group))
        .ok_or_else(|| invalid(format!("group {group} has no tracks")))?;
    let end = (start..project.tracks.len())
        .find(|&at| group_of(project, at) != Some(group))
        .unwrap_or(project.tracks.len());
    Ok((start, end))
}
