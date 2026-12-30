//! SYNC and QUANTIZE: a deck beside a song that plays.

use super::*;

/// Beats of the take, 100 a minute, and of the song, 120.
const TAKE_BEAT: f64 = 28_800.0;
const SONG_BEAT: f64 = 24_000.0;

impl Player {
    /// One bar line every four beats, as a take shared from the groovebox.
    fn knows_its_bars(&mut self) {
        let bar = 4.0 * TAKE_BEAT as f32;
        let words = [960.0, 0.0, 3_840.0, bar, 3_840.0, bar, 3_840.0];
        self.press(GRID, &words);
    }

    /// The song plays, `beat` of a beat in.
    fn beside_a_song(&mut self, beat: f64) {
        self.song.playing = true;
        self.song.anchor_frame = self.song.frame;
        self.song.anchor_tick = beat * PPQ;
    }

    /// Beats the take is ahead of the song, half a beat at most.
    fn ahead(&self) -> f64 {
        let take = self.track().head as f64 / TAKE_BEAT;
        let song = self.song.tick_at(self.song.frame) / PPQ;
        let off = take - song;
        off - (off + 0.5).floor()
    }
}

/// A twentieth of a millisecond, in beats at 120.
const TIGHT: f64 = 1.0e-4;

#[test]
fn pl1_sync_a_deck_falls_into_the_songs_beat_and_stays() {
    // PLAY comes early, on the beat and late.
    for beat in [0.7, 0.0, 0.3] {
        let mut p = Player::new();
        p.knows_its_bars();
        p.params[PLAY] = 0.0;
        p.run(4);
        p.press(SEEK, &[0.0]);
        p.run(1);
        assert_eq!(p.frame(), 0.0, "paused, it waits where it was put");
        p.beside_a_song(beat);
        p.params[SYNC] = 1.0;
        p.params[PLAY] = 1.0;
        p.run(BLOCKS_HALF);
        let from = p.frame();
        p.run(BLOCKS_HALF);
        let run = f64::from(p.frame() - from) / (BLOCKS_HALF * BLOCK) as f64;
        assert!((run - TAKE_BEAT / SONG_BEAT).abs() < 0.001, "{run}");
        assert!(p.ahead().abs() < TIGHT, "{} from {beat}", p.ahead());
        // The song moves its playhead, and its tempo.
        p.beside_a_song(0.45);
        p.run(8);
        assert!(p.ahead().abs() < TIGHT, "{} after a seek", p.ahead());
        let tick = p.song.tick_at(p.song.frame);
        (p.song.anchor_tick, p.song.anchor_frame) = (tick, p.song.frame);
        p.song.tempo = 90.0;
        p.run(200);
        assert!(p.ahead().abs() < 0.002, "{} at 90", p.ahead());
    }
}

/// The beat before the start is waited for, so the first kick is heard
/// whole: from a deck that stands, and from one that plays.
#[test]
fn pl1_sync_a_cue_at_the_start_is_heard_from_its_first_frame() {
    for (plays, quantize) in [(false, 0.0), (false, 1.0), (true, 0.0)] {
        for (beat, wait) in [(0.6, 0.4), (0.9, 0.1)] {
            let mut p = Player::new();
            p.knows_its_bars();
            p.press(SEEK, &[100_000.0]);
            p.params[PLAY] = f32::from(u8::from(plays));
            p.run(8);
            p.press(RESTORE, &[1.0, 0.0, 0.0]);
            p.beside_a_song(beat);
            (p.params[SYNC], p.params[QUANTIZE]) = (1.0, quantize);
            p.params[PLAY] = 1.0;
            p.press(GO, &[1.0, 1.0]);
            let mut waited = 0;
            while waited == 0 || p.frame() == 0.0 || p.frame() > 90_000.0 {
                let heard = p.run(1);
                assert!(plays || p.frame() > 0.0 || heard.iter().all(|&x| x == 0.0));
                waited += 1;
                assert!(waited < 100, "{plays} {beat}: it never starts");
            }
            let late = f64::from(waited) * BLOCK as f64 - wait * SONG_BEAT;
            assert!((-1.0..129.0).contains(&late), "{plays} {beat}: {late} late");
            assert!(p.frame() <= 1.2 * BLOCK as f32 + 2.0, "{}", p.frame());
            p.run(8);
            assert!(p.ahead().abs() < TIGHT, "{} in the beat", p.ahead());
        }
    }
}

/// Hot cues off the beat, and loops, keep the beat.
#[test]
fn pl1_sync_a_jump_lands_in_the_beat() {
    let mut p = Player::new();
    p.knows_its_bars();
    p.beside_a_song(0.2);
    p.params[SYNC] = 1.0;
    p.run(8);
    p.press(RESTORE, &[1.0, 70_123.0, 0.0]);
    p.press(GO, &[1.0, 0.0]);
    p.run(8);
    assert!(p.ahead().abs() < TIGHT, "{}", p.ahead());
    let landed = f64::from(p.frame()) - 8.0 * 128.0 * 1.2;
    assert!((landed - 70_123.0).abs() < TAKE_BEAT / 2.0 + 300.0);
    p.press(LOOP, &[TAKE_BEAT as f32 / HZ]);
    p.run(3 * BLOCKS_HALF);
    assert!(p.ahead().abs() < TIGHT, "{} in a loop", p.ahead());
}

