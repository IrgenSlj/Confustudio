//! Tests of what the studio keeps between visits: the set, the takes on the
//! players with their cues, the players' controls and the mixer.

use super::deck::{decks, load, player, screen, tone};
use super::*;

/// Gives the page's files of the mixer with three channels or fewer.
fn mixer_boards() {
    use confu_app::product::give;
    let two = include_str!("../../../../assets/boards/mx1-2ch.json");
    let four = include_str!("../../../../assets/boards/mx1-4ch.json");
    let controls = include_str!("../../../../assets/boards/mx1-controls.json");
    assert!(give("mx1-2ch", two) && give("mx1-4ch", four) && give("mx1-controls", controls));
}

/// Rests until everything there is to keep has been handed out; the last of
/// it.
pub(crate) fn kept(d: &mut Driver) -> String {
    for _ in 0..25 {
        d.hear(4_800);
        d.idle(100.0);
    }
    d.studio.last().cloned().expect("something to keep")
}

/// The next visit: a page that kept `text` and still has the take.
pub(crate) fn next_visit(text: &str) -> Driver {
    let mut d = Driver::sized(vec2(1400.0, 1400.0));
    d.app.studio(text);
    d.frame(Vec::new());
    d
}

fn says(d: &Driver, name: &str) -> String {
    d.node(name).value().unwrap_or_default().to_owned()
}

/// A player with a take, a hot cue a second in and the tempo fader moved.
fn played() -> Driver {
    mixer_boards();
    let mut d = player();
    load(&mut d);
    d.tap("Play or pause deck");
    d.hear(48_000);
    d.tap("Hot cue B");
    d.hear(4_800);
    d.tap("Play or pause deck");
    d.hear(4_800);
    d.drag_by("Tempo fader", vec2(0.0, 30.0));
    d.tap(Text::Vinyl.name());
    d
}

#[test]
fn studio_sessions_cues_survive_a_reload() {
    let mut d = played();
    let (cues, tempo, vinyl) = (
        decks(&d)[0].cues,
        says(&d, "Tempo fader"),
        d.on(Text::Vinyl.name()),
    );
    assert!(cues[2].is_some_and(|cue| cue.at > 40_000), "{cues:?}");
    let text = kept(&mut d);

    let mut d = next_visit(&text);
    d.tap("PLAYER");
    d.frame(Vec::new());
    assert_eq!(screen(&d), Text::NoTake.name(), "the page looks for it");
    let (take, wave) = tone(&mut d.engine);
    d.app.recall(1, take, Some(wave));
    d.frame(Vec::new());
    d.hear(4_800);
    assert_eq!(screen(&d), "incoming · 00:08.0");
    assert_eq!(decks(&d)[0].cues, cues);
    assert_eq!(decks(&d)[0].head, 0, "it waits at its cue");
    assert_eq!(says(&d, "Tempo fader"), tempo);
    assert_eq!(d.on(Text::Vinyl.name()), vinyl);

    // An engine that starts later has them from the start.
    let patch = d.app.patch().expect("a song");
    let mut fresh = Engine::new(&confu_modules::MODULES, 48_000.0, 128);
    tone(&mut fresh);
    fresh.receive(&patch).expect("a patch");
    fresh.process(&mut [0.0; 128], &mut [0.0; 128]);
    d.engine = fresh;
    assert_eq!(decks(&d)[0].cues, cues);

    // The cues are the recording's: loaded anew it has them too.
    load(&mut d);
    d.hear(4_800);
    assert_eq!(decks(&d)[0].cues, cues);
    assert_eq!(kept(&mut played()), text, "the same again");
}

