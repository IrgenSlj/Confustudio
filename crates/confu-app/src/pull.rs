//! Drags the kernel follows on what has no travel of its own: a length, a
//! lock box, a grip, a list that scrolls. A view draws such a place as any
//! that senses drags, then asks what a finger on it does ([`of`]).

use egui::{Context, Id, Pos2, Response, Ui, Vec2, vec2};

use confu_surface::{Hold, Point, SLOP};

/// Where a pull is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    /// The finger is down.
    Held,
    /// It lifted: this frame keeps what it did.
    Dropped,
    /// The system took it away: this frame puts things back.
    Cancelled,
}

/// A finger's drag, in points.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pull {
    /// The first frame that shows it, which can be its last too.
    pub began: bool,
    /// Where it is in its life.
    pub state: State,
    /// Where the finger is.
    pub at: Pos2,
    /// How far it has gone since it landed.
    pub gone: Vec2,
    /// Whether it ended as the second of two quick taps.
    pub twice: bool,
    /// Whether it has gone further than a tap: what scrolls waits for
    /// that, then stays under the finger.
    pub slides: bool,
}

/// The pull on `r`, if a finger has it.
pub(crate) fn of(ui: &Ui, r: &Response) -> Option<Pull> {
    on(ui, r.id)
}

/// The pull on the place `id`, which this frame need not have drawn yet.
pub(crate) fn on(ui: &Ui, id: Id) -> Option<Pull> {
    let owner = id.value();
    ui.data(|d| d.get_temp::<Shown>(shown()))?
        .into_iter()
        .find_map(|(on, pull)| (on == owner).then_some(pull))
}

/// What a frame shows: each pull by the place it is on.
type Shown = Vec<(u64, Pull)>;

fn shown() -> Id {
    Id::unique("pulls")
}

/// One pull as the kernel tells it, in the page's pixels.
#[derive(Debug)]
struct Track {
    hold: Hold,
    owner: u64,
    began: bool,
    state: State,
    at: Point,
    /// Where it landed, moved along when another finger takes over.
    from: Point,
    twice: bool,
    slides: bool,
}

/// The pulls under way, and those that ended since the last frame.
#[derive(Debug, Default)]
pub(crate) struct Pulls(Vec<Track>);

impl Pulls {
    /// Whether none is left to show.
    pub fn idle(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether `hold` is one.
    pub fn has(&self, hold: Hold) -> bool {
        self.0.iter().any(|p| p.hold == hold)
    }

    /// A finger landed `at` on the place `owner`.
    pub fn begin(&mut self, hold: Hold, owner: u64, at: Point) {
        self.0.push(Track {
            hold,
            owner,
            began: true,
            state: State::Held,
            at,
            from: at,
            twice: false,
            slides: false,
        });
    }

    /// Another finger took over `at`: it goes on from where the last was.
    pub fn drive(&mut self, hold: Hold, at: Point) {
        for p in self.0.iter_mut().filter(|p| p.hold == hold) {
            p.from = Point::new(p.from.x + at.x - p.at.x, p.from.y + at.y - p.at.y);
            p.at = at;
        }
    }

    /// The finger moved to `at`.
    pub fn moved(&mut self, hold: Hold, at: Point) {
        for p in self.0.iter_mut().filter(|p| p.hold == hold) {
            p.at = at;
            p.slides |= at.distance(p.from) >= SLOP;
        }
    }

    /// It ended as `state`.
    pub fn end(&mut self, hold: Hold, state: State) {
        for p in self.0.iter_mut().filter(|p| p.hold == hold) {
            p.state = state;
        }
    }

    /// It is the second of two quick taps.
    pub fn again(&mut self, hold: Hold) {
        for p in self.0.iter_mut().filter(|p| p.hold == hold) {
            p.twice = true;
        }
    }

    /// Hands the frame about to draw, at `scale` pixels a point, the first
    /// pull on each place.
    pub fn show(&self, ctx: &Context, scale: f32) {
        let mut all = Shown::new();
        for p in &self.0 {
            if all.iter().any(|&(owner, _)| owner == p.owner) {
                continue;
            }
            let pull = Pull {
                began: p.began,
                state: p.state,
                at: Pos2::new(p.at.x, p.at.y) / scale,
                gone: vec2(p.at.x - p.from.x, p.at.y - p.from.y) / scale,
                twice: p.twice,
                slides: p.slides,
            };
            all.push((p.owner, pull));
        }
        ctx.data_mut(|d| d.insert_temp(shown(), all));
    }

    /// The frame has drawn: what it showed end is over.
    pub fn settle(&mut self) {
        let mut seen = Vec::new();
        self.0.retain_mut(|p| {
            if seen.contains(&p.owner) {
                return true;
            }
            seen.push(p.owner);
            p.began = false;
            p.state == State::Held
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(pulls: &Pulls, ctx: &Context) -> Shown {
        pulls.show(ctx, 2.0);
        ctx.data(|d| d.get_temp(shown())).expect("shown")
    }

    #[test]
    fn a_pull_slides_past_a_tap_and_a_new_finger_takes_it_on() {
        let (ctx, mut pulls) = (Context::default(), Pulls::default());
        pulls.begin(Hold(1), 7, Point::new(100.0, 100.0));
        pulls.moved(Hold(1), Point::new(100.0, 106.0));
        let (owner, p) = seen(&pulls, &ctx)[0];
        assert_eq!((owner, p.began, p.state), (7, true, State::Held));
        assert_eq!((p.gone, p.slides), (vec2(0.0, 3.0), false), "a tap still");
        pulls.settle();
        pulls.moved(Hold(1), Point::new(100.0, 108.0));
        let p = seen(&pulls, &ctx)[0].1;
        assert_eq!((p.began, p.slides), (false, true));
        pulls.drive(Hold(1), Point::new(300.0, 0.0));
        pulls.moved(Hold(1), Point::new(300.0, 20.0));
        let p = seen(&pulls, &ctx)[0].1;
        assert_eq!((p.gone, p.slides), (vec2(0.0, 14.0), true), "no jump");
        assert_eq!(p.at, Pos2::new(150.0, 10.0));
    }

    #[test]
    fn a_pull_that_ends_shows_once_and_the_next_waits_for_it() {
        let (ctx, mut pulls) = (Context::default(), Pulls::default());
        let at = Point::new(0.0, 0.0);
        pulls.begin(Hold(1), 7, at);
        pulls.end(Hold(1), State::Dropped);
        pulls.begin(Hold(2), 7, at);
        pulls.end(Hold(2), State::Cancelled);
        for state in [State::Dropped, State::Cancelled] {
            let all = seen(&pulls, &ctx);
            assert_eq!((all.len(), all[0].1.state), (1, state));
            assert!(all[0].1.began);
            pulls.settle();
        }
        assert!(pulls.idle() && seen(&pulls, &ctx).is_empty());
    }
}