/// Without bars, without a song in reach, and off: the deck's own speed.
#[test]
fn pl1_sync_only_follows_what_it_can() {
    let ran = |bars: bool, sync: f32, tempo: f64, playing: bool| {
        let mut p = Player::new();
        if bars {
            p.knows_its_bars();
        }
        if playing {
            p.beside_a_song(0.3);
        }
        p.song.tempo = tempo;
        (p.params[RATE], p.params[SYNC]) = (0.96, sync);
        p.run(8);
        let from = p.frame();
        p.run(100);
        f64::from(p.frame() - from) / 12_800.0
    };
    let near = |x: f64, y: f64| (x - y).abs() < 0.001;
    assert!(near(ran(false, 1.0, 120.0, true), 0.96), "no bars");
    assert!(near(ran(true, 0.0, 120.0, true), 0.96), "off");
    assert!(
        near(ran(true, 1.0, 240.0, true), 0.96),
        "too fast to follow"
    );
    assert!(near(ran(true, 1.0, 120.0, false), 1.2), "a song that waits");
}

#[test]
fn pl1_quantize_cues_and_loops_keep_to_the_takes_beats() {
    let mut p = Player::new();
    p.knows_its_bars();
    p.params[QUANTIZE] = 1.0;
    // 16,896 of 28,800 frames in, the next beat is nearer.
    p.run(128);
    p.press(MARK, &[2.0]);
    p.press(LOOP_IN, &[0.0]);
    assert_eq!(p.track().cues[2].unwrap().at, 28_800);
    // The jump waits for the beat: the head goes there first.
    p.press(RESTORE, &[1.0, 57_600.0, 0.0]);
    p.press(GO, &[1.0, 0.0]);
    p.run(93);
    assert_eq!(p.frame(), 28_800.0);
    p.run(1);
    assert_eq!(p.frame(), 57_728.0);
    p.run(200);
    p.press(LOOP_OUT, &[0.0]);
    p.run(1);
    assert_eq!(p.looped().1, Some((28_800, 57_600)));
    p.press(LOOP_EXIT, &[0.0]);
    // Paused, a cue is where the finger put it.
    p.params[PLAY] = 0.0;
    p.run(8);
    let at = p.frame();
    p.press(MARK, &[3.0]);
    assert_eq!(p.track().cues[3].unwrap().at as f32, at);
}

/// What it plays does not hang on the host's blocks.
#[test]
fn pl1_sync_sounds_the_same_in_blocks_of_any_size() {
    let heard = |size: usize| {
        let mut p = Player::new();
        p.knows_its_bars();
        p.press(RESTORE, &[1.0, 60_000.0, 0.0]);
        p.beside_a_song(0.3);
        (p.params[SYNC], p.params[QUANTIZE]) = (1.0, 1.0);
        p.size = size;
        let mut all = p.run(9_600 / size);
        p.press(GO, &[1.0, 0.0]);
        all.extend(p.run(38_400 / size));
        all
    };
    let whole = heard(128);
    assert!(heard(48) == whole && heard(100) == whole);
}

/// Under MASTER a deck leads those it is cabled to, without a song: they
/// play at its tempo and in its beat, and go on when it stops.
#[test]
fn pl1_sync_a_deck_follows_the_master() {
    let mut a = Player::new();
    a.knows_its_bars();
    a.params[RATE] = 1.1;
    a.params[MASTER] = 1.0;
    a.run(20);
    a.says.clear();
    a.run(BLOCKS_HALF);
    let mut b = Player::new();
    b.knows_its_bars();
    b.params[SYNC] = 1.0;
    b.params[RATE] = 0.9;
    b.params[PLAY] = 0.0;
    b.run(4);
    b.press(SEEK, &[50_000.0]);
    b.params[PLAY] = 1.0;
    b.led = core::mem::take(&mut a.says);
    b.run(BLOCKS_HALF);
    let off = (a.track().head as f64 - b.track().head as f64) / TAKE_BEAT;
    let off = off - off.round();
    assert!(off.abs() < TIGHT, "{off} of a beat apart");
    assert!(a.frame() != b.frame());

    // It stops: the other plays on at the same speed.
    a.params[PLAY] = 0.0;
    a.run(200);
    b.led = core::mem::take(&mut a.says);
    b.run(100);
    let from = b.frame();
    b.run(100);
    let run = f64::from(b.frame() - from) / (100 * BLOCK) as f64;
    assert!((run - 1.1).abs() < 0.001, "{run}");

    // Without MASTER it says its tempo, to its channel's effect, and no
    // beat: it leads nobody.
    a.params[PLAY] = 1.0;
    a.params[MASTER] = 0.0;
    a.run(4);
    assert_eq!(a.says.last(), Some(&[[110.0; BLOCK], [-1.0; BLOCK]]));
}
