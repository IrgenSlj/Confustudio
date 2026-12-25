//! SHARE's takes through the worklet's calls: whole bars of the program to
//! the frame, without the metronome.

#![allow(unsafe_code, reason = "drives the engine through its C ABI")]

use confu_engine::Patch;
use confu_engine::protocol::Encoder;
use confu_web::{
    Web, confu_apply, confu_capture, confu_captured, confu_create, confu_destroy, confu_input,
    confu_latency, confu_load, confu_output, confu_process, confu_stage,
};

const RATE: f32 = 48_000.0;
/// The beat, and a bar of it in frames.
const BEAT: &str = include_str!("../../../../examples/beat.json");

struct Host {
    web: *mut Web,
    block: usize,
    /// The left side as it was heard, from the start.
    heard: Vec<f32>,
    /// The take's left side, the frames its bars begin at, and its end.
    take: Vec<f32>,
    bars: Vec<usize>,
    /// The ticks each bar lasts, and whether the take ended on a bar line.
    ticks: Vec<u32>,
    whole: bool,
    over: usize,
}

impl Host {
    fn new(block: usize) -> Self {
        let web = confu_create(RATE, block as u32);
        assert!(!web.is_null());
        let host = Self {
            web,
            block,
            heard: Vec::new(),
            take: Vec::new(),
            bars: Vec::new(),
            ticks: Vec::new(),
            whole: false,
            over: 0,
        };
        let len = host.put(BEAT.as_bytes());
        // SAFETY: a live engine.
        unsafe {
            assert_eq!(confu_load(host.web, len), 0);
            while confu_stage(host.web) == 1 {}
        }
        host
    }

    fn put(&self, bytes: &[u8]) -> u32 {
        let len = u32::try_from(bytes.len()).unwrap();
        // SAFETY: a live engine; the input has room for `len` bytes.
        unsafe {
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), confu_input(self.web, len), bytes.len());
        }
        len
    }

    fn tell(&self, what: impl FnOnce(&mut Encoder)) {
        let mut encoder = Encoder::default();
        what(&mut encoder);
        let len = self.put(&encoder.bytes);
        // SAFETY: a live engine.
        assert_eq!(unsafe { confu_apply(self.web, len) }, len);
    }

    fn share(&self, bars: i32) {
        // SAFETY: a live engine.
        unsafe { confu_capture(self.web, bars) };
    }

    fn latency(&self) -> usize {
        // SAFETY: a live engine.
        unsafe { confu_latency(self.web) as usize }
    }

    fn run(&mut self, blocks: usize) {
        for _ in 0..blocks {
            // SAFETY: a live engine; a side is a block long, and the take's
            // samples are as many stereo frames as it says.
            unsafe {
                assert_eq!(
                    confu_process(self.web, self.block as u32),
                    self.block as u32
                );
                let left = core::slice::from_raw_parts(confu_output(self.web, 0), self.block);
                self.heard.extend(left);
                let captured = &*confu_captured(self.web);
                let (frames, bar, over) = captured.parts();
                self.bars
                    .extend(bar.map(|at| self.take.len() + at as usize));
                let (ticks, whole) = captured.bar();
                self.ticks.extend(bar.map(|_| ticks));
                self.whole |= whole;
                self.take
                    .extend(captured.samples().iter().step_by(2).copied());
                assert_eq!(captured.samples().len(), 2 * frames as usize);
                self.over += usize::from(over);
            }
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // SAFETY: the engine `new` made, not used again.
        unsafe { confu_destroy(self.web) };
    }
}

/// Frames from Play to bar line `n` of the beat: the first whole one on
/// it or after.
fn line(n: usize) -> usize {
    let patch = Patch::from_json(BEAT, &confu_modules::MODULES).unwrap();
    (n as f64 * 4.0 * 60.0 / patch.tempo * f64::from(RATE)).ceil() as usize
}

fn same(a: &[f32], b: &[f32]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits())
}

/// Short enough for the nightly memory check, over the same calls.
#[test]
fn capture_share_crosses_the_calls_in_a_few_blocks() {
    let mut host = Host::new(128);
    host.share(1);
    host.tell(|e| {
        e.play();
    });
    host.run(host.latency().div_ceil(128) + 8);
    host.share(0);
    host.run(1);
    assert_eq!((host.over, &host.bars[..]), (1, &[0][..]));
    let from = host.latency();
    assert!(!host.take.is_empty());
    assert!(same(&host.take, &host.heard[from..from + host.take.len()]));
    // No bar has ended yet.
    host.take.clear();
    host.share(-1);
    host.run(1);
    assert_eq!((host.over, host.take.len()), (2, 0));
}

#[test]
#[cfg_attr(miri, ignore = "plays whole bars")]
fn capture_share_bars_run_from_a_bar_line_for_the_chosen_bars() {
    let bar = line(1);
    for block in [128, 1_024] {
        let mut host = Host::new(block);
        // Asked while stopped, it waits for Play, however long.
        host.share(2);
        host.run(20);
        assert!(host.take.is_empty() && host.over == 0);
        let from = host.heard.len() + host.latency();
        host.tell(|e| {
            e.play();
        });
        host.run(3 * bar / block);
        assert_eq!(host.over, 1, "it ends by itself, once");
        assert_eq!(host.take.len(), line(2), "two bars to the frame");
        assert_eq!(host.bars, [0, bar]);
        assert_eq!((&*host.ticks, host.whole), (&[3_840; 2][..], true));
        assert!(same(&host.take, &host.heard[from..from + line(2)]));
        assert!(host.take.iter().any(|&x| x != 0.0));

        // Asked in the middle of a bar, it waits for the next line.
        host.take.clear();
        host.bars.clear();
        host.share(1);
        host.run(2 * bar / block + 2);
        assert_eq!(host.over, 2);
        let is_bar = |n| same(&host.take, &host.heard[from + line(n)..from + line(n + 1)]);
        assert!((3..5).any(is_bar), "one of the bars heard, whole");
    }
}

