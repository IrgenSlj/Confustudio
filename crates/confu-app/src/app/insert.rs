//! The pedals on MX-1's SEND / RETURN: a document of their own, apart from
//! the song. Its blocks are numbered from [`FIRST`], where no song has any, so
//! that an edit says by its number whose it is, and one that went astray
//! would be refused.

use confu_modules::clubmixer::CHANNELS;
use confu_session::{Actor, Session, SessionError};
use confu_song::blend::Slots;
use confu_song::{Block, BlockId, Chain, Command, Patch, Project, TopologyEdit, compile};

use super::App;
use crate::control::Control;

/// The first number of a pedal's block.
pub const FIRST: BlockId = 1 << 31;

/// Where the pedals are: their document's revision and the channel they are
/// on; none while there is no pedal.
pub(super) type At = Option<(u64, usize)>;

/// The pedals, once they have been in hand.
#[derive(Default)]
pub(super) struct Insert {
    session: Option<Box<Session>>,
    /// The channel they are on.
    channel: usize,
    /// Whether there was a pedal.
    some: bool,
    /// Their document compiled, and its revision then.
    rack: Option<(u64, Patch)>,
}

/// Whether `command` is about a pedal of the document's.
pub(super) fn owns(command: &Command) -> bool {
    let block = match command {
        Command::Batch(all) => return all.first().is_some_and(owns),
        Command::SetParam { block, .. } => *block,
        Command::Topology(edit) => match edit {
            TopologyEdit::InsertBlock { block, .. } => block.id,
            TopologyEdit::RemoveBlock(block)
            | TopologyEdit::MoveBlock { block, .. }
            | TopologyEdit::SetBypass { block, .. }
            | TopologyEdit::SetKey { block, .. }
            | TopologyEdit::SetTrails { block, .. } => *block,
            _ => return false,
        },
        _ => return false,
    };
    block >= FIRST
}

/// Whether `control` moves a pedal of the document's.
pub(super) fn moves(control: &Control) -> bool {
    (control.target.param()).is_some_and(|param| param.block >= FIRST)
}

/// A document with nothing in it, so that no pedal finds a track to follow.
fn empty() -> Project {
    let mut project = Project::factory();
    let on = project.topology().chain(Chain::Master).unwrap_or_default();
    let pedals = on.iter().map(|block| TopologyEdit::RemoveBlock(block.id));
    let tracks = (project.tracks().iter()).map(|track| TopologyEdit::RemoveTrack(track.seq));
    let gone = pedals.chain(tracks).map(Command::Topology).collect();
    // The factory's own can always go.
    Command::Batch(gone).apply(&mut project).ok();
    project
}

impl Insert {
    pub fn session(&mut self) -> &mut Session {
        self.session
            .get_or_insert_with(|| Box::new(Session::new(empty())))
    }

    /// Ends `gesture`, if it is on a pedal.
    pub fn end(&mut self, gesture: u64) {
        if let Some(session) = &mut self.session {
            session.end(Actor::User, gesture);
        }
    }

    /// Calls `gesture` off, if it is on a pedal.
    pub fn cancel(&mut self, gesture: u64) -> Result<bool, SessionError> {
        (self.session.as_mut()).map_or(Ok(false), |session| session.cancel(Actor::User, gesture))
    }

    pub fn expire(&mut self, now_ms: f64) {
        if let Some(session) = &mut self.session {
            session.expire(now_ms);
        }
    }
}

impl Insert {
    /// The pedals, in the order the sound goes through them.
    fn on(&self) -> &[Block] {
        let session = self.session.as_ref();
        let on = session.and_then(|s| s.project().topology().chain(Chain::Master));
        on.unwrap_or_default()
    }

    /// The beat effects moved to `slot`, and the pedals with them. The master
    /// has no way out to pedals: they stay on the channel they were on.
    pub fn follow(&mut self, slot: usize) {
        if slot < CHANNELS {
            self.channel = slot;
        }
    }

    /// Whether there is a pedal, and whether that is news.
    pub fn some(&mut self) -> (bool, bool) {
        let some = !self.on().is_empty();
        (some, core::mem::replace(&mut self.some, some) != some)
    }

    /// Their document as it stands, and the channel they are on, from 1.
    pub fn shown(&self) -> Option<(&Session, usize)> {
        Some((self.session.as_deref()?, self.channel + 1))
    }

    /// Where they are now, their document compiled as it stands.
    pub fn at(&mut self) -> At {
        if self.on().is_empty() {
            return None;
        }
        let session = self.session.as_ref()?;
        let rev = session.rev();
        if self.rack.as_ref().is_none_or(|rack| rack.0 != rev) {
            self.rack = Some((rev, compile(session.project(), session.cue())));
        }
        Some((rev, self.channel))
    }

    /// Puts them in the set, between their channel and the mixer.
    pub fn join(&self, patch: &mut Patch, set: &mut Slots) {
        if let Some((_, rack)) = &self.rack {
            set.insert(patch, self.channel, rack, self.on());
        }
    }
}

