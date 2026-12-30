//! A take that comes in pages: the whole take's sound, and what the deck does
//! while a page is not there.

use confu_assets::Header;
use confu_assets::pages::{self, GUARD, PAGE, PAGED, SLOTS};

use super::*;

const EDGE: f32 = PAGE as f32;
/// The blocks a fade takes, and one.
const FADED: usize = 3;

/// The page `n` of the canonical take `pcm`.
fn page(pcm: &[u8], n: u32) -> Vec<u8> {
    let from = (n as usize * PAGE) as isize - GUARD as isize;
    let sample = |i| {
        let at = 16 + 4 * usize::try_from(i).ok()?;
        pcm.get(at..at + 4)
    };
    (from..from + PAGED as isize)
        .flat_map(|i| sample(i).unwrap_or(&[0; 4]))
        .copied()
        .collect()
}

/// A deck on a take of `long` frames with the pages that `has` names, and the
/// take's bytes.
fn paged_of(long: u32, has: impl Fn(u32) -> bool) -> (Player, Vec<u8>) {
    let mut take = Vec::new();
    let player = Player::with(long, |deck, pcm| {
        take = pcm.to_vec();
        let words: Vec<f32> = (0..16).map(|_| f32::from(0xb0b0_u16)).collect();
        assert!(deck.write_data(0, &words), "its key");
        deck.bind_pages(&KEY, Header::parse(pcm).unwrap());
        for n in (0..long.div_ceil(PAGE as u32)).filter(|&n| has(n)) {
            assert!(deck.put_page(&KEY, n, &page(pcm, n)), "{n}");
        }
    });
    (player, take)
}

fn paged(has: impl Fn(u32) -> bool) -> (Player, Vec<u8>) {
    paged_of(LONG, has)
}

impl Player {
    fn put(&mut self, pcm: &[u8], n: u32) -> bool {
        self.deck.put_page(&KEY, n, &page(pcm, n))
    }

