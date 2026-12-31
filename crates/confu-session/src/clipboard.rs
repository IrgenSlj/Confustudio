//! Copy, paste and clear (C9). A clip is typed: steps of one track, one bar
//! of every track, or a scene. Its JSON, for the system clipboard and for agents,
//! names the song format its steps are written in. A clip of another
//! format is refused with "copy it again": a clipboard never lives long
//! enough to be worth migrating. Pasting fits each step to the track it
//! lands on ([`Track::fit`]) and is one ordinary edit, checked like any
//! other, so one undo step.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use confu_json::Value;
use confu_song::{
    BlockId, Command, MAX_BLOCKS, PatternId, Project, ProjectError, Reader, STEPS, Scene, Sequence,
    Step, Steps, Track, VERSION,
};

use crate::Selection;

/// What was copied.
#[derive(Clone, Debug, PartialEq)]
pub enum Clip {
    /// Steps of one track, each at its distance from the first (which is
    /// at 0), ascending. An empty step is copied too and pastes as one.
    Steps(Vec<(usize, Option<Step>)>),
    /// The shown bar of every track, by track.
    Bar(Vec<(BlockId, Box<[Option<Step>]>)>),
    /// A scene's locks. It lands on a scene, never on the pattern.
    Scene(Scene),
}

impl Clip {
    /// What `selection` copies: the picked steps, else the shown bar of
    /// every track, all from the pattern in focus. None when the project
    /// has no tracks.
    pub fn copy(project: &Project, selection: &Selection) -> Option<Self> {
        let pattern = selection.pattern();
        let picks = selection.picks();
        if let Some(first) = picks.iter().next() {
            let steps = &sequence(project, selection.track()?, pattern)?.steps;
            return Some(Self::Steps(
                picks
                    .iter()
                    .map(|i| (i - first, steps[i].clone()))
                    .collect(),
            ));
        }
        let shown = selection.pages(project).steps(selection.bar());
        let bars: Vec<_> = (project.tracks().iter())
            .filter_map(|track| {
                let steps = &sequence(project, track.seq, pattern)?.steps;
                Some((track.seq, steps[shown.clone()].into()))
            })
            .collect();
        (!bars.is_empty()).then_some(Self::Bar(bars))
    }

    /// The edit that pastes the clip where `selection` points. Steps land
    /// from the first picked step, else from the shown bar's first; those
    /// past the length of the track's sequence are dropped. A bar lands on
    /// the shown bar of each track it names that the project still has, as
    /// much of it as fits there. None when nothing would land.
    pub fn paste(&self, project: &Project, selection: &Selection) -> Option<Command> {
        let pattern = selection.pattern();
        let shown = selection.pages(project).steps(selection.bar());
        match self {
            Self::Steps(steps) => {
                let id = selection.track()?;
                let track = track(project, id)?;
                let sequence = sequence(project, id, pattern)?;
                let anchor = (selection.picks().iter().next()).unwrap_or(shown.start);
                let mut next = sequence.steps.clone();
                let mut landed = false;
                for (offset, step) in steps {
                    let at = anchor + offset;
                    if at < sequence.length as usize {
                        next[at] = step.clone().map(|step| track.fit(step));
                        landed = true;
                    }
                }
                landed.then_some(Command::SetSteps {
                    track: id,
                    pattern,
                    steps: next,
                })
            }
            Self::Bar(bars) => {
                let commands: Vec<_> = (bars.iter())
                    .filter_map(|(id, steps)| {
                        let track = track(project, *id)?;
                        Some(Command::SetBar {
                            track: *id,
                            pattern,
                            step: shown.start,
                            steps: (steps.iter().take(shown.len()))
                                .map(|s| s.clone().map(|s| track.fit(s)))
                                .collect(),
                        })
                    })
                    .collect();
                (!commands.is_empty()).then_some(Command::Batch(commands))
            }
            Self::Scene(_) => None,
        }
    }