#[test]
#[cfg_attr(miri, ignore = "plays whole bars")]
fn capture_share_bars_stop_early_and_with_the_transport() {
    let bar = line(1);
    let mut host = Host::new(128);
    host.tell(|e| {
        e.play();
    });
    host.share(8);
    host.run((bar + bar / 2) / 128);
    host.share(0);
    host.run(10);
    assert_eq!(host.over, 1);
    assert!(
        host.take.len() > bar && host.take.len() < 2 * bar,
        "it keeps what it has"
    );
    assert_eq!(host.bars, [0, bar]);
    assert!(!host.whole, "its last bar is cut");

    host.take.clear();
    host.share(8);
    host.run(2 * bar / 128);
    let had = host.take.len();
    assert!(had > 0);
    host.tell(|e| {
        e.stop();
    });
    host.run(10);
    assert_eq!((host.over, host.take.len()), (2, had), "a stop ends it");

    // One taken back before its bar line leaves nothing.
    host.take.clear();
    host.share(8);
    host.share(0);
    host.run(10);
    assert_eq!((host.over, host.take.len()), (3, 0));
}

#[test]
#[cfg_attr(miri, ignore = "plays whole bars")]
fn capture_share_bars_leave_the_metronome_out() {
    let bar = line(1);
    let take = |click: bool| {
        let mut host = Host::new(128);
        host.tell(|e| {
            e.click(click).play();
        });
        host.share(1);
        host.run(2 * bar / 128);
        (
            core::mem::take(&mut host.take),
            core::mem::take(&mut host.heard),
        )
    };
    let ((plain, quiet), (clicked, loud)) = (take(false), take(true));
    assert!(!same(&quiet, &loud), "the click is heard");
    assert!(same(&plain, &clicked), "and never taken");
}

#[test]
#[cfg_attr(miri, ignore = "plays whole bars")]
fn capture_last_bars_are_those_heard_up_to_the_last_bar_line() {
    for block in [128, 441] {
        let mut host = Host::new(block);
        host.tell(|e| {
            e.play();
        });
        // Into the fourth bar, and past the lines' latency.
        host.run(line(3) / block + 20);
        host.share(-2);
        host.run(line(2) / 1024 + 20);
        let late = host.latency();
        let [from, mid, to] = [1, 2, 3].map(|n| line(n) + late);
        assert_eq!(host.over, 1);
        assert_eq!(host.bars, [0, mid - from], "a mark at each bar");
        assert_eq!((&*host.ticks, host.whole), (&[3_840; 2][..], true));
        assert!(same(&host.take, &host.heard[from..to]), "bit for bit");
        assert!(host.take.iter().any(|x| x.abs() > 0.01));
    }
}

#[test]
#[cfg_attr(miri, ignore = "plays whole bars")]
fn capture_last_bars_give_way_to_a_take_of_the_next() {
    let mut host = Host::new(128);
    host.tell(|e| {
        e.play();
    });
    host.run(line(2) / 128 + 20);
    host.share(-2);
    host.share(1);
    host.run(2 * line(1) / 128 + 4);
    let late = host.latency();
    assert_eq!((host.over, host.bars.len()), (1, 1));
    assert!(same(
        &host.take,
        &host.heard[line(3) + late..line(4) + late]
    ));
}

#[test]
#[cfg_attr(miri, ignore = "plays whole bars")]
fn capture_last_bars_stay_after_stop_and_are_as_many_as_there_are() {
    let mut host = Host::new(128);
    host.share(-4);
    host.run(4);
    assert_eq!((host.over, host.take.len()), (1, 0), "nothing has played");
    host.tell(|e| {
        e.play();
    });
    host.run(line(2) / 128 + 20);
    host.tell(|e| {
        e.stop();
    });
    host.run(2_000);
    host.share(-4);
    host.run(line(2) / 1024 + 20);
    // Play came after four blocks.
    let from = 4 * 128 + host.latency();
    assert_eq!((host.over, host.bars.len()), (2, 2));
    assert!(same(&host.take, &host.heard[from..from + line(2)]));
    // Played again, the bars before are another take's.
    host.tell(|e| {
        e.play();
    });
    host.run(20);
    host.take.clear();
    host.share(-4);
    host.run(4);
    assert_eq!((host.over, host.take.len()), (3, 0));
}

#[test]
#[cfg_attr(miri, ignore = "plays whole bars")]
fn capture_last_bars_hold_as_much_as_the_memory_does() {
    let mut host = Host::new(128);
    host.tell(|e| {
        e.play();
    });
    // Past the memory's end more than once.
    host.run(60 * RATE as usize / 128);
    host.share(-8);
    host.run(8 * line(1) / 1024 + 40);
    assert_eq!(host.over, 1);
    let n = host.bars.len();
    assert!((1..=8).contains(&n), "{n} bars");
    let last = (0..)
        .take_while(|&n| line(n) + host.latency() <= 60 * RATE as usize)
        .last();
    let last = last.unwrap();
    let [from, to] = [last - n, last].map(|n| line(n) + host.latency());
    assert!(same(&host.take, &host.heard[from..to]), "{n} bars");
}
