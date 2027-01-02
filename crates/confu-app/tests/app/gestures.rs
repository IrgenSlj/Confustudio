//! One rule for every control that holds a value, on every screen of every
//! console ([touch rules](../../../../docs/TOUCH.md#a-control-that-holds-a-value)).
//! The screens' own trees name the controls, so a new one is tested the day
//! it is drawn. What differs on purpose stands in [`EXCEPT`], with its reason.

use super::returns::press;
use super::*;

/// What a hand does to a control that holds a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Hand {
    /// One tap leaves it.
    Tap,
    /// A finger that rolls as it presses leaves it.
    Roll,
    /// A finger going sideways leaves it: that scrolls.
    Sideways,
    /// A finger going up raises it.
    Up,
    /// The wheel over it raises it.
    Wheel,
    /// Two quick taps put it back to one value, wherever it stood.
    Twice,
}

use Hand::{Roll, Sideways, Tap, Twice, Up, Wheel};

const HANDS: [Hand; 6] = [Tap, Roll, Sideways, Up, Wheel, Twice];

/// What is otherwise on purpose: the console, a part of the control's name,
/// what a hand does not do there, and why. One that nothing needs any more
/// fails.
const EXCEPT: &[(&str, &str, &[Hand], &str)] = &[
    ("", "Tempo", &[Twice], "taps on it count the tempo"),
    (
        "MX-1",
        "Crossfader",
        &[Roll, Sideways],
        "a cut is heard at once",
    ),
    (
        "PL-1",
        "Jog wheel",
        &[Roll, Sideways, Twice],
        "a platter turns round",
    ),
    ("", " point", &[Sideways, Up], BOTH_WAYS),
    ("", " bell ", &[Sideways], BOTH_WAYS),
    ("", " cut", &[Sideways], BOTH_WAYS),
    ("", "Duck release", &[Sideways], BOTH_WAYS),
    ("", "Duck curve", &[Sideways], BOTH_WAYS),
    ("", "Duck depth and hold", &[Sideways, Up], BOTH_WAYS),
    ("", " bell ", &[Twice], BAND_OFF),
    ("", " cut", &[Twice], BAND_OFF),
];
const BOTH_WAYS: &str = "a curve's handle goes both ways";
const BAND_OFF: &str = "two taps turn an EQ's band off";

/// Faders that lie across: a finger along them turns them.
const ACROSS: &[&str] = &["Crossfader"];

/// The most places a switch has: one goes to a place, by a tap or a push,
/// and has no way between.
const SWITCH: f64 = 3.0;

/// A control that holds a value: its node, its name and its ends.
#[derive(Clone, Debug)]
struct Holds {
    id: NodeId,
    name: String,
    ends: [f64; 2],
}

impl Holds {
    /// All that `d` shows and a finger reaches: under a sheet, the sheet's.
    fn all(d: &Driver) -> Vec<Self> {
        let sheet = d.nodes.iter().find(|(_, n)| n.is_modal());
        let on_it = |id: NodeId| {
            sheet.is_none_or(|(_, sheet)| {
                let mut left = sheet.children().to_vec();
                while let Some(at) = left.pop() {
                    if at == id {
                        return true;
                    }
                    let node = d.nodes.iter().find(|(of, _)| *of == at);
                    left.extend(node.iter().flat_map(|(_, n)| n.children()));
                }
                false
            })
        };
        (d.nodes.iter())
            .filter(|(id, n)| n.supports_action(Action::SetValue) && !n.is_disabled() && on_it(*id))
            .filter_map(|(id, n)| {
                n.numeric_value()?;
                let ends = [n.min_numeric_value()?, n.max_numeric_value()?];
                let (id, name) = (*id, d.name(n)?);
                let holds = Self { id, name, ends };
                holds.free(d).then_some(holds)
            })
            .collect()
    }

    /// Whether a finger there reaches it: what another control lies over is
    /// that one's.
    fn free(&self, d: &Driver) -> bool {
        let Some(at) = self.at(d) else {
            return false;
        };
        let on = d.app.lands_on(at);
        let other = |(of, n): &(NodeId, Node)| {
            *of != self.id && Some(of.0) == on && n.supports_action(Action::SetValue)
        };
        !d.nodes.iter().any(other)
    }

