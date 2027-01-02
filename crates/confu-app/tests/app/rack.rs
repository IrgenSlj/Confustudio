//! Tests of the effects rack: the pedals on a track's board and on the
//! master's, and how far they turn the sound down.

use super::returns::{WIDE, press};
use super::*;

/// The decibels the meter named `label` shows.
fn reading(d: &Driver, label: &str) -> f64 {
    let node = d.node(label);
    assert_eq!(node.role(), Role::Meter);
    node.numeric_value().expect("a meter has a value")
}

/// Whether a key's name says it takes the limiter away.
fn removes(d: &Driver, name: &str) -> bool {
    d.shows(&Text::RemoveSaid.with(name))
}

/// D1: 0 selects the master and opens nothing; FX opens its board, which
/// ends on the limiter: always on, with its ceiling and its lamps, and
/// nothing to take it away or switch it off.
#[test]
fn the_masters_board_ends_on_a_limiter_nothing_removes() {
    let mut d = Driver::sized(WIDE);
    d.key("Digit0", Modifiers::NONE);
    d.frame(Vec::new());
    let project = d.app.session().project();
    let bus = project.topology().bus;
    assert_eq!(d.app.session().selection().block(), Some(bus));
    assert_eq!(d.said().as_deref(), Some("Master"));
    let rack = Text::EffectsRack.name();
    assert!(!d.shows(rack));

    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    assert!(d.on(Text::Master.name()) && d.shows(rack));
    let name = descriptor("confu.limiter").expect("registered").name;
    let limiter = d.node(name);
    assert_eq!(limiter.role(), Role::Group);
    assert_eq!(limiter.description(), Some(Text::LimiterLast.name()));
    assert!(d.shows("Ceiling"));
    assert!(!removes(&d, name) && !d.shows(&Text::OnSaid.with(name)));
    assert_eq!(reading(&d, &Text::GainReductionOf.with(name)), 0.0);
    // Below every pedal the board holds.
    let punch = descriptor("confu.punch").expect("registered").name;
    assert!(removes(&d, punch));
    let last = d.node(name).bounds().expect("bounds");
    let other = d.node(punch).bounds().expect("bounds");
    assert!(last.y0 >= other.y1);
}

/// B4, G3: on the master's board the limiter shows how far it turns the
/// sound down and how loud the program is over 400 ms, over 3 s and since
/// Play, all of one sound. The engine measures from the first look on,
/// looked at or not.
#[test]
fn the_master_shows_the_limiter_at_work_and_three_loudnesses() {
    let mut d = Driver::sized(WIDE);
    d.key("Space", Modifiers::NONE);
    d.hear(4_800);
    assert_eq!(d.engine.loudness(), None, "nobody looks");
    d.key("Space", Modifiers::NONE);
    // The echoes die away.
    d.hear(20 * 48_000);
    d.key("Digit0", Modifiers::NONE);
    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    let loudness = |d: &Driver| {
        [
            Text::LoudnessMomentary,
            Text::LoudnessShortTerm,
            Text::LoudnessIntegrated,
        ]
        .map(|window| {
            let label = Text::LoudnessOf.with(window.name());
            let said = d.node(&label).value().expect("a value").to_owned();
            (reading(d, &label), said)
        })
    };
    let limiter = descriptor("confu.limiter").expect("registered").name;
    let lamps = Text::GainReductionOf.with(limiter);
    d.hear(48_000);
    for (lufs, said) in loudness(&d) {
        assert_eq!((lufs, &*said), (-70.0, Text::NoSound.name()));
    }

    // Down to its lowest ceiling, so the limiter works hard.
    let ceiling = d.centre("Ceiling");
    d.wheel(ceiling, vec2(0.0, -4_000.0));
    d.key("Space", Modifiers::NONE);
    d.meter = Some(Box::new(Meter::new(48_000.0)));
    // The board shuts for part of the take, and the meter hears on.
    d.hear(96_000);
    d.key("KeyT", Modifiers::NONE);
    d.hear(96_000);
    assert!(!d.shows(&lamps));
    d.key("KeyT", Modifiers::NONE);
    let mut most = 0.0_f64;
    for _ in 0..16 {
        d.hear(6_000);
        let project = d.app.session().project();
        let slot = confu_song::slot_of(project, project.topology().limiter);
        let mut gains = Gains::default();
        d.engine.gains(&mut gains);
        let gain = gains.of(slot.expect("a slot") as u16);
        let down = (-20.0 * f64::from(gain).log10()).min(10.0);
        assert!((reading(&d, &lamps) - down).abs() < 0.051, "{down} dB");
        most = most.max(down);
        let heard = d.meter.as_ref().expect("a meter");
        let heard = [heard.momentary(), heard.short_term(), heard.integrated()];
        for ((lufs, said), heard) in loudness(&d).into_iter().zip(heard) {
            assert!((lufs - heard).abs() < 0.051, "{lufs} for {heard}");
            assert_eq!(said, format!("{:.1} LUFS", heard as f32));
        }
    }
    assert!(most > 1.0, "{most} dB: the limiter worked");
}

