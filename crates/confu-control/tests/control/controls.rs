//! What an agent is told about controls: their names, ranges, choices and
//! values, so that it can set them without having seen the device.

use confu_control::Server;
use confu_json::Value;

use crate::server::{ask, error, number, open, result, server, text};

fn controls(s: &mut Server, params: &str) -> Value {
    let mut c = open(s);
    ask(s, &mut c, "doc.controls", params)
}

fn rows(reply: &Value) -> &[Value] {
    let rows = result(reply).get("controls").and_then(Value::as_array);
    rows.expect("controls")
}

fn row<'a>(reply: &'a Value, id: &str) -> &'a Value {
    let found = rows(reply).iter().find(|r| text(r, &["id"]) == id);
    found.unwrap_or_else(|| panic!("no `{id}` in {reply}"))
}

fn apply(s: &mut Server, commands: &str) -> Value {
    let mut c = open(s);
    let rev = s.session().rev();
    let params = format!(r#"{{"expectedRevision":{rev},"commands":[{commands}]}}"#);
    ask(s, &mut c, "doc.batch", &params)
}

fn bass(s: &Server) -> (u32, u32) {
    let project = s.session().project();
    let track = project.tracks().iter().find(|t| t.name == "Bass").unwrap();
    (track.target, track.seq)
}

#[test]
fn controls_gives_a_block_its_controls_and_what_they_stand_at() {
    let mut s = server();
    let (block, _) = bass(&s);
    let ask_for = format!(r#"{{"block":{block}}}"#);
    let before = controls(&mut s, &ask_for);
    let cutoff = row(&before, "cutoff");
    assert_eq!(text(cutoff, &["unit"]), "hz");
    let (min, max) = (number(cutoff, &["min"]), number(cutoff, &["max"]));
    assert!(min < number(cutoff, &["value"]) && number(cutoff, &["value"]) < max);

    let set = format!(r#"{{"type":"setParam","block":{block},"param":"cutoff","value":987}}"#);
    result(&apply(&mut s, &set));
    let after = controls(&mut s, &ask_for);
    assert_eq!(number(row(&after, "cutoff"), &["value"]), 987.0);
    assert_eq!(number(result(&after), &["revision"]), 1.0);
    assert_eq!(
        number(row(&after, "cutoff"), &["default"]),
        number(cutoff, &["default"])
    );
}

#[test]
fn every_range_controls_gives_is_one_the_project_takes() {
    let mut s = server();
    let blocks: Vec<u32> = s
        .session()
        .project()
        .topology()
        .blocks()
        .map(|b| b.id)
        .collect();
    for block in blocks {
        let reply = controls(&mut s, &format!(r#"{{"block":{block}}}"#));
        for end in ["min", "max", "default"] {
            let sets: Vec<String> = (rows(&reply).iter())
                .map(|control| {
                    let (id, value) = (text(control, &["id"]), number(control, &[end]));
                    format!(
                        r#"{{"type":"setParam","block":{block},"param":"{id}","value":{value}}}"#
                    )
                })
                .collect();
            result(&apply(&mut s, &sets.join(",")));
        }
    }
}

#[test]
fn choices_are_named_with_the_value_that_sets_each() {
    let mut s = server();
    let reply = controls(&mut s, r#"{"module":"confu.ducker"}"#);
    let source = row(&reply, "source");
    let choices = source.get("choices").and_then(Value::as_array).unwrap();
    let names: Vec<(f64, &str)> = (choices.iter())
        .map(|c| (number(c, &["value"]), text(c, &["name"])))
        .collect();
    assert_eq!(names, [(0.0, "Beat"), (1.0, "Key")]);
    assert!(source.get("value").is_none(), "a module stands at nothing");
    let port = controls(&mut s, r#"{"module":"confu.midi_out"}"#);
    assert_eq!(number(row(&port, "channel"), &["step"]), 1.0);
    assert!(row(&port, "channel").get("choices").is_none());
}

#[test]
fn a_block_with_many_controls_answers_in_parts_and_to_a_query() {
    let mut s = server();
    let mixer = s.session().project().topology().mixer;
    let all = controls(&mut s, &format!(r#"{{"block":{mixer}}}"#));
    let shown = rows(&all).len() as f64;
    assert!(number(result(&all), &["more"]) > 0.0);
    assert!(all.to_string().len() < 12_000, "{}", all.to_string().len());

    let some = controls(
        &mut s,
        &format!(r#"{{"block":{mixer},"query":"CH2_ send"}}"#),
    );
    assert!(!rows(&some).is_empty() && (rows(&some).len() as f64) < shown);
    assert_eq!(number(result(&some), &["more"]), 0.0);
    for r in rows(&some) {
        assert!(text(r, &["id"]).starts_with("ch2_"), "{r}");
    }
}

#[test]
fn a_track_has_the_controls_of_its_sequencer() {
    let mut s = server();
    let (_, track) = bass(&s);
    let reply = controls(&mut s, &format!(r#"{{"block":{track}}}"#));
    assert_eq!(text(result(&reply), &["module"]), "confu.seq");
    row(&reply, "length");
}

#[test]
fn controls_says_what_it_cannot_find() {
    let mut s = server();
    for (params, code, path) in [
        (r#"{"block":4000000}"#, "not_found", "block"),
        (r#"{"module":"confu.nope"}"#, "not_found", "module"),
        (r#"{"block":1.5}"#, "invalid_params", "block"),
        (r#"{}"#, "invalid_params", ""),
        (r#"{"block":1,"module":"confu.eq"}"#, "invalid_params", ""),
    ] {
        let reply = controls(&mut s, params);
        assert_eq!(text(error(&reply), &["code"]), code, "{params}");
        if !path.is_empty() {
            assert_eq!(text(error(&reply), &["path"]), path, "{params}");
        }
    }
}
