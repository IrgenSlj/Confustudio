//! The screen's slider banks: the selected track's sound in pages of up
//! to four settings over three columns, a fourth as a knob. An
//! instrument's volume is on none: the mixer's level is. While a step is held its own
//! values come first; then Perform, the sound pages and its mixer
//! channel, and the tuner; under the mixer the channel comes before Perform.
//! The wheel wraps. Only params the engine has show.

use confu_modules::kit;
use confu_song::{BlockId, Project, Slot, Track, TrackKind, descriptor};
use confu_widgets::strings::Text;

use crate::control::{Dial, Field, Held, Param, Target};
use crate::locks::Lock;

/// Settings a bank, and the columns they stand in.
const SETTINGS: usize = 4;
pub const COLUMNS: usize = 3;

/// Which part of the sound a bank shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    /// The few a performer reaches for.
    #[default]
    Main,
    /// The source: a drum's voice, an instrument's oscillators.
    Sound,
    /// The filter.
    Filter,
    /// The amp envelope.
    Amp,
    /// The track's mixer channel.
    Mix,
    /// The held step's own values.
    Step,
    /// The track's tuning, beside the tuner.
    Tune,
}

/// A bank by its page and its place among the page's banks: it holds
/// across tracks while the page has one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BankId {
    /// Its page.
    pub page: Page,
    /// Its place in the page.
    pub index: u8,
}

/// One screen slider: the param it moves, what it reads and what a
/// screen reader calls it.
#[derive(Clone, Debug, PartialEq)]
pub struct Slider {
    /// What it moves.
    pub target: Target,
    /// Its short label.
    pub label: String,
    /// Its full name.
    pub name: String,
}

impl Slider {
    /// Whether it moves the param `id`.
    fn is(&self, id: &str) -> bool {
        self.target.param().is_some_and(|p| p.descriptor.id == id)
    }
}

/// How a setting stands in its column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A slider as tall as the column.
    Tall,
    /// A slider over a knob.
    Short,
    /// A knob at the column's foot.
    KnobFoot,
    /// Three knobs as large as two columns hold: at the top and the foot of
    /// the first, and between them on the far side of the second.
    High,
    Mid,
    Low,
}

/// A page of sliders on the wheel.
#[derive(Clone, Debug, PartialEq)]
pub struct Bank {
    /// Which it is.
    pub id: BankId,
    /// What its tab reads.
    pub name: Text,
    /// Its sliders, at most [`SETTINGS`].
    pub sliders: Vec<Slider>,
    /// It is the bank before it slid on a column: no tab of its own.
    pub slid: bool,
}

impl Bank {
    /// The column its `i`th slider stands in, and how.
    pub fn place(&self, i: usize) -> (usize, Shape) {
        match (self.name, self.sliders.len(), i) {
            (Text::BankEqGain, SETTINGS, 0) => (0, Shape::Low),
            (Text::BankEqGain, SETTINGS, 1) => (1, Shape::Mid),
            (Text::BankEqGain, SETTINGS, 2) => (0, Shape::High),
            (Text::BankEqGain, SETTINGS, _) => (2, Shape::Tall),
            // The bell's width goes under its frequency.
            (Text::BankEqShape, SETTINGS, 1) => (1, Shape::Short),
            (Text::BankEqShape, SETTINGS, 2) => (2, Shape::Tall),
            (Text::BankEqShape, SETTINGS, _) if i > 0 => (1, Shape::KnobFoot),
            // The pan keeps its place, however many sends there are.
            (Text::BankSends, n, i) if i + 1 == n => (COLUMNS - 1, Shape::Tall),
            (_, SETTINGS, 2) => (2, Shape::Short),
            (_, SETTINGS, 3) => (2, Shape::KnobFoot),
            _ => (i, Shape::Tall),
        }
    }
}

