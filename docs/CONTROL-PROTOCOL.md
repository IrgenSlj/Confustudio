# Control protocol

**Status:** built through jobs (mix renders) and the MCP adapter, served
on stdio by `confu serve` and `confu mcp`. Not yet built: request keys,
gestures and leases, `transport.*`, `watch`, the socket and `ui.*`.

How every caller changes a
CONFU session: touch, keys, MIDI, the CLI, tests, the
[assistant](#the-assistant) and outside agents. A session can build it
slice by slice ([Build order](#build-order)). Architecture:
[Platform](PLATFORM.md).

## Rules

1. **One registry.** Every caller reaches the same commands through the
   same validation, revision check and undo history. The UI has no private
   edit path.
2. **Nothing changes until everything is checked.** A rejected request
   leaves the document, the revision, the history and the engine as they
   were.
3. **Every edit names the revision it was made against.** A stale edit is
   rejected, never merged silently.
4. **One gesture, one undo step.** A drag, a held pad or a batch undoes as
   one step, and cancelling a gesture leaves no step.
5. **Long work runs as jobs.** A render or an export never blocks edits and
   never changes the document.
6. **Callers get only what they were granted.** No caller can widen its own
   scope.
7. **Tests and agents use the real input path.** Simulated pointers enter
   the same gesture code a finger does.

## Where it lives

| Piece | Crate | Notes |
| --- | --- | --- |
| Envelope, dispatcher, registry, validation, gestures, leases, jobs table, permissions | `confu-control` | `no_std` + `alloc`, no I/O, no clock: the host passes time in. |
| Command declarations | each session schema (`confu-song` for the song) | One declaration per command (see [Registry](#registry)). |
| History, revision | `confu-session` | Exact inverses already exist (`History::apply`). |
| Transports | `confu serve` and `confu mcp` (stdio, later a loopback socket), `confu-app` (in-page) | Framing and auth only; every transport calls the same dispatcher. |
| Semantic tree and pointer injection | `confu-surface` | `ui.*` methods. |

## Framing

- UTF-8 JSON, one message per line, `\n` terminated. No comments, no
  trailing commas, no duplicate keys, finite numbers only.
- Requests at most **1 MiB**, replies at most **8 MiB**. Larger data
  (audio, images, songs with media) moves by reference: an asset digest
  (`sha256:<hex>`) or a job artifact ID.
- Requests on one connection run in order. Watch events can arrive between
  replies.

## Envelope

Request:

```json
{"id": 7, "method": "doc.execute", "params": {...}}
```

- `id`: an integer or a string of at most 64 bytes, unique per connection
  while the request is open. The reply carries it back.
- `method`: one of [Methods](#methods).
- `params`: an object, required (may be `{}`).

Reply:

```json
{"id": 7, "ok": true, "result": {...}}
{"id": 7, "ok": false, "error": {"code": "stale_revision", "message": "...", "retry": "inspect", "details": {"currentRevision": 412}}}
```

Event (watch streams only):

```json
{"event": "revision", "watch": "w1", "seq": 18, "data": {...}}
```

## Errors

Every error has a stable `code`, a human `message`, a `retry` class and
optionally a dotted `path` to the bad field and `details`.

| `retry` | Meaning for the caller |
| --- | --- |
| `safe` | Nothing ran. Resending the same request is safe. |
| `inspect` | The state is not what the caller assumed. Read it before deciding. |
| `never` | The request is wrong. Change it. |

| Code | Retry | When |
| --- | --- | --- |
| `parse_error` | never | The line is not valid JSON, or breaks a framing rule. |
| `too_large` | never | The request exceeds a limit. `details.limit` says which. |
| `unknown_method` | never | No such method. |
| `invalid_params` | never | Missing, unknown or wrongly typed field. `path` points at it. |
| `unknown_command` | never | No such command in the registry. |
| `out_of_range` | never | A value outside its descriptor range. `details` has min, max and unit. |
| `not_found` | inspect | A track, block, pattern, asset or job that does not exist. |
| `disabled` | inspect | The command exists but cannot run now. `message` is its `disabledReason`. |
| `stale_revision` | inspect | `expectedRevision` is not the current revision. `details.currentRevision`. |
| `target_held` | inspect | A gesture lease from another caller holds the target. `details.holder`. |
| `busy` | safe | A queue is full. `details.retryAfterMs`. |
| `not_run` | safe | The deadline passed while the request was still queued. It was removed and did not run. |
| `unauthenticated` | never | The connection has not authenticated. |
| `forbidden` | never | The caller lacks the scope. `details.scope` names it. |
| `job_failed` | inspect | A job ended in failure. `details` carries the job state. |
| `cancelled` | inspect | A job or gesture was cancelled. |
| `internal` | inspect | A bug. The state is unchanged (rule 2 still holds), and the report goes to the log. |

There is no "outcome unknown" code: when a reply never arrives (a dropped
connection, a crashed client), the caller learns the outcome by idempotency
key or by reading the log ([Resending](#resending)).

`DocError` maps as follows: `Json` → `parse_error`, `Schema` →
`invalid_params` with its path, `UnknownVersion` → `invalid_params`, and
`Invalid` is split into `not_found` and `out_of_range` by giving `DocError`
those variants.

## Revisions

- A session's revision is a `u64` that grows by one with every applied
  change, including undo and redo. It never wraps and never repeats within
  a session.
- Opening or replacing the document starts a new `sessionId` (random, 128
  bits) and revision 0. Every reply that reads or changes the document
  carries `sessionId` and `revision`.
- **Every mutation must carry `expectedRevision`.** It is required, not
  optional. A request that omits it gets `invalid_params`.
- A mismatch returns `stale_revision`. The caller reads, rebases its intent
  and sends again. The UI does this without the user noticing: it holds one
  parsed snapshot per revision already.
- No-op edits (assigning the value already there) succeed, return
  `changed: false` and do not advance the revision.

## Gestures and leases

A gesture is a run of edits that the user experiences as one action: a
fader drag, a knob turn, a held pad that edits several steps, a scene
morph.

```json
{"method": "doc.execute", "params": {
  "expectedRevision": 412,
  "command": {"name": "track.param.set", "block": 3, "param": "cutoff", "value": 0.42},
  "gesture": {"id": "g-1f2", "phase": "begin"}
}}
```

- `phase` is `begin`, `update`, `end` or `cancel`.
- `begin` checks `expectedRevision`, records the target's value, opens an
  undo step and takes a **lease** on the command's target (the existing
  `Command::target`).
- `update` carries the gesture ID instead of a fresh revision check: the
  lease guarantees nobody else changed the target. Each update still
  advances the revision and reaches the engine at once. An `update` for
  an ID with no open gesture begins one.
- `end` closes the undo step, after applying its `command` if it carries
  one. A gesture that ends at its starting value leaves no step.
- A gesture keeps one target; a command for another one is refused, and
  so is a command without a target (routing, adding tracks).
- `cancel` restores the starting value and leaves no step.
- A lease expires **2 s** after the last update (a lost finger, a closed
  tab). Expiry behaves as `end`.
- Another caller's edit to a leased target gets `target_held`, with the
  holder's name in `details.holder`. Edits to other targets go through.
  The caller's own plain edit, or any undo or redo, closes the step, so
  the gesture's next value starts a new one. So an agent can work on the drums while a
  finger rides the bass filter, and neither overwrites the other.
- Callers without a natural end (a MIDI controller knob) send `update` and
  let the lease expire.
- Transport and performance gestures (play, note repeat, arpeggiator,
  crossfader in live use) are not document edits. They take no revision
  and leave no undo step.

## Registry

Each command is declared once in Rust. The declaration generates the
parser, the validator, the listing row, the permission scope and the
documentation. Parameters that set module values take their range, unit
and default from the module descriptor, so they cannot drift.

Listing row (`commands` method):

```json
{
  "name": "track.param.set",
  "label": "Set a module parameter",
  "group": "track",
  "params": {
    "block": {"type": "blockId"},
    "param": {"type": "paramId", "of": "block"},
    "value": {"type": "number", "range": "fromDescriptor", "nullable": true}
  },
  "mutates": true,
  "undo": "gesture",
  "scope": "edit",
  "enabled": true,
  "disabledReason": null
}
```

- Names are dotted lower case, stable once shipped. Renames keep an alias.
  The current JSON tags (`{"type": "setParam", ...}` read by
  `Command::from_value`) become aliases of the new names, so saved command
  logs and e2e fixtures keep working.
- `undo` is `step` (one edit, one step), `gesture` (accepts the gesture
  object) or `none` (transport, selection, view).
- `enabled` and `disabledReason` are computed against the current
  document, for example "no sample loaded" or "the master chain is full".
- Parameter types: `number` (with `range` and `unit`), `integer`, `bool`,
  `string` (`maxLength`), `enum`, `blockId`, `paramId`, `assetRef`, and
  arrays and objects of these. This is a closed set, so the MCP adapter and
  the assistant can turn it into JSON Schema mechanically.

## Validation

Every request passes these checks in order, before any effect:

1. Framing and size.
2. Envelope shape. `id`, `method` and `params` are present and typed.
3. Authentication and scope.
4. Params schema. **Unknown keys are rejected** (`invalid_params` with the
   path). Today `Command::from_value` ignores extra fields and must be
   tightened. Types are exact: no strings as numbers, no NaN or infinity.
5. References. Blocks, params, patterns and assets exist.
6. Ranges, from the registry or the descriptor.
7. `enabled`.
8. Revision or lease.
9. Apply to a scratch copy when the command touches more than one value,
   then commit by swap.

UI callers go through the same checks. The app may pre-check for instant
feedback, but the Rust check is the one that counts.

## Methods

| Method | Mutates | Scope | Purpose |
| --- | --- | --- | --- |
| `session.hello` | no | none | Protocol version, server build, `sessionId`, granted scopes, limits, and the challenge on socket transports. Must come first. |
| `methods` | no | read | Methods available to this caller. |
| `commands` | no | read | Registry rows: all, the one called `name`, or those that answer to `query`, best first, by name, everyday word (`bpm`, `sidechain`) or description. |
| `doc.outline` | no | read | The project at a glance, a tenth of its size or less: `songs`, `tracks` and `routing` in their saved form, and each pattern's `steps` by track ID, `x` played and `.` not, with the params its `curves` draw by block. No settings. |
| `doc.inspect` | no | read | The document or a part of it by path (`tracks.2.patterns.0`), with `revision`. |
| `doc.controls` | no | read | The controls of `block`, with the `value` each stands at, or of any block of `module`: `id`, range, unit, `choices` or `step`. `query` keeps those whose ID or name holds every word; `more` counts those left out past 64; `presets` names the sounds that come with the module. |
| `doc.moves` | no | read | What moves the control `param` of `block`: its own `value`; what `set`s it instead, strongest first (`steps`, the curve of a `section` or a `pattern`, `scene`); the modulators `added` to that. |
| `doc.preview` | no | read | Validates a command or batch against the current document and returns the diff it would make, without applying it. |
| `doc.execute` | yes | edit | One command, with optional `gesture` and `requestKey`. `moved` in the answer, a batch's too, names each control it set that steps or curves move elsewhere. A `setRows` that leaves out the `curves` or `tracks` a song's rows have is refused: every new row names them, `{}` for none. |
| `doc.batch` | yes | edit | Up to 256 commands, atomic, one undo step. |
| `doc.preset` | yes | edit | Gives each of `blocks` the sound `name` that comes with its module, as the kit `909`: every control set to it or back to its default, one undo step. |
| `doc.load` | yes | edit | Has `track` play `recording`, by its number in the song or as `import` gave it: over the keys, on `pad`, or cut at `starts` into pads from 0 up. The track becomes a sampler, with pads a kit. Answers with `block`, `sound` and `pads`. |
| `doc.undo`, `doc.redo` | yes | edit | Need `expectedRevision`. |
| `doc.log` | no | read | Applied requests since a revision: request key, caller, command names, resulting revision. |
| `transport.*` | no | perform | `play`, `stop`, `locate`, `state`. Never saved, never undone. |
| `render` | no | render, files.write | Starts a job: some seconds of a pattern as a WAV. |
| `export` | no | render, files.write | Starts a job: a whole song and its tail as a WAV. |
| `analyze` | no | render | Starts a job: the loudness and peaks of some seconds of a pattern. |
| `import` | no | render, assets.import | Starts a job: reads a WAV as a recording, and finds where to cut it. |
| `jobs.list`, `jobs.get`, `jobs.cancel` | no | render | Job state. |
| `watch`, `unwatch` | no | read | Event streams. |
| `ui.inspect` | no | ui | The semantic tree. |
| `ui.pointer`, `ui.key` | through commands | ui | Simulated input. |
| `ui.screenshot` | no | ui | A PNG of a region. Dev and test builds only. |

### `doc.batch`

```json
{"method": "doc.batch", "params": {
  "expectedRevision": 412,
  "label": "Make the drums punchier",
  "commands": [{"name": "...", ...}, {"name": "...", ...}]
}}
```

All commands are validated in order against a scratch copy, each against
the result of the previous one. If any fails, nothing is applied and the
error's `details.step` names the failing index. On success the batch is one
undo step named by `label`, and the revision advances once. Batches cannot
nest and cannot contain gestures.

### Resending

A mutation may carry `requestKey` (a string of at most 64 bytes, unique per
caller). The session remembers the last 1024 keys with their replies. A
repeated key returns the stored reply without applying again. Clients that
retry automatically **must** send a key, and edits without one are never
resent automatically. After a lost connection, a caller without keys reads
`doc.log` to see what landed.

### Jobs

```json
{"method": "export", "params": {"path": "night.wav", "tail": 4, "bits": 24}}
→ {"ok": true, "result": {"job": "j1", "state": "queued", "revision": 412, ...}}
```

| Method | Takes, all but `path` optional | `result` once it succeeded |
| --- | --- | --- |
| `render` | `path`, `song`, `pattern`, `seconds` (8, at most 600), `sampleRate` (48000), `bits` (24) | `path`, `bytes`, `frames`, `peakDb`, `truePeakDb`, `integratedLufs`, `rangeLu` |
| `export` | `path`, `song`, `tail` (4 seconds, at most 600), `sampleRate`, `bits`, `stems` (false) | the same, and with `stems` a list of them: `path` and `peakDb` |
| `analyze` | `song`, `pattern`, `seconds`, `sampleRate` | `frames`, `integratedLufs`, `shortTermLufs`, `rangeLu`, `truePeakDb`, `peakDb`, `rmsDb`, `crestDb`, and `tracks`: each one's `track`, `name`, `integratedLufs` and `peakDb` after its fader and mute (tracks on one channel share a level) |
| `import` | `path`, and `hits` (0 to 1) or `equal` (1 to 64) | `recording` as `doc.load` takes it, `sample` (its key), `frames`, `channels`, `sampleRate`, `seconds`, and `starts`, the frames to cut it at |

- `export` plays the song's rows once, or without rows its first pattern
  once. With its tail it lasts an hour at most.
- A file starts on the first beat: what the engine lags is left out.
- With `stems`, the same pass writes a 32-bit float WAV for each channel,
  group and return into the new folder `night stems`, all as long as the
  mix. The files in it add up to the mix before the master's gain, pedals
  and limiter; a group's own tracks are in a folder of its name. What never
  sounds gets no file, and a folder that is there already is an error.
- Paths are relative to the root and end in `.wav`.
- States: `queued` → `running` → `succeeded` | `failed` | `cancelled`.
- `progress` runs from 0 to 1.
- A job renders the revision it was asked for at. Later edits do not affect it.
- One job runs at a time. At most 16 wait, then `busy`.
- Jobs never change the document. A cancel takes effect within 100 ms.
  Until the owner publishes the mix, a cancellation discards only this
  job's temporary files. A failed mix rename rolls back the new stems.
  A late cancel leaves the finished result alone. The two renames are
  separate, so a crash between them can leave the stems alone.
- Each method answers at once with the queued job, and `jobs.get` polls it.
  Over MCP, a client without the tasks extension gets its reply when the
  job ends, and requests sent meanwhile are answered first.

### Watch

```json
{"method": "watch", "params": {"topics": ["revision", "transport", "jobs"]}}
→ {"ok": true, "result": {"watch": "w1"}}
```

- Topics: `revision` (new revision, caller, command names), `transport`
  (state, position at most 15 times a second), `jobs`, `leases` and
  `meters` (at most 15 times a second, UI and test scopes only).
- Each watch has a bounded queue of 256 events. On overflow the oldest are
  dropped and one `gap` event says how many. The caller re-reads the state.
- `seq` grows by one per watch, so gaps are detectable.

### UI methods

`ui.inspect` returns the semantic tree from `confu-surface`. The same tree
feeds the web accessibility layer and native accessibility:

```json
{"id": "mixer.strip.3.fader", "role": "slider", "label": "Bass level",
 "value": -6.0, "unit": "dB", "range": [-70, 6], "rect": [412, 220, 28, 180],
 "enabled": true, "actions": ["increment", "decrement", "set"]}
```

`ui.pointer` takes a timed script. Coordinates are surface points, or a node
ID with a fractional offset inside its rect:

```json
{"method": "ui.pointer", "params": {"events": [
  {"t": 0,   "pointer": 1, "kind": "touch", "phase": "down", "node": "mixer.strip.3.fader", "at": [0.5, 0.8]},
  {"t": 0,   "pointer": 2, "kind": "touch", "phase": "down", "node": "mixer.strip.4.fader", "at": [0.5, 0.8]},
  {"t": 120, "pointer": 1, "kind": "touch", "phase": "move", "dy": -60},
  {"t": 200, "pointer": 2, "kind": "touch", "phase": "cancel"},
  {"t": 240, "pointer": 1, "kind": "touch", "phase": "up"}
]}}
```

The reply lists the gestures recognised and the commands they issued. `t`
is in ms of script time. Headless runs advance a virtual clock, and live
runs replay in real time. `ui.key` takes key events by layout-independent
code, through the user's bindings.

## Permissions

Callers and their default grants:

| Caller | Default scopes |
| --- | --- |
| The local user (UI, keys, MIDI) | everything |
| Tests (dev and e2e builds) | everything except accounts |
| CLI on stdio | read, edit, perform, render, files within `--root` |
| Agents (assistant, MCP, socket) | read only, until the user grants more |

Scopes: `read`, `edit`, `perform`, `render`, `ui`, `files.read:<root>`,
`files.write:<root>`, `assets.import`. **Never grantable to an agent:**
publishing, going on air, accounts, payments, deleting projects, and
changing grants. These need the local user's hand in the UI.

- The user grants scopes per session in a visible panel, and can revoke
  them at any time. Revocation also ends the agent's leases.
- File roots fail closed. Paths are resolved, symlinks followed, and
  anything outside every granted root is `forbidden`.
- Every agent edit is labelled with its caller in history and `doc.log`.

**Socket authentication.** The socket binds to loopback only and is off by
default. The server writes a random 256-bit token to a file readable only
by the user (`0600`). `session.hello` returns a `serverNonce`. The client
then sends
`auth {clientNonce, proof: HMAC-SHA256(token, serverNonce ‖ clientNonce ‖ "confu-control-v1")}`.
Each nonce is used once. Until the client authenticates, only
`session.hello` and `auth` are answered. Stdio inherits the parent
process's trust.

## Limits

| Limit | Value |
| --- | --- |
| Request | 1 MiB |
| Reply | 8 MiB |
| String field | 4 KiB |
| Batch | 256 commands |
| Remembered request keys | 1024 |
| Open requests per connection | 64 |
| Queued jobs | 16 |
| Watch queue | 256 events |
| Lease expiry | 2 s after the last update |
| Contacts at once in a `ui.pointer` script | 10 (live input is limited by the device) |

`session.hello` reports these values so clients do not hard-code them.

## Transports

- **`confu serve`.** JSON lines on stdio over a song file
  (`--song path --root dir --grant scopes --write`), with the engine
  headless on a worker thread for render jobs. The reference transport;
  the conformance suite runs here. Edits stay in memory unless `--write`
  saves the song, whole and before the reply, after each change.
- **`confu mcp`.** The same over MCP for agents: read only until `--grant`
  says more. Fourteen tools call the dispatcher: `outline` (`doc.outline`), `inspect`, `find`
  (`commands`), `controls` (`doc.controls`), `moves` (`doc.moves`), `propose` (`doc.preview`), `apply` (`doc.batch`),
  `preset` (`doc.preset`), `import`, `load` (`doc.load`), `undo` (`doc.undo`), and `render`, `export` and `analyze`, whose jobs are tasks for clients with the tasks extension. The
  adapter holds no logic of its own.
- **Loopback socket.** `confu serve --listen 127.0.0.1:0` and the native
  app's opt-in setting. Authenticated as above.
- **In-page** (not built). `confu-app` calls the dispatcher directly with
  `request(line) → line`. The in-app assistant calls it with an agent
  identity. Dev and e2e builds also expose it to Playwright. Production builds never expose it
  to page scripts other than our own.

## Conformance

- `tests/control/*.jsonl`: one `{"send", "expect"}` pair per line. `send`
  is a request, or a raw line when a string; the reply must hold what
  `expect` names (objects as subsets, `"<any>"` for any value). They run
  against `confu serve`, and the in-page dispatcher must pass the same
  files.
- Property tests:
  - Any rejected request leaves the document hash, the revision and the
    history unchanged.
  - Gesture `cancel` restores the starting value exactly.
  - A batch either applies whole or not at all.
  - Undo after a batch restores the prior hash.
  - Two callers alternating edits on separate targets never lose an edit.
- Fuzzing: the envelope and command parsers take arbitrary bytes without
  panicking.
- `ui.pointer` scripts for every multitouch control, up to ten contacts
  ([Touch](TOUCH.md#tests)); the scene A/B hold overwrite is the first.
- e2e records the command log and the document hash for each scenario.
  Replaying the log through `confu serve` must reach the same hash.

## Build order

Each slice ships to main with its conformance files.

1. **Envelope and strict commands.** `confu-control` dispatcher, `confu
   serve` on stdio, `session.hello`, `doc.inspect`, `doc.execute`,
   `doc.undo`/`redo`, error codes, `u64` revision, required
   `expectedRevision`, and unknown keys rejected in `Command::from_value`.
2. **Registry listing.** Declarations with generated rows, names and
   aliases. `commands` and `methods`.
3. **Gestures and leases.** Gesture phases on `doc.execute` and in the
   app's calls. Scene A/B hold next.
4. **Batch, preview, request keys, log.**
5. **Jobs.** Render and stems through `confu-render`.
6. **Watch.**
7. **Permissions and socket auth.** Grants panel in the app.
8. **MCP adapter.**
9. **UI methods.** After `confu-surface` owns the gestures.

## The assistant

A language model working as the artist's producer, mix engineer and studio
manager, through this protocol only.

For the first shared harness experiment, use the existing native control
dispatcher from an external scripted driver. Inspect a fixture song and
preview a tempo edit with a read grant. The driver binds the preview to
the greeted connection's session, the observed base revision and the exact
command. Compare the returned preview revision with the inspection
revision. The host checks approval and the current session before
submitting that command through `doc.execute`, which checks its base.
Exercise an intervening human edit, session replacement, and an approved
edit followed by undo. Use the existing control tests for the document
oracle and keep the experiment outside the audio and Wasm build graphs.

- **The artist decides taste.** Creative moves are proposals the artist
  auditions; chores (tidying, exports, gain staging to a stated target)
  may apply within grants.
- **Heard before kept.** A proposal plays as a real-time A/B; keeping it
  is one undo step labelled with what it did.
- **Measure, don't guess.** Numbers come from our own analysis.
- **Small context, exact tools.** A compact digest and seven tools, not
  hundreds of tool definitions or the raw document.
- **Any provider, same behaviour.** One harness; scenario tests pass on
  each model before it is offered.

| Role | Does | Grants |
| --- | --- | --- |
| Producer | Arrangement, sounds and presets, variations, fills, transitions, scene sets, "what's missing", reference-driven direction | read, edit (proposals) |
| Engineer | Gain staging, EQ and compression, masking fixes, buses and returns, loudness and true peak for a target, translation checks | read, edit, render |
| Studio manager | Tidy names, colours and unused blocks; versions; stems and an open-in-DAW package for collaborators; asset and licence report; backups; notes | read, edit, render, files in the project root |

### Context

Stable layers first, so providers that cache prompt prefixes reuse them.

| Layer | Content | Target | Changes |
| --- | --- | --- | --- |
| 0 Charter | Role, principles, the artist's preferences, output style | ≤ 1.5k tokens | rarely |
| 1 Grammar | Command grammar generated from the registry, plus a manual excerpt per module family in use | ≤ 4k | per build |
| 2 Digest | `doc.digest` | ≤ 2.5k | per revision |
| 3 Focus | Selection, view, last few actions, playhead | ≤ 0.5k | per turn |
| 4 On demand | Tool results, trimmed | as needed | per call |

`doc.digest` is a Rust method: tempo, key, length and sections; tracks
with stable ID, name, guessed role, chain, level, pan, sends, mute;
groups, returns and master; the last analysis with its revision; analyzer
issues (clipping, masking pairs, mono bass, DC, silence, unused blocks).
Short IDs, no defaults, under budget on the largest reference song (CI).

### Tools

| Tool | Protocol | Purpose |
| --- | --- | --- |
| `inspect(path)` | `doc.inspect` | Read any part of the document. |
| `find(query)` | registry + digest | Commands, modules, presets or tracks by meaning. |
| `analyze(target, metrics, range)` | analysis job | The ears (below). |
| `propose(label, commands)` | `doc.preview` | Validate a batch and build an audible A/B without applying it. |
| `apply(proposalId)` | `doc.batch` | Apply a kept proposal (granted chores only; otherwise the artist keeps it). |
| `point(nodeId, note)` | `ui.inspect` | Highlight a control with a short note. |
| `task(kind, params)` | `render`, jobs | Exports, stems, snapshots, reports. |

A wrong command costs one error, never a broken song: every proposal
passes full validation.

**Ears.** `analyze` renders the current or proposed revision offline with
`confu-render`: integrated and short-term loudness, true peak and crest
per track, bus and master; octave-band balance, low-end mono and stereo
correlation; a masking matrix; transient density and dynamic range per
section; differences against a reference the artist loads, analysed on
the device. Results are cached by revision plus analyzer version. Raw
audio reaches a model only if the artist allows it for that turn.

**Audition.** `propose` forks the document at the current revision; the
engine runs it as a second patch the transport swaps instantly, and the
artist flips A/B at matched loudness. Keep applies one labelled undo step;
Discard leaves nothing. If the song changed meanwhile, the proposal is
revalidated, rebuilt or dropped. The outcome feeds back to the session.

### Scenarios

A declarative playbook per job in `assistant/scenarios/`, doubling as a
test:

```toml
name = "gain-stage"
role = "engineer"
goal = "Every track peaks between -18 and -6 dBFS before the master; master true peak at most -1 dBTP."
needs = ["digest", "analyze:peak,loudness"]
groups = ["track.level", "track.param", "master"]
autonomy = "chore"          # may apply within grants
budget = { turns = 8, tokens = 60000 }
[[check]]
metric = "track.peak_dbfs"
range = [-18, -6]
[[check]]
metric = "master.true_peak_dbtp"
max = -1
```

`groups` limits the commands the model sees and uses. Rust measures the
checks after the run; producer scenarios are graded by keep rate and an
owner listening panel. First set: gain stage, loudness for a target, low-end
masking, phone translation, mastering prep; loop to song form, a drop,
fills, a variation scene, a reference's energy curve; tidy, stems for a
collaborator, a version snapshot, an asset and licence report. Free talk
loads the closest scenarios' groups and checks.

### Harness

- **`confu-assist`,** a Rust crate: context, tool loop, scenarios and
  checks, shared by web, native and `confu-cli`. The host supplies one
  HTTP streaming port and a key store.
- **Providers.** Adapters normalise messages, streaming, tool calls,
  structured output and cache hints across the hosted API families, the
  common chat-completions shape and local models. Each model has a
  capability row; one without dependable tool calling is not offered.
- **Keys.** Bring your own (native keychain, or browser storage with a
  warning); the CONFU account relay, which meters use and serves providers
  that refuse browser calls; local models need none.
- **Loop control.** Turn, token and time budgets per scenario; a visible
  cost and progress line; cancel any time. Leases keep model and fingers
  from overwriting each other.
- **Memory and privacy.** Preferences live as visible, editable notes in
  the profile, project notes in the project. Nothing leaves the device
  until a provider is enabled; each turn shows what is sent; projects and
  stems are never sent by default.
- **Outside agents.** The MCP adapter exposes the same seven tools and
  scenarios as prompts, under the same grants.

**Tests.** Recorded provider transcripts replay offline in CI to the same
protocol calls. Scenario evals run per model before release, with pass
rate and cost; a model is offered for a role only above its threshold.
Out-of-grant, stale or held requests are refused by the protocol, never by
the prompt. The digest's token size is checked in CI.

**Build order.** 1. `doc.digest` and the analysis job (an issues panel
without any model). 2. Proposals with A/B audition (also for presets and
undo previews). 3. `confu-assist` with one adapter, BYO key and the
engineer scenarios. 4. More adapters, local models, the relay.
5. Producer and studio-manager scenarios, `point`, memory. 6. MCP.