    /// Whether no other one's box holds its middle.
    fn alone(&self, d: &Driver) -> bool {
        let middle = self.node(d).and_then(Node::bounds);
        middle.is_none_or(|b| {
            let (x, y) = ((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0);
            let holds = |n: &Node| {
                n.bounds()
                    .is_some_and(|b| (b.x0..b.x1).contains(&x) && (b.y0..b.y1).contains(&y))
            };
            !(d.nodes.iter())
                .any(|(id, n)| *id != self.id && n.supports_action(Action::SetValue) && holds(n))
        })
    }

    fn node<'a>(&self, d: &'a Driver) -> Option<&'a Node> {
        let node = d.nodes.iter().find(|(id, _)| *id == self.id);
        // A picture's handles change with the knob last touched.
        (node.map(|(_, n)| n)).filter(|n| d.name(n).as_deref() == Some(&self.name))
    }

    /// Where it is now, as a curve's handle moves with its value.
    fn at(&self, d: &Driver) -> Option<Pos2> {
        let b = self.node(d)?.bounds()?;
        let at = pos2((b.x0 + b.x1) as f32, (b.y0 + b.y1) as f32) * d.scale() / 2.0;
        (Rect::from_min_size(Pos2::ZERO, d.window).contains(at)).then_some(at)
    }

    fn reads(&self, d: &Driver) -> Option<f64> {
        self.node(d)?.numeric_value()
    }

    /// Puts it at `share` of the way between its ends; what it reads then.
    fn put(&self, d: &mut Driver, share: f64) -> Option<f64> {
        self.set(d, self.ends[0] + (self.ends[1] - self.ends[0]) * share)
    }

    fn set(&self, d: &mut Driver, to: f64) -> Option<f64> {
        // Long after any tap.
        d.later(1_000.0);
        d.frame(vec![Event::AccessKitActionRequest(ActionRequest {
            action: Action::SetValue,
            target_tree: TreeId::ROOT,
            target_node: self.id,
            data: Some(ActionData::NumericValue(to)),
        })]);
        d.frame(Vec::new());
        self.reads(d)
    }

    /// Whether it goes from place to place, with no way between.
    fn switches(&self, d: &mut Driver) -> bool {
        let [low, high] = self.ends;
        if high - low > SWITCH || (high - low).fract() != 0.0 {
            return false;
        }
        self.put(d, 0.0);
        d.frame(vec![Event::AccessKitActionRequest(ActionRequest {
            action: Action::Increment,
            target_tree: TreeId::ROOT,
            target_node: self.id,
            data: None,
        })]);
        d.frame(Vec::new());
        self.reads(d) == Some(low + 1.0)
    }

    fn drag(&self, d: &mut Driver, by: Vec2) -> Option<f64> {
        let by = if ACROSS.contains(&&*self.name) {
            vec2(-by.y, by.x)
        } else {
            by
        };
        let from = self.at(d)?;
        d.down(from);
        for k in 1..=8 {
            d.moved(from + by * k as f32 / 8.0);
        }
        d.up(from + by);
        d.frame(Vec::new());
        self.reads(d)
    }

    fn tap(&self, d: &mut Driver) -> Option<()> {
        let at = self.at(d)?;
        d.tap_at(at);
        Some(())
    }

    /// Whether `hand` does there what it does everywhere.
    fn obeys(&self, d: &mut Driver, hand: Hand) -> Result<(), String> {
        // Two handles of a curve may meet: where it has the place alone.
        let mut was = None;
        for share in [0.25, 0.4, 0.55, 0.7] {
            was = self.put(d, share);
            if self.alone(d) {
                break;
            }
        }
        let song = d.app.session().project().clone();
        let (now, rises) = match hand {
            Tap => {
                self.tap(d);
                d.frame(Vec::new());
                (self.reads(d), false)
            }
            Roll => (self.drag(d, vec2(3.0, -5.0)), false),
            Sideways => {
                let there = self.drag(d, vec2(-45.0, 3.0));
                if there != was {
                    (there, false)
                } else {
                    (self.drag(d, vec2(45.0, 3.0)), false)
                }
            }
            Up => (self.drag(d, vec2(2.0, -70.0)), true),
            Wheel => {
                for _ in 0..4 {
                    if let Some(at) = self.at(d) {
                        d.wheel(at, vec2(0.0, 40.0));
                        d.frame(Vec::new());
                    }
                }
                (self.reads(d), true)
            }
            Twice => {
                let [low, high] = [0.25, 0.75].map(|share| {
                    self.put(d, share);
                    self.tap(d);
                    self.tap(d);
                    d.frame(Vec::new());
                    self.reads(d)
                });
                return match low.is_some() && low == high {
                    true => Ok(()),
                    false => Err(format!("{low:?} and {high:?}")),
                };
            }
        };
        let as_it_should = if rises { now > was } else { now == was };
        // One that scrolled out of sight is as it was if the song is.
        let scrolled = hand == Sideways && now.is_none() && *d.app.session().project() == song;
        match now.is_some() && as_it_should || scrolled {
            true => Ok(()),
            false => Err(format!("{was:?} to {now:?}")),
        }
    }
}