/// Every bank the wheel turns through for `track`, in order; `mixer` while
/// the mixer shows, `held` while a step that plays is held.
pub fn of(project: &Project, track: &Track, mixer: bool, held: Option<Held>) -> Vec<Bank> {
    let list = |page| {
        let mut all = sliders(project, track, page);
        all.retain(|s| !s.is("level"));
        all
    };
    let drum = matches!(track.kind, TrackKind::Drum { .. });
    let module = module(project, track);
    let mut perform = list(
        if drum
            || matches!(
                module,
                "confu.piano" | "confu.sampler" | "confu.strings" | "confu.midi_out"
            )
        {
            Page::Sound
        } else {
            Page::Filter
        },
    );
    perform.truncate(COLUMNS);
    let main = Bank {
        id: BankId::default(),
        name: Text::BankPerform,
        sliders: perform,
        slid: false,
    };
    let sound = if drum {
        split(Page::Sound, &[Text::BankVoice], list(Page::Sound))
    } else {
        let names: &[Text] = match module {
            "confu.sampler" => &[Text::BankSource, Text::BankPlayback, Text::BankLoop],
            "confu.strings" => &[Text::BankBow, Text::BankPlayers],
            "confu.midi_out" => &[Text::BankControls],
            _ => &[Text::BankSource],
        };
        let mut banks = split(Page::Sound, names, list(Page::Sound));
        banks.extend(split(Page::Filter, &[Text::BankFilter], list(Page::Filter)));
        banks.extend(split(Page::Amp, &[Text::BankEnvelope], list(Page::Amp)));
        banks
    };
    let (eq, sends, pan) = mix(project, track);
    let mut mix = split(Page::Mix, &[Text::BankEqGain, Text::BankEqShape], eq);
    mix.extend(sent(mix.len(), &sends, pan));
    let names = [Text::BankStep, Text::BankNote];
    let mut all = held.map_or_else(Vec::new, |held| {
        split(Page::Step, &names, step(project, track, held))
    });
    if mixer {
        all.extend(mix);
        all.push(main);
        all.extend(sound);
    } else {
        all.push(main);
        all.extend(sound);
        all.extend(mix);
        all.extend(split(Page::Tune, &[Text::BankTune], tune(track, module)));
    }
    all.retain(|b| !b.sliders.is_empty());
    all
}

/// Where `id` stands in `banks`, or the first.
pub fn place(banks: &[Bank], id: BankId) -> usize {
    banks.iter().position(|b| b.id == id).unwrap_or(0)
}

/// The bank whose tab stands for the one at `at`: itself, or the one it
/// is slid from.
pub fn tab(banks: &[Bank], at: usize) -> usize {
    let to = banks.iter().take(at + 1).rposition(|b| !b.slid);
    to.unwrap_or(0)
}

/// The bank `by` tabs past `id`, round the wheel.
pub fn turned(banks: &[Bank], id: BankId, by: i32) -> Option<BankId> {
    let from = tab(banks, place(banks, id));
    let tabs: Vec<usize> = (0..banks.len()).filter(|&i| !banks[i].slid).collect();
    let n = i32::try_from(tabs.len()).ok().filter(|&n| n > 0)?;
    let at = tabs.iter().position(|&i| i == from)?;
    let to = usize::try_from((i32::try_from(at).ok()? + by).rem_euclid(n)).ok()?;
    Some(banks[tabs[to]].id)
}

/// Where a sideways push on the sliders goes: a column on while the bank
/// has more of them that way, else `by` tabs.
pub fn pushed(banks: &[Bank], id: BankId, by: i32) -> Option<BankId> {
    let at = place(banks, id);
    let next = at.checked_add_signed(by.signum() as isize);
    let next = next.and_then(|i| Some((i, banks.get(i)?)));
    match next {
        Some((_, bank)) if by > 0 && bank.slid => Some(bank.id),
        Some((_, bank)) if by < 0 && banks[at].slid => Some(bank.id),
        _ => turned(banks, id, by),
    }
}

/// `all` in banks of four, named in turn, the last name for the rest.
fn split(page: Page, names: &[Text], all: Vec<Slider>) -> Vec<Bank> {
    let mut banks = Vec::new();
    for (i, chunk) in all.chunks(SETTINGS).enumerate() {
        let name = names.get(i).or(names.last()).copied();
        banks.push(Bank {
            id: BankId {
                page,
                index: u8::try_from(i).unwrap_or(u8::MAX),
            },
            name: name.unwrap_or(Text::BankPerform),
            sliders: chunk.to_vec(),
            slid: false,
        });
    }
    banks
}