    /// The clip as JSON, for the system clipboard.
    pub fn to_json(&self) -> String {
        let number = |n: f64| Value::Number(n);
        let (kind, key, items) = match self {
            Self::Scene(scene) => ("scene", "params", scene.to_value()),
            Self::Steps(steps) => (
                "steps",
                "steps",
                Value::Array(
                    (steps.iter())
                        .map(|(at, step)| {
                            let mut fields = vec![("at".into(), number(*at as f64))];
                            if let Some(step) = step {
                                fields.push(("step".into(), step.to_value()));
                            }
                            Value::Object(fields)
                        })
                        .collect(),
                ),
            ),
            Self::Bar(bars) => (
                "bar",
                "tracks",
                Value::Array(
                    (bars.iter())
                        .map(|(id, steps)| {
                            let steps = steps
                                .iter()
                                .map(|s| s.as_ref().map_or(Value::Null, Step::to_value));
                            Value::Object(vec![
                                ("track".into(), number(f64::from(*id))),
                                ("steps".into(), Value::Array(steps.collect())),
                            ])
                        })
                        .collect(),
                ),
            ),
        };
        Value::Object(vec![
            ("clip".into(), Value::String(kind.into())),
            ("format".into(), number(f64::from(VERSION))),
            (key.into(), items),
        ])
        .to_string()
    }

    /// Reads a clip, strictly: every key must be one this build reads.
    pub fn from_json(text: &str) -> Result<Self, ProjectError> {
        let value = confu_json::parse(text).map_err(ProjectError::Json)?;
        Reader::strict(&value, |r| {
            let format = r.field("format")?;
            if format.number()? != f64::from(VERSION) {
                return Err(format.error(&format!(
                    "copied from another version of the song format; this one reads \
                     {VERSION}: copy it again"
                )));
            }
            let kind = r.field("clip")?;
            match kind.string()? {
                "steps" => {
                    let items = r.field("steps")?;
                    let items = items.items()?;
                    let mut steps: Vec<(usize, Option<Step>)> = Vec::new();
                    for item in &items {
                        let at = item.field("at")?;
                        let n = at.index(STEPS)? as usize;
                        let ordered = match steps.last() {
                            None => n == 0,
                            Some(&(last, _)) => n > last,
                        };
                        if !ordered {
                            return Err(at.error("steps start at 0 and ascend, each once"));
                        }
                        let step = item.optional("step").map(|s| s.step()).transpose()?;
                        steps.push((n, step));
                    }
                    if steps.is_empty() {
                        return Err(r.field("steps")?.error("expected at least one step"));
                    }
                    Ok(Self::Steps(steps))
                }
                "bar" => {
                    let field = r.field("tracks")?;
                    let items = field.items()?;
                    if items.is_empty() || items.len() > MAX_BLOCKS {
                        return Err(field.error(&format!("expected 1 to {MAX_BLOCKS} tracks")));
                    }
                    let mut bars: Vec<(BlockId, Box<[Option<Step>]>)> = Vec::new();
                    for item in &items {
                        let track = item.field("track")?;
                        let id = track.block_id()?;
                        if bars.iter().any(|(other, _)| *other == id) {
                            return Err(track.error("each track once"));
                        }
                        bars.push((id, item.field("steps")?.bar()?));
                    }
                    Ok(Self::Bar(bars))
                }
                // What the song it lands in lacks is left out there.
                "scene" => Ok(Self::Scene(Scene {
                    params: r.field("params")?.params(|_, _, _| Ok(()))?,
                })),
                other => Err(kind.error(&format!("no clip `{other}`; steps, bar or scene"))),
            }
        })
    }
}

/// The edit Clear makes: the picked steps emptied, else the steps of every
/// track in the pattern in focus, with what it automates on the mixes. None
/// when it would change nothing it could name.
pub fn clear(project: &Project, selection: &Selection) -> Option<Command> {
    let pattern = selection.pattern();
    let picks = selection.picks();
    if !picks.is_empty() {
        let id = selection.track()?;
        let mut steps = sequence(project, id, pattern)?.steps.clone();
        for i in picks.iter() {
            steps[i] = None;
        }
        return Some(Command::SetSteps {
            track: id,
            pattern,
            steps,
        });
    }
    let mut commands: Vec<_> = (project.tracks().iter())
        .map(|track| Command::SetSteps {
            track: track.seq,
            pattern,
            steps: Steps::default(),
        })
        .collect();
    for (&block, curves) in &project.pattern(pattern)?.curves {
        let tracks = project.tracks();
        let gone = curves
            .keys()
            .filter(|id| !tracks.iter().any(|t| project.owns(t, block, id)));
        commands.extend(gone.map(|param| Command::SetCurve {
            block,
            param: param.clone(),
            over: pattern.into(),
            points: None,
        }));
    }
    (!commands.is_empty()).then_some(Command::Batch(commands))
}

