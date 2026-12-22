//! Tests of the player's screen: its keys and the page each brings up.

use super::*;

/// A key brings up its page, one page at a time, and each player keeps
/// its own. The screen says that its track is an example.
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
    assert_eq!(screen.value(), Some(Text::ExampleTrack.name()));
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
