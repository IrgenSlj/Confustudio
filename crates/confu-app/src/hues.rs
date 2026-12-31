//! The palette as a track's colours: ten hues of eight, dark to light, and
//! the drums' own greens.

use confu_modules::kit;
use confu_song::{Track, TrackKind};
use confu_widgets::tokens::{PALETTE, Rgba, Tokens};

/// Colours in a hue.
pub const SHADES: usize = 8;

/// The hues a track can wear, one a row and each from dark to light, as
/// places in [`PALETTE`].
pub const HUES: [[u8; SHADES]; 12] = [
    row([
        "maroon",
        "garnet",
        "red",
        "signal",
        "speaker-led",
        "led-red",
        "coral",
        "petal",
    ]),
    row([
        "umber",
        "kiln",
        "oxide-red",
        "confu-orange",
        "mango",
        "orange-led",
        "salmon",
        "apricot",
    ]),
    row([
        "walnut",
        "bronze",
        "caramel",
        "ochre",
        "honey",
        "glow",
        "amber-led",
        "cream",
    ]),
    row([
        "dark-khaki",
        "khaki",
        "brass",
        "mustard",
        "acid-yellow",
        "laser-yellow",
        "lemon",
        "screen-ink",
    ]),
    row([
        "thyme",
        "olive",
        "moss",
        "wasabi",
        "neon",
        "lime",
        "chartreuse",
        "pistachio",
    ]),
    row([
        "forest",
        "green-deep",
        "grass",
        "clover",
        "green-led",
        "laser-green",
        "spring-green",
        "celadon",
    ]),
    row([
        "pine",
        "green",
        "fern",
        "viridian",
        "jade",
        "aqua",
        "peppermint",
        "mint",
    ]),
    row([
        "tide",
        "petrol",
        "teal",
        "lagoon",
        "cyan-led",
        "laser-cyan",
        "ice-cyan",
        "frost",
    ]),
    row([
        "ocean",
        "deep-sea",
        "harbour",
        "denim",
        "cobalt",
        "azure",
        "sky",
        "pale-blue",
    ]),
    row([
        "indigo",
        "marine-deep",
        "ultramarine",
        "marine",
        "electric",
        "marine-led",
        "hyacinth",
        "periwinkle",
    ]),
    row([
        "aubergine",
        "plum",
        "grape",
        "orchid",
        "ultraviolet",
        "violet-led",
        "wisteria",
        "lilac",
    ]),
    row([
        "mulberry",
        "wine",
        "magenta",
        "raspberry",
        "acid-pink",
        "orchid-pink",
        "candy",
        "rose",
    ]),
];

/// The first shade of each hue that reads as a light on the black screen.
const LIT: [usize; HUES.len()] = [3, 3, 2, 2, 2, 2, 2, 2, 3, 4, 4, 2];

/// The least a light stands out from the screen.
#[cfg(test)]
const READS: f32 = 3.5;

/// The cap and the light of each drum, in the order of [`kit::PADS`]: the
/// lower the drum, the darker its green.
const DRUMS: [[u8; 2]; kit::PADS.len()] = [
    pair("laser-green", "laser-green"),
    pair("neon", "neon"),
    pair("lime", "lime"),
    pair("peppermint", "peppermint"),
    pair("chartreuse", "chartreuse"),
    pair("pistachio", "pistachio"),
    pair("aqua", "aqua"),
    pair("laser-cyan", "laser-cyan"),
    pair("jade", "jade"),
    pair("spring-green", "spring-green"),
    pair("celadon", "celadon"),
    pair("ice-cyan", "ice-cyan"),
    pair("mint", "mint"),
    pair("frost", "frost"),
    pair("cyan-led", "cyan-led"),
    pair("wasabi", "wasabi"),
];

/// The [`DRUMS`] of the five voices of `confu.drums`, by note.
const VOICES: [usize; 5] = [0, 2, 4, 6, 3];

/// The green the theme gives drums: another one is the player's own pick,
/// and every drum wears it.
const GREEN: u8 = place("laser-green");

/// The place of the colour `name` in [`PALETTE`].
const fn place(name: &str) -> u8 {
    let mut at = 0;
    while at < PALETTE.len() {
        let (own, name) = (PALETTE[at].as_bytes(), name.as_bytes());
        // Past the "pal-" they all start with.
        let mut i = 0;
        while own.len() == name.len() + 4 && i < name.len() && own[i + 4] == name[i] {
            i += 1;
        }
        if own.len() == name.len() + 4 && i == name.len() {
            return at as u8;
        }
        at += 1;
    }
    panic!("not in the palette")
}

