//! A held scene's locks: every edit of one hold joins one gesture, so the
//! hold is one undo step.

use super::*;
use confu_session::Clip;
use confu_song::{Scene, Target};

impl App {
    /// Follows what A and B hold: another scene, or none, ends the hold's
    /// gesture, and the fingers that locked into it let go. Returns whether
    /// the hold changed.
    pub(super) fn follow(&mut self) -> bool {
        let project = self.session.project();
        let held = self.views.perform.scene(project).map(|(_, scene)| scene);
        if held == self.locking.map(|(scene, _)| scene) {
            return false;
        }
        if let Some((_, gesture)) = self.locking.take() {
            if self.grips.iter().any(|g| g.locks.is_some()) {
                self.views.wheel.swipe = 0.0;
            }
            self.grips.retain(|g| g.locks.is_none());
            self.session.end(Actor::User, gesture);
        }
        self.locking = held.map(|scene| (scene, self.next_gesture()));
        true
    }

    /// The hold's gesture, if `command` writes to the scene held.
    pub(super) fn joins(&mut self, command: &Command) -> Option<u64> {
        let (scene, gesture) = self.locking?;
        (command.target() == Some(Target::Scene(scene))).then(|| {
            self.views.perform.used();
            gesture
        })
    }

    /// Ends what the hold has locked so far as one undo step and returns
    /// the scene held; what it locks next is another step.
    fn settle_locks(&mut self) -> Option<usize> {
        let (scene, gesture) = self.locking?;
        self.views.perform.used();
        self.session.end(Actor::User, gesture);
        let next = self.next_gesture();
        for grip in self.grips.iter_mut().filter(|g| g.locks.is_some()) {
            grip.gesture = next;
        }
        self.locking = Some((scene, next));
        Some(scene)
    }

    /// Copies the held scene and says so; whether one is held.
    pub(super) fn copy_scene(&mut self, now_ms: f64) -> bool {
        let Some((scene, _)) = self.locking else {
            return false;
        };
        self.views.perform.used();
        self.session.copy_scene(scene);
        self.speaker.say(&Text::SceneCopied.with(scene + 1), now_ms);
        true
    }

    /// Pastes the scene copied over the held one, or else the clip where
    /// the selection points.
    pub(super) fn paste(&mut self, now_ms: f64) -> Result<bool, SessionError> {
        let Some(scene) = self.settle_locks() else {
            return self.session.paste(Actor::User, None, now_ms);
        };
        let command = match self.session.clip() {
            Some(Clip::Scene(copied)) => Command::SetScene {
                index: scene,
                scene: Box::new(self.session.project().fitting(copied)),
            },
            _ => return Ok(false),
        };
        self.session.apply(Actor::User, None, command, now_ms)
    }

    /// Empties the held scene, or else what is picked.
    pub(super) fn clear(&mut self, now_ms: f64) -> Result<bool, SessionError> {
        let Some(index) = self.settle_locks() else {
            return self.session.clear(Actor::User, now_ms);
        };
        let scene = Box::new(Scene::default());
        let command = Command::SetScene { index, scene };
        self.session.apply(Actor::User, None, command, now_ms)
    }

    /// Puts scene `index` on the end held, and says it; the hold goes on
    /// with it.
    pub(super) fn assign(&mut self, index: usize, now_ms: f64) -> Result<bool, SessionError> {
        let Some((end, _)) = self.views.perform.scene(self.session.project()) else {
            return Ok(false);
        };
        self.views.perform.used();
        self.speaker.say(&Text::SceneIs.with(index + 1), now_ms);
        let command = Command::AssignScene { end, index };
        self.session.apply(Actor::User, None, command, now_ms)
    }
}