impl App {
    /// The song's document, or the pedals'.
    pub(super) fn document(&mut self, pedals: bool) -> &mut Session {
        match pedals {
            true => self.insert.session(),
            false => &mut self.session,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Action;
    use crate::control::{Param, Sideways, Target};
    use confu_song::SampleRef;
    use confu_surface::{Hold, Out, Point, Policy};

    /// A pedal's knob drawn as the control 7, a hundredth a point.
    fn knob(app: &mut App) -> Param {
        let param = Param::of(app.insert.session().project(), FIRST, "intensity").unwrap();
        app.controls = vec![Control {
            owner: 7,
            rect: egui::Rect::EVERYTHING,
            policy: Policy::Newest,
            per_point: [0.0, -0.01],
            target: Target::Param(param),
            also: None,
            sideways: Sideways::Turns,
            resets: false,
            layer: egui::LayerId::background(),
        }];
        param
    }

    /// Every way to turn a pedal of MX-1's: each changes the pedals' document,
    /// as one step, and never a letter of the song's, nor its undo.
    #[test]
    fn mx1_insert_a_turned_pedal_leaves_the_song_alone() {
        let mut app = App::new(Project::factory());
        let was = |app: &App| {
            let session = &app.session;
            (session.rev(), session.project().to_json())
        };
        let before = was(&app);
        let add = Command::Topology(TopologyEdit::InsertBlock {
            chain: Chain::Master,
            index: 0,
            block: Block::new(FIRST, "confu.echo"),
        });
        assert!(app.act(vec![Action::Edit(add)], 0.0));
        let param = knob(&mut app);
        let stands = |app: &mut App| param.travel(app.insert.session().project());
        let rest = stands(&mut app);

        // A finger, with a scene held: pedals know no scenes.
        app.locking = Some((0, 99));
        let at = |y: f32| Point { x: 0.0, y };
        let hold = Hold(1);
        let begin = Out::Begin {
            hold,
            owner: 7,
            at: at(100.0),
        };
        let up = |y| Out::Move { hold, at: at(y) };
        app.grip(vec![begin, up(95.0), up(80.0), Out::End { hold }], 10.0);
        let turned = stands(&mut app);
        assert!((turned - rest - 0.2).abs() < 1e-6, "{rest} to {turned}");
        app.locking = None;
        // One that is called off comes back.
        app.grip(vec![begin, up(60.0)], 20.0);
        assert!(stands(&mut app) > turned + 0.3);
        app.grip(vec![Out::Cancel { hold }], 30.0);
        assert_eq!(stands(&mut app), turned);

        // The wheel, a view's stroke, a stroke called off, a key.
        let turn = |to| Action::Turn {
            id: 7,
            command: param.to(to),
        };
        app.act(vec![turn(0.5), turn(0.6)], 40.0);
        app.rest();
        let stroke = |to| Action::Stroke {
            key: 3,
            command: Command::Batch(vec![param.to(to)]),
        };
        app.act(vec![stroke(0.2), stroke(0.3), Action::StrokeEnd(3)], 50.0);
        assert!((stands(&mut app) - 0.3).abs() < 1e-6);
        app.act(vec![stroke(0.9), Action::StrokeCancel(3)], 60.0);
        assert!((stands(&mut app) - 0.3).abs() < 1e-6);
        app.act(vec![Action::Edit(param.unset())], 70.0);
        assert_eq!(stands(&mut app), rest);
        assert_eq!(was(&app), before);
        assert!(!app.session.history().can_undo());

        // Each was one step of the pedals'.
        let steps = [0.3, 0.6, turned, rest];
        for want in steps {
            assert!(app.insert.session().undo(Actor::User).unwrap());
            assert!((stands(&mut app) - want).abs() < 1e-6, "{want}");
        }
    }

    /// The pedals go where the beat effects are, but stay on their channel
    /// while those are on the master; a turned pedal reaches the engine as a
    /// value, not a new graph; without a pedal the set is as it was.
    #[test]
    fn mx1_insert_the_pedals_follow_the_beat_effects_channel() {
        let mut app = App::new(Project::factory());
        app.select_take(SampleRef {
            hash: "a0".repeat(32),
            name: "Take".to_owned(),
            bytes: 48,
        })
        .unwrap();
        let choose = |app: &mut App, id: &str, value: f32| {
            app.views.faces.sets(id, value);
            app.out.take();
            app.sync();
            (app.link.set().unwrap(), app.out.take())
        };
        let (bare, _) = choose(&mut app, "bfx_slot", 1.0);
        assert!(bare.insert.is_none());
        let add = Command::Topology(TopologyEdit::InsertBlock {
            chain: Chain::Master,
            index: 0,
            block: Block::new(FIRST, "confu.echo"),
        });
        app.act(vec![Action::Edit(add)], 0.0);
        // The head whose sound goes out to the pedal.
        let head = |app: &App, set: Slots| {
            let pedal = set.insert.unwrap().pedals[0].unwrap().1;
            let patch = app.link.patch().unwrap();
            let sent = (patch.cables.iter()).find(|c| c.1.0 == pedal && c.0.1 == "send_l");
            (set.strips.iter()).position(|&strip| strip == sent.map(|c| c.0.0))
        };
        // GB-1 is on the first channel, PL-1 on the second; 4 is the master.
        for (slot, channel) in [(1.0, 1), (4.0, 1), (0.0, 0), (4.0, 0), (1.0, 1)] {
            let (set, _) = choose(&mut app, "bfx_slot", slot);
            assert_eq!(head(&app, set), Some(channel), "slot {slot}");
        }
        let (set, _) = choose(&mut app, "sr_level", 0.5);
        let back = set.insert.unwrap().back as usize;
        let patch = app.link.patch().unwrap();
        assert_eq!(patch.modules[back].params["sr_level"], 0.5);
        let param = Param::of(app.insert.session().project(), FIRST, "intensity").unwrap();
        app.act(vec![Action::Edit(param.to(0.9))], 1.0);
        let (set, sent) = choose(&mut app, "sr_level", 0.5);
        let pedal = set.insert.unwrap().pedals[0].unwrap().1 as usize;
        let turned = param.value(app.insert.session().project());
        assert_eq!(
            app.link.patch().unwrap().modules[pedal].params["intensity"],
            turned
        );
        assert!(!sent.is_empty());
        assert!(!sent.iter().any(|m| matches!(m, crate::Message::Load(_))));
    }
}
