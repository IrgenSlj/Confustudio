//! The gesture kernel: which owner each finger belongs to, and what it does
//! there ([touch rules](../../../docs/TOUCH.md)).
//!
//! A contact has one owner from down to up: the control it landed on, or
//! the bench. A finger is wide, so one that lands just beside a control is
//! on it ([`landing`]). It keeps that owner when it slides off. A second finger on a
//! control follows the control's [`Policy`]. The kernel is pure: touches go
//! in as they came and [`Out`] records come out in order, so a host feeds it
//! a frame's events and a test feeds it a script.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::vec::Vec;

use confu_dsp::math;

/// The most contacts followed at once. A finger past it is ignored, from
/// down to up; the ones already down carry on.
pub const MAX_CONTACTS: usize = 10;

/// How far beside a control a finger may land and still be on it, in the
/// page's pixels: a phone draws a knob 17 to 26 of them wide, and with
/// this either side it is about as wide as a fingertip. A mouse and a pen
/// land where they point.
pub const FINGER: f32 = 12.0;

/// How far a contact goes before it slides rather than taps, and shows
/// which way, in the page's pixels: a finger rolls as it presses, by as
/// much on the glass whatever the zoom.
pub const SLOP: f32 = 8.0;

/// A position in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    /// Rightwards.
    pub x: f32,
    /// Downwards.
    pub y: f32,
}

impl Point {
    /// The point at `x`, `y`.
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    fn mid(self, other: Self) -> Self {
        Self::new((self.x + other.x) / 2.0, (self.y + other.y) / 2.0)
    }

    /// How far `other` is.
    #[must_use]
    pub fn distance(self, other: Self) -> f32 {
        let (dx, dy) = (self.x - other.x, self.y - other.y);
        math::sqrt(dx * dx + dy * dy)
    }
}

/// An area in points, holding `min` and not `max`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    /// The top left corner.
    pub min: Point,
    /// The bottom right corner, just outside.
    pub max: Point,
}

impl Rect {
    /// Whether `p` is inside.
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.min.x && p.x < self.max.x && p.y >= self.min.y && p.y < self.max.y
    }

    /// How far `p` is from the nearest point of it: 0 inside.
    fn away(&self, p: Point) -> f32 {
        let x = p.x.clamp(self.min.x, self.max.x);
        let y = p.y.clamp(self.min.y, self.max.y);
        p.distance(Point::new(x, y))
    }
}

/// What a second finger on a control that is already held does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// Each finger is a hold of its own: a pad, a key, a step.
    EachFinger,
    /// The newest finger drives from the current value, with no jump; the
    /// earlier ones go idle until they lift. One hold until the last lifts:
    /// a knob, a fader, a crossfader.
    Newest,
    /// The first finger drives; later ones are ignored: an XY pad.
    First,
    /// Not a control, but what controls lie on: a panel over the device.
    /// It keeps fingers off the bench and off what is under it, and one
    /// beside a control on it is on that control.
    Ground,
    /// Ground that a finger slides, as a list that scrolls: the newest
    /// finger drives it.
    Slides,
}

/// A control that fingers can land on, by the host's key for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    /// The host's key for the control.
    pub owner: u64,
    /// Where it takes fingers.
    pub rect: Rect,
    /// What a second finger does.
    pub policy: Policy,
}

/// The zone of `zones` that a contact at `at` is on: the topmost, the last
/// of them, that holds the point, else the nearest within `reach` of it.
/// Nothing under a [`Policy::Ground`] or [`Policy::Slides`] that holds the point counts. None is
/// the bench.
pub fn landing(zones: &[Zone], at: Point, reach: f32) -> Option<&Zone> {
    let mut beside: Option<(&Zone, f32)> = None;
    for zone in zones.iter().rev() {
        let ground = matches!(zone.policy, Policy::Ground | Policy::Slides);
        if zone.rect.contains(at) {
            return beside.map(|(z, _)| z).filter(|_| ground).or(Some(zone));
        }
        let away = zone.rect.away(at);
        if !ground && away < beside.map_or(reach, |(_, nearest)| nearest) {
            beside = Some((zone, away));
        }
    }
    beside.map(|(zone, _)| zone)
}

/// Where a contact is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// It landed.
    Down,
    /// It moved.
    Move,
    /// It lifted.
    Up,
    /// The system took the finger away.
    Cancel,
}

