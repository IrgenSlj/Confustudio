//! The worklet's calls, run natively: a load builds one module a block and
//! switches whole (B2), and the transport keeps going through a live one.

#![allow(unsafe_code, reason = "drives the engine through its C ABI")]

use confu_web::{
    Web, confu_apply, confu_create, confu_destroy, confu_input, confu_load, confu_output,
    confu_process, confu_stage, confu_status,
};

const BLOCK: u32 = 128;
const BEAT: &str = include_str!("../../../../examples/beat.json");
/// The beat's modules, in slots 0 to 11.
const MODULES: usize = 12;
const PLAY: [u8; 4] = [3, 0, 0, 0];

pub(super) struct Host(pub(super) *mut Web);

impl Host {
    pub(super) fn new() -> Self {
        let web = confu_create(48_000.0, BLOCK);
        assert!(!web.is_null());
        Self(web)
    }

    fn put(&self, bytes: &[u8]) -> u32 {
        let len = u32::try_from(bytes.len()).unwrap();
        // SAFETY: a live engine; the input has room for `len` bytes.
        unsafe {
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), confu_input(self.0, len), bytes.len())
        };
        len
    }

    /// 0, or the length of the reason.
    pub(super) fn load(&self, json: &str) -> u32 {
        let len = self.put(json.as_bytes());
        // SAFETY: a live engine.
        unsafe { confu_load(self.0, len) }
    }

    /// Blocks until the load is in place, rendering each.
    pub(super) fn stage(&self) -> usize {
        let mut blocks = 0;
        // SAFETY: a live engine.
        while unsafe { confu_stage(self.0) } == 1 {
            self.block();
            blocks += 1;
        }
        blocks
    }

    pub(super) fn play(&self) {
        let len = self.put(&PLAY);
        // SAFETY: a live engine.
        assert_eq!(unsafe { confu_apply(self.0, len) }, len);
    }

    pub(super) fn seek(&self, tick: f64) {
        let mut record = [0; 12];
        record[..4].copy_from_slice(&[5, 0, 8, 0]);
        record[4..].copy_from_slice(&tick.to_le_bytes());
        let len = self.put(&record);
        // SAFETY: a live engine.
        assert_eq!(unsafe { confu_apply(self.0, len) }, len);
    }

    /// The block's largest sample, on either side.
    pub(super) fn block(&self) -> f32 {
        // SAFETY: a live engine; each output holds `BLOCK` samples.
        unsafe {
            assert_eq!(confu_process(self.0, BLOCK), BLOCK);
            (0..2)
                .flat_map(|c| core::slice::from_raw_parts(confu_output(self.0, c), BLOCK as usize))
                .fold(0.0, |peak: f32, x| peak.max(x.abs()))
        }
    }

    /// Playing, and the playhead in ticks.
    pub(super) fn transport(&self) -> (bool, f64) {
        // SAFETY: a live engine; the status is `status::LEN` bytes.
        let s =
            unsafe { core::slice::from_raw_parts(confu_status(self.0), confu_web::status::LEN) };
        (
            s[2] & 1 == 1,
            f64::from_le_bytes(s[16..24].try_into().unwrap()),
        )
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // SAFETY: from `confu_create`, not used again.
        unsafe { confu_destroy(self.0) };
    }
}

/// The beat as a live edit: every slot keeps running except `rebuilt`.
fn live(rebuilt: &[usize]) -> String {
    let carry: Vec<String> = (0..MODULES)
        .filter(|s| !rebuilt.contains(s))
        .map(|s| format!("[{s},{s}]"))
        .collect();
    format!(
        "{{\"carry\":[{}],{}",
        carry.join(","),
        &BEAT.trim_start()[1..]
    )
}

#[test]
#[cfg_attr(miri, ignore = "plays until the beat sounds")]
fn a_load_builds_one_module_a_block_then_switches_whole() {
    let host = Host::new();
    assert_eq!(host.load(BEAT), 0);
    // The empty engine plays on while the beat builds; nothing waits after.
    assert_eq!(host.stage(), MODULES);
    // SAFETY: a live engine.
    assert_eq!(unsafe { confu_stage(host.0) }, 0, "nothing is left");
    host.play();
    assert!(
        (0..200).map(|_| host.block()).any(|peak| peak > 0.01),
        "the beat sounds"
    );
}

#[test]
#[cfg_attr(miri, ignore = "plays a hundred blocks")]
fn a_live_load_builds_only_its_new_modules_and_the_beat_plays_through() {
    let host = Host::new();
    assert_eq!(host.load(BEAT), 0);
    host.stage();
    host.play();
    for _ in 0..100 {
        host.block();
    }
    let (_, before) = host.transport();
    assert_eq!(host.load(&live(&[3, 7])), 0);
    assert_eq!(host.stage(), 2);
    host.block();
    let (playing, after) = host.transport();
    assert!(playing && after > before, "{before} → {after}");
}

