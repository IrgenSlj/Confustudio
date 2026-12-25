//! The pedals on MX-1's SEND / RETURN: a document of their own, apart from
//! the song. Its blocks are numbered from [`FIRST`], where no song has any, so
//! that an edit says by its number whose it is, and one that went astray
//! would be refused.

use confu_session::{Actor, Session, SessionError};
use confu_song::{BlockId, Chain, Command, Project, TopologyEdit};

use super::App;
use crate::control::Control;

/// The first number of a pedal's block.
pub(crate) const FIRST: BlockId = 1 << 31;

/// The pedals' document, once they have been in hand.
#[derive(Default)]
pub(super) struct Insert(Option<Box<Session>>);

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

/// A document whose master chain is empty.
fn empty() -> Project {
    let mut project = Project::factory();
    let on = project.topology().chain(Chain::Master).unwrap_or_default();
    let gone = (on.iter())
        .map(|block| Command::Topology(TopologyEdit::RemoveBlock(block.id)))
        .collect();
    // The factory's own pedal can always go.
    Command::Batch(gone).apply(&mut project).ok();
    project
}

impl Insert {
    pub fn session(&mut self) -> &mut Session {
        self.0
            .get_or_insert_with(|| Box::new(Session::new(empty())))
    }

    /// Ends `gesture`, if it is on a pedal.
    pub fn end(&mut self, gesture: u64) {
        if let Some(session) = &mut self.0 {
            session.end(Actor::User, gesture);
        }
    }

    /// Calls `gesture` off, if it is on a pedal.
    pub fn cancel(&mut self, gesture: u64) -> Result<bool, SessionError> {
        (self.0.as_mut()).map_or(Ok(false), |session| session.cancel(Actor::User, gesture))
    }

    pub fn expire(&mut self, now_ms: f64) {
        if let Some(session) = &mut self.0 {
            session.expire(now_ms);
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
    use confu_song::Block;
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
        app.grip(
            vec![begin, up(95.0), up(80.0), Out::End { hold }],
            10.0,
        );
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
}
