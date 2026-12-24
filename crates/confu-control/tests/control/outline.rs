//! What an agent reads of a project at first.

use confu_json::Value;
use confu_session::Session;
use confu_song::Project;

use crate::server::{ask, open, result, server, text};
use confu_control::Server;

#[test]
fn the_trailer_fits_a_page() {
    let trailer = Project::trailer();
    let whole = trailer.to_value().to_string().len();
    let ids = Box::new(|| "job".to_string());
    let mut s = Server::new(Session::new(trailer), "s1".to_string(), ids);
    let mut c = open(&mut s);
    let page = ask(&mut s, &mut c, "doc.outline", "{}").to_string().len();
    assert!(page < 10_000 && whole > 100_000, "{page} of {whole}");
}

#[test]
fn the_outline_names_what_the_commands_take() {
    let mut s = server();
    let mut c = open(&mut s);
    let reply = ask(&mut s, &mut c, "doc.outline", "{}");
    let page = result(&reply);
    let project: &Project = s.session().project();
    let saved = project.to_value();
    for part in ["songs", "tracks", "routing"] {
        assert_eq!(page.get(part), saved.get(part), "{part}");
    }
    assert_eq!(page.get("revision").and_then(Value::as_f64), Some(0.0));
    let patterns = page.get("patterns").and_then(Value::as_array);
    let first = &patterns.expect("patterns")[0];
    let kick = &project.tracks()[0];
    assert_eq!(text(first, &["name"]), project.patterns()[0].name);
    let sequence = project.patterns()[0].sequence(kick.seq).unwrap();
    let steps = text(first, &["steps", &kick.seq.to_string()]);
    assert_eq!(steps.len(), sequence.length as usize);
    for (step, mark) in sequence.steps.iter().zip(steps.chars()) {
        assert_eq!(step.is_some(), mark == 'x');
    }
    assert!(page.get("params").is_none());
}
