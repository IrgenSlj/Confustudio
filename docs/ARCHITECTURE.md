# Architecture

How CONFUstudio is built: the patterns every crate, host and view
follows, and the order the rewrite lands in. Each pattern has a rule, a
spec and a check. [Platform](PLATFORM.md) holds products, layers and
platform decisions; [control protocol](CONTROL-PROTOCOL.md) and
[touch](TOUCH.md) hold their own specs.

Everything is Rust except the browser's unavoidable glue: the page
loader, the AudioWorklet processor shim and the service worker. The
interface is egui, drawn with the existing art, fonts and layout.

[Audio architecture](AUDIO-ARCHITECTURE.md) covers time, events, the
audio graph and real-time processing (A–B).

## C. Song and session

**C1 Crates.**
- `confu-song` holds the schema, validation, commands and the compiler.
  It is no_std, has no engine dependency and no serde in the worklet
  build. It reads the current format only. The command registry (D1)
  lives here, beside the commands it describes.
- `confu-session` holds revision, history, leases, selection, clipboard
  and the transport and record state machines.
- `confu-control` holds the protocol envelope.
- The compiler emits `confu-graph::Patch`.
- `confu-legacy` reads every older format: each migrates on the JSON to
  the next, and only the current one is parsed, so new code never sees
  old shapes. Its check is one frozen save per version, written by that
  version's own build.

**C2 Commands with inverses.** `apply(&mut Song) -> Result<Inverse>`.
- Step lists are copy on write. A structural edit's undo snapshot shares
  every one it did not write, so a step costs kilobytes, not the
  project's patterns.
- A step exists exactly when the saved song changed. Undo captures redo at
  undo time, and redo captures undo.
