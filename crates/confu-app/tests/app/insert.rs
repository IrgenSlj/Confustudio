//! Tests of the pedals on MX-1's SEND / RETURN: their panel over the mixer,
//! and what is heard of them.

use super::desk::{listen, mixing_in};
use super::studio::{kept, next_visit};
use super::*;

const ECHO: &str = confu_modules::echo::DESCRIPTOR.name;
const REVERB: &str = confu_modules::reverb::DESCRIPTOR.name;
const DELAY: &str = confu_modules::delay::DESCRIPTOR.name;
/// The mixer in a window with room for the panel beside it.
fn mixing() -> Driver {
    mixing_in(vec2(1600.0, 1000.0))
}

const ON: &str = "Send and return";
const WORDS: &str = "Send and return pedals";

/// A panel measures itself for a frame before it shows.
fn shown(d: &mut Driver) {
    d.frame(Vec::new());
    d.frame(Vec::new());
}

fn lit(d: &Driver) -> bool {
    d.node(ON).toggled() == Some(egui::accesskit::Toggled::True)
}

/// Whether a control named `label` is on the screen.
fn there(d: &Driver, label: &str) -> bool {
    (d.nodes.iter()).any(|(_, node)| d.name(node).as_deref() == Some(label))
}

fn add(d: &mut Driver, pedal: &str) {
    d.tap("Add effect");
    shown(d);
    d.tap(pedal);
    shown(d);
}

/// The key under the light: the panel it opens has its name, too.
fn tap_words(d: &mut Driver) {
    let key = (d.nodes.iter())
        .find(|(_, n)| n.role() == Role::Button && d.name(n).as_deref() == Some(WORDS))
        .and_then(|(_, n)| n.bounds())
        .expect("the key");
    let middle = pos2((key.x0 + key.x1) as f32, (key.y0 + key.y1) as f32) / 2.0;
    d.tap_at(middle * d.scale());
}

/// ON without a pedal opens the panel and stays dark; the first pedal is
/// heard at once, the last one gone puts it out; and the song knows nothing
/// of it all.
#[test]
fn mx1_insert_on_opens_the_pedals_and_the_first_lights_it() {
    let mut d = mixing();
    let song = d.app.session().project().to_json();
    assert!(!there(&d, "Add effect") && !lit(&d));
    d.tap(ON);
    shown(&mut d);
    assert!(there(&d, "Add effect") && !lit(&d));
    // Again, it stays: only the words shut it.
    d.tap(ON);
    shown(&mut d);
    assert!(there(&d, "Add effect"));

    add(&mut d, ECHO);
    assert!(lit(&d) && there(&d, &format!("Remove {ECHO}")));
    let wet = listen(&mut d, 400).0;
    d.tap(ON);
    shown(&mut d);
    assert!(!lit(&d) && there(&d, &format!("Remove {ECHO}")));
    d.tap(&format!("Remove {ECHO}"));
    shown(&mut d);
    assert!(!there(&d, &format!("Remove {ECHO}")) && !lit(&d));
    assert!(wet.iter().any(|&x| f32::from_bits(x).abs() > 0.05));

    assert_eq!(d.app.session().project().to_json(), song);
    assert!(!d.can_undo());
}

/// Every pedal the panel offers changes the sound, and LEVEL and ON say how
/// much of it is heard.
#[test]
fn mx1_insert_a_pedal_its_level_and_its_light_are_heard() {
    let heard = |act: &dyn Fn(&mut Driver)| {
        let mut d = mixing();
        d.tap(WORDS);
        shown(&mut d);
        add(&mut d, ECHO);
        tap_words(&mut d);
        shown(&mut d);
        assert!(
            !there(&d, &format!("Remove {ECHO}")),
            "the words shut it too"
        );
        listen(&mut d, 100);
        act(&mut d);
        listen(&mut d, 600).0
    };
    let on = heard(&|_| {});
    let off = heard(&|d| d.tap(ON));
    let half = heard(&|d| d.drag_by("Send and return level", vec2(0.0, 60.0)));
    assert!(on != off && half != on && half != off);
    // Beside the panel, the mixer goes on.
    let mut d = mixing();
    d.tap(WORDS);
    shown(&mut d);
    add(&mut d, ECHO);
    let loads = d.loads;
    let before = d.node("Channel 1 fader").numeric_value();
    d.drag_by("Channel 1 fader", vec2(0.0, 60.0));
    shown(&mut d);
    assert_ne!(d.node("Channel 1 fader").numeric_value(), before);
    assert_eq!(d.loads, loads, "a fader loads nothing");
}

/// Three pedals are the most, and undo is theirs while they show.
#[test]
fn mx1_insert_holds_three_pedals_and_undoes_its_own() {
    let mut d = mixing();
    d.tap(WORDS);
    shown(&mut d);
    for pedal in [ECHO, REVERB, DELAY] {
        assert!(there(&d, "Add effect"), "{pedal}");
        add(&mut d, pedal);
    }
    assert!(!there(&d, "Add effect"));
    d.key("KeyZ", Modifiers::COMMAND);
    shown(&mut d);
    assert!(there(&d, "Add effect") && !there(&d, &format!("Remove {DELAY}")));
    d.key("Escape", Modifiers::NONE);
    shown(&mut d);
    assert!(!there(&d, "Add effect"), "Escape shuts it");
}

