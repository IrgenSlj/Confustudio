//! What an agent is told about curves: what moves a control, that a value it
//! sets is under a curve, and that sections do not lose theirs unsaid.

use confu_control::Server;
use confu_json::Value;

use crate::server::{ask, error, number, open, result, server, text};

/// The factory bass's instrument, and its track.
fn bass(s: &Server) -> (u32, u32) {
    let project = s.session().project();
    let track = project.tracks().iter().find(|t| t.name == "Bass").unwrap();
    (track.target, track.seq)
}

/// Applies `commands` as one step at the revision the project has.
fn apply(s: &mut Server, commands: &str) -> Value {
    let mut c = open(s);
    let rev = s.session().rev();
    let params = format!(r#"{{"expectedRevision":{rev},"commands":[{commands}]}}"#);
    ask(s, &mut c, "doc.batch", &params)
}

/// The kinds in `list`, in order.
fn kinds<'a>(answer: &'a Value, list: &str) -> Vec<&'a str> {
    let items = answer.get(list).and_then(Value::as_array).expect(list);
    items.iter().map(|m| text(m, &["by"])).collect()
}

/// A song of two sections of pattern 0, the second with a cutoff curve of
/// its own, over a pattern with one too.
fn curved(s: &mut Server) -> u32 {
    let (block, _) = bass(s);
    let done = apply(
        s,
        &format!(
            r#"{{"type":"setCurve","block":{block},"param":"cutoff","over":{{"pattern":0}},"points":[[0,300],[8,2000]]}},
            {{"type":"setRows","song":0,"rows":[{{"pattern":0,"bars":2}},
            {{"pattern":0,"bars":4,"curves":{{"{block}":{{"cutoff":[[0,500],[32,4000,"hold"]]}}}}}}]}}"#
        ),
    );
    result(&done);
    block
}