/// One contact's event, by the host's ID for the contact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    /// The host's ID for the contact, the same from down to up.
    pub contact: u64,
    /// What it did.
    pub phase: Phase,
    /// Where it is; ignored when it lifts.
    pub at: Point,
    /// How far beside a control it may land and still be on it: [`FINGER`]
    /// for a finger, 0 for what points exactly.
    pub reach: f32,
}

/// One gesture on one control: an undo step, a note.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Hold(pub u64);

/// What the fingers did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Out {
    /// A finger landed on a control and opened a hold.
    Begin {
        /// The new hold.
        hold: Hold,
        /// The control.
        owner: u64,
        /// Where the finger drives from.
        at: Point,
    },
    /// A newer finger took the hold over: carry on from the value the
    /// control has now, so nothing jumps.
    Drive {
        /// The hold.
        hold: Hold,
        /// Where the new finger drives from.
        at: Point,
    },
    /// The driving finger moved.
    Move {
        /// The hold.
        hold: Hold,
        /// Where it is now.
        at: Point,
    },
    /// The last finger lifted: keep the value.
    End {
        /// The hold.
        hold: Hold,
    },
    /// The system took a finger away: put the value back as it was at
    /// `Begin`, stop the note.
    Cancel {
        /// The hold.
        hold: Hold,
    },
    /// Fingers on the bench moved the view.
    View {
        /// First pan by this much.
        pan: Point,
        /// Then scale by this much…
        zoom: f32,
        /// …about this point.
        about: Point,
    },
}

#[derive(Clone, Copy, Debug)]
enum Owner {
    Bench,
    Hold(Hold),
    /// It landed on ground, or its hold was cancelled: it waits to lift.
    Spent,
}

#[derive(Clone, Copy, Debug)]
struct Contact {
    id: u64,
    at: Point,
    owner: Owner,
}

#[derive(Clone, Copy, Debug)]
struct Open {
    hold: Hold,
    owner: u64,
    policy: Policy,
    /// The contact that drives it, if one does.
    driver: Option<u64>,
    fingers: usize,
}

/// The kernel's state: the contacts down and the holds open.
#[derive(Debug, Default)]
pub struct Surface {
    /// In landing order.
    contacts: Vec<Contact>,
    holds: Vec<Open>,
    /// The bench's two fingers' last centre and spread.
    bench: Option<(Point, f32)>,
    next: u64,
}

impl Surface {
    /// No contacts and no holds.
    pub fn new() -> Self {
        Self::default()
    }

    /// Follows `touch`, which lands on one of `zones` or the bench (see
    /// [`landing`]), and appends what it did to `out`.
    pub fn touch(&mut self, touch: Touch, zones: &[Zone], out: &mut Vec<Out>) {
        let Touch {
            contact, phase, at, ..
        } = touch;
        match phase {
            Phase::Down => {
                // A down for a finger still down means its lift was lost.
                self.lift(contact, false, out);
                self.down(contact, at, landing(zones, at, touch.reach), out);
            }
            Phase::Move => self.moved(contact, at, out),
            Phase::Up => self.lift(contact, false, out),
            Phase::Cancel => self.lift(contact, true, out),
        }
    }

    /// The system took every finger away (focus lost, the page hidden):
    /// every hold cancels and every contact is forgotten.
    pub fn cancel_all(&mut self, out: &mut Vec<Out>) {
        out.extend(self.holds.drain(..).map(|o| Out::Cancel { hold: o.hold }));
        self.contacts.clear();
        self.bench = None;
    }

