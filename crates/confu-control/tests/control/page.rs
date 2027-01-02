//! The song a person has open in their own window: what a hand does there
//! stays, and an agent's change counts once the window has taken it.

use core::cell::{Cell, RefCell};

use confu_control::mcp::{Adapter, Outcome, Page, Persistence, Set};
use confu_control::{Caller, Scopes, Server};
use confu_json::Value;
use confu_session::Actor;
use confu_song::{Command, Project};

use crate::server::server_with;

/// A window with the trailer open.
struct Window {
    song: RefCell<Project>,
    /// Why it answers nothing, or takes nothing.
    away: Cell<Option<&'static str>>,
    busy: Cell<Option<&'static str>>,
    taken: Cell<usize>,
    plays: Cell<bool>,
    says: RefCell<String>,
}

impl Page for Window {
    fn song(&self) -> Result<Project, String> {
        match self.away.get() {
            Some(why) => Err(why.into()),
            None => Ok(self.song.borrow().clone()),
        }
    }

    fn take(&self, song: &Project) -> Result<(), String> {
        if let Some(why) = self.busy.get() {
            return Err(why.into());
        }
        self.taken.set(self.taken.get() + 1);
        *self.song.borrow_mut() = song.clone();
        Ok(())
    }

    fn play(&self, on: bool) -> Result<bool, String> {
        Ok(self.plays.replace(on) != on)
    }

    fn say(&self, text: &str, console: Option<&str>) -> Result<(), String> {
        if console.is_some_and(|name| name != "MIXER") {
            return Err("The window has GROOVER, MIXER.".into());
        }
        let console = console.unwrap_or("all");
        self.says.replace(format!("{console}: {text}"));
        Ok(())
    }
}

impl Window {
    fn new() -> Self {
        Self {
            song: RefCell::new(Project::trailer()),
            away: Cell::new(None),
            busy: Cell::new(None),
            taken: Cell::new(0),
            plays: Cell::new(false),
            says: RefCell::default(),
        }
    }

    /// A hand in the window sets the tempo.
    fn hand(&self, bpm: f32) {
        let mut project = self.song.borrow_mut();
        let song = project.songs()[0].id.0;
        let tempo = format!(r#"{{"type":"setTempo","song":{song},"tempo":{bpm}}}"#);
        let command = Command::from_value(&confu_json::parse(&tempo).unwrap()).unwrap();
        command.apply(&mut project).unwrap();
    }

    /// What the agent's `method` answers.
    fn ask(&self, server: &mut Server, scopes: Scopes, method: &str, rest: &str) -> Value {
        let adapter = Adapter {
            persistence: Persistence::Window,
            tools: Set::Full,
            page: Some(self),
            ..Adapter::default()
        };
        let caller = Caller {
            actor: Actor::Client(1),
            name: "agent".into(),
            scopes,
        };
        let line = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"{method}","params":{{"_meta":{{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}{rest}}}}}"#
        );
        match adapter.handle(server, &caller, &line, 0.0) {
            Outcome::Reply(reply) => confu_json::parse(&reply).unwrap(),
            other => panic!("{other:?}"),
        }
    }

    /// The text `tool` answers with, and whether it is a refusal.
    fn call(&self, server: &mut Server, tool: &str, arguments: &str) -> (String, bool) {
        self.called(server, Scopes::ALL, tool, arguments)
    }

    fn called(
        &self,
        server: &mut Server,
        scopes: Scopes,
        tool: &str,
        arguments: &str,
    ) -> (String, bool) {
        let rest = format!(r#","name":"{tool}","arguments":{arguments}"#);
        let reply = self.ask(server, scopes, "tools/call", &rest);
        let result = reply.get("result").unwrap_or_else(|| panic!("{reply}"));
        let Some(Value::Array(content)) = result.get("content") else {
            panic!("{reply}")
        };
        let text = content[0].get("text").and_then(Value::as_str).unwrap();
        (text.to_owned(), result.get("isError").is_some())
    }
}

const KICK: &str = r#"{"pattern":"Groove","changes":[{"track":"Kick","do":"set","steps":"1 9"}]}"#;

#[test]
fn each_call_starts_from_the_song_as_the_hands_left_it() {
    let (window, mut server) = (Window::new(), server_with(Project::factory()));
    let (page, _) = window.call(&mut server, "look", "{}");
    assert!(page.contains("Groove"), "the window's song: {page}");
    window.hand(97.0);
    let (said, refused) = window.call(&mut server, "hits", KICK);
    assert!(!refused, "{said}");
    assert_eq!(window.taken.get(), 1);
    assert!(*window.song.borrow() == *server.session().project());
    let (page, _) = window.call(&mut server, "look", "{}");
    assert!(page.contains("97"), "the hand's tempo stays: {page}");
    assert_eq!(window.taken.get(), 1, "reading puts nothing back");
}

