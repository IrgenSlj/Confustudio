//! What controls do, in words: which way is brighter, louder or longer,
//! and what people call them.

use confu_sdk::{ParamDescriptor, Unit};

/// A control's ID, or what it ends in after a `_`, and what turning it up
/// and down does. The first that fits counts.
const TURNED: [(&str, &str, &str); 59] = [
    ("sc_hpf", "ignores more bass", "hears more bass"),
    ("key_hpf", "ignores more bass", "hears more bass"),
    ("low_cut", "thinner", "fuller"),
    ("eq_low", "more bass", "less bass"),
    ("eq_mid", "more middle", "less middle"),
    ("eq_high", "brighter", "darker"),
    ("cutoff", "brighter", "darker"),
    ("tone", "brighter", "darker"),
    ("damping", "brighter", "darker"),
    ("colour", "brighter", "darker"),
    ("hardness", "brighter", "softer"),
    ("resonance", "more squelch", "less squelch"),
    ("emphasis", "more squelch", "less squelch"),
    ("env_mod", "the filter opens more on each note", "less"),
    ("env_amount", "the filter opens more on each note", "less"),
    ("contour", "the filter opens more on each note", "less"),
    ("predelay", "starts later", "starts sooner"),
    ("lfo_delay", "starts later", "starts sooner"),
    ("decay", "longer", "shorter"),
    ("release", "longer tail", "shorter tail"),
    ("attack", "softer start", "harder start"),
    ("hold", "longer", "shorter"),
    ("tail", "longer", "shorter"),
    ("sustain", "held notes louder", "held notes quieter"),
    ("return", "louder", "quieter"),
    ("volume", "louder", "quieter"),
    ("gain", "louder", "quieter"),
    ("level", "louder", "quieter"),
    ("output", "louder", "quieter"),
    ("trim", "louder", "quieter"),
    ("ceiling", "louder peaks", "quieter peaks"),
    ("pan", "further right", "further left"),
    ("dist", "dirtier", "cleaner"),
    ("drive", "dirtier", "cleaner"),
    ("fuzz", "dirtier", "cleaner"),
    ("crush", "dirtier", "cleaner"),
    ("wear", "more worn", "less worn"),
    ("detune", "wider and thicker", "tighter"),
    ("width", "wider", "narrower"),
    ("spread", "wider", "narrower"),
    ("fine", "higher", "lower"),
    ("tune", "higher", "lower"),
    ("tuning", "higher", "lower"),
    ("transpose", "higher", "lower"),
    ("suppress", "squeezed harder", "squeezed less"),
    ("feedback", "more repeats", "fewer repeats"),
    ("intensity", "more repeats", "fewer repeats"),
    ("size", "bigger room", "smaller room"),
    ("mix", "more of the effect", "less of the effect"),
    ("echo", "more of the effect", "less of the effect"),
    ("wash", "more of the effect", "less of the effect"),
    ("dry", "more of the plain sound", "less of the plain sound"),
    ("send", "more of the effect", "less of the effect"),
    ("glide", "slower slides", "faster slides"),
    ("slide", "slower slides", "faster slides"),
    ("accent", "stronger accents", "weaker accents"),
    ("vibrato", "more wobble", "less wobble"),
    ("rate", "faster", "slower"),
    ("tempo", "faster", "slower"),
];

/// The control that makes a pedal dirty, pedal by pedal, and then a voice's
/// own.
const DIRT: [&str; 5] = [
    "Distortion Dist",
    "Overdrive Drive",
    "Fuzz Fuzz",
    "Saturator Drive",
    "Drive",
];

/// What people call a control: the word, and the names it may have here,
/// best first.
const CALLED: [(&str, &[&str]); 25] = [
    ("dirt", &DIRT),
    ("drive", &DIRT),
    ("distortion amount", &DIRT),
    ("loudness", &["Volume"]),
    ("fader", &["Volume"]),
    ("gain", &["Volume"]),
    ("muted", &["Mute"]),
    ("panning", &["Pan"]),
    ("balance", &["Pan"]),
    ("brightness", &["Cutoff", "High"]),
    ("filter", &["Cutoff", "Filter"]),
    ("filter cutoff", &["Cutoff"]),
    ("lowpass", &["Cutoff"]),
    ("emphasis", &["Resonance"]),
    ("resonance", &["Emphasis"]),
    ("squelch", &["Resonance", "Emphasis"]),
    ("reverb", &["Reverb Send"]),
    ("delay", &["Delay Send"]),
    ("echo", &["Echo Send", "Delay Send"]),
    ("bass", &["Low"]),
    ("treble", &["High"]),
    ("mids", &["Mid"]),
    ("pitch", &["Tune", "Tuning"]),
    ("bpm", &["Tempo"]),
    ("speed", &["Tempo", "Rate"]),
];

/// The control `id` without the mixer's channel: `ch3_pan` is `pan`.
pub(super) fn bare(id: &str) -> &str {
    let channel = id.strip_prefix("ch").and_then(|rest| rest.split_once('_'));
    match channel {
        Some((n, rest)) if n.bytes().all(|b| b.is_ascii_digit()) => rest,
        _ => id,
    }
}

/// Modules whose times say how fast they squeeze, not how a note sounds.
const SQUEEZE: [&str; 3] = ["confu.compressor", "confu.ducker", "confu.limiter"];
/// The words for the times of a note.
const NOTE: [&str; 5] = ["attack", "hold", "decay", "release", "sustain"];

/// What turning `control` of `module` up and down does, where a word says
/// it.
pub(super) fn turned(
    module: &str,
    control: &ParamDescriptor,
) -> Option<(&'static str, &'static str)> {
    if !control.labels.is_empty() || matches!(control.curve, confu_sdk::Curve::Stepped(_)) {
        return None;
    }
    let id = bare(control.id);
    let id = match id.rsplit_once('_') {
        // `send_a`, `return_b`.
        Some((name, letter)) if letter.len() == 1 => name,
        _ => id,
    };
    let fits = |word: &str| id == word || id.strip_suffix(word).is_some_and(|r| r.ends_with('_'));
    let found = TURNED.iter().find(|(word, ..)| fits(word))?;
    if NOTE.contains(&found.0) && SQUEEZE.contains(&module) {
        return None;
    }
    // A length in a share of the travel, as an LFO's fade, says nothing.
    (control.unit != Unit::None || matches!(found.0, "tempo" | "fine" | "pan" | "decay" | "tone"))
        .then_some((found.1, found.2))
}

/// The names a control that people call `word` may have.
pub(super) fn called(word: &str) -> &'static [&'static str] {
    (CALLED.iter().find(|(w, _)| *w == word)).map_or(&[], |(_, names)| names)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every module a song can hold.
    fn controls() -> impl Iterator<Item = (&'static str, &'static ParamDescriptor)> {
        let modules = confu_modules::REGISTRY.iter();
        modules.flat_map(|m| m.params.iter().map(|p| (m.id, p)))
    }

    #[test]
    fn every_word_stands_at_a_control_there_is() {
        for (word, up, down) in TURNED {
            let has = |(m, c): (&str, &ParamDescriptor)| turned(m, c) == Some((up, down));
            assert!(
                word == "tempo" || word == "volume" || controls().any(has),
                "{word}"
            );
        }
    }

    #[test]
    fn a_channels_controls_read_as_any_other() {
        assert_eq!(bare("ch12_eq_low"), "eq_low");
        assert_eq!(bare("chorus"), "chorus");
        assert_eq!(bare("cutoff"), "cutoff");
    }
}