    /// The holds open, oldest first.
    pub fn holds(&self) -> impl Iterator<Item = (Hold, u64)> + '_ {
        self.holds.iter().map(|o| (o.hold, o.owner))
    }

    /// The contacts down.
    pub fn contacts(&self) -> usize {
        self.contacts.len()
    }

    fn down(&mut self, id: u64, at: Point, on: Option<&Zone>, out: &mut Vec<Out>) {
        if self.contacts.len() == MAX_CONTACTS {
            return;
        }
        let owner = match on {
            None => Owner::Bench,
            Some(zone) if zone.policy == Policy::Ground => Owner::Spent,
            Some(zone) => self.land(id, at, zone, out),
        };
        self.contacts.push(Contact { id, at, owner });
        if matches!(owner, Owner::Bench) {
            self.bench = self.spread();
        }
    }

    /// A finger landing on `zone`: a new hold, a takeover or an idle finger.
    fn land(&mut self, id: u64, at: Point, zone: &Zone, out: &mut Vec<Out>) -> Owner {
        let shared = |o: &&mut Open| o.policy != Policy::EachFinger && o.owner == zone.owner;
        if let Some(open) = (zone.policy != Policy::EachFinger)
            .then(|| self.holds.iter_mut().find(shared))
            .flatten()
        {
            open.fingers += 1;
            if matches!(open.policy, Policy::Newest | Policy::Slides) {
                open.driver = Some(id);
                out.push(Out::Drive {
                    hold: open.hold,
                    at,
                });
            }
            return Owner::Hold(open.hold);
        }
        self.next += 1;
        let hold = Hold(self.next);
        self.holds.push(Open {
            hold,
            owner: zone.owner,
            policy: zone.policy,
            driver: Some(id),
            fingers: 1,
        });
        out.push(Out::Begin {
            hold,
            owner: zone.owner,
            at,
        });
        Owner::Hold(hold)
    }

    fn moved(&mut self, id: u64, at: Point, out: &mut Vec<Out>) {
        let Some(contact) = self.contacts.iter_mut().find(|c| c.id == id) else {
            return;
        };
        if contact.at == at {
            return;
        }
        contact.at = at;
        match contact.owner {
            Owner::Hold(hold) => {
                if self.open(hold).is_some_and(|o| o.driver == Some(id)) {
                    out.push(Out::Move { hold, at });
                }
            }
            Owner::Bench => self.view(id, out),
            Owner::Spent => {}
        }
    }

    fn lift(&mut self, id: u64, cancel: bool, out: &mut Vec<Out>) {
        let Some(i) = self.contacts.iter().position(|c| c.id == id) else {
            return;
        };
        let contact = self.contacts.remove(i);
        match contact.owner {
            Owner::Bench => self.bench = self.spread(),
            Owner::Spent => {}
            Owner::Hold(hold) => {
                let Some(i) = self.holds.iter().position(|o| o.hold == hold) else {
                    return;
                };
                if cancel {
                    self.holds.remove(i);
                    for c in &mut self.contacts {
                        if matches!(c.owner, Owner::Hold(h) if h == hold) {
                            c.owner = Owner::Spent;
                        }
                    }
                    out.push(Out::Cancel { hold });
                    return;
                }
                let open = &mut self.holds[i];
                open.fingers -= 1;
                if open.driver == Some(id) {
                    open.driver = None;
                }
                if open.fingers == 0 {
                    self.holds.remove(i);
                    out.push(Out::End { hold });
                }
            }
        }
    }

    fn open(&self, hold: Hold) -> Option<&Open> {
        self.holds.iter().find(|o| o.hold == hold)
    }

    /// The first two bench fingers' centre and spread, or the one's
    /// position with no spread.
    fn spread(&self) -> Option<(Point, f32)> {
        let mut bench = self
            .contacts
            .iter()
            .filter(|c| matches!(c.owner, Owner::Bench));
        let first = bench.next()?.at;
        Some(match bench.next() {
            Some(second) => (first.mid(second.at), first.distance(second.at)),
            None => (first, 0.0),
        })
    }

    /// The bench finger `id` moved: pan with one, pan and pinch with two.
    fn view(&mut self, id: u64, out: &mut Vec<Out>) {
        let counted = self
            .contacts
            .iter()
            .filter(|c| matches!(c.owner, Owner::Bench))
            .take(2)
            .any(|c| c.id == id);
        let (Some((from, before)), Some((to, after))) = (self.bench, self.spread()) else {
            return;
        };
        if !counted {
            return;
        }
        self.bench = Some((to, after));
        let zoom = if before > PINCH_MIN && after > PINCH_MIN {
            after / before
        } else {
            1.0
        };
        out.push(Out::View {
            pan: Point::new(to.x - from.x, to.y - from.y),
            zoom,
            about: to,
        });
    }
}

/// The least spread, in points, that a pinch scales by: two fingers
/// closer than this are one blob.
const PINCH_MIN: f32 = 8.0;