#[test]
fn moves_says_what_moves_a_control_strongest_first() {
    let mut s = server();
    let mut c = open(&mut s);
    let block = curved(&mut s);
    let (_, track) = bass(&s);
    let lock = format!(
        r#"{{"type":"setStep","track":{track},"pattern":0,"step":2,"value":{{"velocity":1,"chance":1,"condition":0,"ratchet":1,"micro":0,"locks":{{"cutoff":900}}}}}}"#
    );
    result(&apply(&mut s, &lock));
    let ask_for = |s: &mut Server, c: &mut _, block: u32, param: &str| {
        let params = format!(r#"{{"block":{block},"param":"{param}"}}"#);
        ask(s, c, "doc.moves", &params)
    };
    let reply = ask_for(&mut s, &mut c, block, "cutoff");
    let moves = result(&reply);
    assert_eq!(kinds(moves, "set"), ["steps", "section", "pattern"]);
    let set = moves.get("set").and_then(Value::as_array).unwrap();
    assert_eq!(number(&set[0], &["track"]), f64::from(track));
    assert!(set[0].get("steps").unwrap().to_string().contains('2'));
    assert_eq!(number(&set[1], &["over", "row"]), 1.0);
    assert_eq!(number(&set[2], &["over", "pattern"]), 0.0);

    let still = ask_for(&mut s, &mut c, block, "resonance");
    assert_eq!(kinds(result(&still), "set"), [""; 0]);
    let mixer = s.session().project().topology().mixer;
    let fader = ask_for(&mut s, &mut c, mixer, "ch1_gain");
    assert_eq!(kinds(result(&fader), "set"), [""; 0]);
    for (block, param) in [(9999, "cutoff"), (block, "warp")] {
        let e = ask_for(&mut s, &mut c, block, param);
        assert_eq!(text(error(&e), &["code"]), "not_found");
    }
}

#[test]
fn moves_tells_who_sets_a_value_under_a_curve() {
    let mut s = server();
    let block = curved(&mut s);
    let set = |param: &str, value: f64| {
        format!(r#"{{"type":"setParam","block":{block},"param":"{param}","value":{value}}}"#)
    };
    let done = apply(
        &mut s,
        &[set("cutoff", 700.0), set("resonance", 0.2)].join(","),
    );
    let moved = result(&done).get("moved").and_then(Value::as_array);
    let moved = moved.expect("a curve moves the cutoff");
    assert_eq!(moved.len(), 1);
    assert_eq!(text(&moved[0], &["param"]), "cutoff");
    assert_eq!(kinds(&moved[0], "set"), ["section", "pattern"]);
    let done = apply(&mut s, &set("resonance", 0.3));
    assert!(result(&done).get("moved").is_none());

    // One command alone answers as a batch does.
    let mut c = open(&mut s);
    let rev = s.session().rev();
    let params = format!(
        r#"{{"expectedRevision":{rev},"command":{}}}"#,
        set("cutoff", 800.0)
    );
    let done = ask(&mut s, &mut c, "doc.execute", &params);
    assert!(result(&done).get("moved").is_some());
}

#[test]
fn moves_of_a_section_are_not_dropped_unsaid() {
    let mut s = server();
    let block = curved(&mut s);
    let rows = |second: &str| {
        format!(
            r#"{{"type":"setRows","song":0,"rows":[{{"pattern":0,"bars":1}},{{"pattern":0,"bars":4{second}}}]}}"#
        )
    };
    let before = s.session().project().clone();
    let nested = format!(r#"{{"type":"batch","commands":[{}]}}"#, rows(""));
    for (sent, path) in [
        (rows(""), "commands.0.rows.0.curves"),
        (nested, "commands.0.commands.0.rows.0.curves"),
    ] {
        let refused = apply(&mut s, &sent);
        let e = error(&refused);
        assert_eq!(text(e, &["code"]), "invalid_params");
        assert_eq!(text(e, &["path"]), path);
        assert_eq!(*s.session().project(), before);
    }
    let kept = format!(r#","curves":{{"{block}":{{"cutoff":[[0,500]]}}}}"#);
    let said = rows(&kept).replace(r#""bars":1"#, r#""bars":1,"curves":{}"#);
    result(&apply(&mut s, &said));
    let dropped = said.replace(&kept, r#","curves":{}"#);
    result(&apply(&mut s, &dropped));
    // With none left there is nothing to lose.
    result(&apply(&mut s, &rows("")));
}

#[test]
fn proto_musical_targets_follow_overrides_and_report_the_selected_controls() {
    let mut s = server();
    let mut c = open(&mut s);
    let (block, track) = bass(&s);
    let setup = format!(
        r#"
        {{"type":"addPattern","pattern":4,"name":"Alt","at":1,"copy":0}},
        {{"type":"setLength","track":{track},"pattern":4,"length":32}},
        {{"type":"setCurve","block":{block},"param":"cutoff","over":{{"pattern":4}},"points":[[0,300],[8,2000]]}},
        {{"type":"setRows","song":0,"rows":[{{"pattern":0,"bars":1}},{{"pattern":0,"bars":1,"tracks":{{"{track}":4}}}},
        {{"pattern":0,"bars":2,"signature":"7/8","tracks":{{"{track}":4}},"curves":{{"{block}":{{"cutoff":[[0,500],[16,4000]]}}}}}}]}},
        {{"type":"setScene","index":1,"params":{{"{block}":{{"cutoff":800}}}}}}"#
    );
    result(&apply(&mut s, &setup.replace('\n', "")));
    let original = s.session().project().clone();
    let request = r#"{"hit":{"expectedRevision":1,"song":0,"section":0,"occurrence":3,"track":"Bass","bar":2,"step":1,"scope":"occurrence","edit":{"lock":"cutoff","value":900}}}"#;
    let answer = ask(&mut s, &mut c, "doc.preview", request);
    let target = result(&answer).get("target").unwrap();
    assert_eq!(number(target, &["sourcePattern"]), 4.0);
    assert_eq!(number(target, &["after", "locks", "cutoff"]), 900.0);
    assert_eq!(
        kinds(target, "sources"),
        ["lock", "section", "pattern", "scene"]
    );
    let batch = result(&answer).get("batch").unwrap();
    result(&ask(&mut s, &mut c, "doc.batch", &batch.to_string()));
    let updated = s.session().project();
    let rows = &updated.songs()[0].rows;
    assert_eq!(rows[..2], original.songs()[0].rows[..2]);
    assert_eq!(rows[2].curves, original.songs()[0].rows[2].curves);
    let lane = updated.sequence(track, rows[2].plays(track)).unwrap();
    assert_eq!(
        lane.steps[14].as_ref().unwrap().locks,
        [("cutoff".into(), 900.0)]
    );
    result(&ask(
        &mut s,
        &mut c,
        "doc.undo",
        r#"{"expectedRevision":2}"#,
    ));
    assert_eq!(*s.session().project(), original);
}
