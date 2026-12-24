//! What an agent finds when it asks in a musician's words.

use confu_json::Value;
use confu_song::registry::COMMANDS;

use crate::server::{ask, error, open, result, server, text};

fn found(query: &str) -> Vec<String> {
    let mut s = server();
    let mut c = open(&mut s);
    let reply = ask(
        &mut s,
        &mut c,
        "commands",
        &format!(r#"{{"query":"{query}"}}"#),
    );
    let rows = result(&reply).get("commands").and_then(Value::as_array);
    let rows = rows.expect("commands").iter();
    rows.map(|r| text(r, &["name"]).to_string()).collect()
}

#[test]
fn everyday_words_give_the_right_command_first() {
    for (words, first) in [
        ("bpm", "setTempo"),
        ("make it faster", "setTempo"),
        ("chord", "setStep"),
        ("volume", "setParam"),
        ("filter", "setParam"),
        ("mute", "setParam"),
        ("add track", "insertTrack"),
        ("add a reverb", "insertBlock"),
        ("sidechain", "setKey"),
        ("automation", "setCurve"),
        ("delete the track", "removeTrack"),
        ("arrangement", "setRows"),
        ("tempo", "setTempo"),
        ("setKey", "setKey"),
    ] {
        let found = found(words);
        assert_eq!(
            found.first().map(String::as_str),
            Some(first),
            "{words}: {found:?}"
        );
    }
}

#[test]
fn a_word_nothing_answers_to_finds_nothing() {
    assert_eq!(found("zzyzx"), [""; 0]);
}

#[test]
fn every_command_is_found_first_by_its_own_name() {
    for spec in COMMANDS {
        assert_eq!(
            found(spec.name).first().map(String::as_str),
            Some(spec.name)
        );
    }
}

#[test]
fn a_slip_in_a_name_is_told_the_nearest_right_one() {
    let mut s = server();
    let mut c = open(&mut s);
    let block = {
        let project = s.session().project();
        project
            .tracks()
            .iter()
            .find(|t| t.name == "Bass")
            .unwrap()
            .target
    };
    let mut refused = |method: &str, params: &str| {
        let reply = ask(&mut s, &mut c, method, params);
        let e = error(&reply);
        (
            text(e, &["code"]).to_string(),
            text(e, &["details", "nearest"]).to_string(),
        )
    };
    let near = |code: &str, name: &str| (code.to_string(), name.to_string());
    assert_eq!(
        refused("commands", r#"{"name":"setTemop"}"#),
        near("unknown_command", "setTempo")
    );
    assert_eq!(
        refused(
            "doc.preview",
            r#"{"command":{"type":"settempo","song":0,"tempo":99}}"#
        ),
        near("unknown_command", "setTempo")
    );
    let set = format!(
        r#"{{"command":{{"type":"setParam","block":{block},"param":"cutof","value":900}}}}"#
    );
    assert_eq!(refused("doc.preview", &set), near("not_found", "cutoff"));
}
