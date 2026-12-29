//! A take that comes in pages: the whole take's sound, and what the deck does
//! while a page is not there.

use confu_assets::Header;
use confu_assets::pages::{GUARD, PAGE, PAGED, SLOTS};

use super::*;

const LAST: u32 = LONG / PAGE as u32;
const EDGE: f32 = PAGE as f32;
/// The blocks a fade takes, and one.
const FADED: usize = 3;

/// The page `n` of the canonical take `pcm`.
fn page(pcm: &[u8], n: u32) -> Vec<f32> {
    let from = (n as usize * PAGE) as isize - GUARD as isize;
    let sample = |i| {
        let at = 16 + 4 * usize::try_from(i).ok()?;
        Some(f32::from_le_bytes(pcm.get(at..at + 4)?.try_into().unwrap()))
    };
    (from..from + PAGED as isize)
        .map(|i| sample(i).unwrap_or(0.0))
        .collect()
}

/// A deck on the take with the pages that `has` names, each in the slot of its
/// number, and the take's bytes.
fn paged(has: impl Fn(u32) -> bool) -> (Player, Vec<u8>) {
    let mut take = Vec::new();
    let player = Player::with(|deck, pcm| {
        take = pcm.to_vec();
        let words: Vec<f32> = (0..16).map(|_| f32::from(0xb0b0_u16)).collect();
        assert!(deck.write_data(0, &words), "its key");
        let pages = Pages::new(Header::parse(pcm).unwrap()).unwrap();
        assert!(deck.bind_pages(&KEY, pages));
        for n in (0..=LAST).filter(|&n| has(n)) {
            assert!(deck.put_page(&KEY, n as usize, n, &page(pcm, n)), "{n}");
        }
    });
    (player, take)
}

impl Player {
    fn put(&mut self, pcm: &[u8], slot: usize, n: u32) -> bool {
        self.deck.put_page(&KEY, slot, n, &page(pcm, n))
    }
}

/// The same hands on both: the same sound to the bit, and the same place.
#[test]
fn pl1_media_pages_play_as_the_whole_take_does() {
    let (mut a, mut b) = (Player::new(), paged(|_| true).0);
    type Hand = fn(&mut Player);
    let hands: [(&str, usize, Hand); 13] = [
        ("over a page's edge", 90, |p| {
            p.press(SEEK, &[EDGE - 5_000.0]);
        }),
        ("a little slower", 90, |p| p.params[RATE] = 0.94),
        ("fast, as a wide read", 200, |p| p.params[RATE] = 1.97),
        ("a loop over an edge", 200, |p| {
            p.press(SEEK, &[2.0 * EDGE - 3_000.0]);
            p.press(LOOP, &[6_000.0 / HZ]);
        }),
        ("the loop goes back a page", 100, |p| {
            p.press(JUMP, &[-EDGE / HZ]);
        }),
        ("out of it", 20, |p| p.press(LOOP_EXIT, &[0.0])),
        ("backwards", 250, |p| p.params[DIRECTION] = 1.0),
        ("a hand's stroke", 60, |p| p.press(HAND, &[1.0, -0.6])),
        ("let go", 60, |p| p.press(HAND, &[0.0, 0.0])),
        ("on again", 60, |p| p.params[DIRECTION] = 0.0),
        ("SEARCH", 90, |p| p.params[SEARCH] = 2.0),
        ("to the end", 300, |p| {
            p.params[SEARCH] = 0.0;
            p.press(SEEK, &[LONG as f32 - 9_000.0]);
        }),
        ("back from the end", 90, |p| {
            (p.params[RATE], p.params[DIRECTION]) = (1.0, 1.0);
        }),
    ];
    for (name, blocks, hand) in hands {
        for p in [&mut a, &mut b] {
            p.steep = 20.0;
            hand(p);
        }
        let (whole, pages) = (a.run(blocks), b.run(blocks));
        assert!(whole.iter().any(|&x| x != 0.0), "{name}: something plays");
        assert!(whole == pages, "{name}");
        assert_eq!(a.track(), b.track(), "{name}");
    }
}

/// The deck fades before the hole, keeps its time, and is back in it when the
/// page has come: at no point a click.
#[test]
fn pl1_media_a_late_page_leaves_the_deck_in_time() {
    let ((mut p, pcm), mut plain) = (paged(|n| n != 1), Player::new());
    for p in [&mut p, &mut plain] {
        p.press(SEEK, &[EDGE - 40.0 * 128.0]);
        p.steep = 1.5;
    }
    let (a, b) = (p.run(40 - FADED), plain.run(40 - FADED));
    assert!(a == b, "it plays up to the edge");
    p.run(FADED);
    assert!(p.run(100).iter().all(|&x| x == 0.0), "nothing to hear");
    plain.run(FADED + 100);
    assert_eq!(p.track(), plain.track(), "in time");
    assert!(p.put(&pcm, 1, 1), "it comes");
    p.run(FADED);
    plain.run(FADED);
    assert!(p.run(60) == plain.run(60), "as if nothing had been");
}

