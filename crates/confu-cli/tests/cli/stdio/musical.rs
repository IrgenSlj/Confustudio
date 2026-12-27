//! Named hits over the same stdio tools as a musician's assistant.
use super::{Client, Value, at, folder, text, tool};

fn ask(c: &mut Client, name: &str, body: &str) -> Value {
    let v = c.ask(&tool(1, name, &body.replace('\n', "")));
    at(&v, "result.structuredContent").clone()
}

fn setup(c: &mut Client) -> Value {
    let init = ask(
        c,
        "apply",
        r#"{"expectedRevision":0,"commands":[
        {"type":"moveTrack","track":0,"index":2},
        {"type":"renamePattern","pattern":0,"name":"Verse"},
        {"type":"setRows","song":0,"rows":[{"pattern":0,"bars":1},{"pattern":0,"bars":1,"signature":"3/4"}]}
    ]}"#,
    );
    assert_eq!(at(&init, "revision"), &Value::from(1.0));
    let before = ask(c, "inspect", "{}");
    assert_ne!(at(&before, "value.tracks.0.id"), &Value::from(0.0));
    before
}

const HIT: &str = r#"{"hit":{"expectedRevision":1,"song":"Song 1","section":"Verse","occurrence":2,"track":"Kick","bar":1,"step":2,"scope":"occurrence","edit":{"velocity":0.3}}}"#;

