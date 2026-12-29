//! Fuzzing (G2): the song reader, the command parser and the protocol
//! decoder take hostile text without panicking, and what they accept
//! holds its invariants.
//!
//! Each case mutates a real seed: text edits (cut, insert, repeat) or
//! grafts on the parsed tree (replace, drop or add a node, with boundary
//! numbers, odd strings and deep nesting). Proptest shrinks a failure to
//! its smallest edit list. `PROPTEST_CASES=100000` runs a long campaign.

use std::path::PathBuf;
use std::sync::OnceLock;

use confu_control::{Caller, Connection, Scopes, Server, mcp};
use confu_json::Value;
use confu_session::{Actor, Session};
use confu_song::{Command, Cue, Project, compile};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn read(path: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Saves of the current format and older ones, the first the richest.
pub(crate) fn songs() -> &'static [String] {
    static SONGS: OnceLock<Vec<String>> = OnceLock::new();
    SONGS.get_or_init(|| {
        [
            "tests/project/rich.json",
            "tests/project/v19.json",
            "tests/project/v18.json",
            "tests/legacy/songs/v3-rich.json",
            "tests/legacy/songs/v10-rich.json",
            "tests/legacy/songs/v15-sampler.json",
            "tests/legacy/songs/v17-rich.json",
        ]
        .map(read)
        .into()
    })
}

/// One command of every type.
pub(crate) fn commands() -> &'static [String] {
    static COMMANDS: OnceLock<Vec<String>> = OnceLock::new();
    COMMANDS.get_or_init(|| {
        read("tests/protocol/commands.jsonl")
            .lines()
            .map(str::to_string)
            .collect()
    })
}