    /// The page it wants, but for those that `asked` names.
    fn wants(&self, asked: &[u32]) -> Option<u32> {
        let want = self.deck.wants_page(&|_, page| asked.contains(&page))?;
        assert_eq!(want.key, KEY);
        Some(want.page)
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
    let late = Track {
        waits: true,
        ..plain.track()
    };
    assert_eq!(p.track(), late, "in time");
    assert!(p.put(&pcm, 1), "it comes");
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
        // On the very end of its loop it looks past it, for a block.
        let late = Track {
            waits: p.track().waits,
            ..plain.track()
        };
        assert_eq!(p.track(), late, "in time");
        assert!(p.put(&pcm, past));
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
    assert!(p.put(&pcm, 3));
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
    assert!(p.put(&pcm, 2));
    assert!(!p.deck.at_rest(), "the page wakes it");
    plain.params[PLAY] = 1.0;
    assert!(p.run(50) == plain.run(50), "from its first frame");
}

/// A page that is refused leaves the deck as it was, and is wanted still.
#[test]
fn pl1_media_a_page_that_is_no_good_may_come_again() {
    let ((mut p, pcm), mut plain) = (paged(|n| n < 2), Player::new());
    assert_eq!((p.wants(&[]), p.wants(&[2, 3])), (Some(2), Some(4)));
    let mut bad = page(&pcm, 2);
    bad[36..40].copy_from_slice(&f32::INFINITY.to_le_bytes());
    assert!(!p.deck.put_page(&KEY, 2, &bad));
    assert!(
        !p.deck.put_page(&[1; 32], 2, &page(&pcm, 2)),
        "another take's"
    );
    assert_eq!(p.wants(&[]), Some(2));
    assert!(p.put(&pcm, 2), "the same page, again");
    assert_eq!(p.wants(&[]), Some(3));
    assert!(p.run(100) == plain.run(100));
    // A deck on a whole take has no use for any.
    assert!(plain.wants(&[]).is_none() && !plain.put(&pcm, 1));
}

/// More pages than a deck has slots for, each a few blocks late, four on their
/// way at once.
struct Supply {
    pcm: Vec<u8>,
    late: usize,
    coming: Vec<(u32, usize)>,
    now: usize,
}

impl Supply {
    fn run(&mut self, p: &mut Player, blocks: usize) -> Vec<f32> {
        let mut all = Vec::new();
        for _ in 0..blocks {
            self.now += 1;
            while self.coming.len() < 4 {
                let asked: Vec<u32> = self.coming.iter().map(|&(page, _)| page).collect();
                let Some(page) = p.wants(&asked) else { break };
                self.coming.push((page, self.now + self.late));
            }
            while let Some(&(page, due)) = self.coming.first()
                && due <= self.now
            {
                p.put(&self.pcm, page);
                self.coming.remove(0);
            }
            all.extend(p.run(1));
        }
        all
    }
}

#[test]
fn pl1_media_a_deck_asks_for_what_it_needs_before_it_needs_it() {
    const PAGES: u32 = 3 * SLOTS as u32;
    const FAR: f32 = 90.4 * EDGE;
    let long = PAGES * PAGE as u32;
    let (mut p, pcm) = paged_of(long, |_| false);
    let mut plain = Player::with(long, |deck, pcm| {
        deck.bind_sample(&KEY, Arc::new(Sample::from_canonical(pcm).unwrap()));
    });
    let mut supply = Supply {
        pcm,
        late: 15,
        coming: Vec::new(),
        now: 0,
    };
    // Loaded and paused, eight cues far apart.
    for p in [&mut p, &mut plain] {
        p.params[PLAY] = 0.0;
        p.steep = 2.5;
        p.run(FADED);
        for i in 0..8 {
            p.press(RESTORE, &[i as f32, (8 * i + 9) as f32 * EDGE - 64.0, 0.0]);
        }
        p.press(SEEK, &[0.0]);
    }
    assert_eq!((p.wants(&[]), p.wants(&[0])), (Some(0), Some(1)));
    supply.run(&mut p, 200);
    plain.run(200);
    assert!(p.wants(&[]).is_none(), "all it has room for");

    type Hand = fn(&mut Player);
    let hands: [(&str, usize, Hand); 9] = [
        ("from the start", 1_500, |p| p.params[PLAY] = 1.0),
        ("a cue at the edge of a page", 900, |p| {
            p.press(GO, &[3.0, 0.0]);
        }),
        ("another", 300, |p| p.press(GO, &[7.0, 0.0])),
        ("fast", 1_500, |p| p.params[RATE] = 1.9),
        ("back at the first", 600, |p| p.press(GO, &[0.0, 0.0])),
        ("a loop", 900, |p| p.press(LOOP, &[1.3 * EDGE / HZ])),
        ("out of it", 300, |p| p.press(LOOP_EXIT, &[0.0])),
        ("the last cue, backwards", 1_500, |p| {
            p.press(GO, &[6.0, 0.0]);
            p.params[DIRECTION] = 1.0;
        }),
        ("a cue on the way", 600, |p| p.press(GO, &[2.0, 0.0])),
    ];
    for (name, blocks, hand) in hands {
        hand(&mut p);
        hand(&mut plain);
        let (pages, whole) = (supply.run(&mut p, blocks), plain.run(blocks));
        assert!(whole.iter().any(|&x| x != 0.0), "{name}: something plays");
        assert!(pages == whole, "{name}");
        assert_eq!(p.track(), plain.track(), "{name}");
    }
    // A place it could not know of is asked for first, and reached when the
    // page has come: fifteen blocks and the one it is put before.
    p.params[DIRECTION] = 0.0;
    supply.run(&mut p, 600);
    p.press(SEEK, &[FAR.round()]);
    assert_eq!(p.wants(&[]), Some(90));
    supply.run(&mut p, 15);
    assert!(p.frame() < 80.0 * EDGE, "it plays on");
    supply.run(&mut p, 1);
    assert!((p.frame() - FAR).abs() < 2.0 * 128.0, "{}", p.frame());
}

/// Twenty minutes in, on a frame that one float cannot name.
#[test]
fn pl1_media_a_cue_twenty_minutes_in_is_exact() {
    const AT: u32 = 20 * 60 * 48_000 - 100_001;
    assert_ne!(AT as f32 as u32, AT, "or one float would do");
    let mut header = pages::MAGIC.to_vec();
    header.extend(
        [48_000, 1, 20 * 60 * 48_000]
            .into_iter()
            .flat_map(u32::to_le_bytes),
    );
    let header = pages::parse(&header).expect("twenty minutes");
    let mut p = Player::with(LONG, |deck, _| {
        let words: Vec<f32> = (0..16).map(|_| f32::from(0xb0b0_u16)).collect();
        assert!(deck.write_data(0, &words), "its key");
        deck.bind_pages(&KEY, header);
    });
    p.params[PLAY] = 0.0;
    p.run(FADED);
    let [at, more] = parts(AT);
    let [length, longer] = parts(20_000_001);
    p.press(RESTORE, &[3.0, at, length, more, longer]);
    let cue = p.track().cues[3].expect("kept");
    assert_eq!((cue.at, cue.length), (AT, 20_000_001));
    p.press(SEEK, &[at, more]);
    assert_eq!(p.wants(&[]), Some(AT / PAGE as u32));
    let quiet = vec![0; pages::page_bytes(header)];
    assert!(p.deck.put_page(&KEY, AT / PAGE as u32, &quiet));
    p.run(FADED);
    assert_eq!(p.track().head, AT);
    assert_eq!(
        parts(1 << 24),
        [16_777_216.0, 0.0],
        "one is enough up to there"
    );
}

/// The head that a jump left is read until it has faded: its page stays.
#[test]
fn pl1_media_no_page_goes_over_the_one_that_fades() {
    const PAGES: u32 = 3 * SLOTS as u32;
    // Every slot taken, the page that plays far from all it will need.
    let (mut p, pcm) = paged_of(PAGES * PAGE as u32, |n| n < 30 || n == 70 || n == 71);
    p.press(SEEK, &[10.5 * EDGE]);
    p.run(10);
    p.press(SEEK, &[70.5 * EDGE]);
    p.run(1);
    for n in 72..=99.min(PAGES - 1) {
        assert!(p.put(&pcm, n), "{n} goes over one that is not needed");
    }
    assert_eq!(p.wants(&[]), Some(69), "but the pages behind it");
    // Page 10 was not taken before the fade was over: no click.
    p.run(FADED);
}

/// What a screen is told: which cues are ready, and that the deck waits, for
/// the page it plays or is to jump to.
#[test]
fn pl1_media_a_deck_says_what_is_not_there_yet() {
    let (mut p, pcm) = paged(|n| n == 0);
    let away = |p: &Player| {
        let track = p.track();
        let away: Vec<_> = (0..track.away.len()).filter(|&i| track.away[i]).collect();
        (away, track.waits)
    };
    p.press(RESTORE, &[1.0, 0.5 * EDGE, 0.0]);
    p.press(RESTORE, &[4.0, 2.5 * EDGE, 0.0]);
    p.press(RESTORE, &[8.0, 3.5 * EDGE, 0.0]);
    p.run(1);
    assert_eq!(away(&p), (vec![4, 8], false));
    p.press(GO, &[4.0, 0.0]);
    p.run(1);
    assert_eq!(away(&p), (vec![4, 8], true), "a jump waits");
    assert!(p.put(&pcm, 2));
    p.run(1);
    assert_eq!(away(&p), (vec![8], false));
    // It plays into the next, late again, then on its time.
    p.run((0.6 * EDGE / 128.0) as usize);
    assert_eq!(away(&p), (vec![8], true));
    assert!(p.put(&pcm, 3));
    assert_eq!(away(&p), (vec![], false));

    let mut whole = Player::new();
    whole.press(RESTORE, &[4.0, 2.5 * EDGE, 0.0]);
    whole.run(1);
    assert_eq!(away(&whole), (vec![], false), "a whole take is all there");
}
