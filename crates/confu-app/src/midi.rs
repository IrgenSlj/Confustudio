//! The MIDI devices (B6, E4): the page says which ports there are and
//! relays their bytes; what each device does is set and kept here.
//!
//! A device is known by its name and its place among the devices of that
//! name, so two of one model stay apart, and its input and its output share
//! one setup. It comes back whichever port it is given and in whatever
//! order the devices return.

use confu_engine::{MIDI_INPUTS, MPE};
use confu_json::Value;

/// The MIDI outs a song can name.
pub const OUTS: usize = 16;

/// A port as the page lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    /// Whether messages come in by it; else they go out.
    pub input: bool,
    /// Its number, which it keeps while it is there.
    pub port: u8,
    /// Its device's name.
    pub name: String,
}

/// What a device's MIDI clock does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clock {
    /// Nothing.
    #[default]
    Off,
    /// The song follows it.
    In,
    /// It follows the song.
    Out,
}

impl Clock {
    const ALL: [(Self, &'static str); 3] =
        [(Self::Off, "off"), (Self::In, "in"), (Self::Out, "out")];

    fn id(self) -> &'static str {
        Self::ALL[self as usize].1
    }
}

/// How far a device's pitch wheel can bend, in semitones: MIDI's own is the
/// second.
pub const BENDS: [u8; 7] = [1, 2, 3, 5, 7, 12, 24];

/// What the player set a device to; one seen first plays every channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setup {
    /// Whether its notes play.
    pub notes: bool,
    /// The channel whose notes play the selected track, 0–15; `None` for
    /// every one, [`MPE`] for a keyboard with a channel a finger.
    pub auto: Option<u8>,
    /// How far its pitch wheel bends, in semitones.
    pub bend: u8,
    /// Its clock.
    pub clock: Clock,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            notes: true,
            auto: None,
            bend: BENDS[1],
            clock: Clock::Off,
        }
    }
}

impl Setup {
    /// The setup `value` keeps: what no device can have reads as the
    /// default.
    fn read(value: &Value) -> Self {
        let channel = |n: &f64| (0.0..16.0).contains(n) && n.fract() == 0.0;
        let auto = value.get("auto").and_then(Value::as_f64).filter(channel);
        let clock = value.get("clock").and_then(Value::as_str);
        let bend = value.get("bend").and_then(Value::as_f64);
        Self {
            notes: !matches!(value.get("notes"), Some(Value::Bool(false))),
            auto: if value.get("mpe") == Some(&Value::Bool(true)) {
                Some(MPE)
            } else {
                auto.map(|n| n as u8)
            },
            bend: (BENDS.into_iter())
                .find(|&b| Some(f64::from(b)) == bend)
                .unwrap_or(BENDS[1]),
            clock: (Clock::ALL.iter())
                .find(|c| Some(c.1) == clock)
                .map_or(Clock::Off, |c| c.0),
        }
    }

    fn value(self) -> Value {
        let mut fields = vec![("notes".to_owned(), Value::Bool(self.notes))];
        if self.auto == Some(MPE) {
            fields.push(("mpe".to_owned(), Value::Bool(true)));
        } else if let Some(auto) = self.auto {
            fields.push(("auto".to_owned(), Value::Number(auto.into())));
        }
        if self.bend != BENDS[1] {
            fields.push(("bend".to_owned(), Value::Number(self.bend.into())));
        }
        if self.clock != Clock::Off {
            fields.push((
                "clock".to_owned(),
                Value::String(self.clock.id().to_owned()),
            ));
        }
        Value::Object(fields)
    }
}

/// Every device's setup, there or not: part of the device's settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Setups {
    /// By the devices' keys, those set apart from a new one. There are few,
    /// and a map's code weighs more than they do.
    devices: Vec<(String, Setup)>,
    /// The device behind each MIDI out, in order.
    outs: Vec<String>,
}

impl Setups {
    /// The setups `value` keeps.
    pub fn read(value: &Value) -> Self {
        let mut setups = Self::default();
        if let Some(Value::Object(devices)) = value.get("devices") {
            for (key, setup) in devices {
                setups.set(key, Setup::read(setup));
            }
        }
        if let Some(Value::Array(outs)) = value.get("outs") {
            let outs = outs.iter().filter_map(Value::as_str);
            setups.outs = outs.take(OUTS).map(str::to_owned).collect();
        }
        setups
    }

    /// What keeps them, if there is anything to keep.
    pub fn value(&self) -> Option<Value> {
        let devices = (self.devices.iter()).map(|(key, setup)| (key.clone(), setup.value()));
        let outs = self.outs.iter().map(|key| Value::String(key.clone()));
        (*self != Self::default()).then(|| {
            Value::Object(vec![
                ("devices".to_owned(), Value::Object(devices.collect())),
                ("outs".to_owned(), Value::Array(outs.collect())),
            ])
        })
    }

