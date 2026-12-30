//! A ten-minute take from the groovebox, in pages, with the bar lines it
//! brought: more of them than a short one has, and a tempo that moves.

use confu_assets::grid::{Grid, Line};
use confu_assets::pages::{self, PAGE};

use super::*;

const TEN: u32 = 10 * 60 * RATE_HZ;

/// Bars of four beats, each of its own length.
fn lines() -> Vec<Line> {
    let mut lines = Vec::new();
    let mut frame = 1_000;
    while frame < TEN {
        lines.push(Line {
            frame,
            ticks: 3_840,
        });
        frame += 88_000 + 40 * (lines.len() as u32 * 7 % 100);
    }
    lines
}

/// The beat `frame` is on, counted from the first line.
fn beat(lines: &[Line], frame: u32) -> f64 {
    let bar = lines.iter().rposition(|line| line.frame <= frame).unwrap();
    let long = f64::from(lines[bar + 1].frame - lines[bar].frame);
    4.0 * (bar as f64 + f64::from(frame - lines[bar].frame) / long)
}

/// A deck that stands on the take, with none of its sound, its bar lines sent
/// in runs of `run` words.
fn ten_minutes(run: usize) -> (Player, Vec<Line>, confu_assets::Header) {
    let mut header = pages::MAGIC.to_vec();
    header.extend([RATE_HZ, 1, TEN].into_iter().flat_map(u32::to_le_bytes));
    let header = pages::parse(&header).unwrap();
    let mut p = Player::with(LONG, |deck, _| {
        let words: Vec<f32> = (0..16).map(|_| f32::from(0xb0b0_u16)).collect();
        assert!(deck.write_data(0, &words), "its key");
        deck.bind_pages(&KEY, header);
    });
    let lines = lines();
    let grid = Grid::new(960, lines.clone()).unwrap();
    let words: Vec<f32> = grid.steps().map(|word| word as f32).collect();
    for (i, words) in words.chunks(run).enumerate() {
        p.press(GRID + i * run, words);
    }
    p.params[PLAY] = 0.0;
    p.run(4);
    (p, lines, header)
}

/// It stands where it was put while the song goes on, then starts on the
/// song's beat with the first frame of sound.
#[test]
fn pl1_plays_take_a_deck_waits_for_its_page_and_starts_in_the_beat() {
    let (mut p, lines, header) = ten_minutes(usize::MAX);
    let at = lines[230].frame + 500;
    assert!(at > 1 << 24, "past what one float names");
    p.press(SEEK, &parts(at));
    p.run(1);
    p.song.playing = true;
    p.song.anchor_tick = 0.3 * PPQ;
    p.song.anchor_frame = p.song.frame;
    p.params[SYNC] = 1.0;
    p.params[PLAY] = 1.0;
    // Half a beat of the song more than whole ones.
    assert!(p.run(5 * BLOCKS_HALF + 90).iter().all(|&x| x == 0.0));
    assert_eq!((p.track().head, p.track().waits), (at, true));

    let sound: Vec<u8> = (0..pages::page_bytes(header) / 4)
        .flat_map(|_| 0.25_f32.to_le_bytes())
        .collect();
    let first = at / PAGE as u32;
    for page in first - 1..first + 2 {
        assert!(p.deck.put_page(&KEY, page, &sound));
    }
    for blocks in [1, 7, 60] {
        assert!(p.run(blocks).iter().any(|&x| x != 0.0));
        let song = p.song.tick_at(p.song.frame) / PPQ;
        let off = beat(&lines, p.track().head) - song;
        assert!((off - off.round()).abs() < 1.0e-4, "{off} off");
    }
    let run = 68.0 * BLOCK as f64;
    let went = f64::from(p.track().head) - f64::from(at);
    assert!((went - run).abs() < 0.5 * 23_000.0 + 0.1 * run, "{went}");
}

/// So many beats of its own, whatever the tempo between them, as far in as it
/// goes.
#[test]
fn pl1_plays_take_a_beat_jump_lands_on_its_grid() {
    let (mut p, lines, _) = ten_minutes(512);
    assert!(lines.len() > 300);
    for bar in [0, 63, 64, 65, 200, 300] {
        let to = |p: &mut Player, beats: f32| {
            p.press(JUMP, &[0.5 * beats, beats]);
            p.run(1);
            p.track().head
        };
        p.press(SEEK, &parts(lines[bar].frame));
        p.run(1);
        assert_eq!(to(&mut p, 4.0), lines[bar + 1].frame, "a bar on from {bar}");
        assert_eq!(to(&mut p, 8.0), lines[bar + 3].frame);
        assert_eq!(to(&mut p, -12.0), lines[bar].frame, "and back");
        let beat = beat(&lines, to(&mut p, 1.0)) - 4.0 * bar as f64;
        assert!((beat - 1.0).abs() < 1.0e-4, "{beat}");
    }
}
