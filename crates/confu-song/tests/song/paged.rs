//! A deck whose take comes in pages, in the whole studio beside another.

use confu_assets::pages::{GUARD, PAGE, PAGED, SLOTS, Want, page_bytes};
use confu_assets::{Key, MAX_PROJECT_BYTES, Sample, parse_key};
use confu_engine::{Engine, Patch};
use confu_modules::MODULES;
use confu_song::blend::mixed;
use confu_song::{Cue, Project, compile};

use super::blend::{RATE, SOURCE_FRAMES, Stereo, render, take};

fn page(sample: &Sample, n: usize) -> Vec<u8> {
    let from = (n * PAGE) as isize - GUARD as isize;
    let at = |i| {
        usize::try_from(i)
            .ok()
            .and_then(|i| sample.channel(0).get(i))
    };
    (from..from + PAGED as isize)
        .flat_map(|i| at(i).copied().unwrap_or(0.0).to_le_bytes())
        .collect()
}

/// The ledger's words: a page arrives late, the other deck keeps playing, and
/// the same page can be asked for again.
#[test]
fn pl1_media_a_late_page_leaves_the_other_deck_playing() {
    let wave =
        |hz: f32| move |i: u32| 0.2 * (i as f32 / RATE as f32 * hz * std::f32::consts::TAU).sin();
    let takes = [take("a1", wave(110.0)), take("a2", wave(147.0))];
    let keys: [Key; 2] = [0, 1].map(|id| parse_key(&takes[id].0.hash).unwrap());
    let project = Project::factory();
    let (mut patch, mut set) = mixed(compile(&project, Cue::first(&project)), Some(0)).unwrap();
    for (id, (take, _)) in takes.iter().enumerate() {
        set.join(&mut patch, id + 1, id as u8, take).unwrap();
    }
    let patch = Patch::from_json(&patch.to_json(), &MODULES).unwrap();
    let decks = [0, 1].map(|id| set.deck(id).unwrap() as usize);
    let samples = || [take("a1", wave(110.0)).1, take("a2", wave(147.0)).1];

    // Both whole; the second alone; the first in pages, its middle one late.
    let [mut both, mut alone, mut paged] =
        [(); 3].map(|()| Engine::with_patch(&MODULES, RATE as f32, 128, &patch));
    for engine in [&mut both, &mut alone, &mut paged] {
        assert_eq!(engine.missing_samples(), 2);
        let [_, second] = samples();
        assert!(engine.install_sample(keys[1], second));
        assert!(engine.set_param_by_id(decks[1], "play", 1.0));
    }
    let [first, _] = samples();
    let pages = [0, 1, 2].map(|n| page(&first, n));
    let none = |_: &Key, _| false;
    assert_eq!(paged.wants_page(none), None, "nothing is known of it");
    assert!(!paged.put_page(&keys[0], 0, &pages[0]), "early");
    let header = first.header();
    assert!(paged.install_pages(keys[0], header));
    assert_eq!(paged.missing_samples(), 0);
    let room = MAX_PROJECT_BYTES - header.pcm_bytes() - SLOTS * page_bytes(header);
    assert!(paged.can_install_sample(room) && !paged.can_install_sample(room + 1));
    for n in [0, 1] {
        let want = Want {
            key: keys[0],
            page: n,
            rank: n as usize,
        };
        assert_eq!(paged.wants_page(|_, page| page < n), Some(want));
    }
    assert!(paged.put_page(&keys[0], 0, &pages[0]));
    assert!(paged.put_page(&keys[0], 2, &pages[2]));
    assert!(both.install_sample(keys[0], first));
    for engine in [&mut both, &mut paged] {
        assert!(engine.set_param_by_id(decks[0], "play", 1.0));
    }

    let near = |a: &Stereo, b: &Stereo| {
        let pairs = a.iter().flatten().zip(b.iter().flatten());
        pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max) < 1e-5
    };
    let edge = PAGE / 256;
    let mut quiet = 0;
    for i in 0..SOURCE_FRAMES as usize / 256 - 40 {
        let [whole, other, late] = [&mut both, &mut alone, &mut paged].map(|e| render(e)[0]);
        assert!(!near(&whole, &other), "{i}: the first is heard in the sum");
        match i {
            // Up to the hole, and once the page has come: as if nothing had been.
            _ if i < edge - 2 || i > edge + 48 => assert!(near(&late, &whole), "{i}"),
            _ if i > edge + 8 && i < edge + 39 => {
                assert!(near(&late, &other), "{i}: the second plays alone");
                quiet += 1;
            }
            _ => {}
        }
        if i == edge + 20 {
            let half = &pages[1][..PAGE];
            assert!(!paged.put_page(&keys[0], 1, half), "refused");
        }
        if i == edge + 40 {
            assert_eq!(paged.wants_page(none).map(|want| want.page), Some(1));
            assert!(paged.put_page(&keys[0], 1, &pages[1]), "again");
            assert_eq!(paged.wants_page(none), None);
        }
        let place = |engine: &Engine| engine.tracks().of(decks[0] as u16).unwrap().head;
        assert_eq!(place(&paged), place(&both), "{i}: in time all along");
    }
    assert_eq!(quiet, 30);
}

/// Twenty minutes of stereo would be 461 MB whole: no deck asks for that.
#[test]
fn pl1_media_a_deck_takes_twenty_minutes() {
    let project = Project::factory();
    let (mut patch, mut set) = mixed(compile(&project, Cue::first(&project)), Some(0)).unwrap();
    let (mut long, _) = take("a1", |_| 0.0);
    long.bytes = 16 + 8 * 20 * 60 * RATE as usize;
    set.join(&mut patch, 1, 0, &long).unwrap();
    assert!(Patch::from_json(&patch.to_json(), &MODULES).is_ok());
    long.bytes = 16;
    assert!(set.join(&mut patch, 2, 1, &long).is_err(), "nothing in it");
}
