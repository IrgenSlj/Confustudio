//! `import` and `doc.load`: what they take, refuse and answer.

use confu_control::{Cut, Task};
use confu_json::Value;

use crate::server::{ask, error, open, result, server, text};

fn why(reply: &Value) -> (&str, &str) {
    let error = error(reply);
    let path = error.get("path").and_then(Value::as_str);
    (text(error, &["code"]), path.unwrap_or_default())
}

fn recording(digit: &str) -> String {
    let hash = digit.repeat(64);
    format!(r#"{{"hash":"{hash}","name":"take {digit}","bytes":4016}}"#)
}

/// A recording goes on a track in pads, and is cut again by its number; each
/// is one step, taken back whole.
#[test]
fn a_recording_is_loaded_and_cut_again() {
    let mut s = server();
    let mut c = open(&mut s);
    let factory = s.session().project().clone();
    let track = factory.tracks().last().unwrap().seq;
    let take = recording("a");
    let params = format!(
        r#"{{"expectedRevision":0,"track":{track},"recording":{take},"starts":[0,300,500]}}"#
    );
    let done = ask(&mut s, &mut c, "doc.load", &params);
    let number = |v: &Value, key: &str| v.get(key).unwrap().as_f64().unwrap();
    let pads = |v: &Value| -> Vec<(f64, f64)> {
        let pads = result(v).get("pads").unwrap().as_array().unwrap().iter();
        pads.map(|p| (number(p, "pad"), number(p, "start")))
            .collect()
    };
    assert_eq!(pads(&done), [(0.0, 0.0), (1.0, 300.0), (2.0, 500.0)]);
    let block = number(result(&done), "block") as u32;
    let sound = number(result(&done), "sound") as u32;
    assert_eq!(s.session().project().sound_of(block), Some(sound));

    let id = number(
        &result(&done).get("pads").unwrap().as_array().unwrap()[0],
        "recording",
    );
    let again =
        format!(r#"{{"expectedRevision":1,"track":{track},"recording":{id},"starts":[0,310]}}"#);
    let again = ask(&mut s, &mut c, "doc.load", &again);
    assert_eq!(pads(&again), [(0.0, 0.0), (1.0, 310.0)]);
    for revision in [2, 3] {
        let undo = format!(r#"{{"expectedRevision":{revision}}}"#);
        result(&ask(&mut s, &mut c, "doc.undo", &undo));
    }
    assert!(*s.session().project() == factory);
}

#[test]
fn a_wrong_load_is_refused_and_changes_nothing() {
    let mut s = server();
    let mut c = open(&mut s);
    let factory = s.session().project().clone();
    let track = factory.tracks()[0].seq;
    let take = recording("a");
    for (rest, code, path) in [
        (format!(r#""track":{track}"#), "invalid_params", "recording"),
        (format!(r#""recording":{take}"#), "invalid_params", "track"),
        (
            format!(r#""track":9999,"recording":{take}"#),
            "invalid_params",
            "",
        ),
        (
            format!(r#""track":{track},"recording":7"#),
            "not_found",
            "recording",
        ),
        (
            format!(r#""track":{track},"recording":"a""#),
            "invalid_params",
            "recording",
        ),
        (
            format!(r#""track":{track},"recording":{{"hash":"a"}}"#),
            "invalid_params",
            "recording",
        ),
        (
            format!(r#""track":{track},"recording":{take},"pad":64"#),
            "out_of_range",
            "pad",
        ),
        (
            format!(r#""track":{track},"recording":{take},"starts":[0.5]"#),
            "invalid_params",
            "starts",
        ),
        (
            format!(r#""track":{track},"recording":{take},"starts":[]"#),
            "invalid_params",
            "",
        ),
        (
            format!(r#""track":{track},"recording":{take},"starts":[4000]"#),
            "invalid_params",
            "",
        ),
        (
            format!(r#""track":{track},"recording":{take},"pad":1,"starts":[0]"#),
            "invalid_params",
            "",
        ),
    ] {
        let params = format!(r#"{{"expectedRevision":0,{rest}}}"#);
        let refused = ask(&mut s, &mut c, "doc.load", &params);
        assert_eq!(why(&refused), (code, path), "{rest}: {refused}");
    }
    let stale = format!(r#"{{"expectedRevision":5,"track":{track},"recording":{take}}}"#);
    let stale = ask(&mut s, &mut c, "doc.load", &stale);
    assert_eq!(why(&stale).0, "stale_revision");
    assert!(*s.session().project() == factory);
}

#[test]
fn an_import_is_told_how_to_cut() {
    let mut s = server();
    let mut c = open(&mut s);
    for (rest, cut) in [
        ("", None),
        (r#","hits":0.5"#, Some(Cut::Hits(0.5))),
        (r#","equal":16"#, Some(Cut::Equal(16))),
    ] {
        let params = format!(r#"{{"path":"a.wav"{rest}}}"#);
        let queued = ask(&mut s, &mut c, "import", &params);
        let asked = result(&queued).get("params").unwrap().to_string();
        assert_eq!(asked, params, "it says what it was asked");
        let work = s.next_job(0.0).unwrap();
        assert_eq!(work.task, Task::Import("a.wav".into(), cut));
        s.finish_job(&work.id, Ok(Value::Null), 0.0);
    }
    for (rest, path) in [
        (r#""hits":1.5"#, "hits"),
        (r#""equal":0"#, "equal"),
        (r#""equal":65"#, "equal"),
        (r#""hits":0,"equal":4"#, ""),
    ] {
        let params = format!(r#"{{"path":"a.wav",{rest}}}"#);
        let refused = ask(&mut s, &mut c, "import", &params);
        assert_eq!(why(&refused).1, path, "{refused}");
    }
}
