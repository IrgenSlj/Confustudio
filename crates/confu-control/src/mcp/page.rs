//! The song a person has open in their own window. The window owns it: each
//! call starts from the song as it stands there, and a change counts once
//! the window has taken it. What a hand did there is never written over.

use alloc::string::String;

use confu_json::Value;
use confu_song::Project;

use super::object;
use crate::envelope::Params;
use crate::tools::{Tool, closed, plain};
use crate::{Caller, Code, Error, Scopes, Server};

/// A window with a song open, as the host reaches it. Each error is a
/// sentence for the model.
pub trait Page {
    /// The song as the person has it now.
    fn song(&self) -> Result<Project, String>;
    /// Puts `song` in the place of the one [`Self::song`] gave last, as one
    /// undo step. Refused, with the person's own song still there, when that
    /// changed meanwhile.
    fn take(&self, song: &Project) -> Result<(), String>;
    /// Starts or stops the music. Returns whether that changed anything.
    fn play(&self, on: bool) -> Result<bool, String>;
}

/// What a model reads after the plain tools' own words.
pub(super) const TOLD: &str = " The song is open in the person's own window: they hear each change at once, can undo it \
     there, and may change things between your calls. `play` starts and stops the music: use it only \
     when they ask for that.";

/// The tool that only a window has.
pub(super) static PLAY: Tool = Tool {
    name: "play",
    title: "Play or stop",
    method: "play",
    doc: "Start or stop the music in the person's window. Only when they ask you to.",
    hints: (false, false, true),
    plain: true,
};

pub(super) fn definition() -> Value {
    let does = plain::word("What to do", &["play", "stop"]);
    PLAY.described(closed(alloc::vec![("do", does)], &["do"]))
}

fn away(why: String) -> Error {
    Error::new(Code::Disabled, why)
}

/// Has the window play or stop.
pub(super) fn play(
    page: &dyn Page,
    caller: &Caller,
    arguments: &[(String, Value)],
) -> Result<Value, Error> {
    caller.may(PLAY.name, Scopes::EDIT)?;
    let p = Params::new(arguments, &["do"])?;
    let on = match Params::need("do", p.string("do")?)? {
        "play" => true,
        "stop" => false,
        _ => return Err(Error::params("do", "`play` or `stop`")),
    };
    let text = match (page.play(on).map_err(away)?, on) {
        (true, true) => "It plays.",
        (true, false) => "It has stopped.",
        (false, true) => "It was playing already.",
        (false, false) => "It was not playing.",
    };
    Ok(object(alloc::vec![("text", Value::from(text))]))
}

/// Runs `edit` on the song as the window has it, and has the window take
/// what came of it. When it does not, nothing has changed here either.
pub(super) fn call(
    page: &dyn Page,
    server: &mut Server,
    caller: &Caller,
    arguments: &[(String, Value)],
    edit: impl FnOnce(&mut Server) -> Result<Value, Error>,
) -> Result<Value, Error> {
    let there = page.song().map_err(away)?;
    server.follow(&there);
    let revision = server.session().rev();
    let outcome = edit(server);
    if server.session().rev() == revision {
        return outcome;
    }
    if let Err(why) = page.take(server.session().project()) {
        server.follow(&there);
        let key = arguments.iter().find(|(name, _)| name == "requestKey");
        if let Some(key) = key.and_then(|(_, key)| key.as_str()) {
            server.forget(caller.actor, key);
        }
        return Err(away(why));
    }
    outcome
}