/// A loop turns at the edge, either way: the head it leaves fades out on the
/// page past it, or before it while that is not there.
#[test]
fn pl1_media_a_loop_fades_before_a_page_past_its_turn() {
    for (back, past) in [(0.0, 2), (1.0, 0)] {
        let ((mut p, pcm), mut plain) = (paged(|n| n == 1), Player::new());
        for p in [&mut p, &mut plain] {
            p.params[PLAY] = 0.0;
            p.run(FADED);
            p.params[DIRECTION] = back;
            p.run(1);
            p.press(RESTORE, &[1.0, EDGE, EDGE]);
            p.press(GO, &[1.0, 0.0]);
            p.params[PLAY] = 1.0;
        }
        let turns = 3 * PAGE / BLOCK;
        assert!(p.run(turns) != plain.run(turns), "{back}: it dips");
        assert_eq!(p.track(), plain.track(), "in time");
        assert!(p.put(&pcm, 9, past));
        p.run(FADED);
        plain.run(FADED);
        assert!(
            p.run(turns) == plain.run(turns),
            "{back}: as the whole take"
        );
    }
}

/// Jumps from every place in the last fade before the hole: the head it leaves
/// is as quiet as it was.
#[test]
fn pl1_media_a_jump_out_of_a_closing_gate_does_not_click() {
    for frames in (16..256).step_by(16) {
        let (mut p, _) = paged(|n| n != 1);
        p.press(SEEK, &[EDGE - 1_024.0 - frames as f32]);
        p.run(8);
        p.size = 16;
        p.press(SEEK, &[1_000.0]);
        p.run(40);
        assert_eq!(p.frame(), 1_640.0);
    }
}

#[test]
fn pl1_media_a_jump_waits_for_its_page_and_the_deck_plays_on() {
    let ((mut p, pcm), mut plain) = (paged(|n| n != 3), Player::new());
    let there = 3.5 * EDGE;
    p.press(RESTORE, &[2.0, there, 0.0]);
    p.press(GO, &[2.0, 0.0]);
    assert!(p.run(50) == plain.run(50), "it plays on");
    assert!(p.put(&pcm, 3, 3));
    p.run(1);
    assert_eq!(p.frame(), there + 128.0, "there at once");
    // Another place in its stead is the one it goes to.
    let (mut p, _) = paged(|n| n != 3);
    p.press(SEEK, &[there]);
    p.run(10);
    p.press(SEEK, &[2.5 * EDGE]);
    p.run(1);
    assert_eq!(p.frame(), 2.5 * EDGE + 128.0);
}

#[test]
fn pl1_media_a_standing_deck_starts_when_its_page_is_there() {
    let ((mut p, pcm), mut plain) = (paged(|n| n != 2), Player::new());
    for p in [&mut p, &mut plain] {
        p.params[PLAY] = 0.0;
        p.run(FADED);
        p.press(SEEK, &[2.5 * EDGE]);
        p.run(1);
        assert_eq!(p.frame(), 2.5 * EDGE, "it stands there at once");
    }
    p.params[PLAY] = 1.0;
    for back in [0.0, 1.0, 0.0] {
        p.params[DIRECTION] = back;
        assert!(p.run(50).iter().all(|&x| x == 0.0));
        assert_eq!(p.frame(), 2.5 * EDGE, "it waits, whatever the lever does");
    }
    assert!(p.deck.at_rest(), "and may sleep");
    assert!(p.put(&pcm, 30, 2));
    assert!(!p.deck.at_rest(), "the page wakes it");
    plain.params[PLAY] = 1.0;
    assert!(p.run(50) == plain.run(50), "from its first frame");
}

/// A page that is refused leaves the deck as it was, and may come again.
#[test]
fn pl1_media_no_page_goes_over_the_one_that_plays() {
    let ((mut p, pcm), mut plain) = (paged(|n| n < 2), Player::new());
    assert!(!p.put(&pcm, 0, 2), "it is read");
    assert!(p.put(&pcm, 1, 2), "over another");
    assert!(
        !p.deck.put_page(&[1; 32], 1, 1, &page(&pcm, 1)),
        "not its take"
    );
    let mut bad = page(&pcm, 1);
    bad[9] = f32::INFINITY;
    assert!(!p.deck.put_page(&KEY, 1, 1, &bad));
    assert!(!p.put(&pcm, SLOTS, 1));
    assert!(p.run(100) == plain.run(100));
    // The head that a jump left is read until it has faded.
    p.press(SEEK, &[2.25 * EDGE]);
    p.run(1);
    assert!(!p.put(&pcm, 0, 1), "it fades");
    p.run(FADED);
    assert!(p.put(&pcm, 0, 1), "the same page, again");
    // A deck on a whole take has no slots.
    assert!(!plain.deck.put_page(&KEY, 5, 1, &page(&pcm, 1)));
    let pages = Pages::new(Header::parse(&pcm).unwrap()).unwrap();
    assert!(!plain.deck.bind_pages(&[2; 32], pages));
}