/// The banks of `sends`, two beside the `pan`, each a send on from the one
/// before; the page's `from`th and on.
fn sent(from: usize, sends: &[Slider], pan: Option<Slider>) -> Vec<Bank> {
    let beside = COLUMNS - 1;
    (0..=sends.len().saturating_sub(beside))
        .map(|first| Bank {
            id: BankId {
                page: Page::Mix,
                index: u8::try_from(from + first).unwrap_or(u8::MAX),
            },
            name: Text::BankSends,
            sliders: (sends.iter().skip(first).take(beside))
                .chain(&pan)
                .cloned()
                .collect(),
            slid: first > 0,
        })
        .collect()
}

/// The module the track plays.
fn module(project: &Project, track: &Track) -> &'static str {
    let voice = project.topology().voice(track.target);
    voice.map_or("", |v| v.instrument.module)
}

/// A page's sliders for `track`, as the first version listed them.
pub(crate) fn sliders(project: &Project, track: &Track, page: Page) -> Vec<Slider> {
    use Text::*;
    let block = track.target;
    let named = |id: &str, label: Text, name: Option<String>| -> Option<Slider> {
        let param = Param::of(project, block, id)?;
        let name = name.unwrap_or_else(|| param.descriptor.name.to_owned());
        let label = label.name().to_owned();
        Some(Slider {
            target: Target::Param(param),
            label,
            name,
        })
    };
    let instrument = |id: &str, label: Text| named(id, label, None);
    let pick = |list: &[(&str, Text)]| -> Vec<Slider> {
        list.iter()
            .filter_map(|&(id, l)| instrument(id, l))
            .collect()
    };
    let kit = project
        .tracks()
        .iter()
        .filter(|t| t.target == block)
        .count()
        > 1;
    let drive = || instrument("drive", if kit { SlKitDrive } else { SlDrive });
    let volume = || {
        let name = if kit {
            KitVolume.name().to_owned()
        } else {
            TrackVolume.with(&track.name)
        };
        named(
            "level",
            if kit { SlKitVolume } else { SlVolume },
            Some(name),
        )
    };
    let module = module(project, track);
    let list: &[(&str, Text)] = match (module, page) {
        ("confu.sampler", Page::Sound) => &[
            ("start", SlStart),
            ("length", SlLength),
            ("tune", SlTune),
            ("character", SlCharacter),
            ("reverse", SlReverse),
            ("gate", SlPlayback),
            ("attack", SlAttack),
            ("release", SlRelease),
            ("voices", SlVoices),
            ("loop", SlLoop),
            ("loop_from", SlLoopFrom),
            ("blend", SlBlend),
            ("level", SlVolume),
        ],
        ("confu.sampler", _) => &[],
        ("confu.piano", Page::Sound) => &[
            ("hardness", SlFelt),
            ("body", SlBody),
            ("width", SlWidth),
            ("level", SlVolume),
        ],
        ("confu.piano", Page::Amp) => &[("sustain", SlPedal)],
        ("confu.piano", _) => &[],
        ("confu.strings", Page::Sound) => &[
            ("pressure", SlBowPressure),
            ("place", SlBowPlace),
            ("vibrato", SlVibrato),
            ("body", SlBody),
            ("instrument", SlWhich),
            ("players", SlPlayers),
            ("drift", SlDrift),
            ("width", SlWidth),
            ("vibrato_speed", SlVibratoSpeed),
            ("stroke", SlStroke),
            ("level", SlVolume),
        ],
        ("confu.strings", Page::Amp) => &[
            ("attack", SlAttack),
            ("release", SlRelease),
            ("glide", SlSlide),
        ],
        ("confu.strings", _) => &[],
        ("confu.midi_out", Page::Sound) => &[
            ("a", SlControlA),
            ("b", SlControlB),
            ("c", SlControlC),
            ("d", SlControlD),
        ],
        ("confu.midi_out", _) => &[],
        ("confu.acid", Page::Sound) => &[
            ("waveform", SlWave),
            ("tuning", SlTune),
            ("slide", SlSlide),
            ("level", SlVolume),
        ],
        ("confu.acid", Page::Filter) => &[
            ("cutoff", SlCut),
            ("resonance", SlRes),
            ("env_mod", SlEnv),
            ("decay", SlDecay),
        ],
        ("confu.acid", _) => &[("accent", SlAccent), ("level", SlVolume)],
        ("confu.poly", Page::Sound) => &[
            ("saw", SlSaw),
            ("pulse", SlPulse),
            ("pw", SlPw),
            ("sub", SlSub),
            ("noise", SlNoise),
            ("range", SlRange),
            ("chorus", SlChorus),
            ("level", SlVolume),
        ],
        ("confu.poly", Page::Filter) => &[
            ("cutoff", SlCut),
            ("resonance", SlRes),
            ("env_amount", SlEnv),
            ("filter_lfo", SlLfo),
            ("key_track", SlKeys),
            ("hpf", SlHpf),
        ],
        ("confu.poly", _) => &[
            ("attack", SlAttack),
            ("decay", SlDecay),
            ("sustain", SlSustain),
            ("release", SlRelease),
            ("arp", SlArp),
            ("voice_mode", SlVoices),
        ],
        ("confu.mono", Page::Sound) => &[
            ("osc1_wave", SlWave1),
            ("osc2_wave", SlWave2),
            ("osc2_tune", SlTune2),
            ("osc2_level", SlOsc2),
            ("osc3_level", SlOsc3),
            ("noise_level", SlNoise),
            ("loop", SlLoop),
            ("level", SlVolume),
        ],
        ("confu.mono", Page::Filter) => &[
            ("cutoff", SlCut),
            ("emphasis", SlEmphasis),
            ("contour", SlContour),
            ("f_decay", SlDecay),
            ("key_track", SlKeys),
        ],
        ("confu.mono", _) => &[
            ("a_attack", SlAttack),
            ("a_decay", SlDecay),
            ("a_sustain", SlSustain),
            ("decay_release", SlDecayRelease),
            ("level", SlVolume),
        ],
        _ => return drum_or_synth(track, page, (&instrument, &drive, &volume)),
    };
    pick(list)
}

