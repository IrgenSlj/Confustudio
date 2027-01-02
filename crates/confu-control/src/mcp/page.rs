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
    /// Runs `text` over the dot display of `console`, as its tape names it,
    /// or of all of them.
    fn say(&self, text: &str, console: Option<&str>) -> Result<(), String>;
}

/// What a model reads after the plain tools' own words.
pub(super) const TOLD: &str = " The song is open in the person's own window: they hear each change at once, can undo it \
     there, and may change things between your calls. `play` starts and stops the music: use it only \
     when they ask for that. `say` runs a short line over a console's dot display, where their \
     eyes are while they play: what to listen for, whose turn it is, a word of encouragement. Not \
     what you changed, which they hear.";

/// The longest line for a display, in letters: about ten seconds of it.
const LINE: usize = 48;

/// The tools that only a window has.
pub(super) static TOOLS: [&Tool; 2] = [&PLAY, &SAY];

static PLAY: Tool = Tool {
    name: "play",
    title: "Play or stop",
    method: "play",
    doc: "Start or stop the music in the person's window. Only when they ask you to.",
    hints: (false, false, true),
    plain: true,
};

static SAY: Tool = Tool {
    name: "say",
    title: "Say a line",
    method: "say",
    doc: "Run a short line over a console's dot display in the person's window.",
    hints: (false, false, true),
    plain: true,
};

pub(super) fn definitions() -> [Value; 2] {
    let does = plain::word("What to do", &["play", "stop"]);
    let line = "The line, at most 48 letters: English letters, digits and common marks.";
    let console =
        "Whose display, as its tape names it: GROOVER, MIXER, PLAYER 2... All without it.";
    let said = alloc::vec![
        ("text", plain::text(line)),
        ("console", plain::text(console))
    ];
    [
        PLAY.described(closed(alloc::vec![("do", does)], &["do"])),
        SAY.described(closed(said, &["text"])),
    ]
}

fn away(why: String) -> Error {
    Error::new(Code::Disabled, why)
}

/// Calls the window's own `tool`.
pub(super) fn own(
    page: &dyn Page,
    tool: &str,
    caller: &Caller,
    arguments: &[(String, Value)],
) -> Result<Value, Error> {
    caller.may(tool, Scopes::EDIT)?;
    let text = if tool == SAY.name {
        say(page, arguments)?
    } else {
        play(page, arguments)?
    };
    Ok(object(alloc::vec![("text", Value::from(text))]))
}

/// Has a display of the window, or all, say a line.
fn say(page: &dyn Page, arguments: &[(String, Value)]) -> Result<&'static str, Error> {
    let p = Params::new(arguments, &["text", "console"])?;
    let text = p.string("text")?.unwrap_or_default().trim();
    if text.is_empty() || text.chars().count() > LINE {
        return Err(Error::params("text", "one line of 1 to 48 letters"));
    }
    page.say(text, p.string("console")?).map_err(away)?;
    Ok("It runs over the display.")
}

/// Has the window play or stop.
fn play(page: &dyn Page, arguments: &[(String, Value)]) -> Result<&'static str, Error> {
    let p = Params::new(arguments, &["do"])?;
    let on = match p.string("do")?.unwrap_or_default() {
        "play" => true,
        "stop" => false,
        _ => return Err(Error::params("do", "`play` or `stop`")),
    };
    Ok(match (page.play(on).map_err(away)?, on) {
        (true, true) => "It plays.",
        (true, false) => "It has stopped.",
        (false, true) => "It was playing already.",
        (false, false) => "It was not playing.",
    })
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
