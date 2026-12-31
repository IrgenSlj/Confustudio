//! A pedal's key: another sound, or a track's notes, that it follows in
//! place of its own input. The sound comes in on two more ports, the notes
//! as events.

use confu_sdk::{PortDescriptor, PortKind, ProcessContext};

pub(crate) const fn port(id: &'static str, name: &'static str) -> PortDescriptor {
    PortDescriptor {
        id,
        name,
        kind: PortKind::Audio,
        channels: 1,
    }
}

/// The inputs of a stereo pedal with a key.
pub const INPUTS: [PortDescriptor; 4] = [
    port("l", "Left"),
    port("r", "Right"),
    port("key_l", "Key Left"),
    port("key_r", "Key Right"),
];

/// The outputs of a stereo pedal.
pub const OUTPUTS: [PortDescriptor; 2] = [port("l", "Left"), port("r", "Right")];

/// The key's sound this block, left and right, if one is cabled.
pub fn sound<'a>(ctx: &ProcessContext<'a, '_>) -> Option<[&'a [f32]; 2]> {
    let [_, _, l, r, ..] = *ctx.inputs else {
        return None;
    };
    (ctx.connected_inputs & 0b1100 != 0).then_some([l, r])
}
