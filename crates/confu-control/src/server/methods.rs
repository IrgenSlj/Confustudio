//! The dispatcher registry. MCP reads the same grants as the native transport.

use crate::Scopes;

/// A method: who may call it and what it does.
pub(super) struct Method {
    pub(super) name: &'static str,
    pub(super) scopes: Scopes,
    pub(super) mutates: bool,
    pub(super) doc: &'static str,
}

const fn method(name: &'static str, scopes: Scopes, mutates: bool, doc: &'static str) -> Method {
    Method {
        name,
        scopes,
        mutates,
        doc,
    }
}

pub(super) const METHODS: [Method; 27] = [
    method(
        "session.hello",
        Scopes::NONE,
        false,
        "The protocol and registry versions, the session, its revision, the caller's scopes \
         and the limits. A connection says hello first; `client` names it in the log.",
    ),
    method(
        "methods",
        Scopes::READ,
        false,
        "The methods this caller may use.",
    ),
    method(
        "commands",
        Scopes::READ,
        false,
        "The command registry: every command, or those that answer to `query`, everyday words \
         such as `bpm` too, best first, or the one called `name`; the last two with their schemas.",
    ),
    method(
        "doc.look",
        Scopes::READ,
        false,
        "A page of `text` in plain words, names in place of IDs: the song, its tracks and its \
         sections; every hit and note of `pattern`; or what can be set on `track`, with what \
         turning it up does.",
    ),
    method(
        "doc.hits",
        Scopes::EDIT,
        true,
        "Does `changes` to what tracks play in `pattern`, all or none, one undo step. Each names \
         a `track` and what to `do`: set, add or remove `steps`, clear, thin, or move all `by` \
         steps later or earlier or semitones higher or lower. `text` says what was and what is. \
         With `expectedRevision`, only at that revision.",
    ),
    method(
        "doc.sound",
        Scopes::EDIT,
        true,
        "Does `changes` to controls, all or none, one undo step. Each names a `track`, or a \
         group, a return, `Master` or `Song`, a `control`, and the value `to` give it, a change \
         `by` some, or a `turn` up or down. Answers as `doc.hits`.",
    ),
    method(
        "doc.add",
        Scopes::EDIT,
        true,
        "Adds `what`: an instrument, on a new track called `name`, or an effect, last on `track`, \
         a group or `Master`. Answers as `doc.hits`.",
    ),
    method(
        "doc.arrange",
        Scopes::EDIT,
        true,
        "Moves, copies or removes a `section` of the song, `before` or `after` another, or gives \
         it `bars`. Answers as `doc.hits`.",
    ),
    method(
        "doc.outline",
        Scopes::READ,
        false,
        "The project at a glance: songs, tracks and routing in their saved form, and each \
         pattern's `steps` by track ID, `x` played and `.` not, with the params its `curves` \
         draw by block. Each track also has its `mixer`: the `block` and how the IDs of its \
         `controls` there start, as `ch3_`. No settings: `doc.controls` lists a block's.",
    ),
    method(
        "doc.inspect",
        Scopes::READ,
        false,
        "The project in its saved form, or the part of it at the dotted `path`.",
    ),
    method(
        "doc.controls",
        Scopes::READ,
        false,
        "What can be set on `block`, with the `value` each control stands at, or on any block of \
         `module`: ranges, units and choices; with `query`, those whose ID or name holds every \
         word. `more` counts those left out; `presets` names the sounds `doc.preset` takes.",
    ),
    method(
        "doc.moves",
        Scopes::READ,
        false,
        "What moves the control `param` of `block`: its own `value`; what `set`s it instead, \
         strongest first (`steps` that lock it, the curve of a `section` or a `pattern`, \
         `over` as `setCurve` takes it, a `scene` on the fader); and the modulators `added` to that.",
    ),
    method(
        "doc.preview",
        Scopes::READ,
        false,
        "Preview a command or batch, or resolve a named hit into a batch without applying it.",
    ),
    method(
        "doc.execute",
        Scopes::EDIT,
        true,
        "Applies `command` to the project at `expectedRevision`. `moved` in the answer \
         names each control it set that steps or curves move elsewhere. With `gesture` \
         (`id`, `phase`: begin, update, end or cancel), a run of values is one undo step \
         that holds its target until it ends or 2 s pass without a value; only `begin` \
         checks the revision.",
    ),
    method(
        "doc.batch",
        Scopes::EDIT,
        true,
        "Applies `commands` to the project at `expectedRevision`: all or none, one undo step, \
         logged with `label`.",
    ),
    method(
        "doc.preset",
        Scopes::EDIT,
        true,
        "Gives each of `blocks` the sound `name` that comes with its module, as the kit \
         `909`, at `expectedRevision`: every control set to it or back to its default, one \
         undo step. `doc.controls` lists the names as `presets`.",
    ),
    method(
        "doc.load",
        Scopes::EDIT,
        true,
        "Has `track` play `recording`, one the song has by its number or one as `import` gave \
         it, at `expectedRevision`: over its keys, on `pad`, or cut at the frames `starts` into \
         pads from 0 up. The track becomes a sampler, and with pads a kit, whose steps' notes \
         are pads. Cut again, a pad that steps play keeps its number.",
    ),
    method(
        "doc.undo",
        Scopes::EDIT,
        true,
        "Undoes the newest step, if the project is at `expectedRevision`; without it, the \
         caller's own newest edit, if no other change followed it.",
    ),
    method(
        "doc.redo",
        Scopes::EDIT,
        true,
        "Redoes the newest undone step, if the project is at `expectedRevision`.",
    ),
    method(
        "doc.log",
        Scopes::READ,
        false,
        "The changes after revision `since`: who made each and the commands it applied.",
    ),
    method(
        "render",
        Scopes::RENDER.with(Scopes::FILES_WRITE),
        false,
        "Starts a job that renders a song from its first pattern to a WAV file at `path`, \
         inside the granted root.",
    ),
    method(
        "export",
        Scopes::RENDER.with(Scopes::FILES_WRITE),
        false,
        "Starts a job that renders a song from its first row to its end, with a tail of `tail` \
         seconds, to a WAV file at `path`, inside the granted root; with `stems`, also each \
         channel, group and return to a WAV file in the new folder `<path> stems` beside it.",
    ),
    method(
        "analyze",
        Scopes::RENDER,
        false,
        "Starts a job that renders `seconds` of a song and measures its loudness and its peaks.",
    ),
    method(
        "import",
        Scopes::RENDER.with(Scopes::ASSETS_IMPORT),
        false,
        "Starts a job that reads the WAV file at `path`, inside the granted root, as the \
         `recording` that `doc.load` takes, and finds where to cut it: `starts` at its `hits`, \
         an amount from 0, the strongest, to 1, all; or in `equal` parts.",
    ),
    method("jobs.list", Scopes::RENDER, false, "Every job still kept."),
    method("jobs.get", Scopes::RENDER, false, "The job called `job`."),
    method(
        "jobs.cancel",
        Scopes::RENDER,
        false,
        "Cancels the job called `job`: a queued one at once, a running one at its next check.",
    ),
];

pub(crate) fn required(method: &str) -> Scopes {
    METHODS
        .iter()
        .find(|m| m.name == method)
        .expect("registered tool method")
        .scopes
}