/// Makes the instrument's slider for a param id, labelled so.
type Named<'a> = &'a dyn Fn(&str, Text) -> Option<Slider>;
/// Makes one particular slider.
type Made<'a> = &'a dyn Fn() -> Option<Slider>;

/// The drum kit's voice or the plain synth.
fn drum_or_synth(
    track: &Track,
    page: Page,
    (instrument, drive, volume): (Named<'_>, Made<'_>, Made<'_>),
) -> Vec<Slider> {
    use Text::*;
    let pick = |list: &[(&str, Text)]| -> Vec<Slider> {
        list.iter()
            .filter_map(|&(id, l)| instrument(id, l))
            .collect()
    };
    let TrackKind::Drum { note } = track.kind else {
        return match page {
            Page::Sound => pick(&[
                ("waveform", SlWave),
                ("detune", SlDetune),
                ("pulse_width", SlPw),
                ("level", SlVolume),
            ]),
            Page::Filter => pick(&[
                ("cutoff", SlCut),
                ("resonance", SlRes),
                ("env_amount", SlEnv),
                ("filter_decay", SlDecay),
            ]),
            Page::Amp => pick(&[
                ("attack", SlAttack),
                ("decay", SlDecay),
                ("sustain", SlSustain),
                ("release", SlRelease),
                ("level", SlVolume),
            ]),
            Page::Main | Page::Mix | Page::Step | Page::Tune => Vec::new(),
        };
    };
    if track.target_descriptor().id == kit::DESCRIPTOR.id {
        let mut knobs = own_drum(note as usize, instrument);
        match page {
            Page::Sound => {}
            Page::Amp => knobs.retain(|s| [SlDecay, SlLevel].iter().any(|t| s.label == t.name())),
            _ => knobs.clear(),
        }
        return knobs;
    }
    let [tune, decay, colour] = match note {
        0 => ["kick_tune", "kick_decay", "kick_punch"],
        1 => ["snare_tune", "snare_decay", "snare_snap"],
        2 => ["", "hat_decay", "hat_tone"],
        3 => ["", "open_decay", "hat_tone"],
        4 => ["", "clap_decay", ""],
        _ => ["", "", ""],
    };
    let tone = if colour.ends_with("punch") {
        SlPunch
    } else if colour.ends_with("snap") {
        SlSnap
    } else {
        SlTone
    };
    let one = |id: &str, label| (!id.is_empty()).then(|| instrument(id, label)).flatten();
    match page {
        Page::Sound => [
            one(tune, SlTune),
            one(decay, SlDecay),
            one(colour, tone),
            drive(),
            volume(),
        ]
        .into_iter()
        .flatten()
        .collect(),
        Page::Filter => drive().into_iter().collect(),
        Page::Amp => [one(decay, SlDecay), volume()]
            .into_iter()
            .flatten()
            .collect(),
        Page::Main | Page::Mix | Page::Step | Page::Tune => Vec::new(),
    }
}

/// The knobs of the drum `pad` of the 16, called by the end of their ids.
fn own_drum(pad: usize, instrument: Named<'_>) -> Vec<Slider> {
    use Text::*;
    let label = |id: &str| match id.rsplit('_').next() {
        Some("tune") => SlTune,
        Some("decay") => SlDecay,
        Some("tone") => SlTone,
        Some("drive") => SlDrive,
        Some("sweep") => SlSweep,
        Some("click") => SlClick,
        Some("wires") => SlWires,
        Some("body") => SlBody,
        Some("colour") => SlColour,
        Some("spread") => SlSpread,
        Some("tail") => SlTail,
        Some("noise") => SlNoise,
        Some("bite") => SlBite,
        Some("skin") => SlSkin,
        Some("bell") => SlBell,
        Some("attack") => SlAttack,
        Some("pan") => SlPan,
        _ => SlLevel,
    };
    if pad >= kit::PADS.len() {
        return Vec::new();
    }
    let ids = kit::knobs(pad).map(|i| kit::DESCRIPTOR.params[i].id);
    ids.filter_map(|id| instrument(id, label(id))).collect()
}

/// How far `track` is tuned, if it plays notes the tuner can hear.
fn tune(track: &Track, module: &str) -> Vec<Slider> {
    let melodic = matches!(track.kind, TrackKind::Melodic { .. });
    let fine = (melodic && module != "confu.midi_out").then(|| Slider {
        target: Target::Song(Dial::Fine(track.seq)),
        label: Text::TrackFine.name().to_owned(),
        name: format!("{} {}", track.name, Text::TrackFine.name()),
    });
    fine.into_iter().collect()
}

/// The held step's own values, as the first version listed them: its
/// velocity, timing, chance and ratchet; then a drum's pitch or a note
/// and its length, and the condition.
fn step(project: &Project, track: &Track, held: Held) -> Vec<Slider> {
    // The track itself: a kit's drum in hand has no pitch or note of its
    // own, for the step's locks reach every pad on it.
    let track = self::track(project, track.seq).unwrap_or(track);
    let melodic = matches!(track.kind, TrackKind::Melodic { .. });
    let tune = if melodic {
        Some(Lock::Note)
    } else {
        project.pitch_base(track).map(|_| Lock::Pitch)
    };
    let voicing = melodic.then_some([Lock::Chord, Lock::Length]);
    let locks = [Lock::Velocity, Lock::Micro, Lock::Chance, Lock::Ratchet];
    (locks.into_iter())
        .chain(tune)
        .chain(voicing.into_iter().flatten())
        .chain([Lock::Condition])
        .map(|lock| Slider {
            target: Target::Step(Field::of(track, held, lock)),
            label: lock.text().1.name().to_owned(),
            name: lock.held().name().to_owned(),
        })
        .collect()
}

/// The track's mixer channel: its EQ gains and level with the EQ's shape,
/// then its sends, and its pan.
pub(crate) fn mix(project: &Project, track: &Track) -> (Vec<Slider>, Vec<Slider>, Option<Slider>) {
    use Text::*;
    let topology = project.topology();
    let Some(channel) = topology.voice(track.target).map(|v| v.channel) else {
        return (Vec::new(), Vec::new(), None);
    };
    let kit = project
        .tracks()
        .iter()
        .filter(|t| t.target == track.target)
        .count()
        > 1;
    let who = if kit { "Kit" } else { track.name.as_str() };
    let slider = |id: &str, label: String| {
        let param = Param::of(project, Slot::MIXER, &format!("ch{}_{id}", channel + 1))?;
        let name = format!("{who} {label}");
        Some(Slider {
            target: Target::Param(param),
            label,
            name,
        })
    };
    let plain = |id: &str, label: Text| slider(id, label.name().to_owned());
    let eq = [
        ("eq_low", SlLow),
        ("eq_mid", SlMid),
        ("eq_high", SlHigh),
        ("gain", SlLevel),
        ("eq_low_freq", SlLowHz),
        ("eq_mid_freq", SlMidHz),
        ("eq_high_freq", SlHighHz),
        ("eq_mid_q", SlQ),
    ]
    .into_iter()
    .filter_map(|(id, label)| plain(id, label))
    .collect();
    let sends = topology.returns.iter().filter_map(|back| {
        let letter = char::from(b'a' + u8::try_from(back.send).unwrap_or(0));
        let words = back.effects.first().map_or_else(
            || SlReturn.with(letter.to_ascii_uppercase()),
            |pedal| {
                descriptor(pedal.module)
                    .map_or(pedal.module, |d| d.name)
                    .to_owned()
            },
        );
        slider(&format!("send_{letter}"), words)
    });
    (eq, sends.collect(), plain("pan", SlPan))
}

/// The page of `track`'s sound that `touched` is a slider of.
pub fn page(project: &Project, track: &Track, touched: &Target) -> Option<Page> {
    let touched = touched.param()?;
    [Page::Sound, Page::Filter, Page::Amp]
        .into_iter()
        .find(|&page| {
            (sliders(project, track, page).iter())
                .filter_map(|s| s.target.param())
                .any(|p| p.block == touched.block && p.descriptor.id == touched.descriptor.id)
        })
}

/// The track `seq` names.
pub fn track(project: &Project, seq: BlockId) -> Option<&Track> {
    project.tracks().iter().find(|t| t.seq == seq)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every bank of every factory track: settings in places of their own,
    /// and none of them the instrument's volume.
    #[test]
    fn a_bank_sets_each_setting_in_a_place_of_its_own() {
        let project = Project::factory();
        for track in project.tracks() {
            for bank in of(&project, track, false, None) {
                let mut places: Vec<_> = (0..bank.sliders.len()).map(|i| bank.place(i)).collect();
                assert!(places.iter().all(|&(column, _)| column < COLUMNS));
                assert!(!bank.sliders.iter().any(|s| s.is("level")));
                let all = places.len();
                places.sort_by_key(|&(column, shape)| (column, shape as u8));
                places.dedup();
                assert_eq!(places.len(), all, "{:?}", bank.name);
            }
        }
    }

    #[test]
    fn a_third_send_slides_in_beside_the_pan_under_the_one_tab() {
        let project = Project::factory();
        let track = &project.tracks()[0];
        let (eq, _, pan) = mix(&project, track);
        let mut banks = split(Page::Sound, &[Text::BankVoice], eq[..1].to_vec());
        banks.extend(sent(0, &eq[..3], pan));
        let [voice, sends, slid] = &banks[..] else {
            panic!("{} banks", banks.len());
        };
        assert!(slid.slid && !sends.slid);
        assert!(slid.sliders[0].target == eq[1].target);
        assert_eq!(slid.place(2), (COLUMNS - 1, Shape::Tall));
        assert_eq!((tab(&banks, 1), tab(&banks, 2)), (1, 1));
        // A push goes on to the send, then round; an arrow passes it.
        assert_eq!(pushed(&banks, sends.id, 1), Some(slid.id));
        assert_eq!(pushed(&banks, slid.id, 1), Some(voice.id));
        assert_eq!(pushed(&banks, slid.id, -1), Some(sends.id));
        assert_eq!(turned(&banks, sends.id, 1), Some(voice.id));
        assert_eq!(turned(&banks, slid.id, -1), Some(voice.id));
    }
}
