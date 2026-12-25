//! Tests of SHARE on the performance strip, the page played by hand.

use super::*;
use confu_app::{Ask, Share, To};

/// SHARE's name now.
fn share(d: &Driver) -> String {
    let names = d.nodes.iter().filter_map(|(_, n)| d.name(n));
    let mut keys = names.filter(|n| n.starts_with("Share "));
    let name = keys.next().expect("SHARE");
    assert_eq!(keys.next(), None);
    name
}

fn page(d: &mut Driver, share: Share) {
    d.app.shared(share, d.time * 1000.0);
    d.frame(Vec::new());
}

#[test]
fn capture_share_bars_a_drag_sets_the_length_and_a_tap_starts() {
    let mut d = Driver::sized(vec2(1024.0, 768.0));
    assert_eq!(share(&d), "Share 4 bars");
    d.drag("Share 4 bars", 40.0);
    let longer = share(&d);
    let bars: u32 = longer.split(' ').nth(1).unwrap().parse().unwrap();
    assert!(bars >= 8 && bars.is_power_of_two(), "{longer}");
    assert_eq!(d.app.asks(), None, "a drag takes nothing");

    // The arrows step it by one, and sideways as a drag does.
    d.focus_on(&longer);
    d.key("ArrowDown", Modifiers::NONE);
    assert_eq!(share(&d), format!("Share {} bars", bars - 1));
    while share(&d) != "Share 1 bar" {
        d.key("ArrowLeft", Modifiers::NONE);
    }
    d.key("ArrowUp", Modifiers::NONE);

    d.key("Enter", Modifiers::NONE);
    assert_eq!(d.app.asks(), Some(Ask::Share(2)));
    d.frame(Vec::new());
    assert_eq!(share(&d), "Share Wait");
    assert_eq!(d.node("Share Wait").toggled(), Some(Toggled::True));
    assert!(!d.playing(), "it waits for Play");
    assert!(!d.can_undo(), "the song is as it was");
}

#[test]
fn capture_last_bars_are_below_one_bar_on_the_key() {
    let mut d = Driver::sized(vec2(1024.0, 768.0));
    d.focus_on("Share 4 bars");
    for _ in 0..5 {
        d.key("ArrowDown", Modifiers::NONE);
    }
    assert_eq!(share(&d), "Share last 2");
    d.tap("Share last 2");
    assert_eq!(d.app.asks(), Some(Ask::Catch(2)));
    page(&mut d, Share::Bar(1));
    assert_eq!(share(&d), "Share bar 1/2");
    page(&mut d, Share::Ready { sheet: false });
    assert_eq!(share(&d), "Share Ready");
    // It stays at that: the next tap catches again.
    page(&mut d, Share::Idle);
    assert_eq!(share(&d), "Share last 2");
}

#[test]
fn capture_share_bars_count_and_a_second_tap_ends_them_early() {
    let mut d = Driver::sized(vec2(1024.0, 768.0));
    d.tap("Share 4 bars");
    assert_eq!(d.app.asks(), Some(Ask::Share(4)));
    page(&mut d, Share::Bar(3));
    assert_eq!(share(&d), "Share bar 3/4");
    // A drag now changes neither the take nor the next one's length.
    d.drag("Share bar 3/4", 40.0);
    assert_eq!((share(&d).as_str(), d.app.asks()), ("Share bar 3/4", None));
    d.tap("Share bar 3/4");
    assert_eq!(d.app.asks(), Some(Ask::EndShare));
    // A take that never began leaves nothing.
    page(&mut d, Share::Idle);
    assert_eq!(share(&d), "Share 4 bars");
}

#[test]
fn capture_share_bars_go_to_a_file_pl1_or_another_app() {
    let mut d = Driver::sized(vec2(1024.0, 768.0));
    let places = [
        (Text::TakeToTrack, To::Track),
        (Text::TakeToFile, To::File),
        (Text::TakeToPlayer, To::Player),
        (Text::TakeToApps, To::Apps),
        (Text::TakeAway, To::Nowhere),
    ];
    for (key, to) in places {
        d.tap("Share 4 bars");
        page(&mut d, Share::Bar(1));
        page(&mut d, Share::Ready { sheet: true });
        assert_eq!(d.said().as_deref(), Some(Text::TakeIsReady.name()));
        assert_eq!(share(&d), "Share Ready");
        d.tap("Share Ready");
        d.frame(Vec::new());
        d.tap(key.name());
        assert_eq!(d.app.asks(), Some(Ask::SendTake(to)));
        d.frame(Vec::new());
        assert!(!d.shows(key.name()), "the sheet closes");
        // It stays until the page has sent it.
        assert_eq!(share(&d), "Share Ready");
        page(&mut d, Share::Idle);
    }
    // Where the browser has no share sheet, no key promises one.
    page(&mut d, Share::Ready { sheet: false });
    d.tap("Share Ready");
    d.frame(Vec::new());
    assert!(d.shows(Text::TakeToFile.name()) && !d.shows(Text::TakeToApps.name()));
}

#[test]
fn capture_share_on_the_player_takes_what_the_groovebox_would() {
    use confu_app::product::give;
    let board = include_str!("../../../../assets/boards/pl1.json");
    let controls = include_str!("../../../../assets/boards/pl1-controls.json");
    assert!(give("pl1", board) && give("pl1-controls", controls));
    let mut d = Driver::new();
    d.focus_on("Share 4 bars");
    d.key("ArrowDown", Modifiers::NONE);
    d.tap("PLAYER");
    d.frame(Vec::new());
    d.tap(Text::DeckShare.name());
    d.frame(Vec::new());
    assert_eq!(d.app.asks(), Some(Ask::Share(3)));
    d.tap(Text::DeckShare.name());
    d.frame(Vec::new());
    assert_eq!(d.app.asks(), Some(Ask::EndShare));
}
