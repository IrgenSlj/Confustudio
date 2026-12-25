//! Tests of the player's screen: its keys and the page each brings up.

use super::*;
use confu_app::Ask;

/// A key brings up its page, one page at a time, and each player keeps
/// its own. The screen says that it has no take.
#[test]
fn each_player_keeps_the_page_its_keys_bring_up() {
    let mut d = Driver::sized(vec2(1400.0, 900.0));
    d.frame(Vec::new());
    assert!(!d.shows(Text::DeckPage.name()), "none on the groovebox");
    d.tap("PLAYER");
    d.frame(Vec::new());
    let song = d.app.session().project().clone();
    let on = |d: &mut Driver| {
        [Text::DeckPage, Text::BrowsePage, Text::CuesPage].map(|key| d.on(key.name()))
    };
    assert_eq!(on(&mut d), [true, false, false]);
    let screen = d.node(Text::DeckScreen.name());
    assert_eq!(screen.value(), Some(Text::NoTake.name()));
    d.tap(Text::CuesPage.name());
    assert_eq!(on(&mut d), [false, false, true]);
    d.tap(Text::DeckPage.name());
    d.tap(Text::DeckPage.name());
    assert_eq!(on(&mut d), [true, false, false], "both decks");
    d.tap(Text::BrowsePage.name());
    assert_eq!(on(&mut d), [false, true, false]);

    d.tap("Add a deck");
    d.frame(Vec::new());
    d.tap("+ PLAYER");
    d.frame(Vec::new());
    assert_eq!(
        on(&mut d),
        [true, false, false],
        "the second starts on its deck"
    );
    d.tap("Switch to PLAYER 1");
    d.frame(Vec::new());
    assert_eq!(on(&mut d), [false, true, false]);
    assert_eq!(*d.app.session().project(), song, "a page is no edit");
}

/// The player on the bench, its board drawn, and nothing loaded.
fn player() -> Driver {
    use confu_app::product::give;
    let board = include_str!("../../../../assets/boards/pl1.json");
    let controls = include_str!("../../../../assets/boards/pl1-controls.json");
    assert!(give("pl1", board) && give("pl1-controls", controls));
    let mut d = Driver::sized(vec2(1400.0, 1400.0));
    d.frame(Vec::new());
    d.tap("PLAYER");
    d.frame(Vec::new());
    d
}

/// Loads eight seconds of a tone as the page does.
fn load(d: &mut Driver) {
    let pcm: Vec<f32> = (0..8 * 48_000).map(|i| (i as f32 * 0.05).sin()).collect();
    let sound = confu_assets::canonical(48_000, &[&pcm]).unwrap();
    let key = confu_assets::sha256::digest(&sound);
    let sample = confu_assets::Sample::from_canonical(&sound).unwrap();
    assert!(d.engine.install_sample(key, sample));
    let take = confu_song::SampleRef {
        hash: confu_assets::sha256::letters(&key),
        bytes: sound.len(),
        name: "incoming.wav".to_owned(),
    };
    d.app.select_take(take).unwrap();
    d.app
        .draw_take(confu_assets::wave::Wave::of(&sound).unwrap());
    d.frame(Vec::new());
}

fn screen(d: &Driver) -> String {
    let screen = d.node(Text::DeckScreen.name());
    screen.value().unwrap_or_default().to_owned()
}

/// The player asks for a take itself, then shows its name, its length and,
/// on the CUES page, the places its engine keeps.
#[test]
fn pl1_screen_shows_the_take_and_the_cues_its_deck_keeps() {
    let mut d = player();
    assert_eq!(screen(&d), Text::NoTake.name());
    d.tap(Text::LoadTake.name());
    assert_eq!(d.app.asks(), Some(Ask::Take));
    load(&mut d);
    assert_eq!(screen(&d), "incoming · 00:08.0");
    assert!(!d.shows(Text::LoadTake.name()), "the take is on show");

    d.tap("Play or pause deck");
    // Its brake lets go in a few milliseconds.
    d.hear(48_000);
    d.tap("Hot cue B");
    d.hear(24_000);
    d.tap(Text::CuesPage.name());
    d.frame(Vec::new());
    let said = screen(&d);
    let at = said.strip_prefix("incoming · B 00:0").expect("one cue");
    let at: f64 = at.parse().unwrap();
    assert!((0.9..=1.1).contains(&at), "{said}");

    d.tap(Text::BrowsePage.name());
    d.frame(Vec::new());
    assert!(d.shows(Text::LoadTake.name()), "another one");
}

/// The keys over a loop light while the deck turns in it, however it began.
#[test]
fn pl1_screen_the_loop_keys_light_with_the_loop_that_plays() {
    let mut d = player();
    load(&mut d);
    let looks = |d: &Driver| {
        ["Loop in", "Loop out", "Loop four beats", "Loop eight beats"].map(|key| d.ink(key).1)
    };
    d.tap("Play or pause deck");
    d.hear(4_800);
    let dark = looks(&d);
    d.tap("Loop four beats");
    d.hear(4_800);
    let lit = looks(&d);
    let changed: Vec<_> = dark.iter().zip(&lit).map(|(a, b)| a != b).collect();
    assert_eq!(changed, [true, true, true, false]);
    d.tap("Loop four beats");
    d.hear(4_800);
    assert_eq!(looks(&d), dark);
}

/// A key whose work is still to come says so and stays dark.
#[test]
fn pl1_screen_a_key_that_does_nothing_yet_does_not_light() {
    let mut d = player();
    for key in ["Key lock", "Quantize", "Tempo sync", "Tempo master"] {
        assert!(d.node(key).is_disabled(), "{key}");
    }
    let dark = d.ink("Key lock").1;
    d.tap("Key lock");
    d.idle(300.0);
    assert_eq!(d.ink("Key lock").1, dark);
}