#[test]
fn a_change_the_window_does_not_take_is_none() {
    let (window, mut server) = (Window::new(), server_with(Project::factory()));
    let before = window.song.borrow().clone();
    window.busy.set(Some("A hand changed the song meanwhile."));
    let (said, refused) = window.call(&mut server, "hits", KICK);
    assert!(
        refused && said.contains("A hand changed the song"),
        "{said}"
    );
    assert!(*server.session().project() == before && *window.song.borrow() == before);

    // Nor is it remembered as made: the same request may come again.
    let read = window
        .call(&mut server, "inspect", r#"{"path":"songs.0.id"}"#)
        .0;
    let read = confu_json::parse(&read).unwrap();
    let field = |key: &str| read.get(key).unwrap().to_string();
    let edit = format!(
        r#"{{"expectedRevision":{},"commands":[{{"type":"setTempo","song":{},"tempo":99}}],"requestKey":"k","retryToken":{}}}"#,
        field("revision"),
        field("value"),
        field("retryToken"),
    );
    assert!(window.call(&mut server, "apply", &edit).1);
    window.busy.set(None);
    let revision = server.session().rev().to_string();
    let edit = edit.replacen(&field("revision"), &revision, 1);
    let (said, refused) = window.call(&mut server, "apply", &edit);
    assert!(!refused, "{said}");
    assert_eq!(window.taken.get(), 1);
}

#[test]
fn undo_takes_back_only_the_agents_own_change() {
    let (window, mut server) = (Window::new(), server_with(Project::factory()));
    let before = window.song.borrow().clone();
    window.call(&mut server, "hits", KICK);
    let (said, refused) = window.call(&mut server, "undo", "{}");
    assert!(!refused && *window.song.borrow() == before, "{said}");
    window.call(&mut server, "hits", KICK);
    window.hand(97.0);
    let kept = window.song.borrow().clone();
    let (said, refused) = window.call(&mut server, "undo", "{}");
    assert!(refused && said.contains("not yours"), "{said}");
    assert!(*window.song.borrow() == kept);
}

#[test]
fn without_a_window_every_tool_says_what_to_do() {
    let (window, mut server) = (Window::new(), server_with(Project::factory()));
    window.away.set(Some("Ask them to open the page."));
    for (tool, arguments) in [("look", "{}"), ("hits", KICK), ("undo", "{}")] {
        let (said, refused) = window.call(&mut server, tool, arguments);
        assert!(refused && said.contains("open the page"), "{tool}: {said}");
    }
    assert!(*server.session().project() == Project::factory());
}

#[test]
fn play_and_stop_are_there_with_a_window_and_the_right_to_edit() {
    let (window, mut server) = (Window::new(), server_with(Project::factory()));
    let listed = window.ask(&mut server, Scopes::ALL, "tools/list", "");
    assert!(listed.to_string().contains(r#""name":"play""#));
    let found = window.ask(&mut server, Scopes::ALL, "server/discover", "");
    assert!(found.to_string().contains("only when they ask"), "{found}");
    let mut ask = |scopes, does: &str| {
        let arguments = format!(r#"{{"do":"{does}"}}"#);
        window.called(&mut server, scopes, "play", &arguments)
    };
    assert_eq!(ask(Scopes::ALL, "play"), ("It plays.".into(), false));
    assert_eq!(ask(Scopes::ALL, "play").0, "It was playing already.");
    assert_eq!(ask(Scopes::ALL, "stop").0, "It has stopped.");
    assert_eq!(ask(Scopes::ALL, "stop").0, "It was not playing.");
    assert_eq!(ask(Scopes::ALL, "louder").0, "`do`: `play` or `stop`.");
    let (said, refused) = ask(Scopes::READ, "play");
    assert!(refused && said.contains("edit"), "{said}");
    assert!(!window.plays.get());
    let nothing = window.called(&mut server, Scopes::ALL, "play", "{}");
    assert_eq!(nothing, ("`do`: `play` or `stop`.".into(), true));
    let (said, _) = window.called(&mut server, Scopes::ALL, "play", r#"{"on":true}"#);
    assert!(said.ends_with("Its fields: `do`."), "{said}");
}

#[test]
fn studio_messages_agent_says_a_line_on_a_display() {
    let (window, mut server) = (Window::new(), server_with(Project::factory()));
    let listed = window.ask(&mut server, Scopes::ALL, "tools/list", "");
    assert!(listed.to_string().contains(r#""name":"say""#));
    let mut ask = |scopes, arguments: &str| window.called(&mut server, scopes, "say", arguments);
    let one = r#"{"text":" Now the bass ","console":"MIXER"}"#;
    let ran = ("It runs over the display.".to_owned(), false);
    assert_eq!(ask(Scopes::ALL, one), ran);
    assert_eq!(window.says.take(), "MIXER: Now the bass");
    assert_eq!(ask(Scopes::ALL, r#"{"text":"Your turn"}"#), ran);
    assert_eq!(window.says.take(), "all: Your turn");
    let long = format!(r#"{{"text":"{}"}}"#, "a".repeat(49));
    for wrong in ["{}", r#"{"text":"  "}"#, &long] {
        let (said, refused) = ask(Scopes::ALL, wrong);
        assert!(
            refused && said.contains("1 to 48 letters"),
            "{wrong}: {said}"
        );
    }
    let (said, refused) = ask(Scopes::ALL, r#"{"text":"Hi","console":"PLAYER 9"}"#);
    assert!(refused && said.contains("GROOVER, MIXER"), "{said}");
    let (said, refused) = ask(Scopes::READ, one);
    assert!(refused && said.contains("edit"), "{said}");
    assert_eq!(window.says.take(), "");
}

#[test]
fn a_recording_is_loaded_in_the_window_itself() {
    let (window, mut server) = (Window::new(), server_with(Project::factory()));
    for tool in ["import", "load"] {
        let (said, refused) = window.call(&mut server, tool, "{}");
        assert!(refused && said.contains("load a recording there"), "{said}");
    }
    let outline = window.call(&mut server, "outline", "{}").0;
    let outline = confu_json::parse(&outline).unwrap();
    let access = outline.get("access").unwrap();
    let words = |key: &str| access.get(key).unwrap().to_string();
    assert!(words("unavailable").contains("import") && words("unavailable").contains("load"));
    assert_eq!(words("persistence"), "\"window\"");
}