#[test]
fn studio_sessions_the_set_and_the_mixer_survive_a_reload() {
    let mut d = played();
    d.tap("Add a deck");
    d.frame(Vec::new());
    d.tap("+ PLAYER");
    d.frame(Vec::new());
    d.tap("MIXER");
    d.frame(Vec::new());
    d.drag_by("Channel 1 low EQ", vec2(0.0, 40.0));
    d.drag_by("Channel 2 fader", vec2(0.0, -60.0));
    let settings = |d: &Driver| ["Channel 1 low EQ", "Channel 2 fader"].map(|name| says(d, name));
    let (was, gains) = (settings(&d), d.engine.tracks().of(0).is_none());
    let text = kept(&mut d);

    let mut d = next_visit(&text);
    let (take, wave) = tone(&mut d.engine);
    d.app.recall(1, take, Some(wave));
    d.frame(Vec::new());
    d.tap("MIXER");
    d.frame(Vec::new());
    assert_eq!(settings(&d), was);
    assert!(gains);
    d.tap("PLAYER 1");
    d.frame(Vec::new());
    assert!(d.shows("Switch to PLAYER 2"));
}

/// Hands that never rest do not put it off.
#[test]
fn studio_sessions_are_kept_while_hands_move() {
    let mut d = player();
    load(&mut d);
    for i in 0..60 {
        d.moved(pos2(10.0 + i as f32, 10.0));
    }
    let text = d.studio.last().expect("kept within a second");
    assert!(text.contains("incoming"), "{text}");
}

/// Up is faster, as on the other faders; a text kept while up was slower
/// still says the same speed.
#[test]
fn pl1_tempo_up_is_faster() {
    let mut d = player();
    load(&mut d);
    d.drag_by("Tempo fader", vec2(0.0, -30.0));
    let faster = says(&d, "Tempo fader");
    assert!(faster.starts_with('+') && faster != "+0.00%", "{faster}");
    d.drag_by("Tempo fader", vec2(0.0, 80.0));
    assert!(says(&d, "Tempo fader").starts_with('−'));

    let mut d = next_visit(r#"{"version":1,"decks":[{"id":1,"tempo":1}]}"#);
    d.tap("PLAYER");
    d.frame(Vec::new());
    assert_eq!(says(&d, "Tempo fader"), "+10.00%");
}

/// A page that closes right after a move keeps the move.
#[test]
fn studio_sessions_a_closing_page_keeps_the_last_move() {
    let mut d = played();
    d.tap("MIXER");
    d.frame(Vec::new());
    kept(&mut d);
    d.drag_by("Channel 2 fader", vec2(0.0, -60.0));
    let was = says(&d, "Channel 2 fader");
    d.app.closing();
    d.frame(Vec::new());

    let mut d = next_visit(&d.studio.pop().expect("kept at once"));
    d.tap("MIXER");
    d.frame(Vec::new());
    assert_eq!(says(&d, "Channel 2 fader"), was);
}

/// Nothing to keep says nothing; what a page kept wrongly is let go; a take
/// that is gone from the browser leaves its player empty, its cues kept.
#[test]
fn studio_sessions_take_what_can_be_read() {
    let mut d = Driver::sized(vec2(1400.0, 1400.0));
    d.tap("Play");
    d.idle(1_500.0);
    assert!(d.studio.is_empty(), "{:?}", d.studio);

    for text in [
        "",
        "{",
        "[]",
        r#"{"version":1,"set":[4]}"#,
        r#"{"version":1,"set":[0,0,4,0,0,0,1,0,0]}"#,
        r#"{"version":1,"decks":[{"id":9,"hash":"00"},{"id":1,"range":77}],"mixer":{"x":1}}"#,
    ] {
        let mut d = next_visit(text);
        d.tap("PLAYER");
        d.frame(Vec::new());
        assert!(d.shows("MIXER"), "{text}");
    }

    let text = kept(&mut played());
    let mut d = next_visit(&text);
    d.idle(1_500.0);
    assert!(d.studio.is_empty(), "it waits for the page's word");
    let gone = confu_song::SampleRef {
        hash: text
            .split('"')
            .find(|word| word.len() == 64)
            .unwrap()
            .to_owned(),
        bytes: 0,
        name: String::new(),
    };
    d.app.recall(1, gone, None);
    d.idle(1_500.0);
    let after = d.studio.last().expect("the take left");
    assert!(
        after.contains("tracks") && !after.contains("incoming"),
        "{after}"
    );
}
