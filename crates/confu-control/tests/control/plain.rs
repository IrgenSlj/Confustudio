//! The project in plain words: what a page says, and that each edit does
//! what its words say, whole or not at all.

use confu_control::mcp::{self, Outcome};
use confu_control::{Caller, Connection, Scopes, Server};
use confu_json::Value;
use confu_session::Actor;
use confu_song::Project;
use proptest::prelude::*;

use crate::server::{ask, error, number, open, open_as, result, server_with, text};

/// A server with the trailer, a caller, and what they say to each other.
struct Talk {
    server: Server,
    caller: Connection,
}

impl Talk {
    fn new(project: Project) -> Self {
        let mut server = server_with(project);
        let caller = open(&mut server);
        Self { server, caller }
    }

    fn trailer() -> Self {
        Self::new(Project::trailer())
    }

    /// The text `method` answers with.
    fn say(&mut self, method: &str, params: &str) -> String {
        let reply = ask(&mut self.server, &mut self.caller, method, params);
        text(result(&reply), &["text"]).to_string()
    }

    /// The message `method` refuses with, after which nothing has changed.
    fn refused(&mut self, method: &str, params: &str) -> String {
        let (project, rev) = (self.project().clone(), self.server.session().rev());
        let reply = ask(&mut self.server, &mut self.caller, method, params);
        let message = text(error(&reply), &["message"]).to_string();
        assert!(*self.project() == project && self.server.session().rev() == rev);
        message
    }

    fn project(&self) -> &Project {
        self.server.session().project()
    }

    /// The steps `track` plays in `pattern`, from 1.
    fn steps(&self, pattern: &str, track: &str) -> Vec<usize> {
        let p = self.project();
        let pattern = p.patterns().iter().find(|x| x.name == pattern).unwrap();
        let track = p.tracks().iter().find(|x| x.name == track).unwrap();
        let steps = pattern.sequence(track.seq).unwrap().steps.iter();
        let on = steps.enumerate().filter(|(_, s)| s.is_some());
        on.map(|(i, _)| i + 1).collect()
    }

    fn sections(&self) -> Vec<(&str, u32)> {
        let p = self.project();
        let rows = p.songs()[0].rows.iter();
        rows.map(|r| (p.pattern(r.pattern).unwrap().name.as_str(), r.bars))
            .collect()
    }
}

#[test]
fn the_song_reads_as_one_page() {
    let mut t = Talk::trailer();
    let page = t.say("doc.look", "{}");
    for line in [
        "Trailer: 122 bpm, A minor, 4/4, swing 20%, 85 bars (2:46), 13 sections, 12 tracks",
        "3 Groove: bars 9-16 (8), plays ",
        "10 Stop: bar 61 (1 of 2/4), plays ",
    ] {
        assert!(page.contains(line), "{line}\n{page}");
    }
    assert!(page.len() < 4_000, "{} bytes", page.len());
    for project in [Project::factory(), Project::legacy_factory()] {
        assert!(Talk::new(project).say("doc.look", "{}").contains("Tracks"));
    }
}

#[test]
fn hits_change_and_say_what_was_there() {
    let mut t = Talk::trailer();
    let was = t.steps("Break", "Pad");
    let said = t.say(
        "doc.hits",
        r#"{"pattern":"break","changes":[{"track":"kick","do":"set","steps":"every beat"},{"track":"Clap","do":"set","steps":[5,13]}]}"#,
    );
    assert!(said.contains("Kick: was silent; now 1 5 9 13."), "{said}");
    assert_eq!(t.steps("Break", "Kick"), [1, 5, 9, 13]);
    assert_eq!(t.steps("Break", "Clap"), [5, 13]);
    assert_eq!(t.steps("Break", "Pad"), was);
    assert_eq!(t.server.session().rev(), 1);

    let reply = ask(&mut t.server, &mut t.caller, "doc.undo", "{}");
    assert_eq!(number(result(&reply), &["revision"]), 2.0);
    assert!(t.project() == &Project::trailer());
}

