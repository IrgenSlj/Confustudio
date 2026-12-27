//! The project in plain words: what a page says, and that each edit does
//! what its words say, whole or not at all.

use confu_control::{Connection, Server};
use confu_json::Value;
use confu_song::Project;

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
        "10 Stop: bars 61-61 (1 of 2/4), plays ",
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
