//! Two quick taps on one knob, slider or fader, whichever fingers tap:
//! they put it back to its default. A finger that goes on to turn it, or
//! hands it over to a newer one, is no tap.

use confu_surface::{Out, Point, SLOP};

use crate::asks::DOUBLE_TAP_MS;

/// The fingers that still might tap, and the last that did.
#[derive(Debug, Default)]
pub struct Twice {
    down: Vec<Tap>,
    last: Option<(u64, f64)>,
}

#[derive(Clone, Copy, Debug)]
struct Tap {
    hold: u64,
    owner: u64,
    at: Point,
    since: f64,
}

impl Twice {
    /// Follows the kernel's `record`: what a second tap that ends now is on.
    pub fn follow(&mut self, record: &Out, now_ms: f64) -> Option<u64> {
        match *record {
            Out::Begin { hold, owner, at } => self.down.push(Tap {
                hold: hold.0,
                owner,
                at,
                since: now_ms,
            }),
            Out::Move { hold, at } => {
                (self.down).retain(|tap| tap.hold != hold.0 || tap.at.distance(at) < SLOP)
            }
            Out::Drive { hold, .. } | Out::Cancel { hold } => {
                self.down.retain(|tap| tap.hold != hold.0);
            }
            Out::End { hold } => {
                let last = self.last.take();
                let at = self.down.iter().position(|tap| tap.hold == hold.0)?;
                let tap = self.down.swap_remove(at);
                let twice = last.is_some_and(|(owner, then)| {
                    owner == tap.owner && tap.since - then < DOUBLE_TAP_MS
                });
                if twice {
                    return Some(tap.owner);
                }
                self.last = Some((tap.owner, tap.since));
            }
            Out::View { .. } => {}
        }
        None
    }
}