/// Where the window has no room beside the mixer, the panel lies over its
/// keys, and the cross gives them back.
#[test]
fn mx1_insert_in_a_narrow_window_the_cross_gives_the_keys_back() {
    for size in [vec2(1400.0, 1400.0), vec2(390.0, 844.0)] {
        let mut d = mixing_in(size);
        d.tap(WORDS);
        shown(&mut d);
        add(&mut d, ECHO);
        assert!(lit(&d), "{size}");
        // It keeps to the right, by the keys that open it.
        assert!(d.centre("Close effects").x > size.x * 0.75, "{size}");
        d.tap("Close effects");
        shown(&mut d);
        assert!(!there(&d, "Add effect"), "{size}");
        d.tap(ON);
        shown(&mut d);
        assert!(!lit(&d) && !there(&d, "Add effect"), "{size}");
    }
}

/// The next visit finds the pedals as they were: which, how they are set, the
/// channel they are on and whether they are heard.
#[test]
fn mx1_insert_the_pedals_survive_a_reload() {
    let set = |d: &mut Driver| {
        d.tap("MIXER");
        shown(d);
        d.tap(WORDS);
        shown(d);
        let of = |name| d.node(name).value().unwrap_or_default().to_owned();
        let knobs = ["Intensity", "Wear"].map(of);
        (lit(d), d.shows("Channel 2"), knobs)
    };
    let mut d = mixing();
    d.tap("Beat effects on channel 2");
    d.tap(WORDS);
    shown(&mut d);
    let fresh = {
        add(&mut d, ECHO);
        d.node("Intensity").value().map(str::to_owned)
    };
    d.drag_by("Intensity", vec2(0.0, -30.0));
    // The master has no way out to pedals: they stay on channel 2.
    d.tap("Beat effects on master");
    d.tap(ON);
    let text = kept(&mut d);
    d.tap(WORDS);
    shown(&mut d);
    let was = set(&mut d);
    assert!(!was.0 && was.1 && Some(&was.2[0]) != fresh.as_ref());

    let mut d = next_visit(&text);
    assert_eq!(set(&mut d), was);
    for _ in 0..25 {
        d.hear(4_800);
        d.idle(100.0);
    }
    assert!(d.studio.is_empty(), "nothing new to keep: {text}");
    d.tap(&format!("Remove {ECHO}"));
    shown(&mut d);
    let text = kept(&mut d);
    assert!(!text.contains("pedals"), "{text}");
}

/// A pedal or a setting this build does not know is left out, and the others
/// play on; a text that makes no sense leaves no pedal.
#[test]
fn mx1_insert_a_kept_pedal_nobody_knows_is_left_out() {
    // As the page has it, with an edit before and after that say nothing here.
    let mut d = mixing();
    d.tap(WORDS);
    shown(&mut d);
    add(&mut d, ECHO);
    d.drag_by("Intensity", vec2(0.0, -30.0));
    let was = d.node("Intensity").value().map(str::to_owned);
    let text = kept(&mut d);
    let from = text.find("\"on\":[").expect("the pedals") + 5;
    let on = &text[from..text.find("],\"channel\"").expect("their channel") + 1];
    let id = confu_modules::echo::DESCRIPTOR.id;
    let twice = on
        .replace(id, "confu.nothing")
        .replace("2147483648", "2147483649");
    let on = format!("{},{}", &twice[..twice.len() - 1], &on[1..]);
    assert!(on.contains("confu.nothing") && on.contains(id), "{on}");
    for (on, some) in [(&*on, true), ("[7,{}]", false), ("7", false)] {
        let text = format!(r#"{{"version":1,"pedals":{{"on":{on},"channel":-4}}}}"#);
        let mut d = next_visit(&text);
        d.tap("MIXER");
        shown(&mut d);
        d.tap(WORDS);
        shown(&mut d);
        assert_eq!(there(&d, &format!("Remove {ECHO}")), some, "{on}");
        if some {
            assert_eq!(d.node("Intensity").value(), was.as_deref());
        }
    }
}

/// A preset chosen on a pedal here is that pedal's: the song knows nothing
/// of it.
#[test]
fn mx1_insert_a_preset_lands_on_the_mixers_own_pedal() {
    let mut d = mixing();
    d.tap(ON);
    shown(&mut d);
    add(&mut d, ECHO);
    let song = d.app.session().project().to_json();
    let sound = r#"{"name":"Far","module":"confu.echo","params":{"intensity":0.7}}"#;
    d.app.settings(&format!(r#"{{"presets":[{sound}]}}"#));
    shown(&mut d);
    let bar = Text::SoundPreset.with(ECHO);
    d.tap(&bar);
    shown(&mut d);
    d.tap("Far");
    shown(&mut d);
    assert_eq!(d.node(&bar).value(), Some("Far"));
    assert_eq!(d.app.session().project().to_json(), song);
}
