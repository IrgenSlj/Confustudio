//! What a screen reader finds on every page of every product: a name and a
//! value for each control, and silence while the song plays.

use super::*;

/// What is wrong with the controls on show, each in a line.
fn faults(d: &Driver, page: &str) -> Vec<String> {
    let mut seen = 0;
    let mut faults = Vec::new();
    for (_, node) in (d.nodes.iter()).filter(|(_, n)| n.supports_action(Action::Focus)) {
        let name = d.name(node).unwrap_or_default();
        if name.trim().is_empty() {
            let at = node.bounds();
            faults.push(format!(
                "{page}: a {:?} has no name, at {at:?}",
                node.role()
            ));
        }
        if node.role() == Role::Slider && node.numeric_value().is_none() {
            faults.push(format!("{page}: {name:?} tells no value"));
        }
        seen += 1;
    }
    if seen < 10 {
        faults.push(format!("{page}: only {seen} controls"));
    }
    faults
}

/// Every control has a name, and every slider a value, on each page and
/// panel of the groovebox and on the other two products.
#[test]
fn every_control_on_every_page_has_a_name_and_a_value() {
    let mut wrong = Vec::new();
    for page in [
        Text::ShowSequencer,
        Text::ShowRoll,
        Text::ShowMixer,
        Text::ShowAutomation,
        Text::InstrumentKey,
        Text::Fx,
        Text::ShowProject,
        Text::ShowSettings,
    ] {
        let mut d = Driver::sized(vec2(1400.0, 900.0));
        d.tap(page.name());
        d.idle(500.0);
        wrong.extend(faults(&d, page.name()));
    }
    for product in ["PLAYER", "MIXER"] {
        let mut d = Driver::sized(vec2(1400.0, 900.0));
        d.frame(Vec::new());
        d.tap(product);
        d.idle(500.0);
        wrong.extend(faults(&d, product));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Playing says nothing after its start, whichever page is on show.
#[test]
fn a_playing_song_is_silent_to_a_screen_reader() {
    for page in [Text::ShowSequencer, Text::ShowMixer, Text::ShowRoll] {
        let mut d = Driver::sized(vec2(1400.0, 900.0));
        d.tap(page.name());
        d.key("Space", Modifiers::NONE);
        assert!(d.playing());
        d.idle(500.0);
        let said = d.status();
        for _ in 0..240 {
            d.frame(Vec::new());
            let now = d.status();
            let quiet = now == said || now.as_deref().is_none_or(str::is_empty);
            assert!(quiet, "{}: {now:?}", page.name());
        }
    }
}