fn track(project: &Project, id: BlockId) -> Option<&Track> {
    project.tracks().iter().find(|track| track.seq == id)
}

fn sequence(project: &Project, track: BlockId, pattern: PatternId) -> Option<&Sequence> {
    project.sequence(track, pattern)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Actor, Select, Session};
    use confu_song::{PAGE_STEPS, TrackKind};

    fn named(session: &Session, name: &str) -> BlockId {
        let tracks = session.project().tracks();
        tracks.iter().find(|t| t.name == name).unwrap().seq
    }

    const P1: PatternId = PatternId(0);
    const P6: PatternId = PatternId(5);

    fn pattern(session: &Session, id: BlockId, pattern: PatternId) -> Steps {
        sequence(session.project(), id, pattern)
            .unwrap()
            .steps
            .clone()
    }

    /// The factory song with a phrase on the lead: a chord with a lock at
    /// 0, an empty step at 2 and a low note at 3, each picked.
    fn phrase() -> (Session, BlockId) {
        let mut session = Session::new(Project::factory());
        let lead = named(&session, "Lead");
        let lock = track(session.project(), lead)
            .unwrap()
            .target_descriptor()
            .params[0];
        let notes = [
            (
                0,
                Some(Step {
                    chord: vec![3, 7],
                    locks: vec![(lock.id.into(), f64::from(lock.default))],
                    ..Step::on_note(0.9, 12)
                }),
            ),
            (2, None),
            (3, Some(Step::on_note(0.5, -5))),
        ];
        for (step, value) in notes.clone() {
            let set = Command::SetStep {
                track: lead,
                pattern: P1,
                step,
                value,
            };
            session.apply(Actor::User, None, set, 0.0).unwrap();
            session.select(Select::Track(lead));
            session.select(Select::Pick(step, true));
        }
        (session, lead)
    }

    /// A copied scene reads back from its JSON and lands only on a scene, with
    /// the locks the song has a param for.
    #[test]
    fn perform_scene_copy_paste_clear_a_scene_clip_lands_on_scenes_only() {
        let mut session = Session::new(Project::factory());
        let lead = named(&session, "Lead");
        let track = track(session.project(), lead).unwrap();
        let (block, param) = (track.target, track.target_descriptor().params[0]);
        let lock = Command::LockScene {
            index: 2,
            block,
            id: param.id.into(),
            value: Some(f64::from(param.max)),
        };
        session.apply(Actor::User, None, lock, 0.0).unwrap();
        let json = session.copy_scene(2).unwrap();
        assert!(session.copy_scene(16).is_none());
        let Clip::Scene(scene) = Clip::from_json(&json).unwrap() else {
            panic!("{json}");
        };
        assert_eq!(scene, session.project().scenes()[2]);
        assert_eq!(session.paste(Actor::User, Some(&json), 0.0), Ok(false));
        assert_eq!(session.project().fitting(&scene), scene);
        let mut other = scene.clone();
        other.params.insert(9_999, scene.params[&block].clone());
        (other.params.get_mut(&block).unwrap()).insert("no such param".into(), 1.0);
        assert_eq!(session.project().fitting(&other), scene);
    }

    /// C9: a clip reads back from its own JSON, and a clip this build would
    /// misread is refused, naming where.
    #[test]
    fn pattern_c9_clips_round_trip_and_refuse_strangers() {
        let (mut session, _) = phrase();
        let steps = session.copy().unwrap();
        session.select(Select::Unpick);
        let bar = session.copy().unwrap();
        for json in [&steps, &bar] {
            let clip = Clip::from_json(json).unwrap();
            assert_eq!(&clip.to_json(), json);
        }
        assert!(steps.starts_with(r#"{"clip":"steps","format":"#));
        assert!(steps.contains(r#"{"at":2},{"at":3,"step":"#));
        let v = VERSION;
        let s = |steps: &str| format!(r#"{{"clip":"steps","format":{v},"steps":[{steps}]}}"#);
        let bar = |tracks: &str| format!(r#"{{"clip":"bar","format":{v},"tracks":[{tracks}]}}"#);
        let empty = "null,".repeat(PAGE_STEPS - 1) + "null";
        for (text, error) in [
            (s(r#"{"at":0}],"extra":[1"#), "extra: unexpected key"),
            (s(r#"{"at":0,"tie":true}"#), "steps.0.tie: unexpected key"),
            (
                s(r#"{"at":0,"step":{"velocity":1}}"#),
                "steps.0.step: missing `locks`",
            ),
            (s(""), "at least one step"),
            (s(r#"{"at":1}"#), "start at 0"),
            (s(r#"{"at":0},{"at":0}"#), "ascend"),
            (s(r#"{"at":0},{"at":64}"#), "steps.1.at"),
            (s(r#"{"at":0.5}"#), "steps.0.at"),
            (
                s(r#"{"at":0}"#).replace("steps\"", "notes\""),
                "no clip `notes`",
            ),
            (
                s(r#"{"at":0}"#).replace(&format!(":{v},"), ":12,"),
                "copy it again",
            ),
            (bar(""), "1 to"),
            (
                bar(&format!(r#"{{"track":1,"steps":[{empty},null]}}"#)),
                "16 steps",
            ),
            (
                bar(&format!(
                    r#"{{"track":1,"steps":[{empty}]}},{{"track":1,"steps":[{empty}]}}"#
                )),
                "tracks.1.track: each track once",
            ),
            ("{".into(), ""),
        ] {
            let e = Clip::from_json(&text).expect_err(&text).to_string();
            assert!(e.contains(error), "{text}: {e}");
        }
    }

    /// C9: steps paste from the first pick, fitted to the track they land
    /// on; a bar pastes onto every track; each paste and each clear is
    /// one undo step, and one that changes nothing is none.
    #[test]
    fn pattern_c9_paste_fits_each_track_and_is_one_undo_step() {
        let (mut session, lead) = phrase();
        let add = Command::AddPattern {
            pattern: P6,
            name: "P6".into(),
            copy: None,
            at: 1,
        };
        session.apply(Actor::User, None, add, 0.0).unwrap();
        let steps = session.copy().unwrap();
        let kick = session.project().tracks()[0].seq;
        assert!(matches!(
            track(session.project(), kick).unwrap().kind,
            TrackKind::Drum { .. }
        ));
        session.select(Select::Track(kick));
        session.select(Select::Pick(4, true));
        let before = session.project().to_json();
        let rev = session.rev();
        assert!(session.paste(Actor::User, None, 1e6).unwrap());
        assert_eq!(session.rev(), rev + 1);
        let landed = pattern(&session, kick, P1);
        let source = pattern(&session, lead, P1);
        let fitted = |step: &Option<Step>| {
            let mut step = step.clone().unwrap();
            (step.note, step.chord) = (None, vec![]);
            step.locks.clear();
            Some(step)
        };
        assert_eq!(landed[4], fitted(&source[0]), "no note, chord or lead lock");
        assert_eq!(landed[6], None, "an empty step pastes as one");
        assert_eq!(landed[7], fitted(&source[3]));
        assert!(
            !session.paste(Actor::User, None, 2e6).unwrap(),
            "no change, no step"
        );
        assert_eq!(session.rev(), rev + 1);
        session.undo(Actor::User).unwrap();
        assert_eq!(session.project().to_json(), before);

        // Steps past the sequence's length are dropped.
        let length = sequence(session.project(), kick, P1).unwrap().length as usize;
        session.select(Select::Unpick);
        session.select(Select::Pick(length - 1, true));
        assert!(session.paste(Actor::User, None, 3e6).unwrap());
        let landed = pattern(&session, kick, P1);
        assert_eq!(landed[length - 1], fitted(&source[0]));
        let untouched = Project::from_json(&before).unwrap();
        let untouched = &sequence(&untouched, kick, P1).unwrap().steps;
        assert_eq!(landed[length + 2], untouched[length + 2]);
        session.undo(Actor::User).unwrap();

        // A bar onto another pattern of every track, then cleared.
        session.select(Select::Unpick);
        session.copy().unwrap();
        session.select(Select::Pattern(P6));
        assert!(session.paste(Actor::User, None, 4e6).unwrap());
        for t in session.project().tracks() {
            assert_eq!(
                pattern(&session, t.seq, P6)[..PAGE_STEPS],
                pattern(&session, t.seq, P1)[..PAGE_STEPS],
                "{}",
                t.name
            );
        }
        assert!(session.clear(Actor::User, 5e6).unwrap());
        let tracks = session.project().tracks();
        assert!(
            tracks
                .iter()
                .all(|t| pattern(&session, t.seq, P6).is_empty())
        );
        session.undo(Actor::User).unwrap();
        session.undo(Actor::User).unwrap();
        assert_eq!(session.project().to_json(), before);

        // The lead's bar under the kick's name lands fitted to the kick.
        let lead_bar: Box<[Option<Step>]> = source[..PAGE_STEPS].into();
        let swapped = Clip::Bar(vec![(kick, lead_bar.clone())]).to_json();
        assert!(session.paste(Actor::User, Some(&swapped), 6e6).unwrap());
        let landed = pattern(&session, kick, P6);
        assert_eq!(landed[0], fitted(&lead_bar[0]));
        session.undo(Actor::User).unwrap();

        // A bar naming only tracks the song lacks pastes nothing.
        let stranger = Clip::Bar(vec![(999, vec![None; PAGE_STEPS].into())]);
        let text = stranger.to_json();
        assert!(!session.paste(Actor::User, Some(&text), 6e6).unwrap());

        // With nothing picked, steps land from the shown bar's first step.
        let lengthen = Command::SetLength {
            track: kick,
            pattern: P6,
            length: 32,
        };
        session.apply(Actor::User, None, lengthen, 7e6).unwrap();
        session.select(Select::Bar(1));
        assert!(session.paste(Actor::User, Some(&steps), 8e6).unwrap());
        assert_eq!(pattern(&session, kick, P6)[PAGE_STEPS], fitted(&source[0]));
    }

    /// Clear takes the notes and what the pattern draws on its mixes; what it
    /// draws on a track's own sound stays, on the mixer too.
    #[test]
    fn automation_clear_keeps_the_curves_a_track_owns() {
        let (mut session, _) = phrase();
        let topology = session.project().topology();
        let (mixer, bus) = (topology.mixer, topology.bus);
        for (block, param) in [
            (mixer, "ch1_gain"),
            (mixer, confu_song::FILL),
            (bus, "gain"),
        ] {
            let then = confu_song::automation::Then::Hold(0.0);
            let curve = Command::SetCurve {
                block,
                param: param.into(),
                over: P1.into(),
                points: Some(vec![confu_song::automation::Knot { at: 0.0, then }].into()),
            };
            session.apply(Actor::User, None, curve, 1e6).unwrap();
        }
        session.select(Select::Unpick);
        assert!(session.clear(Actor::User, 2e6).unwrap());
        let pattern = session.project().pattern(P1).unwrap();
        let left = [
            (mixer, "ch1_gain"),
            (mixer, confu_song::FILL),
            (bus, "gain"),
        ]
        .map(|(block, param)| pattern.curve(block, param).is_some());
        assert_eq!(left, [true, false, false]);
    }

    /// C9: any text pastes as a valid edit or is refused; the song stays
    /// valid either way.
    #[test]
    fn mangled_clips_paste_validly_or_not_at_all() {
        let (mut session, _) = phrase();
        let steps = session.copy().unwrap();
        session.select(Select::Unpick);
        let bar = session.copy().unwrap();
        // Half the rounds change digits only, so the clip still parses and
        // the song's own checks must catch what is wrong; the rest break
        // the syntax too.
        let alphabet = b"0123456789-.e\"{}[],: ntrux";
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let (mut pasted, mut refused) = (0, 0);
        for n in 0..4000 {
            let mut text = if n % 2 == 0 {
                steps.clone()
            } else {
                bar.clone()
            }
            .into_bytes();
            let digits: Vec<usize> = (0..text.len())
                .filter(|&i| text[i].is_ascii_digit())
                .collect();
            for _ in 0..1 + next(3) {
                if n % 4 < 2 {
                    text[digits[next(digits.len())]] = b'0' + next(10) as u8;
                } else {
                    let at = next(text.len());
                    text[at] = alphabet[next(alphabet.len())];
                }
            }
            let text = String::from_utf8(text).unwrap();
            session.select(Select::Pick(next(20), true));
            match session.paste(Actor::User, Some(&text), f64::from(n) * 1e4) {
                Ok(changed) => {
                    pasted += usize::from(changed);
                    session.project().validate().unwrap();
                }
                Err(_) => refused += 1,
            }
            if next(8) == 0 {
                session.undo(Actor::User).unwrap();
            }
        }
        assert!(
            pasted > 100 && refused > 100,
            "{pasted} pasted, {refused} refused"
        );
    }
}
