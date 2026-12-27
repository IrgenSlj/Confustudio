# Control protocol

**Today.** `confu serve` and `confu mcp` run on stdio. The dispatcher
handles edits, gestures, leases, preview, log and jobs. Use `methods`,
`commands` and MCP `tools/list` for the installed contracts.
[Retries](#resending), [named hits](#named-hits) and both
[MCP profiles](#mcp-profiles) work on stdio. Transport control, watches,
sockets and `ui.*` are planned.

## Rules

1. **One session owner.** The app edits its own session directly. A CLI
   process owns a separate snapshot, even for the same file. Share typed
   commands, admission, history and engine updates through the session.
   Keep JSON at the boundary. A live client must join the app's owner.
2. **Nothing changes until everything is checked.** A rejected request
   leaves the document, the revision, the history and the engine as they
   were.
3. **Reject stale edits.** Check the revision at admission and the target
   lease for continuing gestures.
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
| History, revision | `confu-session` | One undo step per batch or gesture with exact inverses. |
| Stdio transports | `confu serve` and `confu mcp` | Both call the same dispatcher. The in-page transport and socket are planned. |
| Semantic tree and pointer injection | `confu-surface` | `ui.*` methods. |

## Framing

- UTF-8 JSON, one message per line, `\n` terminated. No comments, no
  trailing commas, no duplicate keys, finite numbers only.
- Requests at most **1 MiB**, replies at most **8 MiB**. Larger data
  (audio, images, songs with media) moves by reference: an asset digest
  (`sha256:<hex>`) or a job artifact ID.
- Dispatch in input order. Match replies by ID because a job can finish
  after a later read. Future watch events can arrive between replies.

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
| `stale_session` | inspect | The session changed or the retry receipt may have expired. |
| `request_key_mismatch` | never | This caller already used the key with a different method or parameters. |
| `target_held` | inspect | A gesture lease from another caller holds the target. `details.holder`. |
| `busy` | safe | A queue is full. `details.retryAfterMs`. |
| `not_run` | safe | The deadline passed while the request was still queued. It was removed and did not run. |
| `unauthenticated` | never | The connection has not authenticated. |
| `forbidden` | never | The caller lacks the scope. `details.scope` names it. |
| `job_failed` | inspect | A job ended in failure. `details` carries the job state. |
| `cancelled` | inspect | A job or gesture was cancelled. |
| `internal` | inspect | A bug. The state is unchanged (rule 2 still holds), and the report goes to the log. |

A missing reply leaves the outcome unknown. A save can succeed before
the connection closes or the reply queue fills. Follow
[Resending](#resending) before deciding whether to edit again.

`DocError` maps as follows: `Json` → `parse_error`, `Schema` →
`invalid_params` with its path, `UnknownVersion` → `invalid_params`, and
`Invalid` is split into `not_found` and `out_of_range` by giving `DocError`
those variants.

## Revisions

- A session's revision is a `u64` that grows by one with every applied
  change, including undo and redo. It never wraps and never repeats within
  a session.
- `session.hello` and `doc.inspect` identify the session and revision.
  Reopening starts a new session at revision zero. Bind a revision to the
  session that produced it. Refresh after reconnect.
- Send `expectedRevision` for a mutation or a gesture start. Continuing
  gestures use their lease. A missing required revision is `invalid_params`.
  On `stale_revision` read again before deciding whether to edit.
- Setting the same value returns `changed: false` without advancing.

**File ownership.** With `--write`, both stdio adapters claim the
canonical song path before reading it. `load` and `open --out` claim
their destination too. The hidden `.NAME.writer.lock` file stays in
place so all writers can lock the same file across saves. The operating
system releases the lock when the process exits. Read-only access is
available while a writer holds the lock.

Before replacing the song, the session compares contents and file
metadata with the last open or save. On a conflict, it keeps the file
on disk, tries to write the edited song into a sibling named
`NAME.recovered-….json` or `NAME.recovered-….confu`, reports the result
on stderr and exits before sending a success reply. Open the reported
copy to recover the edit. The lock coordinates these CLI commands on
filesystems that support file locking. An outside writer can still
change the song between the last check and replacement.

## Gestures and leases

A gesture is a run of edits that the user experiences as one action: a
fader drag, a knob turn, a held pad that edits several steps, a scene
morph.

```json
{"method": "doc.execute", "params": {
  "expectedRevision": 412,
  "command": {"type": "setTempo", "song": 0, "tempo": 110},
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

Use the [generated commands](COMMANDS.md) and [schema](../tests/protocol/commands.schema.json).
Commands use a `type` tag such as `setParam`. Query `commands` for
names and aliases and `doc.controls` for module ranges, units and choices.
Keep old tags readable in stored logs. If dotted names are introduced,
map them to existing commands.

Extend the registry with grant, undo mode, target, availability and
reason when disabled. Generate tool schemas from the same constrained
types and descriptors. Check examples against the real dispatcher.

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
| `commands` | no | read | Registry rows: all, the one called `name`, or those that answer to `query`, best first, by name, everyday word (`bpm`, `sidechain`) or description. Use `tool` alone for full MCP tool help. |
| `doc.outline` | no | read | The project at a glance with `songs`, `tracks` and `routing` in their saved form, and each pattern's `steps` by track ID, `x` played and `.` not, with the params its `curves` draw by block. No settings. |
| `doc.inspect` | no | read | The document or a part of it by path (`tracks.2`), with `sessionId` and `revision`. |
| `doc.controls` | no | read | The controls of `block`, with the `value` each stands at, or of any block of `module`: `id`, range, unit, `choices` or `step`. `query` keeps those whose ID or name holds every word; `more` counts those left out past 64; `presets` names the sounds that come with the module. |
| `doc.moves` | no | read | What moves the control `param` of `block`: its own `value`; what `set`s it instead, strongest first (`steps`, the curve of a `section` or a `pattern`, `scene`); the modulators `added` to that. |
| `doc.preview` | no | read | Preview a command, batch or [named hit](#named-hits) and see its changes without applying it. |
| `doc.execute` | yes | edit | One command with an optional `gesture`. `moved` in the answer, a batch's too, names each control it set that steps or curves move elsewhere. A `setRows` that leaves out the `curves` or `tracks` a song's rows have is refused: every new row names them, `{}` for none. |
| `doc.batch` | yes | edit | Up to 256 commands, atomic, one undo step. |
| `doc.preset` | yes | edit | Gives each of `blocks` the sound `name` that comes with its module, as the kit `909`: every control set to it or back to its default, one undo step. |
| `doc.load` | yes | edit | Has `track` play `recording`, by its number in the song or as `import` gave it: over the keys, on `pad`, or cut at `starts` into pads from 0 up. The track becomes a sampler, with pads a kit. Answers with `block`, `sound` and `pads`. |
| `doc.undo`, `doc.redo` | yes | edit | Need `expectedRevision`. |
| `doc.log` | no | read | Applied requests since a revision with caller, command names and resulting revision. |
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
  "label": "Set tempo to 110",
  "commands": [{"type": "setTempo", "song": 0, "tempo": 110}]
}}
```

All commands are validated in order against a scratch copy, each against
the result of the previous one. If any fails, nothing is applied and the
error's `details.step` names the failing index. On success the batch is one
undo step named by `label`, and the revision advances once. Batches cannot
nest and cannot contain gestures.

### Resending

For `doc.execute` without a gesture, `doc.batch`, `doc.preset`, `doc.load`,
`doc.undo` and `doc.redo`, optionally send both fields with the first edit.

- Copy `retryToken` from `session.hello` or `doc.inspect` (MCP `inspect`).
- Choose a fresh `requestKey` for each decision, 1–64 bytes of text.

After a lost reply resend the same method and parameters, including both
fields and the original `expectedRevision`. The transport ID may change.
The dispatcher checks current grants first. For the same caller and key
it compares canonical JSON, so object field order is immaterial. A match
returns the original result or refusal before the revision check. The
reported revision belongs to that result. A different request gets
`request_key_mismatch`. Neither case edits, saves or adds history.

Receipts live in memory. When the oldest receipt for the current token
is evicted, the token changes even if the revision stayed the same.
Retained requests still replay. An unknown key with an old token or a
request from another opening gets `stale_session`. Inspect the document
and `doc.log` before deciding on a new edit. Never substitute a fresh
token on a retry. If the original edit had no key, inspect after a lost
reply. The log alone cannot prove which request landed across a restart.

### Jobs

```json
{"method": "export", "params": {"path": "night.wav", "tail": 4, "bits": 24}}
→ {"ok": true, "result": {"job": "j1", "state": "queued", "revision": 412, ...}}
```

| Method | Takes, all but `path` optional | `result` once it succeeded |
| --- | --- | --- |
| `render` | `path`, `song`, `pattern`, `seconds` (8, at most 600), `sampleRate` (48000), `bits` (24) | `path`, `bytes`, `frames`, `peakDb`, `truePeakDb`, `integratedLufs`, `rangeLu` |
| `export` | `path`, `song`, `tail` (4 seconds, at most 600), `sampleRate`, `bits`, `stems` (false) | the same, and with `stems` a list of them: `path` and `peakDb` |
| `analyze` | `mode`, `song`, `pattern`, `startFrame`, `frames` or `seconds`, `sampleRate`, arrangement `tail` | Timeline, master readings, and aligned sources as described below |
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

**Job lifetime.** The table holds up to 64 jobs, with at most 16 waiting.
Pollable jobs and MCP tasks keep their result for an hour after completion.
A synchronous MCP job releases its slot when the host queues the reply
for its writer.
If the client cancels that request, a queued job releases at once and a
running job releases when the worker stops.

**Analysis windows.** `mode` defaults to `pattern` and measures eight
seconds. `arrangement` defaults to the whole song and a zero-second
tail. Supply `frames` or `seconds` to choose a shorter window and
`startFrame` to count from the first output sample. The job plays through
earlier frames to establish delay, reverb and automation state before
measuring. Its result identifies the revision, song, pattern in pattern
mode, `startFrame`, `frames`, `sampleRate`, `playInFrames`, and the
configured `tailFrames`.

The master reports `truePeakDb`, `peakDb`, `rmsDb`, `crestDb`,
`integratedLufs`, `maxShortTermLufs` and `rangeLu`. The latter three
are null until measurable. `loudnessStatus` reports `measured`,
`insufficient_window`, `silence` or `below_gate` for each. A short hit
can have a valid peak before the first full loudness window.
`sources` lists each exported tap once, identified by `tap` (`post`,
`group` or `return`), its index and stem name. Each entry has member
`tracks`, its window's `peakDb` and `integratedLufs`, and the
`integratedLufsStatus`. Returns do not have a fixed track membership.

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
| `confu serve` | read, edit, render, files.write under `--root`, assets.import |
| Agents (assistant, MCP, socket) | read only, until the user grants more |

Future scopes include `perform`, `ui` and per-root file access.
Only the local user can publish, go on air, manage accounts and payments,
delete projects or change grants.

- In the planned panel the user grants scopes per session and can revoke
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
| Remembered request keys | 1024 per session, up to 16 MiB of encoded parameters and outcomes |
| Stdio input queue | 16 events |
| Stdio replies in flight | 16 queued, 16 MiB including the writer's line |
| Queued jobs | 16 |
| Watch queue | 256 events |
| Lease expiry | 2 s after the last update |
| Contacts at once in a `ui.pointer` script | 10 (live input is limited by the device) |

`session.hello` reports the current request, reply, string, batch, job
queue, request key count and log limits. Both stdio adapters stop reading when their input
queue fills. The reader keeps at most a request line plus one byte of an
oversized line before draining it. Worker progress may skip updates when
the queue is full. Completion is delivered.

The stdio writer preserves reply order while the session owner handles
input, including cancellation. If queuing a reply would exceed the
line or byte limit, the process exits with an explanation on stderr and cancels
work it has in flight. A caller should drain replies while sending
requests. Both adapters enforce the reply limit after encoding the whole
line, including both copies of a tool result in MCP. A `too_large` reply
calls for a narrower read. The watch limit is a target.

## Transports

- **`confu serve`.** JSON lines on stdio over a song file
  (`--song path --root dir --grant scopes --write`), with the engine
  headless on a worker thread for render jobs. The reference transport;
  the conformance suite runs here. Edits stay in memory unless `--write`
  saves the song, whole and before the reply, after each change.
- **`confu mcp`.** Read only until `--grant` says more. Discover with
  `server/discover` and `tools/list`. The adapter speaks the
  [version in the implementation](../crates/confu-control/src/mcp.rs)
  and rejects the older `initialize` handshake. Use the same dispatcher
  and jobs. Test a compatibility adapter only for a client that needs it.
- **Loopback socket** (planned). `confu serve --listen 127.0.0.1:0` and
  the native app's opt-in setting. Authenticate as above.
- **In-page** (planned). `confu-app` calls the dispatcher directly.
  The assistant uses an agent identity. Expose browser test hooks only
  in development and test builds.

## Conformance

- Today use the [dispatcher tests](../crates/confu-control/tests/control/server.rs)
  and [stdio tests](../crates/confu-cli/tests/cli/stdio.rs). For transport
  parity, replay the same request and expected reply pairs against
  `confu serve` and the future in-page dispatcher. Match named fields
  and allow wildcards only for variable values.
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

Follow the [ledger](../rewrite/ledger.json). Prove the writable file boundary
first, then job lifetime, bounded replies and safe retries. Add musical
targeting once in Rust. Exercise it through stdio before introducing
profiles, approval or a provider. The live path must join the app's
session owner. Watch, transport, local grants, socket authentication and
`ui.*` can follow when a caller needs them.

## The assistant

The artist chooses the sound. A producer proposes arrangements, fills and
presets. An engineer measures and compares mixes. A studio manager handles
names, versions, assets, licences and delivery. A role grants nothing.
Chores such as exporting stems or setting a stated peak may run within
explicit grants. Creative changes require a local decision.

### MCP profiles

Run `confu mcp` for the compact catalog or `confu mcp --profile guided`
for examples and suggested next steps. Choose at launch. Both default to
read access. Pass `--grant` separately. The model name has no effect.

| | Compact | Guided |
| --- | --- | --- |
| Discovery | Short descriptions | Task titles, examples and prerequisites |
| Context | Song map or changes since a revision | Same data with guidance on what to inspect |
| Result | Structured result and its text copy | Same fields with an extra text block for next actions and clarification when relevant |

Both catalogs use the same schema and list required grants from the
dispatcher. Discovery and list replies expire immediately so a client
cannot reuse another launch's catalog. `find` with `{"tool":"propose"}`
returns the full tool definition in either profile. Search for a command
by `query` or get its schema by `name`. Use `controls` for ranges and units.

Start with `outline`. For the change log alone, pass `{"since":12}` with
the revision last read in this session. Both `outline` and `inspect` give
the session ID, revision and `access`. Check the effective grants,
unavailable tools, whether edits stay in memory or save to the song,
and whether audio output is allowed under the granted root. Saving to
a text song prevents import. Paths stay private.

`access.missingRecordings` lists recording IDs absent from the host,
or `null` if unknown. Audio jobs also report `missingRecordings` when
references were absent from the decoded samples. Check this warning
before trusting silence. The [stdio replay](../crates/confu-cli/tests/cli/stdio/profiles.rs)
compares both catalogs, resolved commands, refusals, exported audio
and undo. It measures bytes and calls with a scripted client. Model
performance needs separate trials.

### Named hits

Pass `hit` to `doc.preview` (MCP `propose`) instead of raw commands. For
a quiet kick on the second sixteenth of the second verse, use the revision
from the current session and an explicit velocity.

```json
{"hit":{"expectedRevision":12,"song":0,"section":"Verse","occurrence":2,"track":"Kick","bar":1,"step":2,"scope":"occurrence","edit":{"velocity":0.3}}}
```

- Select the song, track and section by exact name or stable numeric ID.
  A section uses its row's main pattern name and ID. Missing and duplicate
  names return choices. Count occurrences of that pattern from one in
  song order. Specify which when it appears more than once.
- Count bars within the row from one (default 1), then sixteenths within
  the bar from one. The row's meter and the track's own pattern and loop
  length determine the stored step. Use one [step edit](COMMANDS.md#editstep).
- `occurrence` copies a shared pattern and redirects only this track in
  this row when needed. It refuses to guess when the step plays more
  than once in that row. `pattern` edits every use of the played pattern.
- Check `target` for the resolved IDs, one-based row, bar span, meter,
  grid, number of rows using the source across songs, and hit before
  and after. `sources` lists saved locks, curves, scenes and modulators
  on the track. A saved scene does not establish a live fader position.
- Review `changes` and `truncated`. The returned `batch` is ready for
  `doc.batch` (MCP `apply`) as one undo step. Its command indices are
  already zero-based. Inspect again after a stale revision or reconnect.

### Approval and listening

Today `propose` validates on a copy and returns a diff. `apply` takes a
fresh batch. A preview grants no authority. A caller with `edit` can
already change the song directly.

1. Begin with an external scripted client and a fixture. Read the session
   and revision, preview a tempo edit with read access and compare the
   returned revision. Have the host submit the exact approved command
   through `doc.execute`. Test a human edit, session replacement at
   revision zero, successful keep and undo. Use the existing document
   tests as the oracle. Keep this experiment outside the audio build.
2. The host holds a proposal by opaque ID, bound to caller, session,
   project, revision, resolved commands, media identities and audition
   settings. Give a creative caller preview access only. The local owner
   checks approval, grants, leases and freshness at commit. A fresh
   `apply`, `preset` or `load` must never bypass that decision.
3. Render both snapshots offline over identical frames with the same
   play-in, seed, quality, latency and taps. Let the artist switch at the
   same musical position with loudness matched and hear the raw levels
   too. Add live switching only within the measured callback budget.
4. Discard, cancellation or expiry leaves no edit. A changed input needs
   a new preview and approval. Keep commits once as one labelled undo
   step. Read back the target and verify undo restores state and audio.

### Context and analysis

Build a useful issues view without any model first. Put stable material
before changing context. Budget up to 1.5k tokens for preferences and
role, 4k for requested grammar and module help, 2.5k for the song digest
and 0.5k for selection, playhead and recent actions. These are ceilings.
Measure serialized bytes in CI on the largest fixture and count tokens
with each model. Page detail and show what was left out.

The digest extends `doc.outline` with levels, pan, sends, mute, groups,
returns, master, signal chains and revisioned findings. Label inferred
roles. Use [analysis jobs](#jobs) for peaks, loudness, dynamics and silence.
Add band balance, low-end mono, stereo correlation, masking, transient
density and on-device reference comparisons as scenarios need them.
Cache by snapshot and media, range, tap, render settings and analysis
version. A missing or invalid reading cannot justify a gain change.

### Scenarios and harness

- Run the same unseen songs through both profiles on a small and a
  frontier model. Include reordered and duplicate tracks, repeated
  sections, odd meter, conflicting automation, silent or short material,
  stale revisions, denied grants and deliberately unclear requests.
  Score correct edits, correct refusals, silent wrong targets, calls,
  tokens, time and cost. An unintended edit fails even if the answer
  sounds right. Keep guided detail where it improves completion. If a
  single profile with optional help does as well, keep only that one.
- Store the goal, permitted command groups, grants, autonomy, turn,
  time and token limits and executable checks per scenario. For a gain
  staging exercise, ask for track peaks between −18 and −6 dBFS and
  master true peak at most −1 dBTP. Check in Rust. These are task
  targets, never mix defaults. Judge creative work by listening and
  keep rate. Include variations, translation, stem delivery and recovery.
- Replay recorded, synthetic transcripts offline in CI. Check discovery,
  unsupported versions, calls, task polling, cancellation, bad arguments,
  out-of-order replies and disconnect. Compare final document, audible
  range and undo. Run live evaluations separately and record models,
  versions, fixtures and role thresholds before enabling a model.
- Prove one provider through the external driver before extracting
  `confu-assist` for shared native, CLI and web use. The host supplies
  streaming and key storage. Adapters normalize tool calls, structured
  replies and caching. Show cost, progress and cancel. Later options are
  local models, a metered relay, more providers, scenario prompts and
  pointing at a control.
- Providers start disabled. Show each outgoing payload. Keep projects,
  stems and audio local unless shared explicitly for that turn. Save
  editable preferences in the profile and project notes in the project.
  Use the native key store, warn before browser key storage and let local
  models run without keys.
