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
    for part in ["songs", "routing"] {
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

/// The saved routing counts channels from 0 and the mixer's controls from 1:
/// a caller who reads one and sets the other mutes the wrong track.
#[test]
fn the_outline_says_which_mixer_controls_are_a_tracks() {
    let mut s = server();
    let mut c = open(&mut s);
    let reply = ask(&mut s, &mut c, "doc.outline", "{}");
    let page = result(&reply).clone();
    let project = s.session().project().clone();
    let tracks = page.get("tracks").and_then(Value::as_array).unwrap();
    assert_eq!(tracks.len(), project.tracks().len());
    for (track, shown) in project.tracks().iter().zip(tracks) {
        let mixer = shown.get("mixer").expect("a track's mixer controls");
        let block = mixer.get("block").and_then(Value::as_f64).unwrap();
        let mute = format!("{}mute", text(mixer, &["controls"]));
        let params = format!(r#"{{"block":{block},"param":"{mute}"}}"#);
        let reply = ask(&mut s, &mut c, "doc.moves", &params);
        assert!(result(&reply).get("value").is_some(), "{mute}: {reply}");
        let voice = project.topology().voice(track.target).unwrap();
        assert_eq!(mute, format!("ch{}_mute", voice.channel + 1));
    }
}
