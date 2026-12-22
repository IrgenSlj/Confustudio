//! The screen's slider banks: the selected track's sound in pages of
//! four, as the first version laid them. While a step is held its own
//! values come first; then Perform, the sound pages and its mixer
//! channel; under the mixer the channel comes before Perform. The wheel
//! wraps. Only params the engine has show.

use confu_song::{BlockId, Project, Slot, Track, TrackKind, descriptor};
use confu_widgets::strings::Text;

use crate::control::{Field, Held, Param, Target};
use crate::locks::Lock;

/// Sliders a bank.
pub const SLIDERS: usize = 4;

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

/// A page of four sliders on the wheel.
#[derive(Clone, Debug, PartialEq)]
pub struct Bank {
    /// Which it is.
    pub id: BankId,
    /// What its tab reads.
    pub name: Text,
    /// Its sliders, at most [`SLIDERS`].
    pub sliders: Vec<Slider>,
}

/// Every bank the wheel turns through for `track`, in order; `mixer` while
/// the mixer shows, `held` while a step that plays is held.
pub fn of(project: &Project, track: &Track, mixer: bool, held: Option<Held>) -> Vec<Bank> {
    let list = |page| sliders(project, track, page);
    let drum = matches!(track.kind, TrackKind::Drum { .. });
    let module = module(project, track);
    let mut perform = list(
        if drum || matches!(module, "confu.piano" | "confu.sampler") {
            Page::Sound
        } else {
            Page::Filter
        },
    );
    perform.truncate(3);
    // The master filter is a performance of its own; until it comes,
    // the track's volume holds its place, as it did without one.
    let volume = (list(Page::Amp).into_iter()).rfind(|s| s.is("level"));
    perform.extend(volume);
    let main = Bank {
        id: BankId::default(),
        name: Text::BankPerform,
        sliders: perform,
    };
    let sound = if drum {
        split(
            Page::Sound,
            &[Text::BankVoice, Text::BankLevel],
            list(Page::Sound),
        )
    } else {
        let amp = (list(Page::Amp).into_iter())
            .filter(|s| !s.is("level"))
            .collect();
        let mut banks = split(Page::Sound, &[Text::BankSource], list(Page::Sound));
        banks.extend(split(Page::Filter, &[Text::BankFilter], list(Page::Filter)));
        banks.extend(split(Page::Amp, &[Text::BankEnvelope], amp));
        banks
    };
    let names = [Text::BankEqGain, Text::BankEqShape, Text::BankSends];
    let mix = split(Page::Mix, &names, list(Page::Mix));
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
    }
    all.retain(|b| !b.sliders.is_empty());
    all
}

/// Where `id` stands in `banks`, or the first.
pub fn place(banks: &[Bank], id: BankId) -> usize {
    banks.iter().position(|b| b.id == id).unwrap_or(0)
}

/// The bank `by` turns past `id`, round the wheel.
pub fn turned(banks: &[Bank], id: BankId, by: i32) -> Option<BankId> {
    let n = i32::try_from(banks.len()).ok().filter(|&n| n > 0)?;
    let at = i32::try_from(place(banks, id)).ok()?;
    let to = usize::try_from((at + by).rem_euclid(n)).ok()?;
    Some(banks[to].id)
}

/// `all` in banks of four, named in turn, the last name for the rest.
fn split(page: Page, names: &[Text], all: Vec<Slider>) -> Vec<Bank> {
    let mut banks = Vec::new();
    for (i, chunk) in all.chunks(SLIDERS).enumerate() {
        let name = names.get(i).or(names.last()).copied();
        banks.push(Bank {
            id: BankId {
                page,
                index: u8::try_from(i).unwrap_or(u8::MAX),
            },
            name: name.unwrap_or(Text::BankPerform),
            sliders: chunk.to_vec(),
        });
    }
    banks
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
    if page == Page::Mix {
        return mix(project, track);
    }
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
            ("tune", SlTune),
            ("gate", SlPlayback),
            ("release", SlRelease),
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
            Page::Main | Page::Mix | Page::Step => Vec::new(),
        };
    };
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
        Page::Main | Page::Mix | Page::Step => Vec::new(),
    }
}

/// The held step's own values, as the first version listed them: its
/// velocity, timing, chance and ratchet; then a drum's pitch or a note
/// and its length, and the condition.
fn step(project: &Project, track: &Track, held: Held) -> Vec<Slider> {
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

/// The track's mixer channel: its EQ gains and level, the EQ's shape,
/// then the first two sends and the pan.
fn mix(project: &Project, track: &Track) -> Vec<Slider> {
    use Text::*;
    let topology = project.topology();
    let Some(channel) = topology.voice(track.target).map(|v| v.channel) else {
        return Vec::new();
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
    let mut all: Vec<Slider> = [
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
    for back in topology.returns.iter().take(2) {
        let letter = char::from(b'a' + u8::try_from(back.send).unwrap_or(0));
        let words = back.effects.first().map_or_else(
            || SlReturn.with(letter.to_ascii_uppercase()),
            |pedal| {
                descriptor(pedal.module)
                    .map_or(pedal.module, |d| d.name)
                    .to_owned()
            },
        );
        all.extend(slider(&format!("send_{letter}"), words));
    }
    all.extend(plain("pan", SlPan));
    all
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