- A gesture's values are one step; the session holds its target with a
  2 s lease ([protocol](CONTROL-PROTOCOL.md#gestures-and-leases)).
  `doc.batch` is all or nothing.
- Check: state-machine property tests. Random command sequences, then undo
  everything, give the original bytes; redo everything gives the final
  bytes; `validate()` runs after every transition.

**C3 Identity.** Blocks, tracks, patterns and songs have stable numeric
IDs that the project stores and every command uses; nothing saved names
one by its position. Fixed banks (scenes, mixer channels, buses, sends)
are addressed by position, which is their identity.
- New IDs come from `Project::fresh_ids`, smallest first. A freed ID may
  return, because removing a block forgets everything stored under it.
- Commands carry their base revision (C7), so no client acts on IDs from a
  song it has not seen.
- Actor-scoped IDs and fractional order keys wait for co-editing; the log
  format leaves room for them.

**C4 Strict schema and codegen.**
- Reading is strict at both layers. The JSON reader takes RFC 8259 with
  I-JSON's limits: no duplicate keys, no unpaired surrogates, no number
  beyond f64. A song or command holding a key no reader visits is refused
  with that key's path; `null` reads as absent unless it is the value.
- Other tools keep data only in the song's `extensions` object, preserved
  verbatim on round trip.
- The writer is byte for byte `JSON.stringify` and keeps the song's fixed
  key order, so saves stay readable and diffable. Hashes and the protocol
  use the RFC 8785 canonical form.
- `confu commands schema|docs` writes the JSON Schema and the
  [command reference](COMMANDS.md) from the registry (D1); a test fails
  when either file is stale.

**C5 Migrations.** Pure JSON-to-JSON steps from version n to n+1, with a
frozen fixture per version (`tests/legacy/songs/`, `tests/project/v<n>.json`).
The steps live in confu-legacy and never call the current writer.
- Each object kind keeps an append-only list of retired keys
  (`RETIRED`): never written again, refused on read.
- A save names its `version` and its `minReader`, the oldest format
  that reads it whole. A change older readers would refuse or misread
  raises `minReader`; a key written only when used keeps it, and the
  save that first uses it names that version. A reader opens a newer
  save whose `minReader` it meets, read-only (E1), and refuses the rest
  naming the format needed.
- Persisted commands are versioned by the registry: the journal (C10)
  records its version and migrates older steps. The clipboard is
  transient: a clip from another format is refused.

**C6 Invariants.** One rule, the reader's: a song is valid when it reads
back from its own save equal to itself. `Project::validate()` runs it on every
load and after every transition in debug builds.
- It checks ranges, references, unique block IDs and lengths. Routing is a
  tree by construction (voice, group, master), so no cycle can be written.
- Stored param values need only be finite and known: the engine clamps,
  so a song outlives a narrowed range. New client edits are range-checked
  in `Command::admit` (D1); undo, redo and scene recall skip it, so they
  can restore any value a song holds.

**C7 One revisioned log.** Every change goes through the session, which
logs `(rev, actor, command)`: undo and redo log the inverse they applied,
opening a song logs the song. Watchers, the protocol and the crash journal
replay `changes_since(rev)`; one further back than the newest 1024 changes
re-reads the song. Views query the session per frame; there is no JSON
snapshot per revision.
- A command may name the revision it was written against. If the song has
  moved on, it is refused and the sender re-reads: no client edits a song
  it has not seen.
- Digests belong to the journal's checkpoints (C10), not to each change.
- Future collaboration would be server-authoritative, last writer wins per
  property. There is no CRDT now, and the log format already allows one
  later.
- Check: the mixer opens in under 30 ms; each edit stays within its
  main-thread budget.

**C8 Transport and record** are one pure machine in `confu-session`. The
host feeds it presses and the engine's clock reports; each transition
returns what the engine must do. Nothing in it is saved.
- Play pauses where it is. Stop returns to the start, through the master's
  tape stop when Settings has one; Stop while stopped silences everything.
- A tape stop ends on an engine frame, never a host timer. The transport
  stops under the run-down tape, which holds 0.4 s so tails die under it.
- Armed, Play counts in as many bars as Settings asks, one at first, or
  records at once; recording is armed while playing.

  | State | Record key | Play | Stop |
  |---|---|---|---|
  | stopped | armed | playing | stopped, silent |
  | armed | stopped | counting in | armed, silent |
  | counting in | counts on, then plays | armed | armed |
  | recording | playing | armed | stopping |
  | stopping (the tape) | stops, not armed | counting in | armed |

- A take is one track's and one undo step, which restores each pattern the
  song went through. Another track, a pattern the person cues, a lost
  window or a new graph ends it, with every held note; the key stays lit
  and the next note begins another take.
- A held key takes the notes off each step it is held at least half
  through; a pad held on a drum plays one hit and takes none.
- The engine listens to the selected track all the time. Outside a take
  the session keeps the last 4,096 notes; CAPTURE writes the newest phrase,
  no longer than its pattern and ended by a bar of rest, a stop or another
  track. Played while the song stood, it starts on the first step, in time
  at the tempo it was played. One undo step.
- A control of the track's instrument turned during a take is written as
  automation when it is let go, one curve a control, in the take's undo
  step. The hand is heard over the curve and the step locks meanwhile;
  the control's own value stays. Only the steps the hand was on change.
  The strip's stick on a track is kept the same way: its push, laid over
  the curve or value it pushed, springing back where it was let go. What
  the strip holds on a mix (the stick, REPEAT, ARP) becomes lanes on that
  mix's Punch FX, and FILL a lane on the mixer for every track.
- Check: the transition table, and every path of six inputs against a
  model engine (in step, tape always let go).

**C9 Selection, focus and clipboard** live in the session; none is saved
or undone.
- The selection names a track, a focused block (whose controls show; the
  track's instrument by default), a pattern, a bar and picked steps. It is
  fitted after every change, so it never names what is gone: a removed
  track gives way to its neighbour, a removed block to the track's
  instrument, and shortening drops picks and bars past the end.
- Clips are tagged: steps (offsets from the first pick) and a bar (every
  track's shown bar). Track and pedal-chain clips arrive with their
  surfaces (M5), since they mint fresh IDs. The text form names the song
  format; another format is refused ("copy it again"), never migrated.
- Paste is one undo step and lands at the first pick, else at the shown
  bar. Each step is fitted to the track it lands on (`Track::fit`): a drum
  drops pitch, a note shifts by octaves into range, locks on params the
  instrument lacks are dropped and the rest clamped. Clear empties the
  picks, else every track's pattern.
- Check: random edits never leave the selection naming what is gone;
  clips round-trip, strangers are refused, and mangled clips paste
  validly or not at all.

**C10 Crash journal.**
- `Session::journal` gives out what each frame changed, and the host stores
  it. Records are length-prefixed and checksummed. Replay goes through the
  history, so it recomputes the inverses and undo works after a reload.
- A segment opens with a checkpoint, the whole song. The next starts after
  200 undo steps, 256 KiB or 2 minutes, with the first edit after that;
  a ring of 10 is kept. The newest two are read, for more undo.
- In the browser both live in IndexedDB (`songs.js`), not in files: one
  transaction holds a segment and the edit that began it, and it needs no
  worker. Appends are relaxed and segments strict.
- One tab writes (H5). The newest tab gets the song; the one before it
  plays on read-only, and takes the song back at a key. Nothing stored is
  written over: a tab that takes the song starts the next segment.
- A song this build cannot read stays as it is, and the page keeps nothing.
- Undo history is not saved in `.confu`.
- Check: killing the app at every write step, including a torn last
  record, then reopening gives the last durable document.

**C11 Project, songs and patterns.** A project is one sound and the music
played on it: songs are made of patterns, patterns of track sequences.
- The sound is shared by the whole project: tracks (name, colour, kind,
  instrument), routing, modulators, params, samples and scenes. A pattern varies
  it only through its steps' locks and its lanes; scenes are recalled by
  hand. No kit per pattern: one sound keeps every switch instant and lets
  any pattern follow any other.
- The pattern bank holds 1 to 64 patterns in display order.
  Each has a stable ID (smallest free first), a name of up to 8
  characters and a sequence per track: length, steps and automation
  lanes. A track a pattern does not hold rests there; that default
  (16 empty steps, no lanes) is never stored. Patterns never share
  sequences: a duplicate is a copy, whose steps are shared only until
  written (C2).
- 1 to 64 songs, each with a stable ID, a name of up to 32 characters, a
  tempo, a time signature, a swing and the grid it leans on, and up to 64
  rows of (pattern, bars, a signature of its own or none). A group and a track each add a swing of their own to the song's. A
  pattern played on its own takes the selected song's tempo and swing.
- A signature runs from 2/4 to 15/8. It says where bars and beats fall and
  how long a row lasts; it never moves a note or changes a length. One map,
  `confu_sdk::Meter`, turns a tick into its bar for the metronome, the
  count-in, mutes at the next bar, modulation that restarts each bar and
  the interface. A pattern is written in the signature of the first row
  that plays it and has its own, else the song's.
  Removing a pattern removes the rows that play it.
- Saved as `{"version","minReader","songs":[{"id","name","tempo","swing","rows"}],
  "patterns":[{"id","name","tracks":[{"track","length","steps","lanes"}],
  "mixes":[{"block","lanes"}]}],
  "tracks",…}`. Version 17 migrates: every pattern up to the last one a
  track or row uses keeps its number ("P1"…), a row that gave tracks
  patterns of their own becomes one pattern per distinct combination
  ("Row n"), each track's length and lanes copy into its sequences, and
  tempo, swing and rows become "Song 1".
- Compiling takes a cue (song, pattern): the song gives tempo, swing and
  rows, the cue the pattern played outside the song. The session keeps the
  cue apart from the selection, never saved or undone, and fits it like
  the selection when its song or pattern goes; the device cues the pattern
  it selects. Each sequencer holds
  the whole bank, every pattern's steps and length, at a fixed size so an
  edit reaches any pattern without allocating, and plays pattern `n` from
  its slot `n`, so an edit never moves the pattern playing.
- A step can keep up to 64 hits as they were played, each its time, note,
  velocity and length against the step's own, so moving the step carries
  them. They play in place of its note, chord, ratchet and gate; setting
  one of those drops them. A track keeps at most 2,048. Its sequencer holds
  them in a fixed pool of twice that, which any change of song fits.
- A new pattern, and joining or leaving the song, waits for the playing
  pattern's loop end. In the song each row starts its pattern at the row's
  first bar, so what plays is a function of the playhead alone.
- A lane belongs to one pattern and runs in steps over its loop. The
  sequencer that feeds the track's instrument says which pattern plays
  and where in its loop; while the pattern has no lane, the param plays
  its own value. A mix's lanes run over the loop of the pattern's longest
  track (of equals, the lowest ID), and a switch or a choice holds each
  value until its next point.
- The selection names a song and a pattern, fitted like tracks (C9); a
  take records into the pattern it plays.
- Check: random bank, song and step edits keep every reference valid and
  undo exactly; every older save migrates and renders as before.

**C12 Engine link.** The session keeps a running engine in step with the
song. After the commands of a frame it compiles the project with the cue
once and compares the engine state the last patch implied with the next
(`confu_song::sync`), built from the modules that changed alone, so an
edit costs what it touched. The same graph gets only what differs: tempo,
params, footswitches and data writes. A changed graph gets a live patch,
whose carried modules are bare `{slot, type}` and keep their state (B2).
Undo, redo, scene recall and song switches take the same path, so all of
them work while playing.
- Check: random command sequences sent live leave the engine in the state
  the final song implies, and a graph change keeps the carried modules'
  state.

## D. Control and interface

**D1 The registry is the only way in.** UI, keys, MIDI learn, assistant
and scripts all call commands.
- Each command declares:
  - id and argument schema;
  - range and unit;
  - undo kind and merge kind (assign or structural);
  - scope and gesture policy;
  - journal flag and schema version;
  - doc text.
- The registry generates the JSON Schema and the command reference;
  later, the control inventory and the assistant tools.

**D2 Gesture kernel** ([touch](TOUCH.md)), in `confu-surface`:
- one owner per contact;
- a second-finger policy per control;
- a 2 s lease;
- cancel restores the previous value;
- one undo step per gesture.

**D3 Keymap as data.** A table maps keys to commands; CI fails on
conflicts. Keys are physical codes, so a binding stays put on any layout,
and the note keys are reserved. A focused control keeps the keys it
presses and moves with; a text field keeps every key.

**D4 egui views.** `confu-app` holds the interface and the session in one
module: a pure frame function from input records to meshes, platform
output and engine edits. Each host owns its glue: on the web an
import-free module with our own WebGL2 painter and input forwarding
([measured](PLATFORM.md#why-egui)); native hosts choose at their
milestone.
- Views read session state each frame and emit commands; they never write
  the song.
- Each middle view (SEQ, MIXER, ROLL, AUTOMATION, PROJECT) and each drawer
  is a mode, chosen by a `match`. Its own state lives on the App, kept
  while hidden and never saved; selection stays in the session, egui
  memory holds only widget internals. A mode draws from a read-only
  context and returns actions, which the App applies after the pass,
  each to a typed outcome: changed, same or refused. A refusal speaks
  through D7, and a refused stroke stays refused until its mode ends it.
  A batch reads the song as it stood before it, so a mode whose asks in
  one batch build on each other keeps the running value itself. The
  contract is `trait Mode` in `confu-app`; its test harness runs each mode
  alone on a fixed song, with no engine, and reads the actions it returns
  and the name of every control it draws.
- A mode names the finger zones it owns, and the kernel routes their
  records to it. A stroke is a key and a command: the App maps keys to
  session gestures, so one paint with several fingers is one undo step.
- Side panels and drawers lie over the device, which never moves.
  Opening one is device state with no undo step; it owns the fingers
  under it, and its content is a mode.
- Widgets live in `confu-widgets` (knob, fader, pad, meter, LED, key,
  pedal, screen) and draw the existing art and fonts.
- The device is a fixed scene that zooms and pans, as today.
- Spacing: a panel's inset on every side equals the gap between its
  children, and both stay tight. A wider or narrower space is a named
  choice: a group gap, the bezel, a segmented column, rows kept level
  with a neighbouring grid.
- Knobs in an array are as large as their column allows. Each always
  shows its name; where name and value do not both fit, the value takes
  the name's place while the knob is hovered, turned or in focus.
- Layout and paint time are measured during playback.
- Check: scenario scripts drive the app headless through the semantic
  layer (D6), pressing, dragging and typing by a control's label, and
  compare the song and the engine edits. A mode harness runs one mode on
  a fixed session and checks the actions it returns.

**D5 Design tokens.** The token sheets in `assets/` hold colours,
shadows, type, spacing, radii and motion per theme. They are CSS custom
properties, the form the design tool exports, so a new design drops in
without a second format to keep in step. `confu-widgets` reads them into
typed groups:
- A theme is every `:root` block and its own `[data-theme]` blocks, the
  last declaration winning.
- A skin is one more sheet on top. It can retint a palette colour, which
  every role reading it follows, override any token, or add a theme.
- A name no widget reads, and text below WCAG 2.2 contrast (4.5:1, or
  3:1 for marks), come back as notes. Anything outside the subset is an
  error with its line, never a guess.
- The look is a setting of the device, never song data: the wordmark
  switches it and the host keeps it for the next visit.

**Boards.** The faces of PL-1 and of MX-1 with one to four channels are
drawn from the design hand-off by the board painter in
`confu-widgets` (`board.rs`), not by hand-placed widgets:
- A board file in `assets/boards/` is one paint list for both looks,
  one item a line. A colour both looks share is written once; a token's
  colour is `var(--name)`, so a token sheet or a skin retints it; any
  other is `pair(studio, stage)`. An item's `stage` field holds what
  the stage look changes in its shape. `board::look` resolves a list
  for the theme in use before it is read.
- egui has no gradients or inner shadows, so the painter meshes each
  box as rings of points round its outline. The shapes are kept until
  the place or the pixel density changes.
- A control sheet beside each face (`*-controls.json`) names the
  controls and their drawn states. The face is painted less the
  controls a finger works; `confu-app`'s `faces` module draws those
  from their states each frame. MX-1 with three channels is cut from
  four.
- The faces cost nothing until shown: the web build serves their files
  under `boards/`, the page fetches them when idle and hands each in
  through `ui_board`; native builds include them.
- The set's bar above the device (`product::bar`) is a row of paper
  tapes, one a kind, that stands on the device's top edge at every zoom:
  it chooses what the bench shows (view state, never song data), adds
  decks and takes them away after asking. It is never wider than a
  console: past that it is cropped at both sides, fading where it goes on,
  and slides. Each tape is as wide as the longest name it can have, so
  showing another console moves none. In the decks view every device has
  its own tape and **+** over its middle. The device and its tabs rest
  centred with 8 pixels of bench around them.
- The set's order (`product::Set::row`) is one order for tapes and
  devices. It is view state too: moving a device never moves its mixer
  channel, which goes with its id.
- The bench draws one gear, on the device nearest the middle, and one
  speaker talks, the one of the device in hand (`Bench::fronts`). The modules, the rack, the set clock and the loop
  from GB-1's takes to PL-1 are in [Products](PRODUCTS.md), with the
  recipe every product follows.

**D6 Semantic layer.** Every inventory control has a role, label and value.
AccessKit provides it on native; on the web it is our own hidden DOM
mirror of the AccessKit tree.
- The app sends only the nodes that changed since the last frame, with
  ids mapped to small numbers; a still frame sends nothing.
- The glue keeps one element per node, laid over the canvas at its
  scale: a knob or fader is a native range input with its value text, a
  pad or key a pressed-state button, a meter a meter that takes no
  focus.
- Meters, load and position change the mirror at most four times a
  second and are never announced.
- Tab walks the controls in tree order and leaves the page after the
  last; focus follows both ways.
- One live region, there from page load, speaks the status line and host
  messages: debounced, joined, and a deliberate repeat still spoken.
- Keyboard reach is always on. Touch exploration by a screen reader is
  off until switched on, in Settings or by a "Screen reader" button only
  a screen reader finds, as it routes pointer events through the mirror.
- Check: unit tests of the diff, glue tests on a small fake DOM, and a
  browser journey that tabs through every control and out.

**D7 Strings table.** Tips, errors and manual text live in one table. A
tip may link to a manual section that Short shows; the manual check holds
it there.
The manual has a [guide](MANUAL.md) and a [reference](MANUAL-REFERENCE.md)
that Settings shows in two
readings, Short and Full. In each `##` or `###` section the text before a
`<!-- more -->` line is in both; the rest is Full only. A section that
starts with the marker is Full only, and a heading shows in Short when it
or a child has short text. Links are `[text](#slug)` to GitHub-style
heading slugs. `xtask check` keeps it sound: unique slugs, every link
resolves, short text links only to sections Short shows, one marker per
section, and no code spans.

**D8 Errors and recovery.**
- Errors are typed per crate; user messages come from D7.
- A stalled or failed audio processor is rebuilt, and the graph and
  transport are restored from the session.
- The `interrupted` audio state resumes on the next gesture.
- Check: an injected failure recovers within one second.

## E. Files and assets

**E1 `.confu` container**, a zip of stored entries, written and read by
`confu_legacy::file`. The same song is the same bytes. Media, credits,
signature and view join with the parts that need them.
- A stored first entry `mimetype` names the format, so readers can sniff it.
- `manifest.json`:
  - kind (song, track, preset or kit), `formatVersion`, `minReader`;
  - app and engine version, sample rate, tempo, key, length, title;
  - credits, SPDX licence, packages by digest, optional signature.
- `song.json` in canonical JSON.
- `media/<digest>`, each with its original name, format, rate, channels,
  frames, file digest and original relative path.
- Optional `view.json`; `cache/`, cover and preview can always be rebuilt.

Saving and reading:
- Native save writes a temp file in the same folder, syncs, renames, then
  syncs the folder. In a browser a `.confu` file is a download, packed and
  opened by a module of its own (`confu_file.wasm`) fetched when first
  needed; the song itself is kept by the journal (C10).
- A newer file opens read-only with a notice, is not kept in the browser,
  and is never written over.
- An import puts the file's song in the open one's place, in one undo step.
- A track's file holds a song of that track alone (`Project::alone`), so it
  opens through the same migrations, and joins a song by `Project::graft`:
  instrument, pedals and modulators with their settings, without steps,
  scenes or a place in the mix.
- Check: every legacy song opens and saves losslessly.

**E2 Asset store.**
- Two digests per file: the original file (relink, import dedupe) and the
  canonical PCM (storage key).
- Native rate is kept; resampling happens at load.
- Missing media relinks by digest, then size, then name.
- Files are reference-counted, decoded lazily in a worker, and kept under a
  memory budget with least-recently-used eviction (never audible PCM).
- The browser asks for persistent storage and shows the answer.

**E3 Jobs.** Render, export, analysis and import are jobs with progress,
cancel and a result, through the protocol. Cancel takes effect within
100 ms.

**E4 Settings** live in a separate versioned store, never in the song. A text
from an older version is upgraded one step a version, and one from a newer
version keeps what this build knows.

## F. Hosts and platform

**F1 Layers.** `cargo xtask layers` fails on any upward dependency
([layers](PLATFORM.md#crate-layers)).

**F2 Capabilities.** Hosts declare what they can do (output select, input,
MIDI, files, share, background audio, wake lock, media keys). Features
ask for a capability, never test the platform. Hosts declare them by the
names in `tests/protocol/capabilities.txt`; an app ignores a name it does
not know.

**F3 Portable core.** Everything below the hosts builds for wasm32 and
native. The worklet stays single-threaded; stems, analysis and decoding run
in workers with their own instances.

**F4 Budgets**, recorded in CI:
- first-load compressed size, attributed to groups of crates by
  `cargo xtask web size`, and cold time to the first note;
- mixer open time and main-thread time per edit;
- CPU per module in ns per sample and the worst block;
- memory high-water.

The engine takes its memory when it is made: room for two graphs of the
heaviest demo at the device's rate, the most a load holds at once, since
it frees the graph it replaced on the next block. Loads within it never
grow the memory, and `process` never allocates.

**F5 Handshake.** The host makes the engine with the device's sample rate
and block size (`renderQuantumSize`); the engine answers with a hello: its
protocol and engine versions, rate, largest block, SIMD build, memory
pages and its audio channels in port order. The host refuses an engine older than its protocol (in a browser, a
stale cache) and reloads. Binary fixtures pin the records and the hello.

**F6 Browser life cycle.**
- Hidden, silent pages are throttled after five minutes; a wake lock and a
  media session keep a playing set alive.
- Autoplay waits for the first gesture: a key, a mouse press, or a touch
  as the finger lifts (the standard's activation events).
- Web MIDI is missing on some browsers, and the UI says so (F2).

**F7 Extension seams.** Instruments, effects, sounds and faces from
outside arrive as [packages](PLATFORM.md#community-extensions) after
parity. Until then every layer keeps the door open:
- Projects name modules by descriptor id and version, never by a closed
  enum, and an unknown or missing module opens as a labelled bypass. The
  B3 registry is a table, so WASM modules join it at load time (import-free,
  memory and CPU capped) without a format change.
- Presets, kits and scenes are data read by the C4 reader with C5
  migrations; a preset names its module, so it loads on any track that
  holds that module, including a second instance.
- Widgets draw by role from D5 tokens and a face, never from art fixed in
  code, so a face package swaps knobs, faders, pads and pedals whole.

## G. Quality and tooling

**G1 Oracle.** A reference hash tells us that bytes changed. The current
spec, test and measurement tell us whether the result is right. New features
get tests in the current system. Use the first version to resolve a
`keep` row's behaviour or investigate a regression.

1. **During the rewrite**, `cargo xtask oracle diff all` compares the current
   CLI's renders, compiled patches, descriptors and factory song with
   `tests/oracle/manifest.json` and the latest differences in
   `tests/oracle/approved.json`. The manifest stays frozen. The separate
   `cargo xtask oracle legacy` rebuilds the tagged CLI to reproduce it.
2. **When an output changes**, isolate the cause. Fix unintended changes.
   For an intended change, add a test of the new behaviour and compare the
   affected outputs. For audible changes include measurements and a
   level-matched listen. Record the new hash and reason as a proposal.
   An earlier approval applies only to its exact hash. Only the owner can
   approve a replacement by date. A recorded hash supersedes all earlier
   hashes, including the original. A return to one fails as unexpected.
3. **Before switching the root**, resolve every proposal with the owner.
   Daily checks accept proposed hashes. `cargo xtask milestone M9` rejects
   them. That command runs after the switch, so check the verdicts before
   `cutover.root-switch` as well. A null test alone cannot approve a hash.
4. **After the switch**, `studio.oracle-rebase` records every reference
   from the accepted new app, clears the legacy differences and retires
   the tagged rebuild and its approval path. Future changes to those
   references still require owner approval. Keep the independent DSP,
   migration and geometry tests. See the
   [retirement checks](ENGINEERING-REVIEW.md#retiring-the-legacy-oracle).

**G2 Tests.**
- unit tests;
- property and state-machine tests;
- golden audio and the block-size matrix;
- scenario replay;
- fuzzing of the song reader, protocol decoder and command parser;
- mutation testing of the engine core (`cargo xtask mutants`): each
  planted fault fails a test, or is listed as equivalent with its reason;
  functions are recorded by hash, so a run tests what changed;
- one end-to-end script per mode, driven through `ui.pointer`.

**G3 Counters.** The engine counts late events, event overflow, lost MIDI
and guard trips; the host counts each block's render time as a share of
its budget (a histogram that sets B10's timer errors apart), xruns and
dropped frames. Counts only rise; a debug panel and telemetry show the
change between reads.

**G4 One command.** `cargo xtask check` is the gate CI runs; until the
product ships, clippy, the mutants record and loom only advise, and the
nightly `--strict` run makes them fail. CI runs the gate's parts and the
web tests side by side; a push's CI stays under ten minutes. Beside it,
`cargo deny` and `ledger verify` rerun what the gate does not: on a push
the browser journeys and the oracle, at night every row. `verify` runs the
rows' cargo tests in one invocation per package set and still fails a row
whose filter ran no test. A push reruns only the rows whose line changed or
whose check builds a crate the change reaches: a crate and those depending
on it. A change outside the crates reruns them all, but for files no row
reads (the docs other than the manual and the command reference, the agent
notes, the state file).

**G5 Guards.**
- Own, researched Rust implementations come first. A workspace member may
  name only the external crates on the check's allowlist, each with its
  reason, and every crate in the build must be permissively licensed.
- Brand grep runs before every commit.
- A test count may never drop, and no new ignored tests are allowed.

## H. Protocols

Standards apply at the edges; inside, everything is A2 events, C commands
and frames. Each protocol has one owning crate, a pinned version and a
ledger row. Versions and sources: `lab/research/protocols/` (local).

**H1 Notes at MIDI 2 precision.** The A2 model (note ids, absolute `f32`
per-note expression, pitch in octaves) holds everything MIDI 1.0, MPE and
MIDI 2.0 per-note messages carry, so no later protocol changes the engine.
Mapping lives at the host edge: (channel, key) or the per-note number
becomes a `NoteId`; 7-, 14- and 32-bit values normalise to `f32`; MPE
member channels become `NoteExpr`. MIDI input at M4 (parity, no SysEx);
MPE input at M10 (`proto.mpe-in`).

**H2 MIDI out ports.** An external instrument is the `confu.midi_out`
module (port and channel params, no audio) standing where a track's
instrument would, so live notes, note repeat and sequencer cables reach it
as they reach any instrument. Its encoder writes MIDI 1.0 channel messages
and keeps one note per key per channel: a retrigger sends the off first;
a stop, a target change, leaving the graph or `release_midi` releases
every held key. The engine stamps each message with its absolute frame,
merges a block's by frame (slot order at equal frames, O(n log n)) into
a queue of fixed capacity. A full queue loses and counts starts, but owes
a release: it goes out at the first block with room, before any newer
start on its key, so no key stays held. The host drains after
every block and install and converts frames to device time with a
per-port offset (A1). M6 adds clock out (24 PPQN, start, stop, song
position) aligned to program latency, then clock in with drift smoothing.
- Check: three sequenced notes leave on their exact frames at block sizes
  1 to 1000; stop, removal and release leave no key held, even past a
  full queue; sending touches no heap.

**H3 Audio files.** Our own RIFF writer in `confu-media` (M2): PCM 16 and
24 bit, 32-bit float; the extensible format for PCM above 16 bits and above
two channels (float stereo keeps format 3); `fact` with float; `cue `
markers with labels. 16-bit is TPDF-dithered from counter-based noise, so a
render is the same file every time. The 24-bit writer rounds. M10 adds
broadcast `bext` with `TimeReference` on stems and RF64 for takes past
4 GiB (a reserved `JUNK` chunk becomes `ds64`). Tests read
every file back with a strict reader. Media in `.confu` is FLAC
(RFC 9639); lossy input is decoded once on import and stored as FLAC, so
renders stay deterministic.

**H4 Control and agents.** The C envelope is JSON lines, shaped like
JSON-RPC 2.0 without claiming it; param schemas are JSON Schema 2020-12
generated from the registry (C4). Hashed JSON is RFC 8785 canonical;
integers above 2^53 are strings. An MCP adapter over stdio ships in
`confu-cli` at M3, on the current stateless MCP revision: grants come from
the transport, never a handshake, and jobs map to its tasks extension. MCP
over HTTP (OAuth 2.1, protected-resource metadata, resource indicators)
and OSC 1.0 come after parity with the native host.

**H5 Browser platform.** Each API is feature-detected and degrades as the
[I/O table](PLATFORM.md#studio-io) says.
- M4: AudioWorklet (render-size hint and playback stats where present);
  output device choice with the media-element fallback, our service worker
  for cross-origin isolation, wake lock, media session and MIDI in.
- M5: Pointer Events 3; the WAI-ARIA 1.2 DOM mirror (D6) is our own, as
  the accessibility-tree library has no web adapter.
- M7 records takes. M8 keeps songs in IndexedDB (C10) and their media in
  origin-private storage, with `persist()`, and uses Web Locks and `BroadcastChannel` for one journal writer.
- M10 keeps takes there too and adds browser input with echo cancellation, noise suppression and
  gain control off.

**H6 Loudness.** BS.1770-5 (in `confu-dsp`) feeds R 128 meters:
momentary, short-term, integrated, range and true peak (M6), checked
against the EBU conformance signals. The export report (M10) states
integrated level and true peak against a chosen streaming target.

**H7 Licences.** Specs are free to implement; code is the constraint. G5
refuses copyleft dependencies, MPL-2.0 included; LGPL system audio and
MIDI libraries are linked dynamically, never vendored. Plugins: the open format first, then
the widely supported commercial format through its MIT SDK on a
permissive binding, then the system format on Apple platforms. Network
tempo sync and the low-latency Windows driver interface stay out: their
licences are not taken.

**After parity.** The longer-term plan includes community packages
(faces, sounds, then modules, F7), native audio and MIDI, plugins in H7
order, open DAW project export then import, and MCP over HTTP and OSC.
Other directions include MIDI 2.0 I/O with capability inquiry, network
MIDI 2.0, control surfaces over MIDI, HID and gamepads, and WHIP and HLS
for going live. Private project formats, post-production interchange
(custom licence) and notation exchange stay out of scope.

**Sounds after parity.** Each is a module behind `module!` with its own
face, named by the owner or by what it is; a model follows a circuit or an
instrument, never a product.
- **Panama Automatic**, an autopan pedal: equal-power pan from an LFO
  synced to the engine clock (sine, triangle, slewed square, random),
  with depth, width and a tremolo mode.
- **NaughtyCEO**, an orange four-stage phaser pedal: four all-pass stages
  swept by one LFO through a modelled transistor bias, Speed and a
  feedback switch.
- **Smile Toddler**, a wah pedal with three modes: wah (an inductor
  band-pass swept by its treadle, A5), auto-wah (an envelope follower
  sweeps it) and a vowel mode (formant filters).
- **A pitch pedal** swept by its treadle: bend (fully shifted, heel to toe
  between two intervals), harmony (the dry note with a bent interval),
  detune (a few cents; the treadle sets the mix) and dive. Time domain,
  under 10 ms: two read heads on a delay line spaced by the detected
  period (a 1-bit autocorrelation tracker), crossfaded, reset at attacks.
  The wah and the pitch pedal are two pedals, each with its own treadle;
  they share the treadle's face and code.
- **An amp pedal**: preamp, tone stack and power-amp sag modelled per amp
  family of the 1950s to the 2000s, a clean channel, a noise gate before
  the gain, and a cabinet impulse response from the sample pool.
- **An FM and wavetable synth**: operators that modulate each other,
  wavetables from the pool, unison up to 16 voices a note (detune, spread,
  blend), several envelopes and LFOs through a modulation matrix, macros
  that turn many destinations from one knob, per-note expression (A2).
  Its cost is polyphony × unison, so B10 shedding drops unison first.
- **An electric bass and a single-coil guitar**: waveguide strings from
  the piano's work, pluck and pickup positions, the pickup's coil as a
  resonant low-pass, a passive tone control; slides, bends and mutes as
  per-note expression.
- **A granulator, its own instrument.** It reads the sampler's pool through
  the sampler's interpolating reader, so the sampler keeps its params and
  descriptor. Its grain engine (scheduler, windows, per-grain pitch and
  pan, freeze) lives in the SDK, so a later live grain delay that writes a
  ring buffer reuses it.
- **Also:** a tuner for guitar and bass inputs, a spring reverb
  (dispersive all-pass chirps, which the delay-network reverb cannot
  make), a bit crusher and sample-rate reducer, an octaver, and a vocoder
  with a synth as carrier and an input as modulator.

## Rewrite

The legacy app is frozen on the `legacy` branch and tag `legacy-final`,
and stays live at the site root until the new app reaches parity. The new
app deploys to `/next`. The ledger orders work on all three products. The
[engineering review](ENGINEERING-REVIEW.md) explains the choices and
risks behind that order.

**State files.** Git is the log; these hold only current truth.
- `rewrite/ledger.json` lists every behaviour as `{id, area, behaviour,
  source, decision: keep|change|drop|new, spec, check, milestone, needs,
  passes}`. Only `cargo xtask ledger pass <id>...` sets `passes` after
  a successful check. Several rows can share a step and retain separate
  proofs. CI reruns the checks.
- The ledger is the plan: rows go in milestone order and, within one, in
  the order they are worked. `needs` lists the rows that must pass
  first; `status` shows the rows ready now and what the rest wait on.
  Every product's rows sit in these milestones: a row only one product
  has is in the area named by its code (`pl1`, `mx1`), a row across
  products in `studio` ([Products](PRODUCTS.md#the-recipe)).
- `rewrite/state.json` records `{milestone, blocked: [{row,
  question}]}`. It is overwritten, never appended.
- G1 governs changes to `tests/oracle/`. For a `keep` row, use
  `git log legacy-final` to investigate the original behaviour.

**Session loop.** Follow [the loop](../CONTRIBUTING.md#the-loop) for
selection, batching, checks and handoff. Start each step with the first ready
row. Keep unrelated work and independent risks separate.

At a milestone's end, a fresh reviewer compares the diff to the cited
pattern ids.

**Milestone gates**

- Every row through the milestone passes.
- Every reference has an expected G1 verdict, with no proposals by cutover.
  Where a null test is specified, the residual also meets its limit.
- `cargo xtask check` is green.
- No test was removed.
- The milestone gate below holds.

| Milestone | Ships | Gate |
| --- | --- | --- |
| M0 Freeze | `legacy` branch and tag; legacy site at root; oracle; ledger; xtask | Oracle hashes reproduce on the legacy build |
| M1 Core | Workspace by layer, xtask, CI; `confu-dsp`, `confu-json`, B9 primitives, `confu-sdk` with A1 clock and A2 events | DSP goldens and metrics equal the oracle |
| M2 Engine | `confu-modules` via `module!` (B3), `confu-engine` with B1, B2, B7, B8, B10, B11, H2; `confu-render` with H3, `confu-cli` | Every oracle render bit-exact; block-size matrix green |
| M3 Song | `confu-song`, `confu-legacy`, `confu-session`, `confu-control`: C1–C11, D1; MCP over stdio (H4) | Every legacy song loads, validates and renders equal to the oracle; undo property tests |
| M4 Web host | Worklet shim, engine WASM with SIMD (B13), B9 browser side, F5, F6, D8, B6 | The demo plays at `/next`; touch-to-sound measured |
| M5 Interface | `confu-widgets`, `confu-surface` (D2), `confu-app` with C12: device scene, transport, pads, SEQ; then in slices: first-load and edit-time measures, the mode contract (D4), side panels and drawers, knobs and step locks, tracks and keys, scenes, screen life, the web mirror (D6) | Ledger rows for those areas; owner plays a beat once panels, knobs and step locks land |
| M6 Modes | Playable slices in ledger order. Studio accessibility and views, MX-1 core and first blend, instruments, B5 and FX, B4 taps, mixer with R 128 and sidechains, settings (E4), time signatures, automation and scenes with A5, recording with A3, MIDI, Roll and press budgets | Each area's ledger rows |
| M7 Renders | Offline renders (B12), SHARE's recording in bars | Offline and live renders give the same bits |
| M8 Files | E1–E3, C10 journal, relink | Kill-and-recover; legacy import |
| M9 Parity | GB-1 does what the first version does; PL-1 and MX-1 may be unfinished. Meet floor-device budgets, check the owner's library and screen readers, switch the root and verify rollback. Complete every row through M9 | The root serves the new app and `studio.oracle-rebase` passes |
| M10 After the switch | Stems; PL-1's deck, media, jog, waves and key lock; MX-1's rack; the set on one clock, its takes, library and messages; MPE, more export formats, cue and inputs, treadle pedals, master multiband and mid/side, microtuning, pattern generators, stem separation after its research, final face art and the measured first-load pass | Each area's ledger rows |