/// D1: on an upright phone FX opens the rack in a drawer on the track's
/// board, and its keys turn it to the master's.
#[test]
fn the_portrait_drawer_turns_between_the_track_and_the_master() {
    let mut d = Driver::sized(vec2(390.0, 640.0));
    press(&mut d, Text::Fx.name());
    assert_eq!(d.node(Text::EffectsDrawer.name()).role(), Role::Dialog);
    let (track, master) = (Text::TargetTrack.name(), Text::Master.name());
    assert!(d.on(track) && !d.on(master));
    press(&mut d, master);
    assert!(d.on(master) && !d.on(track));
    assert!(d.shows(Text::EffectsRack.name()));
    // The pedal's left edge, beside its knobs, which take the wheel.
    let pedal = d.node("Punch FX").bounds().expect("bounds");
    let mut over = d.centre(Text::EffectsRack.name());
    over.x = (pedal.x0 as f32 + 4.0) * d.scale();
    d.wheel(over, vec2(0.0, -2000.0));
    d.frame(Vec::new());
    assert_eq!(d.node("Limiter").role(), Role::Group, "at the board's foot");
}

/// D1: a compressor put on the bass while it plays turns it down, and its
/// lamps show by how much; switched off, it shows nothing.
#[test]
fn partizan_turns_the_bass_down_and_its_lamps_show_it() {
    let mut d = Driver::sized(WIDE);
    d.focus_track("Bass");
    d.key("Space", Modifiers::NONE);
    d.key("KeyT", Modifiers::NONE);
    d.frame(Vec::new());
    press(&mut d, Text::AddEffect.name());
    press(&mut d, "Partizan");
    assert!(removes(&d, "Partizan"));
    for knob in ["Suppress", "Output", "Regime", "Mix"] {
        assert!(d.shows(knob), "{knob}");
    }
    let lamps = Text::GainReductionOf.with("Partizan");
    let mut most = 0.0_f64;
    for _ in 0..16 {
        d.hear(d.sixteenth());
        most = most.max(reading(&d, &lamps));
    }
    assert!(most > 0.5, "{most} dB");
    press(&mut d, &Text::OnSaid.with("Partizan"));
    d.hear(d.sixteenth());
    assert_eq!(reading(&d, &lamps), 0.0, "off, it turns nothing down");
}

/// `mixer.master-dynamics`: the master board offers Coalition, puts it
/// before the limiter, and each of its three rows of lamps follows its own
/// band; switched off, they all rest.
#[test]
fn mixer_master_dynamics_coalition_shows_each_bands_cut_on_the_master() {
    let mut d = Driver::sized(WIDE);
    d.key("Digit0", Modifiers::NONE);
    d.key("KeyT", Modifiers::NONE);
    d.key("Space", Modifiers::NONE);
    d.frame(Vec::new());
    press(&mut d, Text::AddEffect.name());
    // The last of the cards, out of sight until they scroll.
    let card = d.centre("Delay");
    d.wheel(card, vec2(0.0, -2_000.0));
    d.frame(Vec::new());
    press(&mut d, "Coalition");
    let chain = d.app.session().project().topology().master.clone();
    assert_eq!(chain.last().map(|b| b.module), Some("confu.multiband"));
    let band = |band: Text| {
        let of = Text::GainReductionOf.with("Coalition");
        format!("{of}, {}", band.name())
    };
    let bands = [Text::SlLow, Text::SlMid, Text::SlHigh];
    let hear = |d: &mut Driver| {
        let mut most = [0.0_f64; 3];
        for _ in 0..16 {
            d.hear(d.sixteenth());
            for (most, name) in most.iter_mut().zip(bands) {
                *most = most.max(reading(d, &band(name)));
            }
        }
        most
    };
    assert_eq!(hear(&mut d), [0.0; 3], "at rest");
    let low = d.centre("Low");
    d.wheel(low, vec2(0.0, 4_000.0));
    let [low, mid, high] = hear(&mut d);
    assert!(low >= 2.0 && [mid, high] == [0.0; 2], "{low} {mid} {high}");
    let high = d.centre("High");
    d.wheel(high, vec2(0.0, 4_000.0));
    let [low, mid, high] = hear(&mut d);
    assert!(
        low >= 2.0 && mid == 0.0 && high >= 1.0,
        "{low} {mid} {high}"
    );
    press(&mut d, &Text::OnSaid.with("Coalition"));
    d.hear(4_800);
    for name in bands {
        assert_eq!(reading(&d, &band(name)), 0.0, "off");
    }
}