/// Control requests from the conformance file, then MCP requests.
fn requests() -> &'static (Vec<String>, Vec<String>) {
    static REQUESTS: OnceLock<(Vec<String>, Vec<String>)> = OnceLock::new();
    REQUESTS.get_or_init(|| {
        let control = read("tests/control/basics.jsonl")
            .lines()
            .map(|line| {
                let case = confu_json::parse(line).unwrap();
                case.get("send").unwrap().to_string()
            })
            .collect();
        let meta = format!(
            r#""_meta":{{"io.modelcontextprotocol/protocolVersion":"{}","io.modelcontextprotocol/clientCapabilities":{{"extensions":{{"io.modelcontextprotocol/tasks":{{}}}}}}}}"#,
            mcp::VERSION
        );
        let mcp = [
            ("server/discover", String::new()),
            ("tools/list", String::new()),
            ("tools/call", r#","name":"inspect","arguments":{"path":"songs.0.tempo"}"#.into()),
            ("tools/call", r#","name":"find","arguments":{"query":"tempo"}"#.into()),
            ("tools/call", r#","name":"look","arguments":{"track":"Bass","pattern":"A1"}"#.into()),
            ("tools/call", r#","name":"hits","arguments":{"section":"1 A1","changes":[{"track":"Hat","do":"set","steps":"1 3 5 (soft 3; hard 5)"},{"track":"Kick","do":"soft"}]}"#.into()),
            ("tools/call", r#","name":"hits","arguments":{"pattern":"1","changes":[{"track":"Bass","do":"set","steps":"1 A1, 5 C2+E2"},{"track":"Kick","do":"later","by":3}]}"#.into()),
            ("tools/call", r#","name":"sound","arguments":{"changes":[{"track":"Bass","control":"Cutoff","by":"-20%"},{"track":"Bass","control":"Volume","turn":"up a lot"}]}"#.into()),
            ("tools/call", r#","name":"add","arguments":{"what":"Reverb","track":"Bass"}"#.into()),
            ("tools/call", r#","name":"add","arguments":{"what":"Strings","name":"Pad"}"#.into()),
            ("tools/call", r#","name":"arrange","arguments":{"section":"1","do":"copy","after":"1","bars":4}"#.into()),
            ("tools/call", r#","name":"propose","arguments":{"commands":[{"type":"setSwing","song":0,"swing":0.2}]}"#.into()),
            ("tools/call", r#","name":"apply","arguments":{"expectedRevision":0,"commands":[{"type":"setTempo","song":0,"tempo":99}],"label":"faster"}"#.into()),
            ("tools/call", r#","name":"render","arguments":{"path":"a.wav"}"#.into()),
            ("tasks/get", r#","taskId":"j-1""#.into()),
            ("tasks/cancel", r#","taskId":"j-1""#.into()),
        ]
        .iter()
        .enumerate()
        .map(|(id, (method, rest))| {
            format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{{{meta}{rest}}}}}"#)
        })
        .chain([r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":6}}"#.to_string()])
        .collect();
        (control, mcp)
    })
}

/// An edit to a seed's text, at a position taken modulo its length.
#[derive(Clone, Debug)]
enum Splice {
    Cut(usize, usize),
    Insert(usize, String),
    Repeat(usize, usize),
}

/// An edit to a seed's tree: the walk picks a child at each level, modulo
/// its count, and stops at a leaf.
#[derive(Clone, Debug)]
enum Graft {
    Set(Vec<usize>, Value),
    Drop(Vec<usize>, usize),
    Add(Vec<usize>, String, Value),
}

/// A seed as it is, or mutated.
#[derive(Clone, Debug)]
enum Mutation {
    Text(Vec<Splice>),
    Tree(Vec<Graft>),
}

/// A request sequence passes some lines as they are, so the ones mutated
/// meet a session in many states.
fn maybe_mutation() -> impl Strategy<Value = Mutation> {
    prop_oneof![1 => Just(Mutation::Text(Vec::new())), 2 => mutation()]
}

fn splice(text: &str, edits: &[Splice]) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    for edit in edits {
        let n = chars.len();
        match edit {
            Splice::Cut(at, len) => {
                let at = at % (n + 1);
                chars.drain(at..(at + len).min(n));
            }
            Splice::Insert(at, text) => {
                let at = at % (n + 1);
                chars.splice(at..at, text.chars());
            }
            Splice::Repeat(at, len) => {
                let at = at % (n + 1);
                let end = (at + len).min(n);
                let part = chars[at..end].to_vec();
                chars.splice(end..end, part);
            }
        }
    }
    chars.into_iter().collect()
}

fn walk<'a>(value: &'a mut Value, path: &[usize]) -> &'a mut Value {
    let Some((&step, rest)) = path.split_first() else {
        return value;
    };
    let n = match &*value {
        Value::Array(items) => items.len(),
        Value::Object(fields) => fields.len(),
        _ => 0,
    };
    if n == 0 {
        return value;
    }
    match value {
        Value::Array(items) => walk(&mut items[step % n], rest),
        Value::Object(fields) => walk(&mut fields[step % n].1, rest),
        _ => unreachable!("only a container has children"),
    }
}

fn graft(text: &str, edits: &[Graft]) -> String {
    let Ok(mut root) = confu_json::parse(text) else {
        return text.to_string();
    };
    for edit in edits {
        match edit {
            Graft::Set(path, with) => *walk(&mut root, path) = with.clone(),
            Graft::Drop(path, k) => match walk(&mut root, path) {
                Value::Array(items) if !items.is_empty() => drop(items.remove(k % items.len())),
                Value::Object(fields) if !fields.is_empty() => {
                    drop(fields.remove(k % fields.len()))
                }
                _ => {}
            },
            Graft::Add(path, key, with) => match walk(&mut root, path) {
                Value::Array(items) => items.push(with.clone()),
                Value::Object(fields) => fields.push((key.clone(), with.clone())),
                _ => {}
            },
        }
    }
    root.to_string()
}

fn mutate(text: &str, mutation: &Mutation) -> String {
    match mutation {
        Mutation::Text(edits) => splice(text, edits),
        Mutation::Tree(edits) => graft(text, edits),
    }
}

/// Numbers at the edges the schema draws: channel, input and ID ranges,
/// integer limits and the largest doubles.
const NUMBERS: &[f64] = &[
    -1.0,
    -0.0,
    0.0,
    0.5,
    1.0,
    2.0,
    15.0,
    16.0,
    17.0,
    32.0,
    33.0,
    64.0,
    127.0,
    128.0,
    255.0,
    256.0,
    1000.0,
    65535.0,
    65536.0,
    4294967295.0,
    4294967296.0,
    9007199254740993.0,
    1e300,
    -1e300,
    1e-300,
];

const KEYS: &[&str] = &[
    "type",
    "id",
    "song",
    "songs",
    "track",
    "tracks",
    "pattern",
    "patterns",
    "block",
    "blocks",
    "tempo",
    "version",
    "minReader",
    "command",
    "commands",
    "method",
    "params",
    "input",
    "channel",
    "name",
    "path",
    "steps",
    "extensions",
    "expectedRevision",
    "jsonrpc",
    "arguments",
    "stray",
];

fn deep(levels: usize) -> Value {
    (0..levels).fold(Value::Null, |inner, _| Value::Array(vec![inner]))
}

fn value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        prop::sample::select(NUMBERS).prop_map(Value::Number),
        any::<f64>()
            .prop_filter("JSON numbers are finite", |x| x.is_finite())
            .prop_map(Value::Number),
        prop::sample::select(KEYS).prop_map(|k| Value::String(k.to_string())),
        "\\PC{0,12}".prop_map(Value::String),
        (1usize..80).prop_map(deep),
    ];
    leaf.prop_recursive(2, 8, 3, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..3).prop_map(Value::Array),
            prop::collection::vec((key(), inner), 0..3).prop_map(Value::Object),
        ]
    })
}

fn key() -> impl Strategy<Value = String> {
    prop_oneof![
        prop::sample::select(KEYS).prop_map(str::to_string),
        "[a-zA-Z]{1,8}"
    ]
}

fn mutation() -> impl Strategy<Value = Mutation> {
    let at = || 0usize..20_000;
    let splice = prop_oneof![
        (at(), 1usize..24).prop_map(|(a, n)| Splice::Cut(a, n)),
        (at(), "[\\[\\]{}\":,0-9a-z.eE+\\-\\\\ \u{e9}\u{1f600}]{1,8}")
            .prop_map(|(a, s)| Splice::Insert(a, s)),
        (at(), 1usize..64).prop_map(|(a, n)| Splice::Repeat(a, n)),
    ];
    let path = || prop::collection::vec(any::<usize>(), 0..8);
    let graft = prop_oneof![
        (path(), value()).prop_map(|(p, v)| Graft::Set(p, v)),
        (path(), any::<usize>()).prop_map(|(p, k)| Graft::Drop(p, k)),
        (path(), key(), value()).prop_map(|(p, k, v)| Graft::Add(p, k, v)),
    ];
    prop_oneof![
        prop::collection::vec(splice, 1..4).prop_map(Mutation::Text),
        prop::collection::vec(graft, 1..4).prop_map(Mutation::Tree),
    ]
}

/// A song the reader accepts validates, reads back equal to itself and
/// compiles.
fn song_holds(text: &str) -> Result<(), TestCaseError> {
    if let Ok(value) = confu_json::parse(text) {
        let again = confu_json::parse(&value.to_string());
        prop_assert_eq!(again.as_ref(), Ok(&value));
    }
    if let Ok(project) = confu_legacy::open(text) {
        prop_assert_eq!(project.validate(), Ok(()));
        compile(&project, Cue::first(&project));
    }
    Ok(())
}

/// A command the parser accepts writes back to itself; applied, it keeps
/// the song valid and its inverse restores it; refused, it changes nothing.
fn command_holds(text: &str, song: &Project) -> Result<(), TestCaseError> {
    let Ok(value) = confu_json::parse(text) else {
        return Ok(());
    };
    let Ok(command) = Command::from_value(&value) else {
        return Ok(());
    };
    let again = Command::from_value(&command.to_value());
    prop_assert_eq!(again.as_ref(), Ok(&command));
    let mut edited = song.clone();
    match command.apply(&mut edited) {
        Ok(inverse) => {
            prop_assert_eq!(edited.validate(), Ok(()));
            inverse.apply(&mut edited).expect("an inverse applies");
            prop_assert!(&edited == song, "{text}: its inverse restores the song");
        }
        Err(_) => prop_assert!(&edited == song, "{text}: a refusal changes nothing"),
    }
    Ok(())
}

fn server() -> Server {
    let mut n = 0;
    let ids = Box::new(move || {
        n += 1;
        format!("j-{n}")
    });
    Server::new(Session::new(Project::factory()), "s-1".to_string(), ids)
}

fn caller() -> Caller {
    Caller {
        actor: Actor::Client(1),
        name: "fuzz".to_string(),
        scopes: Scopes::ALL,
    }
}

/// One JSON object on one line, of the given protocol.
fn reply_holds(line: &str, rpc: bool) -> Result<(), TestCaseError> {
    prop_assert!(!line.contains('\n'), "one line: {line}");
    let reply = confu_json::parse(line).map_err(|e| TestCaseError::fail(format!("{e}: {line}")))?;
    if rpc {
        prop_assert_eq!(reply.get("jsonrpc").and_then(Value::as_str), Some("2.0"));
        prop_assert!(reply.get("result").is_some() != reply.get("error").is_some());
    } else {
        prop_assert!(matches!(reply.get("ok"), Some(Value::Bool(_))), "{line}");
    }
    Ok(())
}

proptest! {
    #[test]
    fn pattern_g2_fuzz_the_song_reader(seed in 0usize..7, m in mutation()) {
        song_holds(&mutate(&songs()[seed], &m))?;
    }

    #[test]
    fn pattern_g2_fuzz_the_command_parser(seed in any::<prop::sample::Index>(), m in mutation()) {
        static SONG: OnceLock<Project> = OnceLock::new();
        let song = SONG.get_or_init(|| Project::from_json(&songs()[0]).unwrap());
        let seed = seed.get(commands());
        command_holds(&mutate(seed, &m), song)?;
    }

    #[test]
    fn pattern_g2_fuzz_the_protocol_decoder(
        lines in prop::collection::vec((any::<prop::sample::Index>(), maybe_mutation()), 1..8),
    ) {
        let (control, _) = requests();
        let mut s = server();
        let mut c = Connection::new(caller());
        s.handle(&mut c, &control[1], 0.0);
        for (seed, m) in &lines {
            let line = mutate(seed.get::<String>(control), m);
            reply_holds(&s.handle(&mut c, &line, 0.0), false)?;
        }
        prop_assert_eq!(s.session().project().validate(), Ok(()));
    }

    #[test]
    fn pattern_g2_fuzz_the_mcp_decoder(
        lines in prop::collection::vec((any::<prop::sample::Index>(), maybe_mutation()), 1..8),
    ) {
        let (_, requests) = requests();
        let mut s = server();
        let caller = caller();
        for (seed, m) in &lines {
            let line = mutate(seed.get::<String>(requests), m);
            if let mcp::Outcome::Reply(reply) = mcp::handle(&mut s, &caller, &line, 0.0) {
                reply_holds(&reply, true)?;
            }
        }
        prop_assert_eq!(s.session().project().validate(), Ok(()));
    }
}
