# Commands

Generated from the command registry by `confu commands docs`: do not edit. [commands.schema.json](../tests/protocol/commands.schema.json) states the same rules as JSON Schema.

A client changes a song by sending commands: JSON objects whose `type` names the command. Registry version 1.

- An optional field may be absent or `null`.
- Ranges bound what a client sends. A song may hold values outside them, and undo and scene recall restore those.
- A param value or lock must lie in the param's range, from its module's descriptor, unless it is the value already in place. Params depend on the block, so applying the command checks this.
- IDs are whole numbers from 0 to 4294967295.
- Batches nest at most 8 deep.

| Undo | How history undoes it |
|---|---|
| merge | It assigns one place; repeats to the same place within the coalescing window are one undo step, as a drag is. |
| step | It assigns; one undo step each time. |
| structural | It changes routing or tracks; one undo step, never merged. |
| batch | Its commands are one undo step; repeats merge while they all edit steps of one pattern. |

| Command | Undo | What it does |
|---|---|---|
| [`setSample`](#setsample) | step | Load a sample into a sampler, or empty it. |
| [`setTempo`](#settempo) | merge | Set the tempo. |
| [`setSwing`](#setswing) | merge | Set the swing. |
| [`setTrackName`](#settrackname) | merge | Rename a track. |
| [`setTrackColour`](#settrackcolour) | merge | Colour a track. |
| [`setParam`](#setparam) | merge | Set a block's param, or return it to its default. |
| [`setStep`](#setstep) | merge | Set or clear one step. |
| [`moveNote`](#movenote) | step | Move a melodic note to an empty step, or change its pitch in place. |
| [`editStep`](#editstep) | merge | Change one thing about a step, as a gesture on its pad does. An empty step starts from the track's default step. |
| [`setPattern`](#setpattern) | merge | Replace a whole pattern of one track (paste, clear). |
| [`setBar`](#setbar) | step | Replace one bar of a pattern; the rest of it is kept. |
| [`setLength`](#setlength) | merge | Set how many steps a track plays; steps past it are kept. |
| [`setAutomation`](#setautomation) | merge | Replace a track's automation. |
| [`setArrangement`](#setarrangement) | merge | Replace the arrangement. |
| [`setScene`](#setscene) | merge | Replace a scene (capture, clear). |
| [`insertBlock`](#insertblock) | structural | Insert an effect into a chain. |
| [`removeBlock`](#removeblock) | structural | Remove an effect from its chain. |
| [`addReturn`](#addreturn) | structural | Add a return channel with its pedal. |
| [`removeReturn`](#removereturn) | structural | Remove a return channel. |
| [`setBypass`](#setbypass) | structural | Switch an effect off or on; it keeps its settings. |
| [`setTrails`](#settrails) | structural | Let a bypassed effect's tail ring out, or cut it. |
| [`setKey`](#setkey) | structural | Set the track whose notes duck a ducker. |
| [`moveBlock`](#moveblock) | structural | Move an effect, within its chain or to another. |
| [`replaceInstrument`](#replaceinstrument) | structural | Swap a voice's instrument, keeping its ID and chain. |
| [`replaceTrackMachine`](#replacetrackmachine) | structural | Make a track drum or melodic, or change its note or scale. |
| [`insertTrack`](#inserttrack) | structural | Add a track, with a voice of its own or on an existing one. |
| [`moveTrack`](#movetrack) | structural | Move a track. |
| [`removeTrack`](#removetrack) | structural | Remove a track; its voice goes when no other track plays it. |
| [`removeVoice`](#removevoice) | structural | Remove a voice and the tracks that play it. |
| [`splitTrack`](#splittrack) | structural | Give a track that shares a voice one of its own: a copy of the instrument on a free channel. |
| [`groupTracks`](#grouptracks) | structural | Group adjacent tracks on a new group strip. |
| [`ungroup`](#ungroup) | structural | Remove a group; its tracks feed the master. |
| [`setTrackGroup`](#settrackgroup) | structural | Route a track's voice to a group, or to the master. |
| [`moveGroup`](#movegroup) | structural | Move a group's tracks one place, past the next track or group. |
| [`resizeGroup`](#resizegroup) | structural | Grow a group by the track on its right, or shrink it by its last. |
| [`renameGroup`](#renamegroup) | structural | Rename a group. |
| [`batch`](#batch) | batch | Several commands as one: all apply or none, and one undo step. |

## `setSample`

Load a sample into a sampler, or empty it. Undo: step.

| Field | Type | Meaning |
|---|---|---|
| `block` | ID | The sampler, by block ID. |
| `sample` | [sample](#sample) or `null` | The sample; `null` empties it. |

## `setTempo`

Set the tempo. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `value` | number in [20, 400] BPM | Tempo. |

## `setSwing`

Set the swing. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `value` | number in [0, 1] | Swing: 0 straight, 1 the most. |

## `setTrackName`

Rename a track. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `name` | text of 1 to 8 characters | Its name. |

## `setTrackColour`

Colour a track. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `colour` | colour: `"green"`, `"marine"`, `"orange"`, `"ember"`, `"ice"`, `"amber"` or a lowercase `"#rrggbb"` or `null` | Its colour; `null` takes its role's. |

## `setParam`

Set a block's param, or return it to its default. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `block` | ID | The block, by ID. |
| `param` | param ID | The param. |
| `value` | number or `null` | A value in the param's range; `null` returns it to its default. |

## `setStep`

Set or clear one step. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `pattern` | integer in [0, 15] | Pattern, from 0. |
| `step` | integer in [0, 63] | Step, from 0. |
| `value` | [step](#step) or `null` | The step; `null` clears it. |

## `moveNote`

Move a melodic note to an empty step, or change its pitch in place. Undo: step.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `pattern` | integer in [0, 15] | Pattern, from 0. |
| `from` | integer in [0, 63] | Its step. |
| `to` | integer in [0, 63] | The step it moves to; the same step changes only its pitch. |
| `note` | integer in [-127, 127] semitones | Its note there, above the track's root. |

## `editStep`

Change one thing about a step, as a gesture on its pad does. An empty step starts from the track's default step. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `pattern` | integer in [0, 15] | Pattern, from 0. |
| `step` | integer in [0, 63] | Step, from 0. |
| `edit` | object with one of: `reset` · `velocity` · `note` · `played` · `micro` · `chance` · `condition` · `ratchet` · `length` · `accent` · `chord` · `pitch` · `lock` and `value` | The change, named by its one key. |
| `edit.reset` | `true` | Back to the track's default step. |
| `edit.velocity` | number in [0, 1] | How hard it plays. |
| `edit.note` | integer in [-127, 127] semitones | Melodic note above the track's root. |
| `edit.played` | object | Notes and velocity from one played gesture; each is its own undo step. |
| `edit.played.note` | integer in [-127, 127] semitones | The lowest note, above the root. |
| `edit.played.chord` | list: at most 5 × integer in [-24, 24] semitones | The other notes, from it. |
| `edit.played.velocity` | number in [0, 1] | How hard. |
| `edit.micro` | number in [-0.5, 0.5] steps | Timing offset. |
| `edit.chance` | number in [0, 1] | Chance it plays each time round. |
| `edit.condition` | integer, one of 0, 1, 2, 3, 4, 21, 22, 31, 32, 33, 41, 42, 43, 44, 51, 52, 53, 54, 55, 61, 62, 63, 64, 65, 66, 71, 72, 73, 74, 75, 76, 77, 81, 82, 83, 84, 85, 86, 87, 88 | Trig condition: 0 always, 1 fill, 2 not fill, 3 first, 4 not first, 10·b + a the a-th of every b loops (2 ≤ b ≤ 8, 1 ≤ a ≤ b). |
| `edit.ratchet` | integer in [1, 8] | Hits in the step. |
| `edit.length` | number in [0.05, 64] steps or `null` | The note's own gate; `null` plays the track's. |
| `edit.accent` | boolean | Accented. |
| `edit.chord` | list: at most 5 × integer in [-24, 24] semitones | Extra notes from the step's note, ascending, none of them 0. |
| `edit.pitch` | number in [-127, 127] semitones | Pitch from the voice's tuning, as a lock; 0 removes the lock. |
| `edit.lock` | param ID | Lock this param of the track's instrument. |
| `edit.value` | number or `null` | A value in the param's range; `null` unlocks it. |

## `setPattern`

Replace a whole pattern of one track (paste, clear). Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `pattern` | integer in [0, 15] | Pattern, from 0. |
| `steps` | list: 1 to 64 × [step](#step) or `null` | Its steps from the first; the rest are empty. |

## `setBar`

Replace one bar of a pattern; the rest of it is kept. Undo: step.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `pattern` | integer in [0, 15] | Pattern, from 0. |
| `bar` | integer in [0, 3] | Bar, from 0. |
| `steps` | list: exactly 16 × [step](#step) or `null` | Its steps. |

## `setLength`

Set how many steps a track plays; steps past it are kept. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `length` | integer in [1, 64] steps | Length. |

## `setAutomation`

Replace a track's automation. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `automation` | [automation](#automation) | The automation. |

## `setArrangement`

Replace the arrangement. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `rows` | list: at most 64 × [row](#row) | Its sections in order; none loops the current pattern. |

## `setScene`

Replace a scene (capture, clear). Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `index` | integer in [0, 7] | Scene, from 0. |
| `params` | [params](#params) | The values it recalls. |

## `insertBlock`

Insert an effect into a chain. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `chain` | [chain](#chain) | The chain. |
| `index` | integer in [0, 64] | Where, from the top of the chain. |
| `block` | [insert](#insert) | The effect. |

## `removeBlock`

Remove an effect from its chain. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `block` | ID | The block, by ID. |

## `addReturn`

Add a return channel with its pedal. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `send` | integer in [0, 7] | Its send, from 0 (A). |
| `block` | [insert](#insert) | Its pedal. |

## `removeReturn`

Remove a return channel. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `send` | integer in [0, 7] | Its send, from 0 (A). |

## `setBypass`

Switch an effect off or on; it keeps its settings. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `block` | ID | The block, by ID. |
| `bypass` | boolean | Off. |

## `setTrails`

Let a bypassed effect's tail ring out, or cut it. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `block` | ID | The block, by ID. |
| `trails` | boolean | Ring out. |

## `setKey`

Set the track whose notes duck a ducker. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `block` | ID | The block, by ID. |
| `key` | ID or `null` | The track, by ID; `null` for none. |

## `moveBlock`

Move an effect, within its chain or to another. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `block` | ID | The block, by ID. |
| `chain` | [chain](#chain) | The chain. |
| `index` | integer in [0, 64] | Where, from the top of the chain. |

## `replaceInstrument`

Swap a voice's instrument, keeping its ID and chain. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `block` | ID | The instrument, by block ID. |
| `module` | [sound module](#modules) | The new instrument. |

## `replaceTrackMachine`

Make a track drum or melodic, or change its note or scale. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `machine` | [machine](#machine) | What it plays. |

## `insertTrack`

Add a track, with a voice of its own or on an existing one. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `index` | integer in [0, 64] | Where, from the first track. |
| `track` | [track](#track) | The track. |
| `voice` | [voice](#voice) (optional) | Its new voice; absent plays the voice its instrument starts. |

## `moveTrack`

Move a track. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `index` | integer in [0, 64] | Where, from the first track. |

## `removeTrack`

Remove a track; its voice goes when no other track plays it. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |

## `removeVoice`

Remove a voice and the tracks that play it. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `instrument` | ID | The voice, by its instrument's block ID. |

## `splitTrack`

Give a track that shares a voice one of its own: a copy of the instrument on a free channel. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `instrument` | ID | The copy's block ID, unused in the song. |
| `channel` | integer in [0, 15] | Its mixer channel, free. |

## `groupTracks`

Group adjacent tracks on a new group strip. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `tracks` | list: at least 1 × ID | The tracks, by ID, side by side. |
| `strip` | ID | The strip's block ID, unused in the song. |
| `name` | text of 1 to 8 characters | Its name. |

## `ungroup`

Remove a group; its tracks feed the master. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `group` | ID | The group, by strip ID. |

## `setTrackGroup`

Route a track's voice to a group, or to the master. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `group` | ID or `null` | The group, by strip ID; `null` for the master. |

## `moveGroup`

Move a group's tracks one place, past the next track or group. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `group` | ID | The group, by strip ID. |
| `step` | integer, one of -1, 1 | -1 left, 1 right. |

## `resizeGroup`

Grow a group by the track on its right, or shrink it by its last. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `group` | ID | The group, by strip ID. |
| `grow` | boolean | Grow; false shrinks. |

## `renameGroup`

Rename a group. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `group` | ID | The group, by strip ID. |
| `name` | text of 1 to 8 characters | Its name. |

## `batch`

Several commands as one: all apply or none, and one undo step. Undo: batch.

| Field | Type | Meaning |
|---|---|---|
| `commands` | list: any number × [command](#commands) | The commands, in order. |

## Shapes

### step

One step that plays; `null` in its place is an empty step.

| Field | Type | Meaning |
|---|---|---|
| `velocity` | number in [0, 1] | How hard it plays. |
| `chance` | number in [0, 1] | Chance it plays each time round. |
| `condition` | integer, one of 0, 1, 2, 3, 4, 21, 22, 31, 32, 33, 41, 42, 43, 44, 51, 52, 53, 54, 55, 61, 62, 63, 64, 65, 66, 71, 72, 73, 74, 75, 76, 77, 81, 82, 83, 84, 85, 86, 87, 88 | Trig condition: 0 always, 1 fill, 2 not fill, 3 first, 4 not first, 10·b + a the a-th of every b loops (2 ≤ b ≤ 8, 1 ≤ a ≤ b). |
| `ratchet` | integer in [1, 8] | Hits in the step. |
| `micro` | number in [-0.5, 0.5] steps | Timing offset. |
| `locks` | map: param ID → number, at most 4 entries | Param locks of the track's instrument, param ID → value in the param's range. An accent takes one of the slots. |
| `accent` | boolean (optional) | Accented. |
| `note` | integer in [-127, 127] semitones (optional) | Melodic note above the track's root; drum steps have none. |
| `length` | number in [0.05, 64] steps (optional) | The note's own gate; absent plays the track's. |
| `chord` | list: at most 5 × integer in [-24, 24] semitones (optional) | Extra notes from the step's note, ascending, none of them 0. |

### machine

What a track plays: one drum note, or notes on a scale.

**`kind`: `"drum"`**: A drum track: one note.

| Field | Type | Meaning |
|---|---|---|
| `note` | integer in [0, 127] | The MIDI note it plays. |

**`kind`: `"melodic"`**: A melodic track: notes on a scale.

| Field | Type | Meaning |
|---|---|---|
| `root` | number in [-8, 8] octaves | Root, from middle C. |
| `rows` | list: at least 1 × number in [-128, 128] semitones | The scale: the pad rows, in semitones from the root. |
| `gate` | number in [0.05, 64] steps | How long notes hold. |

### track

A new track, with no steps yet.

**`kind`: `"drum"`**: A drum track: one note.

| Field | Type | Meaning |
|---|---|---|
| `name` | text of 1 to 8 characters | Its name. |
| `note` | integer in [0, 127] | The MIDI note it plays. |
| `id` | ID | Its ID, unused in the song. |
| `instrument` | ID | The instrument it plays, by block ID. |

**`kind`: `"melodic"`**: A melodic track: notes on a scale.

| Field | Type | Meaning |
|---|---|---|
| `name` | text of 1 to 8 characters | Its name. |
| `id` | ID | Its ID, unused in the song. |
| `instrument` | ID | The instrument it plays, by block ID. |
| `root` | number in [-8, 8] octaves | Root, from middle C. |
| `rows` | list: at least 1 × number in [-128, 128] semitones | The scale: the pad rows, in semitones from the root. |
| `gate` | number in [0.05, 64] steps | How long notes hold. |

### instrument

The instrument at the head of a voice.

| Field | Type | Meaning |
|---|---|---|
| `id` | ID | Its block ID, unused in the song. |
| `module` | [sound module](#modules) | Its module. |

### insert

An effect in a chain.

| Field | Type | Meaning |
|---|---|---|
| `id` | ID | Its block ID, unused in the song. |
| `module` | [effect module](#modules) | Its module. |
| `bypass` | boolean (optional) | Switched off: it keeps its settings and the signal goes around it. |
| `trails` | boolean (optional) | When bypassed, its tail rings out instead of stopping. |
| `key` | ID (optional) | A ducker's key: the track whose notes duck it. |

### voice

A mixer channel with its instrument and inserts.

| Field | Type | Meaning |
|---|---|---|
| `channel` | integer in [0, 15] | Mixer channel, from 0. |
| `instrument` | [instrument](#instrument) | The instrument. |
| `effects` | list: at most 64 × [insert](#insert) | Inserts in signal order. |
| `group` | ID (optional) | The group it feeds, by strip ID; absent feeds the master. |

### chain

A chain of inserts.

**`kind`: `"voice"`**: A voice's inserts.

| Field | Type | Meaning |
|---|---|---|
| `instrument` | ID | The voice, by its instrument's block ID. |

**`kind`: `"master"`**: The master inserts, before the limiter.

No other fields.

**`kind`: `"group"`**: A group's inserts.

| Field | Type | Meaning |
|---|---|---|
| `group` | ID | The group, by strip ID. |

**`kind`: `"return"`**: A return channel's pedal.

| Field | Type | Meaning |
|---|---|---|
| `send` | integer in [0, 7] | The send, from 0 (A). |

### sample

A sample file in the song's media, by content hash.

| Field | Type | Meaning |
|---|---|---|
| `hash` | SHA-256 as 64 lowercase hex digits | SHA-256 of the canonical file. |
| `name` | text of 1 to 120 characters | File name to show. |
| `bytes` | integer in [20, 8388624] bytes, a multiple of 4 | Size of the canonical file, header included. |

### automation

A track's automation: drawn lanes and LFOs on its instrument's params.

| Field | Type | Meaning |
|---|---|---|
| `lanes` | list: at most 4 × object (optional) | Drawn lanes. |
| `lanes[].param` | param ID | The param, unique among lanes. |
| `lanes[].points` | list: 1 to 32 × tuple (number in [0, 64) steps; number in [0, 1]; number in [-1, 1]) | Breakpoints `[at, value, tension]`, ascending in `at`; value is normalized, tension bends the segment after it. |
| `lfos` | list: at most 2 × object (optional) | LFOs. |
| `lfos[].param` | param ID | The param it moves. |
| `lfos[].rate` | number in [0.25, 256] steps | One cycle. |
| `lfos[].depth` | number in [-1, 1] | Normalized amount. |
| `lfos[].phase` | number in [0, 1) (optional) | Start phase; absent is 0. |
| `lfos[].retrigger` | `"free"`, `"bar"` or `"note"` (optional) | What restarts it: nothing (from the song's start), each bar or each note; absent is free. |
| `lfos[].shape` | list: 1 to 32 × tuple (number in [0, 1); number in [-1, 1]; number in [-1, 1]) | One cycle as breakpoints `[at, value, tension]`, ascending in `at`. |

### params

Param values: block ID → param ID → value in the param's range.

Type: map: ID → map: param ID → number.

### row

A section of the arrangement.

| Field | Type | Meaning |
|---|---|---|
| `pattern` | integer in [0, 15] | The pattern every track plays. |
| `bars` | integer in [1, 64] bars | Length. |
| `lanes` | map: ID → integer in [0, 15] (optional) | Track ID → pattern, for tracks that play another one. |

## Modules

| Family | Module IDs |
|---|---|
| sound | `confu.osc`, `confu.synth`, `confu.drums`, `confu.acid`, `confu.mono`, `confu.poly`, `confu.piano`, `confu.sampler`, `confu.midi_out` |
| effect | `confu.delay`, `confu.reverb`, `confu.punch`, `confu.compressor`, `confu.ducker`, `confu.eq`, `confu.overdrive`, `confu.saturator`, `confu.distortion`, `confu.fuzz`, `confu.ensemble`, `confu.echo` |