    /// What the device `key` is set to.
    pub fn of(&self, key: &str) -> Setup {
        let mut devices = self.devices.iter();
        devices
            .find(|d| d.0 == key)
            .map_or_else(Setup::default, |d| d.1)
    }

    /// Sets the device `key`. The song follows one clock: a device whose
    /// clock comes in turns off another's that did.
    pub fn set(&mut self, key: &str, setup: Setup) {
        if setup.clock == Clock::In {
            for (_, other) in &mut self.devices {
                if other.clock == Clock::In {
                    other.clock = Clock::Off;
                }
            }
        }
        self.devices.retain(|d| d.0 != key);
        if setup != Setup::default() {
            self.devices.push((key.to_owned(), setup));
        }
    }

    /// The MIDI out the device `key` is behind, from 0.
    pub fn out(&self, key: &str) -> Option<usize> {
        self.outs.iter().position(|out| out == key)
    }
}

/// A device that is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Device<'a> {
    /// What its setup is kept by.
    pub key: &'a str,
    /// The port its messages come in by.
    pub input: Option<u8>,
    /// The port messages to it go out by.
    pub output: Option<u8>,
}

/// The devices that are there: each port with its device's key.
#[derive(Debug, Default)]
pub struct Devices(Vec<(Port, String)>);

impl Devices {
    /// Takes the page's list of `ports`. A device that stays keeps its key;
    /// a new one takes the first place free among those of its name.
    /// Returns `setups` with a MIDI out for each new output.
    pub fn list(&mut self, ports: Vec<Port>, setups: &Setups) -> Setups {
        self.0.retain(|(port, _)| ports.contains(port));
        for port in ports {
            if self.0.iter().any(|(p, _)| *p == port) {
                continue;
            }
            let taken =
                |key: &String| (self.0.iter()).any(|(p, k)| p.input == port.input && k == key);
            let mut keys = (1..).map(|n| format!("{} #{n}", port.name));
            let Some(key) = keys.find(|key| !taken(key)) else {
                continue;
            };
            self.0.push((port, key));
        }
        let mut setups = setups.clone();
        self.welcome(&mut setups);
        setups
    }

    /// Puts each output that `setups` sees for the first time behind the
    /// next MIDI out. With all taken, it takes the first whose device is
    /// away.
    pub fn welcome(&self, setups: &mut Setups) {
        let out = |key: &str| (self.devices()).any(|d| d.output.is_some() && d.key == key);
        for device in self.devices().filter(|d| d.output.is_some()) {
            if setups.out(device.key).is_some() {
                continue;
            }
            if setups.outs.len() < OUTS {
                setups.outs.push(device.key.to_owned());
            } else if let Some(at) = setups.outs.iter().position(|key| !out(key)) {
                setups.outs[at] = device.key.to_owned();
            }
        }
    }

    /// The devices, in the order their first ports came.
    pub fn devices(&self) -> impl Iterator<Item = Device<'_>> {
        let first = |i: usize, key: &str| self.0[..i].iter().all(|(_, k)| k != key);
        let keys = self.0.iter().enumerate();
        keys.filter(move |(i, (_, key))| first(*i, key))
            .map(|(_, (_, key))| {
                let port = |input| {
                    let mut ports = self.0.iter().filter(|(p, k)| p.input == input && k == key);
                    ports.next().map(|(p, _)| p.port)
                };
                Device {
                    key,
                    input: port(true),
                    output: port(false),
                }
            })
    }

    /// What the player reads of `key`: the name alone while one device has
    /// it.
    pub fn name<'a>(&self, key: &'a str) -> &'a str {
        let Some((name, _)) = key.rsplit_once(" #") else {
            return key;
        };
        let alike = self
            .devices()
            .filter(|d| d.key.rsplit_once(" #").map(|k| k.0) == Some(name));
        if alike.count() > 1 { key } else { name }
    }

    /// Whether each input port of the engine plays and on which channel;
    /// `None` where no device is.
    pub fn inputs(&self, setups: &Setups) -> Inputs {
        let mut inputs = [None; MIDI_INPUTS];
        for (port, key) in self.0.iter().filter(|(p, _)| p.input) {
            if let Some(input) = inputs.get_mut(usize::from(port.port)) {
                let setup = setups.of(key);
                *input = Some((setup.notes, setup.auto, setup.bend));
            }
        }
        inputs
    }

    /// The output ports that hear the song's clock, by their bits.
    pub fn clocks(&self, setups: &Setups) -> u16 {
        let outs = self.0.iter().filter(|(p, _)| !p.input);
        outs.filter(|(_, key)| setups.of(key).clock == Clock::Out)
            .fold(0, |bits, (p, _)| bits | 1 << (p.port % 16))
    }

    /// The input port whose clock the song follows.
    pub fn follows(&self, setups: &Setups) -> Option<u8> {
        let mut ins = self.0.iter().filter(|(p, _)| p.input);
        ins.find(|(_, key)| setups.of(key).clock == Clock::In)
            .map(|(p, _)| p.port)
    }
}

