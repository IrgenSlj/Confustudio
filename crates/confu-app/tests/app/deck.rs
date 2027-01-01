//! Tests of the player's screen: its keys and the page each brings up.

use super::*;
use confu_app::Ask;
use confu_assets::grid::{Grid, Line};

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
pub fn player() -> Driver {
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
pub fn load(d: &mut Driver) {
    load_with(d, None);
}

/// [`load`], a take that knows its bars by `grid`.
fn load_with(d: &mut Driver, grid: Option<Grid>) {
    let (take, wave) = tone(&mut d.engine);
    d.app.select_take(take).unwrap();
    d.app.draw_take(confu_assets::wave::Wave { grid, ..wave });
    d.frame(Vec::new());
}

/// Eight seconds of a tone, which `engine` has: as the page names it, and its
/// wave.
pub fn tone(engine: &mut Engine) -> (confu_song::SampleRef, confu_assets::wave::Wave) {
    let pcm: Vec<f32> = (0..8 * 48_000).map(|i| (i as f32 * 0.05).sin()).collect();
    let sound = confu_assets::canonical(48_000, &[&pcm]).unwrap();
    let key = confu_assets::sha256::digest(&sound);
    let sample = confu_assets::Sample::from_canonical(&sound).unwrap();
    assert!(engine.install_sample(key, sample));
    let take = confu_song::SampleRef {
        hash: confu_assets::sha256::letters(&key),
        bytes: sound.len(),
        name: "incoming.wav".to_owned(),
    };
    (take, confu_assets::wave::Wave::of(&sound).unwrap())
}

pub fn screen(d: &Driver) -> String {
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
    d.tap(Text::OpenFile.name());
    assert_eq!(d.app.asks(), Some(Ask::Take), "another one");
}

/// A long take comes in pages: a cue's pad is dark until its sound is there,
/// and the screen says that the deck waits once that takes a while.
#[test]
fn pl1_media_a_pad_lights_when_its_cue_is_ready() {
    use confu_assets::{Header, pages, sha256};
    let mut d = player();
    let pcm: Vec<f32> = (0..8 * 48_000).map(|i| (i as f32 * 0.05).sin()).collect();
    let sound = confu_assets::canonical(48_000, &[&pcm]).unwrap();
    let wave = confu_assets::wave::Wave::of(&sound).unwrap();
    let key = sha256::digest(&sound);
    let header = Header::parse(&sound).unwrap();
    assert!(d.engine.install_pages(key, header));
    let take = confu_song::SampleRef {
        hash: sha256::letters(&key),
        bytes: sound.len(),
        name: "long.wav".to_owned(),
    };
    d.app.select_take(take).unwrap();
    d.app.draw_take(wave);
    d.frame(Vec::new());
    let put = |d: &mut Driver, n: usize| {
        let from = (n * pages::PAGE) as isize - pages::GUARD as isize;
        let at = |i: isize| usize::try_from(i).map_or(0.0, |i| pcm[i]);
        let page: Vec<u8> = (from..from + pages::PAGED as isize)
            .flat_map(|i| at(i).to_le_bytes())
            .collect();
        assert!(d.engine.put_page(&key, n as u32, &page), "{n}");
        d.hear(4_800);
        d.frame(Vec::new());
    };
    let ink = |d: &Driver| {
        let own = confu_widgets::style::colour(d.app.tokens().deck.cue_b);
        d.ink("Hot cue B").1.contains(&own)
    };
    let says = |d: &Driver| screen(d).contains(Text::Loading.name());
    d.tap("Hot cue B");
    for _ in 0..30 {
        // The host asks what it wants, and has no answer yet.
        assert!(d.engine.wants_page(|_, _| false).is_some());
        d.hear(1_600);
        d.frame(Vec::new());
    }
    assert!(says(&d), "nothing is there yet: {}", screen(&d));
    assert!(d.on("Hot cue B") && !ink(&d), "set, and not ready");
    put(&mut d, 0);
    assert!(!says(&d));
    assert!(d.on("Hot cue B") && ink(&d), "it plays at once now");
}

/// Each hot cue has a colour of its own, the pad's light the same as the
/// screen's: the one its token names.
#[test]
fn pl1_pads_light_in_eight_colours_as_the_screen_does() {
    for look in ["studio", "stage"] {
        let mut d = player();
        d.app.theme(look);
        let line = |i: u32| Line {
            frame: i * 48_000,
            ticks: if i < 8 { 3_840 } else { 0 },
        };
        load_with(&mut d, Grid::new(960, (0..=8).map(line).collect()));
        d.tap("Auto cue");
        d.hear(4_800);
        d.frame(Vec::new());
        let of = d.app.tokens().deck.clone();
        let named = [
            of.cue_a, of.cue_b, of.cue_c, of.cue_d, of.cue_e, of.cue_f, of.cue_g, of.cue_h,
        ];
        let inks = named.map(confu_widgets::style::colour);
        for (letter, ink) in ('A'..='H').zip(inks) {
            let painted = d.ink(&format!("Hot cue {letter}")).1;
            let lights: Vec<_> = (inks.iter()).filter(|c| painted.contains(c)).collect();
            assert_eq!(lights, [&ink], "{letter}, {look}");
        }
    }
}

/// A saved pad is heard at once on a paused deck, from its own place, and the
/// deck plays on.
#[test]
fn pl1_core_a_saved_pad_plays_a_paused_deck() {
    let mut d = player();
    load(&mut d);
    d.tap("MIXER");
    d.frame(Vec::new());
    d.drag_by("Channel 2 fader", vec2(0.0, -300.0));
    d.tap("PLAYER");
    d.frame(Vec::new());
    d.tap("Hot cue B");
    assert_eq!(d.hear(4_800), 0.0, "it stores, and stays paused");
    d.tap("Hot cue B");
    for _ in 0..3 {
        assert!(d.hear(4_800) > 0.05, "it plays");
    }
    assert_eq!(decks(&d)[0].head, 3 * 4_800);
    assert!(d.on("Play or pause deck"));
}

/// AUTO CUE pressed before the page has drawn the take lays its cues as soon
/// as it has.
#[test]
fn pl1_auto_cue_waits_for_the_takes_wave() {
    let mut d = player();
    let (take, wave) = tone(&mut d.engine);
    d.app.select_take(take).unwrap();
    d.frame(Vec::new());
    d.tap("Auto cue");
    d.hear(4_800);
    assert!(!d.on("Hot cue A"), "nothing to go by yet");
    d.app.draw_take(wave);
    d.frame(Vec::new());
    d.hear(4_800);
    d.frame(Vec::new());
    assert!(d.on("Auto cue") && d.on("Hot cue A"));
}

/// AUTO CUE fills the pads the hand left empty, a drag changes how, a second
/// tap takes only its own away, and a page that opens again knows which they
/// are.
#[test]
fn pl1_auto_cue_fills_the_empty_pads_and_takes_only_its_own_away() {
    let mut d = player();
    // A bar a second.
    let line = |i: u32| Line {
        frame: i * 48_000,
        ticks: if i < 8 { 3_840 } else { 0 },
    };
    load_with(&mut d, Grid::new(960, (0..=8).map(line).collect()));
    let lit = |d: &mut Driver| {
        d.frame(Vec::new());
        ('A'..='H')
            .filter(|l| d.on(&format!("Hot cue {l}")))
            .count()
    };
    d.tap("Hot cue B");
    d.hear(4_800);
    assert_eq!(lit(&mut d), 1);
    d.tap("Auto cue");
    assert!(d.shows("Parts"), "its choices are on the screen");
    d.hear(4_800);
    assert_eq!(
        lit(&mut d),
        8,
        "the start is the hand's, seven bars are left"
    );
    let said = screen(&d);
    assert!(
        said.contains("B 00:00.0") && said.contains("A 00:01.0"),
        "{said}"
    );

    // Sideways from 8 bars apart to 4, up from the parts to the bars.
    d.drag_by("Auto cue", vec2(-40.0, -40.0));
    d.hear(4_800);
    d.frame(Vec::new());
    assert!(d.on("Bars") && d.on("4 bars"));
    assert_eq!(lit(&mut d), 2, "the hand's, and the fifth bar");
    d.tap("Auto cue");
    d.hear(4_800);
    assert_eq!(lit(&mut d), 1, "the hand's stays");
    assert!(!d.on("Auto cue"));
    d.tap("Parts");
    d.hear(4_800);
    assert!(
        d.on("Auto cue") && lit(&mut d) == 8,
        "a choice lays them too"
    );
}

/// The CUES page has a cross on each hot cue the hand set, which takes that
/// one away, for the next visit too. Those of AUTO CUE have none, and the pads
/// play on from their cues as before.
#[test]
fn pl1_cues_a_cross_takes_away_a_cue_the_hand_set() {
    let mut d = player();
    let line = |i: u32| Line {
        frame: i * 48_000,
        ticks: if i < 8 { 3_840 } else { 0 },
    };
    load_with(&mut d, Grid::new(960, (0..=8).map(line).collect()));
    let cross = |letter: char| Text::RemoveDeck.with(Text::HotCue.with(letter));
    let crosses = |d: &mut Driver| {
        d.frame(Vec::new());
        ('A'..='H')
            .filter(|&l| d.shows(&cross(l)))
            .collect::<String>()
    };
    d.tap("Play or pause deck");
    for pad in ["Hot cue B", "Hot cue D"] {
        d.hear(12_000);
        d.tap(pad);
    }
    d.hear(4_800);
    assert_eq!(crosses(&mut d), "", "none on the deck's own page");
    d.tap("Auto cue");
    d.hear(4_800);
    assert!(d.on("Hot cue A"), "AUTO CUE laid one, and shows the page");
    assert_eq!(crosses(&mut d), "BD", "the hand's own");

    d.tap(&cross('B'));
    d.hear(4_800);
    let cues = decks(&d)[0].cues;
    assert!(cues[1].is_some() && cues[2].is_none() && cues[4].is_some());
    assert!(!d.on("Hot cue B") && d.on("Hot cue D") && d.on("Hot cue A"));
    assert_eq!(crosses(&mut d), "D");
    assert!(!screen(&d).contains("B 00:"), "{}", screen(&d));
    assert!(d.on("Play or pause deck"), "nothing stops");

    let text = super::studio::kept(&mut d);
    let head = decks(&d)[0].head;
    d.tap("Hot cue D");
    d.hear(4_800);
    assert!(decks(&d)[0].head < head, "a pad plays on from its cue");
    d.tap("Hot cue B");
    d.hear(4_800);
    assert_eq!(crosses(&mut d), "BD", "the pad is free for another");

    let mut d = super::studio::next_visit(&text);
    d.tap("PLAYER");
    d.frame(Vec::new());
    let (take, wave) = tone(&mut d.engine);
    d.app.recall(1, take, Some(wave));
    d.frame(Vec::new());
    d.hear(4_800);
    assert_eq!(decks(&d)[0].cues, cues, "it stays away");
}

/// The page's library: `names`, each a second longer than the one before,
/// the first of them `load`'s take.
pub fn library(names: &[&str]) -> Vec<(confu_song::SampleRef, Option<confu_assets::wave::Wave>)> {
    (names.iter().enumerate())
        .map(|(i, name)| {
            let sample = confu_song::SampleRef {
                hash: format!("{i:02x}").repeat(32),
                bytes: 100,
                name: format!("{name}.wav"),
            };
            let rate = 48_000;
            let wave = confu_assets::wave::Wave {
                rate,
                frames: rate * (61 + i as u32),
                step: rate,
                peaks: vec![[200, 100, 50]; 61 + i],
                grid: None,
                key: None,
            };
            (sample, (i != 1).then_some(wave))
        })
        .collect()
}

/// BROWSE lists what the page keeps. A tap picks a take and leaves the deck
/// alone; LOAD asks for the one picked, for this deck.
#[test]
fn studio_library_browse_lists_the_takes_and_loads_the_one_picked() {
    let mut d = Driver::sized(vec2(1400.0, 900.0));
    d.frame(Vec::new());
    assert_eq!(d.app.asks(), None, "nobody needs it on the groovebox");
    d.tap("PLAYER");
    d.frame(Vec::new());
    assert_eq!(d.app.asks(), Some(Ask::Library));
    d.frame(Vec::new());
    assert_eq!(d.app.asks(), None, "asked once");
    d.tap(Text::BrowsePage.name());
    d.frame(Vec::new());
    assert!(d.node(Text::LoadPicked.name()).is_disabled());

    let names: Vec<String> = (0..20).map(|i| format!("take {i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    d.app.library(library(&names));
    d.frame(Vec::new());
    assert!(d.shows("take 0") && d.shows("take 6"));
    assert!(!d.shows("take 19"), "past the screen's foot");
    d.tap("take 1");
    d.frame(Vec::new());
    assert!(d.on("take 1") && !d.on("take 0"));
    assert_eq!(d.app.asks(), None, "picking loads nothing");
    d.tap(Text::LoadPicked.name());
    assert_eq!(d.app.asks(), Some(Ask::LoadTake([1; 32])));

    // A finger scrolls it.
    let at = d.centre("take 5");
    d.moved(at);
    d.down(at);
    for i in 1..=8 {
        d.moved(at - vec2(0.0, 20.0 * i as f32));
    }
    d.up(at - vec2(0.0, 160.0));
    d.frame(Vec::new());
    let seen: Vec<_> = names.iter().filter(|n| d.shows(n)).collect();
    assert!(!d.shows("take 0") && d.shows("take 8"), "{seen:?}");
    d.tap(Text::LoadPicked.name());
    let picked = Some(Ask::LoadTake([1; 32]));
    assert_eq!(d.app.asks(), picked, "a drag picks nothing");
}

/// The picked take's cross asks: CANCEL leaves the take, DELETE has the page
/// take it from the list, and the take on the deck plays on.
#[test]
fn studio_library_the_cross_of_a_take_asks_before_it_goes() {
    let mut d = Driver::sized(vec2(1400.0, 900.0));
    d.frame(Vec::new());
    d.tap("PLAYER");
    d.frame(Vec::new());
    d.app.asks();
    d.app.library(library(&["one", "two"]));
    d.tap(Text::BrowsePage.name());
    d.frame(Vec::new());
    let cross = Text::RemoveDeck.with("one");
    assert!(!d.shows(&cross), "only the picked take has one");
    d.tap("one");
    d.frame(Vec::new());
    assert!(!d.shows(&Text::RemoveDeck.with("two")));
    let delete = format!("{}: one", Text::ConfirmDelete.name());
    d.tap(&cross);
    d.frame(Vec::new());
    assert!(d.shows(&delete) && d.shows("two"));
    d.tap(Text::Cancel.name());
    d.frame(Vec::new());
    assert_eq!(d.app.asks(), None);
    assert!(d.on("one"), "still there, and picked");

    d.tap(&cross);
    d.frame(Vec::new());
    d.tap("two");
    d.frame(Vec::new());
    assert!(!d.shows(&delete), "another pick takes the question back");
    d.tap("one");
    d.frame(Vec::new());
    d.tap(&cross);
    d.frame(Vec::new());
    d.tap(&delete);
    assert_eq!(d.app.asks(), Some(Ask::Forget([0; 32])));
    assert!(!d.app.holds(&[0; 32]));
    d.app.library(library(&["one", "two"]).split_off(1));
    d.frame(Vec::new());
    assert!(!d.shows("one") && d.shows("two"));
    assert!(d.node(Text::LoadPicked.name()).is_disabled());
}

/// TRACK forward loads the library's next take, and the first on a deck
/// without one; past the last it does nothing.
#[test]
fn studio_library_track_forward_loads_the_next_take() {
    let mut d = player();
    d.app.asks();
    let next = |d: &mut Driver| {
        d.tap("Next track");
        d.frame(Vec::new());
        d.app.asks()
    };
    assert_eq!(next(&mut d), None, "nothing to load");
    d.app.library(library(&["one", "two"]));
    d.frame(Vec::new());
    assert_eq!(next(&mut d), Some(Ask::LoadTake([0; 32])));
    let [one, two] = [0, 1].map(|i| library(&["one", "two"]).remove(i).0);
    d.app.select_take(one).unwrap();
    d.frame(Vec::new());
    assert_eq!(next(&mut d), Some(Ask::LoadTake([1; 32])));
    d.app.select_take(two).unwrap();
    d.frame(Vec::new());
    assert_eq!(next(&mut d), None, "the last");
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
    // Pressed again it halves the loop, and lights over four beats alone.
    d.tap("Loop four beats");
    d.hear(4_800);
    let halved = looks(&d);
    assert_eq!(halved[..2], lit[..2]);
    assert_eq!(halved[2..], dark[2..]);
    d.tap("Exit or reloop");
    d.hear(4_800);
    assert_eq!(looks(&d), dark);
}

/// A key whose work is still to come says so and stays dark.
#[test]
fn pl1_screen_a_key_that_does_nothing_yet_does_not_light() {
    let mut d = player();
    assert!(d.node("Key lock").is_disabled());
    let dark = d.ink("Key lock").1;
    d.tap("Key lock");
    d.idle(300.0);
    assert_eq!(d.ink("Key lock").1, dark);
}

/// SYNC plays a take at the song's tempo and in its beat; QUANTIZE puts a
/// cue on the take's beat. Neither lights over a take that knows no bars.
#[test]
fn pl1_sync_keeps_the_take_in_the_songs_beat() {
    let mut d = player();
    load(&mut d);
    let keys = ["Tempo sync", "Quantize"];
    let dark = keys.map(|key| d.ink(key).1);
    for key in keys {
        d.tap(key);
        d.idle(300.0);
    }
    assert_eq!(keys.map(|key| d.ink(key).1), dark, "no beats to keep to");

    // Bars of four beats at 100 a minute, 28,800 frames a beat.
    let line = |bar: u32| Line {
        frame: bar * 4 * 28_800,
        ticks: 3_840,
    };
    load_with(&mut d, Grid::new(960, (0..4).map(line).collect()));
    for key in keys {
        d.tap(key);
        d.idle(300.0);
    }
    let lit = keys.map(|key| d.ink(key).1);
    assert!(lit[0] != dark[0] && lit[1] != dark[1]);
    for key in ["GROOVER", "Play", "PLAYER"] {
        d.tap(key);
        d.frame(Vec::new());
    }
    d.hear(10_000);
    d.tap("Play or pause deck");
    d.hear(24_000);
    let head = |d: &Driver| {
        let tracks = d.engine.tracks();
        let deck = (0..=u16::MAX).find_map(|slot| tracks.of(slot).copied());
        deck.expect("a deck").head
    };
    let song = d.app.session().project().songs()[0].tempo;
    let from = head(&d);
    d.hear(48_000);
    let ran = f64::from(head(&d) - from) / 48_000.0;
    assert!((ran - song / 100.0).abs() < 0.001, "{ran} at {song}");
    let ahead = f64::from(head(&d)) / 28_800.0 - d.engine.position() / 960.0;
    let ahead = ahead - ahead.round();
    assert!(ahead.abs() < 0.001, "{ahead} of a beat ahead");

    d.tap("Hot cue B");
    d.hear(4_800);
    let tracks = d.engine.tracks();
    let deck = (0..=u16::MAX).find_map(|slot| tracks.of(slot).copied());
    let cue = deck.unwrap().cues[2].expect("B is set").at;
    assert_eq!(cue % 28_800, 0, "on a beat");
}

/// What the engine says of each deck, in the order of the mixer's channels.
pub fn decks(d: &Driver) -> Vec<confu_sdk::track::Track> {
    let tracks = d.engine.tracks();
    (0..64)
        .filter_map(|slot| tracks.of(slot).copied())
        .collect()
}

/// Two players hold a take each, on the mixer's channels 2 and 3: a key
/// works on its own player's deck and nothing else, the headphones hear
/// them both, and one that leaves takes only its own along.
#[test]
fn studio_set_two_players_play_a_take_each() {
    use confu_app::product::give;
    let four = include_str!("../../../../assets/boards/mx1-4ch.json");
    let controls = include_str!("../../../../assets/boards/mx1-controls.json");
    assert!(give("mx1-4ch", four) && give("mx1-controls", controls));
    let mut d = player();
    load(&mut d);
    d.tap("Add a deck");
    d.frame(Vec::new());
    d.tap("+ PLAYER");
    d.frame(Vec::new());
    assert_eq!(screen(&d), Text::NoTake.name(), "the second has none yet");
    d.tap("Play or pause deck");
    d.hear(4_800);
    assert_eq!(decks(&d).len(), 1, "a key without a take starts no deck");
    assert_eq!(decks(&d)[0].head, 0);

    d.tap(Text::LoadTake.name());
    load(&mut d);
    assert_eq!(screen(&d), "incoming · 00:08.0");
    d.tap("Play or pause deck");
    d.hear(24_000);
    let [first, second] = decks(&d)[..] else {
        panic!("two decks");
    };
    assert!(first.head == 0 && second.head > 20_000);

    d.tap("Switch to PLAYER 1");
    d.frame(Vec::new());
    d.tap("Play or pause deck");
    d.hear(24_000);
    let [first, second] = decks(&d)[..] else {
        panic!("two decks");
    };
    assert!((20_000..30_000).contains(&first.head) && second.head > 44_000);

    // The second leaves: the first plays on where it was.
    d.tap("Switch to PLAYER 2");
    d.frame(Vec::new());
    d.tap("Remove PLAYER 2");
    d.frame(Vec::new());
    d.idle(400.0);
    d.tap("Confirm delete: PLAYER 2");
    d.hear(4_800);
    let [left] = decks(&d)[..] else {
        panic!("one deck");
    };
    assert!((first.head + 4_000..first.head + 6_000).contains(&left.head));
}

/// What a point of a close wave lasts, in seconds (`SECOND`).
const POINT: f64 = 1.0 / 96.0;

/// Both decks' waves stand where the speaker is, not where the engine is: a
/// wireless one plays 83 ms later, and its host hands each report on as it
/// is heard, every second frame. Each deck runs at its own speed.
#[test]
fn studio_wave_sync_every_deck_stands_where_the_speaker_is() {
    const FRAME: usize = 800;
    const BEHIND: usize = 5;
    let mut d = player();
    load(&mut d);
    d.tap("Add a deck");
    d.frame(Vec::new());
    d.tap("+ PLAYER");
    d.frame(Vec::new());
    load(&mut d);
    d.drag_by("Tempo fader", vec2(0.0, 60.0));
    let start = |d: &mut Driver| {
        d.tap("Play or pause deck");
        d.hear(12_000);
        d.tap("Hot cue B");
        d.hear(4_800);
    };
    start(&mut d);
    d.tap("Switch to PLAYER 1");
    d.frame(Vec::new());
    start(&mut d);
    // Both on one screen.
    d.tap(Text::DeckPage.name());
    d.frame(Vec::new());

    let mut played = Vec::new();
    let mut worst = 0.0_f64;
    for n in 0..60_usize {
        played.push(d.play(FRAME));
        let Some(heard) = n.checked_sub(BEHIND) else {
            continue;
        };
        if n % 2 == 0 {
            // The frame about to run takes it.
            let now = (d.time + 1.0 / 60.0) * 1000.0;
            d.app.status(played[heard], now);
        }
        d.frame(Vec::new());
        if heard < 2 {
            continue;
        }
        let tracks: Vec<_> = (0..64).filter_map(|s| played[heard].tracks.of(s)).collect();
        for (deck, track) in tracks.iter().enumerate() {
            let cue = track.cues[2].expect("B is set").at;
            let since = f64::from(track.head - cue) / 48_000.0;
            worst = worst.max((run(&d, deck) - since).abs());
        }
    }
    let [first, second] = decks(&d)[..] else {
        panic!("two decks");
    };
    let [from, to] = [first, second].map(|t| t.head - t.cues[2].unwrap().at);
    assert!(from.abs_diff(to) > 2_000, "each at its own speed");
    // The painter sets each of the two lines on a whole pixel.
    assert!(worst < POINT, "a wave is {worst} s from its sound");
}

/// How far the close wave of deck `n` of the two on the screen has run past
/// hot cue B, in seconds of its take, by what the last frame painted.
fn run(d: &Driver, n: usize) -> f64 {
    let of = d.app.tokens();
    let stands = |ink| {
        let ink = confu_widgets::style::colour(ink);
        let (from, to) = (d.painted().iter())
            .filter_map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(mesh) if p.clip_rect.height() < 400.0 => {
                    // Its foot, where the line down ends.
                    let foot = p.clip_rect.top() + [157.2, 303.9][n];
                    Some(
                        mesh.vertices
                            .iter()
                            .filter(move |v| (v.pos.y - foot).abs() < 1.0),
                    )
                }
                _ => None,
            })
            .flatten()
            .filter(|v| v.color == ink)
            .fold((f32::MAX, f32::MIN), |(a, b), v| {
                (a.min(v.pos.x), b.max(v.pos.x))
            });
        assert!(to - from < 2.5, "one line on deck {n}: {from} to {to}");
        f64::from(from + to) / 2.0
    };
    (stands(of.speaker.led) - stands(of.deck.cue_b)) * POINT
}

/// The ring round the wheel is white off air and red while the mixer lets
/// the deck through, and blinks while the take nears its end.
#[test]
fn studio_set_the_ring_light_is_red_on_air() {
    let mut d = player();
    let red = Color32::from_rgb(0xff, 0x68, 0x4f);
    let lit = |d: &Driver| d.ink(Text::Jog.name()).1.contains(&red);
    load(&mut d);
    assert!(!lit(&d), "its fader is closed");
    let slide = |d: &mut Driver, by: f32| {
        d.tap("MIXER");
        d.frame(Vec::new());
        d.drag_by("Channel 2 fader", vec2(0.0, by));
        d.tap("PLAYER");
        d.frame(Vec::new());
    };
    slide(&mut d, -300.0);
    assert!(lit(&d), "on air, though it waits");
    d.tap("Play or pause deck");
    let mut seen = Vec::new();
    for _ in 0..20 {
        d.hear(4_800);
        let now = lit(&d);
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    assert!(seen.len() > 6, "twice a second for the last: {seen:?}");
    d.tap("Play or pause deck");
    d.hear(48_000);
    assert!(lit(&d), "paused, it is steady");
    slide(&mut d, 300.0);
    assert!(!lit(&d));
}

/// MASTER on one player leads the other's SYNC with no song playing. One
/// leads at a time, and alone it has nobody to lead.
#[test]
fn studio_set_a_player_leads_the_others() {
    let line = |every: u32| {
        let line = |bar: u32| Line {
            frame: bar * 4 * every,
            ticks: 3_840,
        };
        Grid::new(960, (0..4).map(line).collect())
    };
    let mut d = player();
    // 100 beats a minute, then 110 on the second player.
    load_with(&mut d, line(28_800));
    let master = "Tempo master";
    let dark = d.ink(master).1;
    d.tap(master);
    d.idle(300.0);
    assert_eq!(d.ink(master).1, dark, "it leads nobody");
    d.tap("Add a deck");
    d.frame(Vec::new());
    d.tap("+ PLAYER");
    d.frame(Vec::new());
    load_with(&mut d, line(26_182));
    d.tap(master);
    d.idle(300.0);
    let lit = d.ink(master).1;
    assert_ne!(lit, dark);
    d.tap("Play or pause deck");
    d.hear(20_000);
    let switch = |d: &mut Driver, to: &str| {
        d.tap(to);
        d.frame(Vec::new());
        d.idle(300.0);
    };
    switch(&mut d, "Switch to PLAYER 1");
    assert_eq!(d.ink(master).1, dark);
    d.tap("Tempo sync");
    d.tap("Play or pause deck");
    d.hear(48_000);
    let from = decks(&d);
    d.hear(48_000);
    let to = decks(&d);
    let ran = f64::from(to[0].head - from[0].head) / 48_000.0;
    assert!((ran - 1.1).abs() < 0.001, "{ran}");
    let off = f64::from(to[0].head) / 28_800.0 - f64::from(to[1].head) / 26_182.0;
    assert!((off - off.round()).abs() < 0.001, "{off} beats apart");

    // The first takes the lead, and the second's key goes out.
    d.tap(master);
    d.idle(300.0);
    assert_eq!(d.ink(master).1, lit);
    switch(&mut d, "Switch to PLAYER 2");
    assert_eq!(d.ink(master).1, dark);
}

/// A hand on the wheel takes the track along, SEARCH scans it, the lever
/// turns it round and the screen over the fader sets how far that reaches.
#[test]
fn pl1_jog_fingers_scratch_search_and_turn_the_track_round() {
    let mut d = player();
    load(&mut d);
    d.hear(4_800);
    let head = |d: &Driver| decks(d)[0].head;
    let ran = |d: &mut Driver, frames: usize| {
        let from = head(d);
        d.hear(frames);
        i64::from(head(d)) - i64::from(from)
    };
    let wheel = d.centre("Jog wheel");
    // Paused, a short turn moves the track by steps of 1/150 s.
    d.down(wheel + vec2(0.0, -60.0));
    d.moved(wheel + vec2(60.0, 0.0));
    let by = ran(&mut d, 48_000);
    assert!((by - 21_600).abs() < 330, "a quarter turn, {by}");
    d.up(wheel + vec2(60.0, 0.0));
    d.hear(48_000);

    d.tap("Play or pause deck");
    d.hear(24_000);
    // On top with VINYL on it holds the track, and lets it go.
    d.down(wheel + vec2(0.0, -60.0));
    d.hear(24_000);
    assert!(ran(&mut d, 24_000).abs() < 10, "held");
    d.up(wheel + vec2(0.0, -60.0));
    d.hear(96_000);
    assert_eq!(ran(&mut d, 4_800), 4_800);

    let back = d.centre("Search backward");
    d.down(back);
    d.hear(9_600);
    let by = ran(&mut d, 4_800);
    assert!(by < -4_800, "{by}");
    d.up(back);
    d.hear(96_000);
    assert_eq!(ran(&mut d, 4_800), 4_800);

    let lever = d.centre("Playback direction");
    d.down(lever);
    d.moved(lever + vec2(0.0, 60.0));
    d.up(lever + vec2(0.0, 60.0));
    d.hear(48_000);
    let by = ran(&mut d, 4_800);
    assert!((by + 4_800).abs() <= 1, "REV, {by}");

    let range = |d: &Driver| d.node("Tempo range").value().map(str::to_owned);
    assert_eq!(range(&d).as_deref(), Some("±10%"));
    d.tap("Tempo range");
    d.frame(Vec::new());
    assert_eq!(range(&d).as_deref(), Some("±16%"));
}