/// What a sweep finds: every fault, and the exceptions it met.
#[derive(Default)]
struct Found {
    /// The controls swept elsewhere.
    swept: Vec<String>,
    faults: Vec<String>,
    met: Vec<(usize, Hand)>,
}

impl Found {
    /// One that leaves out what GB-1 shows on every screen.
    fn beside_pads() -> Self {
        let swept = Holds::all(&Driver::new()).into_iter().map(|h| h.name);
        Self {
            swept: swept.collect(),
            ..Self::default()
        }
    }

    /// Tries every hand on every control that `fresh` shows on `screen`.
    fn sweep(&mut self, screen: &str, fresh: &dyn Fn() -> Driver) {
        let mut d = fresh();
        let all = Holds::all(&d);
        assert!(!all.is_empty(), "{screen}: nothing holds a value");
        for holds in all {
            if self.swept.contains(&holds.name) {
                continue;
            }
            let mut switches = None;
            for hand in HANDS {
                // One control may hide another, or change the picture.
                if holds.at(&d).is_none() || hand == Tap {
                    d = fresh();
                }
                let switches = *switches.get_or_insert_with(|| holds.switches(&mut d));
                if switches && matches!(hand, Sideways | Up) {
                    continue;
                }
                let Err(how) = holds.obeys(&mut d, hand) else {
                    continue;
                };
                let known = EXCEPT.iter().position(|e| {
                    screen.starts_with(e.0) && holds.name.contains(e.1) && e.2.contains(&hand)
                });
                match known {
                    Some(entry) => self.met.push((entry, hand)),
                    None => (self.faults).push(format!("{screen}: {} {hand:?}: {how}", holds.name)),
                }
            }
        }
    }
}

fn groovebox() -> Found {
    let mut found = Found::default();
    found.sweep("GB-1 pads", &Driver::new);
    found.sweep("GB-1 on a phone", &|| Driver::sized(vec2(390.0, 844.0)));
    found.sweep("GB-1 mixer", &Driver::in_mixer);
    found.sweep("GB-1 returns", &super::returns::desk);
    for (screen, key) in [
        ("GB-1 roll", Text::ShowRoll),
        ("GB-1 automation", Text::ShowAutomation),
        ("GB-1 project", Text::ShowProject),
    ] {
        found.sweep(screen, &|| {
            let mut d = Driver::new();
            press(&mut d, key.name());
            d.idle(300.0);
            d
        });
    }
    found
}

fn instruments() -> Found {
    let mut found = Found::beside_pads();
    for machine in super::bay::MACHINES {
        found.sweep(&format!("GB-1 {machine}"), &|| {
            super::bay::instrument(machine)
        });
    }
    found
}

fn pedals() -> Found {
    let mut found = Found::beside_pads();
    for pedal in super::bay::addable() {
        found.sweep(&format!("GB-1 {pedal}"), &|| {
            let mut d = super::bay::effects("Bass");
            press(&mut d, Text::AddEffect.name());
            press(&mut d, &pedal);
            d
        });
    }
    found
}

fn clubs() -> Found {
    let mut found = Found::default();
    found.sweep("PL-1", &super::deck::player);
    found.sweep("MX-1", &|| super::desk::mixing_in(vec2(1400.0, 1400.0)));
    found
}

/// Every control that holds a value obeys one rule, on every screen of every
/// console; one run shows every fault, and every exception no longer needed.
#[test]
fn every_control_that_holds_a_value_obeys_one_rule() {
    let parts: [fn() -> Found; 4] = [groovebox, instruments, pedals, clubs];
    let found: Vec<Found> = std::thread::scope(|s| {
        let parts = parts.map(|part| s.spawn(part));
        let done = |part: std::thread::ScopedJoinHandle<'_, Found>| part.join().expect("a sweep");
        parts.into_iter().map(done).collect()
    });
    let met: Vec<_> = found.iter().flat_map(|f| &f.met).collect();
    let mut faults: Vec<_> = found.iter().flat_map(|f| f.faults.clone()).collect();
    for (at, (console, name, hands, why)) in EXCEPT.iter().enumerate() {
        for &hand in *hands {
            if !met.contains(&&(at, hand)) {
                faults.push(format!("no need: {console} {name} {hand:?}, {why}"));
            }
        }
    }
    assert!(faults.is_empty(), "{}\n{}", faults.len(), faults.join("\n"));
}