#[test]
fn changes_run_in_order_each_on_what_the_last_left() {
    let mut t = Talk::trailer();
    t.say(
        "doc.hits",
        r#"{"pattern":"Break","changes":[{"track":"Kick","do":"set","steps":"1 5"},{"track":"Kick","do":"add","steps":9},{"track":"Kick","do":"later"},{"track":"Kick","do":"remove","steps":"6"}]}"#,
    );
    assert_eq!(t.steps("Break", "Kick"), [2, 10]);
    t.say(
        "doc.sound",
        r#"{"changes":[{"track":"Bass","control":"Volume","to":"-6 dB"},{"track":"Bass","control":"Volume","by":"-3"}]}"#,
    );
    let page = t.say("doc.look", r#"{"track":"Bass"}"#);
    assert!(page.contains("Volume: -9 dB"), "{page}");
}

#[test]
fn notes_are_written_as_they_are_read() {
    let mut t = Talk::trailer();
    let line = "1 A1, 5 A1, 9 C2+E2, 13 D2";
    let changes = format!(
        r#"{{"pattern":"Break","changes":[{{"track":"Bass","do":"set","steps":"{line}"}}]}}"#
    );
    let said = t.say("doc.hits", &changes);
    assert!(said.contains(&format!("now {line}.")), "{said}");
    let page = t.say("doc.look", r#"{"pattern":"Break","track":"Bass"}"#);
    assert!(page.contains(line), "{page}");
    // What a page says of every pattern reads back as the same steps.
    let before = t.project().clone();
    for pattern in before.patterns() {
        let page = t.say("doc.look", &format!(r#"{{"pattern":"{}"}}"#, pattern.name));
        for line in page.lines().skip(1).filter(|l| !l.starts_with("Silent")) {
            let (track, steps) = line.split_once(": ").unwrap();
            let track = track.split(',').next().unwrap();
            let change = format!(r#"{{"track":"{track}","do":"set","steps":"{steps}"}}"#);
            let params = format!(r#"{{"pattern":"{}","changes":[{change}]}}"#, pattern.name);
            let said = t.say("doc.hits", &params);
            assert!(said.contains("stays"), "{line}: {said}");
        }
    }
}

#[test]
fn what_is_added_keeps_the_step_it_joins() {
    let mut t = Talk::trailer();
    let change =
        |what: &str| format!(r#"{{"pattern":"Groove","changes":[{{"track":"Bass",{what}}}]}}"#);
    let track = |t: &Talk| {
        t.project()
            .tracks()
            .iter()
            .find(|x| x.name == "Bass")
            .unwrap()
            .seq
    };
    let steps = |t: &Talk| {
        let p = t.project();
        let pattern = p.patterns().iter().find(|x| x.name == "Groove").unwrap();
        pattern.sequence(track(t)).unwrap().steps.clone()
    };
    let was = steps(&t);
    t.say("doc.hits", &change(r#""do":"higher","by":12"#));
    t.say("doc.hits", &change(r#""do":"lower","by":12"#));
    let now = steps(&t);
    let said = t.say("doc.hits", &change(r#""do":"add","steps":"1 4""#));
    assert!(said.contains("Bass: stays 1 A1, 4 A1,"), "{said}");
    for (was, now) in was.iter().zip(now.iter()) {
        let note = |s: &confu_song::Step| (s.note.unwrap_or(0), s.velocity, s.locks.clone());
        assert_eq!(was.as_ref().map(note), now.as_ref().map(note));
    }
}

#[test]
fn a_sound_edit_says_which_way_it_went() {
    let mut t = Talk::trailer();
    for (change, right) in [
        (
            r#""track":"Acid","control":"cutoff","turn":"up""#,
            "(brighter)",
        ),
        (
            r#""track":"Acid","control":"cutoff","turn":"up""#,
            "Its own curve still moves it in Build",
        ),
        (
            r#""track":"Bass","control":"loudness","by":"-2 dB""#,
            "(quieter)",
        ),
        (
            r#""track":"Lead","control":"delay","by":"+4 dB""#,
            "Lead Delay Send: was 30%, now 47.5%",
        ),
        (
            r#""track":"Snare","control":"Reverb Send","to":"-12 dB""#,
            "now 25.1%",
        ),
        (
            r#""track":"Hat","control":"Pan","to":"30% left""#,
            "was 18% right, now 30% left (further left)",
        ),
        (
            r#""track":"Hat","control":"pan","by":"10% right""#,
            "now 20% left (further right)",
        ),
        (
            r#""track":"Hat","control":"Pan","to":"centre""#,
            "now centre",
        ),
        (r#""track":"Hat","control":"Pan","to":0.5"#, "now 50% right"),
        (
            r#""track":"Rim","control":"Mute","to":"on""#,
            "was off, now on",
        ),
        (
            r#""track":"Rim","control":"Mute","to":true"#,
            "is on already",
        ),
        (
            r#""track":"Lead","control":"Fine","to":"-7 cents""#,
            "was 0 cents, now -7 cents (lower)",
        ),
        (r#""track":"Lead","control":"fine","by":10"#, "now 3 cents"),
        (
            r#""track":"Song","control":"Tempo","to":140"#,
            "was 122 bpm, now 140 bpm (faster)",
        ),
        (
            r#""track":"Master","control":"Volume","by":-1"#,
            "(quieter)",
        ),
    ] {
        let said = t.say("doc.sound", &format!(r#"{{"changes":[{{{change}}}]}}"#));
        assert!(said.contains(right), "{change}: {said}");
    }
    assert_eq!(t.project().songs()[0].tempo, 140.0);
}

#[test]
fn an_effect_turns_off_and_on() {
    let mut t = Talk::trailer();
    let set = |to: &str| {
        format!(r#"{{"changes":[{{"track":"Acid","control":"Distortion","to":"{to}"}}]}}"#)
    };
    t.say("doc.sound", &set("off"));
    assert!(t.say("doc.look", "{}").contains("Distortion (off)"));
    t.say("doc.sound", &set("on"));
    assert!(t.project() == &Project::trailer());
}

#[test]
fn sections_move_copy_go_and_change_length() {
    let mut t = Talk::trailer();
    let was: Vec<String> = t.sections().iter().map(|(n, _)| n.to_string()).collect();
    t.say(
        "doc.arrange",
        r#"{"section":"Solo","do":"move","before":"Break"}"#,
    );
    let names: Vec<&str> = t.sections().iter().map(|(n, _)| *n).collect();
    assert_eq!(names[6..9], ["Drop", "Solo", "Break"]);
    t.say(
        "doc.arrange",
        r#"{"section":"Solo","do":"move","after":"Break"}"#,
    );
    assert_eq!(
        t.sections().iter().map(|(n, _)| *n).collect::<Vec<_>>(),
        was
    );

    t.say(
        "doc.arrange",
        r#"{"section":"Groove","do":"copy","after":"End","bars":2}"#,
    );
    assert_eq!(t.sections()[13], ("Groove", 2));
    let page = t.say("doc.look", "{}");
    assert!(page.contains("14 Groove (2): bars 86-87 (2)"), "{page}");
    t.say("doc.arrange", r#"{"section":"Groove (2)","do":"remove"}"#);
    t.say("doc.arrange", r#"{"section":"3","do":"bars","bars":16}"#);
    assert_eq!(t.sections()[2], ("Groove", 16));
    assert_eq!(t.sections().len(), 13);
}

/// The trailer with its Groove once more after the Solo, as `Groove (2)`.
fn twice() -> Talk {
    let mut t = Talk::trailer();
    t.say(
        "doc.arrange",
        r#"{"section":"Groove","do":"copy","after":"Solo"}"#,
    );
    t
}

#[test]
fn one_section_changes_alone() {
    let mut t = twice();
    let before = t.project().clone();
    let kick = t.steps("Groove", "Kick");
    let said = t.say(
        "doc.hits",
        r#"{"section":"Groove (2)","changes":[{"track":"Kick","do":"clear"},{"track":"Clap","do":"add","steps":"3"}]}"#,
    );
    assert!(said.contains("\nSection 10 Groove (2) only\n"), "{said}");
    assert!(
        said.contains("Kick (now from Take 1): was 1 ") && said.contains("; now silent."),
        "{said}"
    );
    assert!(said.contains("Clap (now from Take 1): was 5 13; now 3 5 13."));
    assert_eq!(t.steps("Groove", "Kick"), kick);
    assert_eq!(t.steps("Groove", "Clap"), [5, 13]);
    let patterns = |t: &Talk| t.project().patterns().len();
    assert_eq!(patterns(&t), before.patterns().len() + 1, "one for both");

    // The section has patterns of its own now, and keeps to them.
    let said = t.say(
        "doc.hits",
        r#"{"section":"10","changes":[{"track":"Kick","do":"set","steps":"1"}]}"#,
    );
    assert!(
        said.contains("Kick (from Take 1): was silent; now 1."),
        "{said}"
    );
    assert_eq!(patterns(&t), before.patterns().len() + 1);
    assert_eq!(t.steps("Take 1", "Kick"), [1]);

    let page = t.say("doc.look", r#"{"section":"Groove (2)"}"#);
    assert!(
        page.starts_with("Section 10 Groove (2), bars 61-68 (8)."),
        "{page}"
    );
    assert!(page.contains("Kick (from Take 1), 16 steps: 1\n"), "{page}");
    let page = t.say("doc.look", r#"{"pattern":"Groove"}"#);
    let played = "Played in: 3 Groove (8 bars), 10 Groove (2) (8 bars, its own Kick, Clap).";
    assert!(page.contains(played), "{page}");

    // An edit of the pattern says where it is not heard.
    let said = t.say(
        "doc.hits",
        r#"{"pattern":"Groove","changes":[{"track":"Kick","do":"add","steps":"4"},{"track":"Hat","do":"thin"}]}"#,
    );
    assert!(
        said.contains("\nPattern Groove, in Groove, Groove (2)\n"),
        "{said}"
    );
    assert!(
        said.contains(" 16. Not in Groove (2), which has its own Kick."),
        "{said}"
    );
    assert_eq!(said.matches("Not in").count(), 1);

    for _ in 0..3 {
        t.say("doc.undo", "{}");
    }
    assert!(*t.project() == before);
}

#[test]
fn a_section_edit_makes_no_pattern_it_does_not_need() {
    // The only section that plays its pattern, a change that changes nothing,
    // and a section given as a pattern.
    let mut t = twice();
    let before = t.project().patterns().len();
    let edit = |place: &str, what: &str| format!(r#"{{{place},"changes":[{{{what}}}]}}"#);
    let kick = r#""track":"Kick","do":"set","steps":"1 5""#;
    let said = t.say("doc.hits", &edit(r#""section":"Break""#, kick));
    assert!(said.contains("Kick: was silent; now 1 5."), "{said}");
    assert_eq!(t.steps("Break", "Kick"), [1, 5]);
    let same = r#""track":"Clap","do":"set","steps":"5 13""#;
    let said = t.say("doc.hits", &edit(r#""section":"Groove (2)""#, same));
    assert!(said.contains("Clap: stays 5 13."), "{said}");
    assert_eq!(t.project().patterns().len(), before);
    let said = t.say("doc.hits", &edit(r#""pattern":"Groove (2)""#, kick));
    assert!(said.contains("\nSection 10 Groove (2) only\n"), "{said}");
    assert_eq!(t.project().patterns().len(), before + 1);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Whatever is changed in one section, every other plays what it played.
    #[test]
    fn a_section_edit_is_heard_nowhere_else(
        edits in prop::collection::vec((0usize..14, 0usize..12, 1usize..9), 1..5)
    ) {
        let mut t = twice();
        for (section, track, step) in edits {
            let before = t.project().clone();
            let name = &before.tracks()[track].name;
            let note = if track < 6 { "" } else { " C3" };
            let change = format!(r#"{{"track":"{name}","do":"set","steps":"{step}{note}"}}"#);
            t.say("doc.hits", &format!(r#"{{"section":"{}","changes":[{change}]}}"#, section + 1));
            let after = t.project();
            let rows = before.songs()[0].rows.iter().zip(&after.songs()[0].rows);
            for (i, (was, now)) in rows.enumerate() {
                for (j, lane) in before.tracks().iter().enumerate() {
                    let old = before.sequence(lane.seq, was.plays(lane.seq)).unwrap();
                    let new = after.sequence(lane.seq, now.plays(lane.seq)).unwrap();
                    if (i, j) == (section, track) {
                        let mut on = new.steps.iter().take(new.length as usize);
                        prop_assert_eq!(on.position(Option::is_some), Some(step - 1));
                    } else {
                        prop_assert_eq!(old, new, "section {}, track {}", i + 1, lane.name);
                    }
                }
            }
        }
    }
}

#[test]
fn hits_are_soft_and_hard() {
    let mut t = Talk::trailer();
    let mut hits = |what: &str| {
        let params = format!(r#"{{"pattern":"Break","changes":[{{"track":"Kick",{what}}}]}}"#);
        t.say("doc.hits", &params)
    };
    let said = hits(r#""do":"set","steps":"1 5 9 13 (soft 3 7; hard 9)""#);
    assert!(
        said.contains("now 1 3 5 7 9 13 (soft 3 7; hard 9)."),
        "{said}"
    );
    let said = hits(r#""do":"soft","steps":"every beat""#);
    assert!(said.contains("(soft 1 3 5 7 9 13)."), "{said}");
    let said = hits(r#""do":"normal""#);
    assert!(said.contains("now 1 3 5 7 9 13."), "{said}");
    let said = hits(r#""do":"hard","steps":"1 2""#);
    assert!(said.contains("(hard 1)."), "{said}");
    let said = hits(r#""do":"add","steps":"4 soft, 16 hard""#);
    assert!(
        said.contains("now 1 3 4 5 7 9 13 16 (soft 4; hard 1 16)."),
        "{said}"
    );
    let told = t.refused(
        "doc.hits",
        r#"{"pattern":"Break","changes":[{"track":"Kick","do":"soft","steps":"2"}]}"#,
    );
    assert!(told.contains("no hit there"), "{told}");
    // A soft hit keeps how soft it is when it is written back.
    let page = t.say("doc.look", r#"{"pattern":"Groove","track":"Snare"}"#);
    assert!(page.contains("(soft "), "{page}");
}

#[test]
fn drums_take_a_kit_by_its_name() {
    let mut t = Talk::trailer();
    let steps = t.steps("Groove", "Clap");
    let page = t.say("doc.look", r#"{"track":"Clap"}"#);
    let line = "Kit: its own (one of Main Stage, 808, 909,";
    assert!(page.contains(line), "{page}");
    let kit =
        |to: &str| format!(r#"{{"changes":[{{"track":"Clap","control":"Kit","to":"{to}"}}]}}"#);
    let said = t.say("doc.sound", &kit("909"));
    assert!(
        said.ends_with("\nClap Kit: was its own, now 909."),
        "{said}"
    );
    assert_eq!(t.steps("Groove", "Clap"), steps);
    assert_eq!(t.server.session().rev(), 1);
    let page = t.say("doc.look", r#"{"track":"Clap"}"#);
    assert!(
        page.contains("Clap Tail: ") && !page.contains("Kick"),
        "{page}"
    );
    let said = t.say("doc.sound", &kit("909"));
    assert!(said.contains("Clap Kit: is 909 already."), "{said}");
    assert_eq!(t.server.session().rev(), 1, "nothing to do is no step");
    let said = t.say("doc.sound", &kit("main stage"));
    assert!(said.contains("was 909, now Main Stage."), "{said}");
    let told = t.refused("doc.sound", &kit("707"));
    assert!(told.contains("There are: Main Stage, 808, 909,"), "{told}");
    // Turned by hand, it is no kit by name.
    let knob = r#"{"changes":[{"track":"Clap","control":"Clap Decay","turn":"up"}]}"#;
    t.say("doc.sound", knob);
    assert!(t.say("doc.look", r#"{"track":"Clap"}"#).contains(line));
    // The Rim is a snare voice, and finds the pad of its name.
    let rim = r#"{"changes":[{"track":"Rim","control":"Kit","to":"808"}]}"#;
    t.say("doc.sound", rim);
    let page = t.say("doc.look", r#"{"track":"Rim"}"#);
    assert!(page.contains("Rim Bite: "), "{page}");
}

#[test]
fn a_refusal_names_what_there_is_and_changes_nothing() {
    let mut t = Talk::trailer();
    for (method, params, right) in [
        (
            "doc.look",
            r#"{"pattern":"Chorus"}"#,
            "There are: Intro, Pulse",
        ),
        ("doc.look", r#"{"track":"Flute"}"#, "There are: Kick"),
        (
            "doc.hits",
            r#"{"changes":[{"track":"Kick","do":"clear"}]}"#,
            "Say which `pattern`, or which `section`",
        ),
        (
            "doc.hits",
            r#"{"section":"Chorus","changes":[{"track":"Kick","do":"clear"}]}"#,
            "no section called Chorus",
        ),
        (
            "doc.hits",
            r#"{"pattern":"Groove","changes":[{"track":"Kick","do":"set","steps":"1 5"},{"track":"Clap","do":"add","steps":"99"}]}"#,
            "Change 2: There is no step 99",
        ),
        (
            "doc.hits",
            r#"{"pattern":"Groove","changes":[{"track":"Kick","do":"set"}]}"#,
            "needs `steps`",
        ),
        (
            "doc.hits",
            r#"{"pattern":"Groove","changes":[{"track":"Kick","do":"higher"}]}"#,
            "plays no notes",
        ),
        (
            "doc.sound",
            r#"{"changes":[{"track":"Bass","control":"Sparkle","turn":"up"}]}"#,
            "It has: Volume",
        ),
        (
            "doc.sound",
            r#"{"changes":[{"track":"Bass","control":"Volume"}]}"#,
            "Say one of `to`, `by` and `turn`",
        ),
        (
            "doc.arrange",
            r#"{"section":"Solo","do":"move"}"#,
            "Say where",
        ),
        (
            "doc.arrange",
            r#"{"section":"Chorus","do":"remove"}"#,
            "There are: Intro",
        ),
    ] {
        let told = t.refused(method, params);
        assert!(told.contains(right), "{params}: {told}");
        assert!(
            method == "doc.look" || told.ends_with("Nothing was changed."),
            "{told}"
        );
    }
}

#[test]
fn a_new_track_comes_by_its_instruments_name_and_takes_notes() {
    let mut t = Talk::trailer();
    let before = t.project().clone();
    let said = t.say("doc.add", r#"{"what":"strings","name":"Choir"}"#);
    assert!(said.contains("Choir: a new track, Strings,"), "{said}");
    assert!(said.contains("silent until"), "{said}");
    assert_eq!(t.project().tracks().len(), before.tracks().len() + 1);
    let notes = r#"{"pattern":"Break","changes":[{"track":"Choir","do":"set","steps":"1 A3+C4+E4 for a bar"}]}"#;
    let said = t.say("doc.hits", notes);
    assert!(said.contains("now 1 A3+C4+E4 for 16."), "{said}");
    let read = t.say("doc.look", r#"{"pattern":"Break"}"#);
    assert!(read.contains("1 A3+C4+E4 for 16"), "{read}");
    assert_eq!(t.steps("Break", "Choir"), [1]);
    t.say("doc.undo", "{}");
    t.say("doc.undo", "{}");
    assert_eq!(*t.project(), before);
}

#[test]
fn a_new_track_takes_the_place_of_one_when_the_mixer_is_full() {
    let mut t = Talk::trailer();
    while t.project().free_channel().is_some() {
        t.say("doc.add", r#"{"what":"Kick","name":"Spare"}"#);
    }
    let full = t.project().clone();
    // The refusal says which tracks play nothing, and how to go on.
    let told = t.refused("doc.add", r#"{"what":"Strings"}"#);
    assert!(told.contains("Spare"), "{told}");
    assert!(told.contains("`instead`"), "{told}");
    assert!(!told.contains("Snare"), "it plays: {told}");
    let silent = full.tracks().last().unwrap().name.clone();
    let params = format!(r#"{{"what":"Strings","name":"Choir","instead":"{silent}"}}"#);
    let said = t.say("doc.add", &params);
    assert!(said.contains("Choir: a new track, Strings,"), "{said}");
    assert!(said.contains(&format!("{silent} is gone")), "{said}");
    let names: Vec<_> = t
        .project()
        .tracks()
        .iter()
        .map(|t| t.name.clone())
        .collect();
    assert_eq!(names.len(), full.tracks().len());
    assert!(names.contains(&"Choir".to_string()) && !names.contains(&silent));
    t.say("doc.undo", "{}");
    assert_eq!(*t.project(), full, "one undo brings it back");
    // An effect takes no track's place.
    let told = t.refused(
        "doc.add",
        r#"{"what":"Reverb","track":"Snare","instead":"Kick"}"#,
    );
    assert!(told.contains("instead"), "{told}");
}

#[test]
fn an_empty_track_grows_to_what_the_others_play() {
    let mut t = Talk::trailer();
    let p = t.project();
    let long = |p: &Project| {
        let longest = |x: &confu_song::Pattern| {
            let steps = p.tracks().iter().filter_map(|t| x.sequence(t.seq));
            steps.map(|s| s.length).max().unwrap_or(0)
        };
        let found = p.patterns().iter().find(|x| longest(x) > 16);
        found.map(|x| (x.name.clone(), longest(x)))
    };
    let (pattern, length) = long(p).expect("the trailer has a pattern of more than a bar");
    t.say("doc.add", r#"{"what":"Strings","name":"Choir"}"#);
    let before = t.project().clone();
    let hits =
        |what: &str| format!(r#"{{"pattern":"{pattern}","changes":[{{"track":"Choir",{what}}}]}}"#);
    // A bar that fits stays a bar, and repeats.
    t.say("doc.hits", &hits(r#""do":"set","steps":"1 A3""#));
    let of = |t: &Talk| {
        let p = t.project();
        let pattern = p.patterns().iter().find(|x| x.name == pattern).unwrap();
        pattern
            .sequence(p.tracks().last().unwrap().seq)
            .unwrap()
            .length
    };
    assert_eq!(of(&t), 16);
    t.say("doc.undo", "{}");
    t.say("doc.hits", &hits(r#""do":"set","steps":"1 A3, 19 C4""#));
    assert_eq!(of(&t), length);
    assert_eq!(t.steps(&pattern, "Choir"), [1, 19]);
    t.say("doc.undo", "{}");
    assert_eq!(*t.project(), before, "one undo takes back steps and length");
    let told = t.refused("doc.hits", &hits(r#""do":"set","steps":"1 A3, 999 C4""#));
    assert!(told.contains(&format!("steps 1 to {length}")), "{told}");
}

/// The words the tool `add` lists for `what`.
fn offered(t: &mut Talk) -> Value {
    let caller = Caller {
        actor: Actor::Client(7),
        name: "agent".to_string(),
        scopes: Scopes::ALL,
    };
    let line = format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{{"_meta":{{"io.modelcontextprotocol/protocolVersion":"{}","io.modelcontextprotocol/clientCapabilities":{{}}}}}}}}"#,
        mcp::VERSION
    );
    let Outcome::Reply(listed) = mcp::handle(&mut t.server, &caller, &line, 0.0) else {
        panic!("a list of tools")
    };
    let listed = confu_json::parse(&listed).unwrap();
    let tools = listed.get("result").unwrap().get("tools").unwrap();
    let mut tools = tools.as_array().unwrap().iter();
    let add = tools.find(|tool| text(tool, &["name"]) == "add").unwrap();
    ["inputSchema", "properties", "what", "enum"]
        .iter()
        .fold(add, |v, key| v.get(key).unwrap())
        .clone()
}

#[test]
fn every_instrument_and_effect_on_offer_goes_in() {
    let mut t = Talk::new(Project::factory());
    let Value::Array(offered) = offered(&mut t) else {
        panic!("a list of words")
    };
    assert!(offered.len() > 20, "{offered:?}");
    for what in offered {
        let what = what.as_str().unwrap();
        let before = t.project().clone();
        let said = t.say("doc.add", &format!(r#"{{"what":"{what}","track":"Bass"}}"#));
        assert!(
            said.starts_with("Done, as one undo step."),
            "{what}: {said}"
        );
        assert_ne!(*t.project(), before, "{what}");
        t.say("doc.undo", "{}");
        assert_eq!(*t.project(), before, "{what}: one undo step");
    }
}

#[test]
fn an_effect_goes_last_on_a_track_a_group_or_the_master() {
    let mut t = Talk::trailer();
    let said = t.say("doc.add", r#"{"what":"Reverb","track":"the bass"}"#);
    let line = t.say("doc.look", "{}");
    let line = line.lines().find(|l| l.starts_with("Bass:")).unwrap();
    assert!(line.contains("Reverb,"), "{line}");
    assert!(
        said.contains("Reverb") && said.contains("Reverb Wet"),
        "{said}"
    );
    t.say(
        "doc.sound",
        r#"{"changes":[{"track":"Bass","control":"Reverb Wet","turn":"down"}]}"#,
    );
    let said = t.say("doc.add", r#"{"what":"eq","track":"Master"}"#);
    assert!(said.contains("> EQ (2)."), "{said}");
}

#[test]
fn an_addition_that_cannot_be_says_why() {
    let mut t = Talk::trailer();
    for (params, right) in [
        (r#"{"what":"Banjo"}"#, "There are: Kit, "),
        (r#"{"what":"Reverb"}"#, "Which `track`"),
        (r#"{"what":"Reverb","track":"Flute"}"#, "There are: Kick"),
        (r#"{"what":"Reverb","track":"Song"}"#, "no effects"),
        (r#"{}"#, "what"),
    ] {
        let told = t.refused("doc.add", params);
        assert!(told.contains(right), "{params}: {told}");
        assert!(told.ends_with("Nothing was changed."), "{told}");
    }
    while t.project().free_channel().is_some() {
        t.say("doc.add", r#"{"what":"Kick"}"#);
    }
    let told = t.refused("doc.add", r#"{"what":"Kick"}"#);
    assert!(told.contains("mixer channel"), "{told}");
}

#[test]
fn undo_without_a_revision_takes_back_only_ones_own() {
    let mut t = Talk::new(Project::factory());
    let hits = r#"{"pattern":"A1","changes":[{"track":"Kick","do":"clear"}]}"#;
    let name = t.project().patterns()[0].name.clone();
    let hits = hits.replace("A1", &name);
    t.say("doc.hits", &hits);
    let mut other = open_as(&mut t.server, 8);
    let rev = t.server.session().rev();
    let tempo = format!(
        r#"{{"expectedRevision":{rev},"commands":[{{"type":"setTempo","song":0,"tempo":99}}]}}"#
    );
    result(&ask(&mut t.server, &mut other, "doc.batch", &tempo));
    let told = t.refused("doc.undo", "{}");
    assert!(told.contains("not yours"), "{told}");
    let rev = t.server.session().rev();
    let known = format!(r#"{{"expectedRevision":{rev}}}"#);
    result(&ask(&mut t.server, &mut t.caller, "doc.undo", &known));
    assert_ne!(t.project().songs()[0].tempo, 99.0);
}

#[test]
fn an_edit_at_an_old_revision_is_refused() {
    let mut t = Talk::trailer();
    let change = r#""changes":[{"track":"Kick","control":"Mute","to":"on"}]"#;
    t.say("doc.sound", &format!("{{{change}}}"));
    let told = t.refused(
        "doc.sound",
        &format!(r#"{{"expectedRevision":0,{change}}}"#),
    );
    assert!(told.contains("revision 1"), "{told}");
    let log = ask(&mut t.server, &mut t.caller, "doc.log", r#"{"since":0}"#);
    let rows = result(&log)
        .get("changes")
        .and_then(Value::as_array)
        .unwrap();
    assert!(text(&rows[0], &["label"]).contains("Mute: was off, now on"));
}

#[test]
fn a_pedal_answers_to_the_name_on_its_face() {
    let mut t = Talk::new(Project::factory());
    let said = t.say("doc.add", r#"{"what":"marsattack","track":"Lead"}"#);
    assert!(said.contains("Echo Time"), "{said}");
    let turned = r#"{"changes":[{"track":"Lead","control":"Marsattack Tone","turn":"up"}]}"#;
    let said = t.say("doc.sound", turned);
    assert!(said.contains("Lead Echo Tone: was"), "{said}");
    let off = r#"{"changes":[{"track":"Lead","control":"the Marsattack","to":"off"}]}"#;
    let said = t.say("doc.sound", off);
    assert!(said.contains("Lead Echo: was on, now off"), "{said}");
    let page = t.say("doc.look", "{}");
    assert!(page.contains("Echo is Marsattack"), "{page}");
    let told = t.refused("doc.add", r#"{"what":"Banjo"}"#);
    assert!(told.contains("Echo (Marsattack)"), "{told}");
}

#[test]
fn undo_with_nothing_left_says_so() {
    let mut t = Talk::new(Project::factory());
    let nothing = "There is nothing of yours to undo. Nothing was changed.";
    assert_eq!(t.refused("doc.undo", "{}"), nothing);
    t.say("doc.add", r#"{"what":"Kick"}"#);
    t.say("doc.undo", "{}");
    assert_eq!(t.refused("doc.undo", "{}"), nothing);
}

#[test]
fn a_long_name_is_cut_and_the_answer_says_so() {
    let mut t = Talk::new(Project::factory());
    let said = t.say("doc.add", r#"{"what":"Hat","name":"Very long name"}"#);
    assert!(said.contains("a name has 8 letters at most"), "{said}");
    let said = t.say("doc.add", r#"{"what":"Hat","name":"Shaker"}"#);
    assert!(!said.contains("letters"), "{said}");
}

#[test]
fn a_value_out_of_range_reads_as_a_sentence() {
    let mut t = Talk::new(Project::factory());
    let loud = r#"{"changes":[{"track":"Bass","control":"Volume","to":"90 dB"}]}"#;
    let told = t.refused("doc.sound", loud);
    let right = "Volume cannot be 90 dB: it goes from off to 12 dB. Nothing was changed.";
    assert_eq!(told, right);
}