#[test]
fn proto_musical_targets_one_reordered_track_in_the_second_verse() {
    let dir = folder("musical-verse");
    let mut c = Client::start(&["mcp", "--grant", "read,edit"], &dir);
    let before = setup(&mut c);
    let preview = ask(&mut c, "propose", HIT);
    let target = at(&preview, "target");
    for (field, n) in [
        ("track", 0),
        ("row", 2),
        ("firstBar", 2),
        ("bars", 1),
        ("bar", 1),
        ("step", 2),
        ("sourcePattern", 0),
        ("pattern", 1),
        ("uses", 2),
    ] {
        assert_eq!(at(target, field), &Value::from(f64::from(n)), "{field}");
    }
    assert_eq!(text(target, "meter"), "3/4");
    assert_eq!(text(target, "grid"), "1/16");
    assert_eq!(at(target, "before"), &Value::Null);
    assert_eq!(at(target, "after.velocity"), &Value::from(0.3));
    let paths: Vec<_> = at(&preview, "changes")
        .as_array()
        .unwrap()
        .iter()
        .map(|v| text(v, "path"))
        .collect();
    assert_eq!(paths, ["minReader", "songs.0.rows.1.tracks", "patterns.1"]);
    assert_eq!(ask(&mut c, "inspect", "{}"), before);
    let batch = at(&preview, "batch");
    assert_eq!(at(batch, "commands.2.step"), &Value::from(1.0));
    let applied = ask(&mut c, "apply", &batch.to_string());
    assert_eq!(at(&applied, "revision"), &Value::from(2.0));
    let after = ask(&mut c, "inspect", "{}");
    assert_eq!(
        at(&after, "value.patterns.0"),
        at(&before, "value.patterns.0")
    );
    assert_eq!(
        at(&after, "value.songs.0.rows.0"),
        at(&before, "value.songs.0.rows.0")
    );
    assert_eq!(
        at(&after, "value.songs.0.rows.1.tracks").to_string(),
        r#"{"0":1}"#
    );
    let lanes = |v: &Value, path: &str| {
        let mut lanes = at(v, path).as_array().unwrap().to_vec();
        lanes.retain(|l| at(l, "track") != &Value::from(0.0));
        lanes
    };
    assert_eq!(
        lanes(&after, "value.patterns.1.tracks"),
        lanes(&before, "value.patterns.0.tracks")
    );
    let kick = at(&after, "value.patterns.1.tracks")
        .as_array()
        .unwrap()
        .iter()
        .find(|l| at(l, "track") == &Value::from(0.0))
        .unwrap();
    assert_eq!(at(kick, "steps.1"), at(target, "after"));
    assert_eq!(
        text(&ask(&mut c, "propose", HIT), "error.code"),
        "stale_revision"
    );
    ask(&mut c, "undo", r#"{"expectedRevision":2}"#);
    assert_eq!(
        at(&ask(&mut c, "inspect", "{}"), "value"),
        at(&before, "value")
    );
    assert!(c.close().1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn proto_musical_targets_refuse_ambiguous_names_and_unreachable_positions() {
    let dir = folder("musical-choices");
    let mut c = Client::start(&["mcp", "--grant", "read,edit"], &dir);
    setup(&mut c);
    for (request, path) in [
        (HIT.replace(r#""occurrence":2,"#, ""), "hit.occurrence"),
        (
            HIT.replace(r#""occurrence":2"#, r#""occurrence":0"#),
            "hit.occurrence",
        ),
        (HIT.replace("Kick", "Missing"), "hit.track"),
        (HIT.replace(r#""step":2"#, r#""step":13"#), "hit.step"),
        (HIT.replace(r#""bar":1"#, r#""bar":2"#), "hit.bar"),
    ] {
        assert_eq!(text(&ask(&mut c, "propose", &request), "error.path"), path);
    }
    let both = ask(
        &mut c,
        "propose",
        &HIT.replace(r#""scope":"occurrence""#, r#""scope":"pattern""#),
    );
    assert_eq!(at(&both, "batch.commands").as_array().unwrap().len(), 1);
    assert_eq!(text(&both, "changes.0.path"), "patterns.0.tracks.0.steps.1");
    let duplicate = ask(
        &mut c,
        "apply",
        r#"{"expectedRevision":1,"commands":[
        {"type":"setTrackName","track":1,"name":"Kick"},
        {"type":"setLength","track":0,"pattern":0,"length":4}
    ]}"#,
    );
    assert_eq!(at(&duplicate, "revision"), &Value::from(2.0));
    let hit = HIT.replace("Revision\":1", "Revision\":2");
    let ambiguous = ask(&mut c, "propose", &hit);
    assert_eq!(text(&ambiguous, "error.path"), "hit.track");
    assert_eq!(
        at(&ambiguous, "error.details.choices")
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let by_id = hit.replace(r#""Kick""#, "0");
    assert_eq!(
        text(&ask(&mut c, "propose", &by_id), "error.path"),
        "hit.scope"
    );
    assert_eq!(
        at(&ask(&mut c, "outline", "{}"), "revision"),
        &Value::from(2.0)
    );
    assert!(c.close().1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn proto_musical_targets_copy_only_for_a_change_and_keep_names_distinct() {
    let dir = folder("musical-copy");
    let mut c = Client::start(&["mcp", "--grant", "read,edit"], &dir);
    setup(&mut c);
    let init = ask(
        &mut c,
        "apply",
        r#"{"expectedRevision":1,"commands":[
        {"type":"addPattern","at":1,"name":"Take 1","pattern":3},
        {"type":"editStep","track":0,"pattern":0,"step":1,"edit":{"velocity":0.4}}
    ]}"#,
    );
    assert_eq!(at(&init, "revision"), &Value::from(2.0));
    let hit = HIT.replace("Revision\":1", "Revision\":2");
    let same = ask(&mut c, "propose", &hit.replace("0.3", "0.4"));
    assert_eq!(at(&same, "changed"), &Value::Bool(false));
    assert_eq!(at(&same, "batch.commands").as_array().unwrap().len(), 1);
    let copy = ask(&mut c, "propose", &hit);
    assert_ne!(text(&copy, "batch.commands.0.name"), "Take 1");
    assert_eq!(at(&copy, "target.before.velocity"), &Value::from(0.4));
    let bad = ask(&mut c, "propose", &hit.replace(r#""Kick""#, "false"));
    assert_eq!(text(&bad, "error.code"), "invalid_params");
    assert!(c.close().1);
    std::fs::remove_dir_all(dir).unwrap();
}