/// What the engine is told of its inputs: whether each plays notes, its
/// auto channel, and how far it bends.
pub type Inputs = [Option<(bool, Option<u8>, u8)>; MIDI_INPUTS];

#[cfg(test)]
mod tests {
    use super::*;

    fn port(input: bool, port: u8, name: &str) -> Port {
        let name = name.to_owned();
        Port { input, port, name }
    }

    /// Set up, reloaded and plugged in again in reverse, on other ports:
    /// every setting is the same device's as before.
    #[test]
    fn settings_midi_come_back_by_name_in_any_order() {
        let (mut rig, setups) = (Devices::default(), Setups::default());
        let first = vec![
            port(true, 0, "Keys"),
            port(false, 0, "Keys"),
            port(true, 1, "Pads"),
            port(false, 1, "Synth"),
        ];
        let mut setups = rig.list(first, &setups);
        let keys = Setup {
            notes: true,
            auto: Some(3),
            bend: 12,
            clock: Clock::Out,
        };
        let pads = Setup {
            notes: false,
            auto: None,
            bend: 2,
            clock: Clock::In,
        };
        setups.set("Keys #1", keys);
        setups.set("Pads #1", pads);
        let was = rig.devices().map(|d| (d.key.to_owned(), setups.out(d.key)));
        let was: Vec<_> = was.collect();
        assert_eq!(
            was.iter().map(|w| w.1).collect::<Vec<_>>(),
            [Some(0), None, Some(1)]
        );

        let text = setups.value().expect("setups").to_string();
        let kept = Setups::read(&confu_json::parse(&text).expect("JSON"));
        assert_eq!(kept, setups);
        let mut rig = Devices::default();
        let back = [
            port(false, 0, "Synth"),
            port(true, 0, "Pads"),
            port(false, 1, "Keys"),
            port(true, 1, "Keys"),
        ];
        let mut now = kept;
        for n in 1..=back.len() {
            now = rig.list(back[..n].to_vec(), &now);
        }
        assert_eq!(now, setups);
        for (key, out) in was {
            assert_eq!(now.out(&key), out, "{key}");
        }
        let inputs = rig.inputs(&now);
        assert_eq!(
            inputs[..3],
            [Some((false, None, 2)), Some((true, Some(3), 12)), None]
        );
        let found: Vec<_> = rig.devices().collect();
        let device = |key, input, output| Device { key, input, output };
        assert_eq!(found[2], device("Keys #1", Some(1), Some(1)));
    }

    /// Two of one model stay apart, also while the first is away.
    #[test]
    fn settings_midi_two_of_a_name_stay_apart() {
        let mut rig = Devices::default();
        let both = [port(true, 0, "Keys"), port(true, 1, "Keys")];
        let mut setups = rig.list(both.to_vec(), &Setups::default());
        let off = Setup {
            notes: false,
            ..Setup::default()
        };
        setups.set("Keys #2", off);
        assert_eq!(rig.name("Keys #2"), "Keys #2");
        rig.list(both[1..].to_vec(), &setups);
        assert_eq!(rig.inputs(&setups)[..2], [None, Some((false, None, 2))]);
        assert_eq!(rig.name("Keys #2"), "Keys");
        rig.list(both.to_vec(), &setups);
        assert_eq!(
            rig.inputs(&setups)[..2],
            [Some((true, None, 2)), Some((false, None, 2))]
        );
    }

    /// With every MIDI out taken, a new device takes that of one away.
    #[test]
    fn settings_midi_a_seventeenth_out_takes_an_absent_ones() {
        let out = |n: u8| port(false, n % OUTS as u8, &format!("Synth {n}"));
        let mut rig = Devices::default();
        let setups = rig.list((0..16).map(out).collect(), &Setups::default());
        assert_eq!(setups.out("Synth 15 #1"), Some(15));
        let setups = rig.list((1..17).map(out).collect(), &setups);
        assert_eq!(setups.out("Synth 16 #1"), Some(0));
        assert_eq!(setups.out("Synth 0 #1"), None);
        assert_eq!(setups.out("Synth 15 #1"), Some(15));
    }

    #[test]
    fn settings_midi_read_what_no_device_can_have_as_a_new_one() {
        let read = |text: &str| Setups::read(&confu_json::parse(text).expect("JSON"));
        for odd in [
            "{}",
            "[]",
            r#"{"devices":[],"outs":{}}"#,
            r#"{"devices":{"a":3}}"#,
        ] {
            assert_eq!(read(odd), Setups::default(), "{odd}");
        }
        let odd = r#"{"devices":{"a":{"notes":"no","auto":16,"clock":"on"},"b":{"auto":1.5},"c":{"auto":15,"bend":13}}}"#;
        let kept = read(odd);
        assert_eq!(kept.of("a"), Setup::default());
        assert_eq!(kept.of("b"), Setup::default());
        assert_eq!(kept.of("c").auto, Some(15));
        assert_eq!(kept.of("c").bend, 2);
        assert!(Setups::default().value().is_none());
    }
}