const fn pair(cap: &str, light: &str) -> [u8; 2] {
    [place(cap), place(light)]
}

const fn row(names: [&str; SHADES]) -> [u8; SHADES] {
    let mut row = [0; SHADES];
    let mut i = 0;
    while i < SHADES {
        row[i] = place(names[i]);
        i += 1;
    }
    row
}

/// The colours of a bank's sixteen patterns, by their place in it.
const PLACES: [u8; 16] = [
    place("azure"),
    place("aqua"),
    place("chartreuse"),
    place("honey"),
    place("orange-led"),
    place("led-red"),
    place("acid-pink"),
    place("violet-led"),
    place("marine-led"),
    place("laser-cyan"),
    place("laser-green"),
    place("acid-yellow"),
    place("coral"),
    place("orchid-pink"),
    place("peppermint"),
    place("wisteria"),
];

/// The colour of the pattern at `index` of the bank.
pub fn pattern(index: usize, tokens: &Tokens) -> Rgba {
    tokens.palette[usize::from(PLACES[index % PLACES.len()])]
}

/// The light of the colour `cap`: itself, or for one of the [`HUES`] too
/// dark for the screen the first shade of its hue that reads there.
pub fn light(cap: Rgba, tokens: &Tokens) -> Rgba {
    let of = |place: u8| tokens.palette[usize::from(place)];
    for (row, lit) in HUES.iter().zip(LIT) {
        if row[..lit].iter().any(|&shade| of(shade) == cap) {
            return of(row[lit]);
        }
    }
    cap
}

/// The cap and the light of the drum `track` plays at `note`: a drum
/// track's own whatever the note, a kit's by its pad.
pub fn drum(track: &Track, note: Option<i32>, tokens: &Tokens) -> [Rgba; 2] {
    let c = &tokens.colours;
    let of = |place: u8| tokens.palette[usize::from(place)];
    let note = match track.kind {
        TrackKind::Drum { note } => Some(note as usize),
        _ => note.and_then(|note| usize::try_from(note).ok()),
    };
    let drum = (note.filter(|_| c.track_drums == of(GREEN))).and_then(|note| {
        match track.target_descriptor().id {
            "confu.kit" => Some(note),
            "confu.drums" => VOICES.get(note).copied(),
            _ => None,
        }
    });
    match drum.and_then(|drum| DRUMS.get(drum)) {
        Some(shades) => shades.map(of),
        None => [c.track_drums, c.track_drums_led],
    }
}

/// The name of a colour of the [`HUES`], as people read it: "Deep sea".
pub fn name(colour: Rgba, tokens: &Tokens) -> Option<String> {
    let place = (HUES.iter().flatten()).find(|&&p| tokens.palette[usize::from(p)] == colour)?;
    let name = PALETTE[usize::from(*place)];
    let name = name.trim_start_matches("pal-").replace('-', " ");
    Some(name[..1].to_uppercase() + &name[1..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_widgets::tokens::{STAGE, STUDIO};

    #[test]
    fn every_light_reads_on_the_screen_and_stays_in_its_hue() {
        for theme in [STUDIO, STAGE] {
            let tokens = Tokens::built_in(theme).unwrap();
            let of = |place: u8| tokens.palette[usize::from(place)];
            let reads = |light: Rgba| light.contrast(tokens.colours.screen) >= READS;
            for (row, lit) in HUES.iter().zip(LIT) {
                for (i, &shade) in row.iter().enumerate() {
                    let light = light(of(shade), &tokens);
                    assert_eq!(light, of(row[i.max(lit)]));
                    assert!(reads(light), "{}", PALETTE[usize::from(shade)]);
                }
            }
            assert!(DRUMS.iter().all(|&[_, light]| reads(of(light))));
            let own = Rgba::hex(0x10_20_30_ff);
            assert_eq!(light(own, &tokens), own, "a typed colour is its own light");
        }
    }

    #[test]
    fn a_drum_has_one_bright_colour_and_no_two_the_same() {
        let tokens = Tokens::built_in(STUDIO).unwrap();
        for (i, &[cap, light]) in DRUMS.iter().enumerate() {
            assert_eq!(cap, light);
            assert!(tokens.palette[usize::from(cap)].contrast(tokens.colours.screen) >= READS);
            assert!(DRUMS[..i].iter().all(|other| other[0] != cap), "drum {i}");
        }
    }
}
