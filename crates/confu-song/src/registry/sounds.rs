//! The shapes of a song's recordings and sounds.

use super::*;
use crate::project::{PADS, RECORDINGS, REGION_GAIN, REGION_TUNE};

const NAME: Type = Type::Text {
    min: 1,
    max: SAMPLE_NAME,
};
/// The last frame of the longest recording.
const LAST: i64 = (confu_assets::MAX_SAMPLE_BYTES / 4) as i64;

/// A recording's file.
pub const SAMPLE_DEF: Def = Def {
    name: "sample",
    doc: kept("A recording in the song's media, by content hash."),
    ty: Type::Object(&[
        field("hash", Type::Hash, "SHA-256 of the canonical file."),
        field("name", NAME, "File name to show."),
        field(
            "bytes",
            Type::Integer {
                min: (confu_assets::HEADER_BYTES + 4) as i64,
                max: (confu_assets::HEADER_BYTES + confu_assets::MAX_SAMPLE_BYTES) as i64,
                step: 4,
                unit: "bytes",
            },
            "Size of the canonical file, header included.",
        ),
    ]),
};

/// A piece of a recording.
pub const REGION_DEF: Def = Def {
    name: "region",
    doc: kept("A piece of a recording, on a pad or over the keys."),
    ty: Type::Object(&[
        optional(
            "pad",
            integer(0, PADS as i64 - 1, ""),
            "The pad that plays it; absent plays it over the keys, at pitch from C4.",
        ),
        field(
            "recording",
            integer(0, RECORDINGS as i64 - 1, ""),
            "The recording, by number.",
        ),
        optional(
            "start",
            integer(0, LAST - 1, "frames"),
            "Its first frame; absent is the recording's first.",
        ),
        optional(
            "end",
            integer(1, LAST, "frames"),
            "The frame it ends before; absent is the recording's end.",
        ),
        optional(
            "tune",
            number(REGION_TUNE.0, REGION_TUNE.1, "semitones"),
            "From the pitch it was recorded at.",
        ),
        optional(
            "gain",
            number(REGION_GAIN.0, REGION_GAIN.1, ""),
            "Its level.",
        ),
    ]),
};

/// A sound of the bank.
pub const SOUND_DEF: Def = Def {
    name: "sound",
    doc: kept("What a sampler plays: a loop in pieces, a kit, or a recording over the keys."),
    ty: Type::Object(&[
        field("name", NAME, "Its name."),
        field(
            "regions",
            Type::List {
                item: &Type::Def(&REGION_DEF),
                min: 0,
                max: Some(PADS),
            },
            "Its pieces, ascending by pad, the one over the keys first.",
        ),
    ]),
};
