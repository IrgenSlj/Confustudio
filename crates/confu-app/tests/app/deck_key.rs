//! The key a deck shows, and the light it has when another's goes with it.

use confu_assets::tonality::Tonality;
use confu_widgets::strings::Text;
use egui::vec2;

use crate::Driver;
use crate::deck::{player, screen, tone};

/// Loads a take in `key`, on the player that has none, else on the first.
fn load(d: &mut Driver, key: Option<Tonality>) {
    let (take, wave) = tone(&mut d.engine);
    d.app.select_take(take).unwrap();
    d.app.draw_take(confu_assets::wave::Wave { key, ..wave });
    d.frame(Vec::new());
}

/// A minor beside C, its relative, fits; beside B flat minor it does not. A
/// deck that runs faster sounds higher, and its key goes with it.
#[test]
fn pl1_key_display_decks_say_their_keys_and_light_when_they_fit() {
    let fits = Text::KeyFits.name();
    let mut d = player();
    load(&mut d, None);
    assert_eq!(screen(&d), "incoming · 00:08.0", "it tells none");
    load(&mut d, Some(Tonality::new(9, true)));
    assert_eq!(
        screen(&d),
        "incoming · 00:08.0 · Am 8A",
        "alone it fits none"
    );

    d.tap("Add a deck");
    d.frame(Vec::new());
    d.tap("+ PLAYER");
    d.frame(Vec::new());
    assert!(!screen(&d).contains("8A"), "each deck its own");
    load(&mut d, Some(Tonality::new(0, false)));
    let lit = format!("C 8B · {fits}");
    assert!(screen(&d).ends_with(&lit), "{}", screen(&d));
    // Another on the first player: B flat minor, then A minor again.
    load(&mut d, Some(Tonality::new(10, true)));
    assert!(screen(&d).ends_with("C 8B"), "{}", screen(&d));
    load(&mut d, Some(Tonality::new(9, true)));
    assert!(screen(&d).ends_with(&lit), "{}", screen(&d));

    // At its fader's foot, 10 % slower, this deck sounds two semitones lower.
    d.drag_by("Tempo fader", vec2(0.0, 400.0));
    d.frame(Vec::new());
    assert!(screen(&d).ends_with("Bb 6B"), "{}", screen(&d));
    d.tap("Switch to PLAYER 1");
    d.frame(Vec::new());
    assert!(screen(&d).ends_with("Am 8A"), "{}", screen(&d));
}