#[test]
fn a_load_begun_while_one_builds_puts_that_one_in_place_first() {
    let host = Host::new();
    assert_eq!(host.load(BEAT), 0);
    host.stage();
    host.play();
    // The second live edit is begun against the first: were the first not
    // in place, the engine would refuse it as stale.
    assert_eq!(host.load(&live(&[3])), 0);
    assert_eq!(host.load(&live(&[5])), 0);
    assert_eq!(host.stage(), 1);
    assert!(host.transport().0);
}

#[test]
fn a_refused_load_leaves_the_one_being_built() {
    let host = Host::new();
    assert_eq!(host.load(BEAT), 0);
    // SAFETY: a live engine.
    assert_eq!(unsafe { confu_stage(host.0) }, 1);
    assert!(host.load("{\"not\": \"a patch\"") > 0);
    assert_eq!(host.stage(), MODULES - 1);
}

#[test]
fn the_click_is_heard_beside_the_music_and_never_metered() {
    let host = Host::new();
    const CLICK: [u8; 8] = [10, 0, 4, 0, 1, 0, 0, 0];
    let len = host.put(&CLICK);
    // SAFETY: a live engine.
    assert_eq!(unsafe { confu_apply(host.0, len) }, len);
    host.play();
    let heard = (0..40).map(|_| host.block()).fold(0.0, f32::max);
    assert!(heard > 0.1, "the first beat clicks: {heard}");
    // SAFETY: a live engine; the status is `status::LEN` bytes.
    let s = unsafe { core::slice::from_raw_parts(confu_status(host.0), confu_web::status::LEN) };
    let metered = f32::from_le_bytes(s[56..60].try_into().unwrap());
    assert_eq!(metered, 0.0, "the program is silent");
}

#[test]
fn the_status_carries_the_channels_levels_and_starts_them_again() {
    let host = Host::new();
    assert_eq!(host.load(BEAT), 0);
    host.stage();
    host.play();
    let read = || {
        // SAFETY: a live engine; the status is `status::LEN` bytes.
        let s =
            unsafe { core::slice::from_raw_parts(confu_status(host.0), confu_web::status::LEN) };
        confu_web::status::Status::decode(s).unwrap()
    };
    for _ in 0..4 {
        host.block();
    }
    let kick = |s: &confu_web::status::Status| {
        let mut all = s.levels.as_slice().iter();
        all.find(|at| (at.slot, at.channel) == (8, 0))
            .map(|at| at.peak)
    };
    let peak = kick(&read()).expect("the kick is on the mixer's first channel");
    assert!(peak > 0.1, "it sounds: {peak}");
    assert_eq!(kick(&read()), None, "no block since the last report");
}

#[test]
#[cfg_attr(miri, ignore = "plays thousands of blocks")]
fn a_curve_alone_is_in_place_at_once_and_a_strange_one_changes_nothing() {
    let host = Host::new();
    assert_eq!(host.load(BEAT), 0);
    host.stage();
    host.play();
    let peak = |blocks: usize| (0..blocks).map(|_| host.block()).fold(0.0, f32::max);
    let loud = peak(800);
    assert!(loud > 0.01, "the beat sounds");
    let curve = |slot: usize, kind: &str, lanes: &str| {
        format!(
            "{{\"curves\":[{{\"slot\":{slot},\"type\":\"{kind}\",\
             \"modulation\":{{\"param\":\"gain\"{lanes}}}}}]}}"
        )
    };
    let down = ",\"seq\":0,\"lanes\":[{\"pattern\":0,\"points\":[[0,0,0]]}]";
    // Another module's, and one that follows no sequencer.
    assert_ne!(host.load(&curve(9, "confu.master", down)), 0);
    assert_ne!(
        host.load(&curve(
            11,
            "confu.master",
            &down.replace("\"seq\":0", "\"seq\":9")
        )),
        0
    );
    assert!(peak(800) > loud * 0.5, "refused whole");
    // The master's gain drawn down to nothing, while a load still builds.
    assert_eq!(host.load(&live(&[3, 7])), 0);
    assert_eq!(host.load(&curve(11, "confu.master", down)), 0);
    assert_eq!(host.stage(), 0, "nothing is built");
    peak(400);
    assert!(peak(800) < loud * 0.01, "turned down");
    // Taken away, the knob rules again.
    assert_eq!(host.load(&curve(11, "confu.master", "")), 0);
    let (playing, _) = host.transport();
    assert!(playing && peak(1_200) > loud * 0.5, "it sounds again");
}
