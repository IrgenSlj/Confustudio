# Commands

Generated from the command registry by `confu commands docs`: do not edit. [commands.schema.json](../tests/protocol/commands.schema.json) states the same rules as JSON Schema.

A client changes a song by sending commands: JSON objects whose `type` names the command. Registry version 5.

- An optional field may be absent or `null`.
- Ranges bound what a client sends. A song may hold values outside them, and undo and scene recall restore those.
- A param value or lock must lie in the param's range, from its module's descriptor, unless it is the value already in place. Params depend on the block, so applying the command checks this.
- IDs are whole numbers from 0 to 4294967295.
- Batches nest at most 8 deep.

| Undo | How history undoes it |
|---|---|
| merge | It assigns one place, which a gesture may hold: all of one gesture's values are one undo step, as a drag is. |
| step | It assigns; one undo step each time. |
| structural | It changes routing or tracks; one undo step, never part of a gesture. |
| batch | Its commands are one undo step; a gesture may hold it while they all edit steps of one pattern. |

| Command | Undo | What it does |
|---|---|---|
| [`setRecording`](#setrecording) | step | Keep a recording in the song, in place of another, or take one out that no sound uses. |
| [`setSound`](#setsound) | merge | Put a sound in the song's bank, in place of another, or take one out that no sampler plays. |
| [`playSound`](#playsound) | step | Give a sampler a sound of the bank to play, or none. |
| [`mapKnob`](#mapknob) | merge | Tie a knob, fader or button of MIDI gear to a control of the song, or let it go. |
| [`setTempo`](#settempo) | merge | Set a song's tempo. |
| [`setSwing`](#setswing) | merge | Set a song's swing. |
| [`setSwingGrid`](#setswinggrid) | merge | Choose what a song's swing leans on. |
| [`setSignature`](#setsignature) | merge | Set a song's time signature. |
| [`setScale`](#setscale) | merge | Set a song's key and scale: what the piano roll and the pads light on every melodic track. It moves no note. |
| [`setGroupSwing`](#setgroupswing) | merge | Set the swing a group's tracks add to the song's. |
| [`setTrackSwing`](#settrackswing) | merge | Set the swing a track adds to its group's and the song's. |
| [`setTrackFine`](#settrackfine) | merge | Tune a melodic track's notes, on whatever instrument plays them. |
| [`setTuning`](#settuning) | merge | Tune a song's keys: which pitch each plays on every melodic track without its own tuning. Notes that sound keep theirs. |
| [`setTrackTuning`](#settracktuning) | merge | Tune the keys of one melodic track. |
| [`setTrackName`](#settrackname) | merge | Rename a track. |
| [`setTrackColour`](#settrackcolour) | merge | Colour a track. |
| [`setTrackMidiChannel`](#settrackmidichannel) | merge | Claim a MIDI channel for a track: a note on it plays the track whatever is selected, and every track claiming it plays together. |
| [`setTrackInput`](#settrackinput) | merge | Set the audio input a track samples, or where the gear it plays comes back. Inputs are logical: the host's device setup maps them to device channels. |
| [`setStick`](#setstick) | merge | Set what the performance strip's stick moves on a track while it is pushed. It moves nothing in the song. |
| [`setParam`](#setparam) | merge | Set a block's param, or return it to its default. |
| [`setStep`](#setstep) | merge | Set or clear one step. |
| [`moveNote`](#movenote) | step | Move a melodic note to an empty step, or change its pitch in place. |
| [`editStep`](#editstep) | merge | Change one thing about a step, as a gesture on its pad does. An empty step starts from the track's default step. |
| [`setSteps`](#setsteps) | merge | Replace all the steps of one track in a pattern (paste, clear). |
| [`setBar`](#setbar) | step | Replace a bar of a track in a pattern, or a part of one; the rest is kept. |
| [`setDice`](#setdice) | merge | Set what a track rolls in a pattern: how its steps vary as they play, and the rhythm they were dealt. It writes no steps. |
| [`setLength`](#setlength) | merge | Set how many steps a track plays in a pattern; steps past it are kept. |
| [`setCurve`](#setcurve) | merge | Draw a control's curve in a pattern or over a section, or take it away. |
| [`setShape`](#setshape) | merge | Draw a modulator's wave. |
| [`setRoute`](#setroute) | merge | Let a modulator move a param. |
| [`setRows`](#setrows) | merge | Replace a song's rows. |
| [`addPattern`](#addpattern) | step | Add a pattern to the bank: a copy of another, which then changes apart, or empty. |
| [`removePattern`](#removepattern) | step | Remove a pattern and every song row that plays it; the bank keeps at least one. |
| [`renamePattern`](#renamepattern) | merge | Rename a pattern. |
| [`movePattern`](#movepattern) | step | Move a pattern in the bank. |
| [`addSong`](#addsong) | step | Add a song: a copy of another's tempo, swing, signature, scale and rows, or empty. |
| [`removeSong`](#removesong) | step | Remove a song; the project keeps at least one. |
| [`renameSong`](#renamesong) | merge | Rename a song. |
| [`moveSong`](#movesong) | step | Move a song among the songs. |
| [`setScene`](#setscene) | merge | Replace a scene (paste, clear). |
| [`lockScene`](#lockscene) | merge | Set a param's value in a scene, or let it play the song's. |
| [`assignScene`](#assignscene) | merge | Put a scene on A or B, the ends of the scenes' fader. |
| [`insertBlock`](#insertblock) | structural | Insert an effect into a chain. |
| [`removeBlock`](#removeblock) | structural | Remove an effect from its chain, or a modulator and its routes. |
| [`addModulator`](#addmodulator) | structural | Add a modulator, such as an LFO. |
| [`addReturn`](#addreturn) | structural | Add a return channel with its pedal. |
| [`removeReturn`](#removereturn) | structural | Remove a return channel. |
| [`setBypass`](#setbypass) | structural | Switch an effect off or on; it keeps its settings. |
| [`setTrails`](#settrails) | structural | Let a bypassed effect's tail ring out, or cut it. |
| [`setKey`](#setkey) | structural | Set what a ducker or a compressor follows. A ducker hears its key only while its `source` is 1 (Key). |
| [`moveBlock`](#moveblock) | structural | Move an effect, within its chain or to another. |
| [`replaceInstrument`](#replaceinstrument) | structural | Swap a voice's instrument, keeping its ID and chain. |
| [`replaceTrackMachine`](#replacetrackmachine) | structural | Make a track a drum lane, melodic or a kit, or change its note or scale. A drum lane given another note keeps its instrument; most changes of kind bring a new one. |
| [`insertTrack`](#inserttrack) | structural | Add a track, with a voice of its own or on an existing one. |
| [`moveTrack`](#movetrack) | structural | Move a track. |
| [`removeTrack`](#removetrack) | structural | Remove a track. Its voice stays, on its channel: `removeVoice` takes it out. |
| [`removeVoice`](#removevoice) | structural | Remove a voice that no track plays any more, with its effects, and free its channel. |
| [`splitTrack`](#splittrack) | structural | Give a track that shares a voice one of its own: a copy of the instrument on a free channel. |
| [`groupTracks`](#grouptracks) | structural | Group adjacent tracks on a new group strip. |
| [`ungroup`](#ungroup) | structural | Remove a group; its tracks feed the master. |
| [`setTrackGroup`](#settrackgroup) | structural | Route a track's voice to a group, or to the master. |
| [`moveGroup`](#movegroup) | structural | Move a group's tracks one place, past the next track or group. |
| [`resizeGroup`](#resizegroup) | structural | Grow a group by the track on its right, or shrink it by its last. |
| [`renameGroup`](#renamegroup) | structural | Rename a group. |
| [`batch`](#batch) | batch | Several commands as one: all apply or none, and one undo step. |

## `setRecording`

Keep a recording in the song, in place of another, or take one out that no sound uses. Undo: step.

| Field | Type | Meaning |
|---|---|---|
| `recording` | integer in [0, 255] | The recording, by number. |
| `value` | [sample](#sample) or `null` | Its file; `null` takes it out. |

## `setSound`

Put a sound in the song's bank, in place of another, or take one out that no sampler plays. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `sound` | integer in [0, 127] | The sound, by number. |
| `value` | [sound](#sound) or `null` | What it plays; `null` takes it out. |

## `playSound`

Give a sampler a sound of the bank to play, or none. Undo: step.

| Field | Type | Meaning |
|---|---|---|
| `block` | ID | The sampler, by block ID. |
| `sound` | integer in [0, 127] or `null` | The sound, by number; `null` plays nothing. |

## `mapKnob`

Tie a knob, fader or button of MIDI gear to a control of the song, or let it go. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `channel` | integer in [1, 16] | The channel it sends on. |
| `controller` | integer in [0, 119] | Its controller number. |
| `to` | [turned](#turned) or `null` | What it turns; `null` lets it go. |

## `setTempo`

Set a song's tempo. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `song` | integer in [0, 63] | The song, by ID. |
| `tempo` | number in [20, 400] BPM | Tempo. |

## `setSwing`

Set a song's swing. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `song` | integer in [0, 63] | The song, by ID. |
| `swing` | number in [0, 1] | Swing: 0 straight, 1 the most. |

## `setSwingGrid`

Choose what a song's swing leans on. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `song` | integer in [0, 63] | The song, by ID. |
| `grid` | integer, one of 8, 16 | Every second eighth (8) or sixteenth (16). |

## `setSignature`

Set a song's time signature. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `song` | integer in [0, 63] | The song, by ID. |
| `signature` | `"2/4"`, `"3/4"`, `"4/4"`, `"5/4"`, `"6/4"`, `"7/4"`, `"4/8"`, `"5/8"`, `"6/8"`, `"7/8"`, `"8/8"`, `"9/8"`, `"10/8"`, `"11/8"`, `"12/8"`, `"13/8"`, `"14/8"` or `"15/8"` | Its beats and bars. |

## `setScale`

Set a song's key and scale: what the piano roll and the pads light on every melodic track. It moves no note. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `song` | integer in [0, 63] | The song, by ID. |
| `scale` | [scale](#scale) or `null` | The key and scale; `null` is chromatic on C. |

## `setGroupSwing`

Set the swing a group's tracks add to the song's. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `group` | ID | The group, by strip ID. |
| `swing` | number in [0, 1] | Swing: 0 follows the song. |

## `setTrackSwing`

Set the swing a track adds to its group's and the song's. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `swing` | number in [0, 1] | Swing: 0 follows its group and the song. |

## `setTrackFine`

Tune a melodic track's notes, on whatever instrument plays them. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `cents` | number in [-100, 100] cents | How far up, or down below 0. |

## `setTuning`

Tune a song's keys: which pitch each plays on every melodic track without its own tuning. Notes that sound keep theirs. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `song` | integer in [0, 63] | The song, by ID. |
| `tuning` | [tuning](#tuning) or `null` | The tuning; `null` is equal temperament. |

## `setTrackTuning`

Tune the keys of one melodic track. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `tuning` | [tuning](#tuning) or `null` | The tuning; `null` follows the song's. |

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

## `setTrackMidiChannel`

Claim a MIDI channel for a track: a note on it plays the track whatever is selected, and every track claiming it plays together. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `channel` | integer in [1, 16] or `null` | The channel; `null` follows the selection. |

## `setTrackInput`

Set the audio input a track samples, or where the gear it plays comes back. Inputs are logical: the host's device setup maps them to device channels. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `input` | list: 1 to 2 × integer in [1, 32] or `null` | One input, or left and right; `null` takes none. |

## `setStick`

Set what the performance strip's stick moves on a track while it is pushed. It moves nothing in the song. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `stick` | [stick](#stick) or `null` | Its four ways; `null` starts with pitch and vibrato, or a drum's tune and decay. |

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
| `pattern` | integer in [0, 63] | The pattern, by ID. |
| `step` | integer in [0, 63] | Step, from 0. |
| `value` | [step](#step) or `null` | The step; `null` clears it. |

## `moveNote`

Move a melodic note to an empty step, or change its pitch in place. Undo: step.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `pattern` | integer in [0, 63] | The pattern, by ID. |
| `from` | integer in [0, 63] | Its step. |
| `to` | integer in [0, 63] | The step it moves to; the same step changes only its pitch. |
| `note` | integer in [-127, 127] semitones | Its note there, above the track's root. |

## `editStep`

Change one thing about a step, as a gesture on its pad does. An empty step starts from the track's default step. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `pattern` | integer in [0, 63] | The pattern, by ID. |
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

## `setSteps`

Replace all the steps of one track in a pattern (paste, clear). Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `pattern` | integer in [0, 63] | The pattern, by ID. |
| `steps` | list: 1 to 64 × [step](#step) or `null` | Its steps from the first; the rest are empty. |

## `setBar`

Replace a bar of a track in a pattern, or a part of one; the rest is kept. Undo: step.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `pattern` | integer in [0, 63] | The pattern, by ID. |
| `step` | integer in [0, 63] | The first step replaced. |
| `steps` | list: 1 to 16 × [step](#step) or `null` | Its steps. |

## `setDice`

Set what a track rolls in a pattern: how its steps vary as they play, and the rhythm they were dealt. It writes no steps. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `pattern` | integer in [0, 63] | The pattern, by ID. |
| `dice` | [dice](#dice) | The rolls; `{}` for none. |

## `setLength`

Set how many steps a track plays in a pattern; steps past it are kept. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `pattern` | integer in [0, 63] | The pattern, by ID. |
| `length` | integer in [1, 64] steps | Length. |

## `setCurve`

Draw a control's curve in a pattern or over a section, or take it away. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `block` | ID | The block with the control: an instrument, a pedal, an LFO, a group, the master or the mixer, which also has `fill`. |
| `param` | param ID | The param. |
| `over` | object with one of: `pattern` · `row` and `song` | What it runs over: the loop of a pattern, or a section of a song. |
| `over.pattern` | integer in [0, 63] | The pattern, by ID. |
| `over.row` | integer in [0, 63] | The section, by its row. |
| `over.song` | integer in [0, 63] | The song, by ID. |
| `points` | [curve](#curve) or `null` | The curve; `null` takes it away. |

## `setShape`

Draw a modulator's wave. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `block` | ID | The modulator, by block ID. |
| `shape` | [shape](#shape) | The wave. |

## `setRoute`

Let a modulator move a param. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `from` | ID | The modulator, by block ID. |
| `output` | `"out"` | Its output. |
| `to` | ID | The block it moves, by ID. |
| `param` | param ID | The param it moves. |
| `amount` | number in [-1, 1] or `null` | How much of the param's range a full output moves it; `null` removes the route. |

## `setRows`

Replace a song's rows. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `song` | integer in [0, 63] | The song, by ID. |
| `rows` | list: at most 64 × [row](#row) | Its rows in order; none loops the current pattern. |

## `addPattern`

Add a pattern to the bank: a copy of another, which then changes apart, or empty. Undo: step.

| Field | Type | Meaning |
|---|---|---|
| `pattern` | integer in [0, 63] | Its ID, unused in the bank. |
| `name` | text of 1 to 8 characters | Its name. |
| `copy` | integer in [0, 63] (optional) | The pattern to copy; absent is empty. |
| `at` | integer in [0, 63] | Its place in the bank, from 0. |

## `removePattern`

Remove a pattern and every song row that plays it; the bank keeps at least one. Undo: step.

| Field | Type | Meaning |
|---|---|---|
| `pattern` | integer in [0, 63] | The pattern, by ID. |

## `renamePattern`

Rename a pattern. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `pattern` | integer in [0, 63] | The pattern, by ID. |
| `name` | text of 1 to 8 characters | Its name. |

## `movePattern`

Move a pattern in the bank. Undo: step.

| Field | Type | Meaning |
|---|---|---|
| `pattern` | integer in [0, 63] | The pattern, by ID. |
| `at` | integer in [0, 63] | Its new place, from 0. |

## `addSong`

Add a song: a copy of another's tempo, swing, signature, scale and rows, or empty. Undo: step.

| Field | Type | Meaning |
|---|---|---|
| `song` | integer in [0, 63] | Its ID, unused in the project. |
| `name` | text of 1 to 32 characters | Its name. |
| `copy` | integer in [0, 63] (optional) | The song to copy; absent is empty. |
| `at` | integer in [0, 63] | Its place among the songs, from 0. |

## `removeSong`

Remove a song; the project keeps at least one. Undo: step.

| Field | Type | Meaning |
|---|---|---|
| `song` | integer in [0, 63] | The song, by ID. |

## `renameSong`

Rename a song. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `song` | integer in [0, 63] | The song, by ID. |
| `name` | text of 1 to 32 characters | Its name. |

## `moveSong`

Move a song among the songs. Undo: step.

| Field | Type | Meaning |
|---|---|---|
| `song` | integer in [0, 63] | The song, by ID. |
| `at` | integer in [0, 63] | Its new place, from 0. |

## `setScene`

Replace a scene (paste, clear). Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `index` | integer in [0, 15] | Scene, from 0. |
| `params` | [params](#params) | The values it recalls. |

## `lockScene`

Set a param's value in a scene, or let it play the song's. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `index` | integer in [0, 15] | Scene, from 0. |
| `block` | ID | The block, by ID. |
| `param` | param ID | The param. |
| `value` | number or `null` | A value in the param's range; `null` lets it go. |

## `assignScene`

Put a scene on A or B, the ends of the scenes' fader. Undo: merge.

| Field | Type | Meaning |
|---|---|---|
| `end` | `"a"` or `"b"` | Which end. |
| `index` | integer in [0, 15] | Scene, from 0. |

## `insertBlock`

Insert an effect into a chain. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `chain` | [chain](#chain) | The chain. |
| `index` | integer in [0, 256] | Where, from the top of the chain. |
| `block` | [insert](#insert) | The effect. |

## `removeBlock`

Remove an effect from its chain, or a modulator and its routes. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `block` | ID | The block, by ID. |

## `addModulator`

Add a modulator, such as an LFO. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `modulator` | [modulator](#modulator) | The modulator. |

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

Set what a ducker or a compressor follows. A ducker hears its key only while its `source` is 1 (Key). Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `block` | ID | The block, by ID. |
| `key` | [key](#key) or `null` | The key; `null` for its own input. |

## `moveBlock`

Move an effect, within its chain or to another. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `block` | ID | The block, by ID. |
| `chain` | [chain](#chain) | The chain. |
| `index` | integer in [0, 256] | Where, from the top of the chain. |

## `replaceInstrument`

Swap a voice's instrument, keeping its ID and chain. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `block` | ID | The instrument, by block ID. |
| `module` | [sound module](#modules) | The new instrument. |

## `replaceTrackMachine`

Make a track a drum lane, melodic or a kit, or change its note or scale. A drum lane given another note keeps its instrument; most changes of kind bring a new one. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `machine` | [machine](#machine) | What it plays. |

## `insertTrack`

Add a track, with a voice of its own or on an existing one. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `index` | integer in [0, 256] | Where, from the first track. |
| `track` | [track](#track) | The track. |
| `voice` | [voice](#voice) (optional) | Its new voice; absent plays the voice its instrument starts. |

## `moveTrack`

Move a track. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |
| `index` | integer in [0, 256] | Where, from the first track. |

## `removeTrack`

Remove a track. Its voice stays, on its channel: `removeVoice` takes it out. Undo: structural.

| Field | Type | Meaning |
|---|---|---|
| `track` | ID | The track, by ID. |

## `removeVoice`

Remove a voice that no track plays any more, with its effects, and free its channel. Undo: structural.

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
| `hits` | list: at most 64 × tuple (number in [-0.75, 0.75] steps; integer in [-127, 127] semitones; number in [0, 1]; number in [0.001, 64] steps) (optional) | Hits as they were played, `[time, note, velocity, length]`, ascending: from the step's start and its note, and a share of its velocity. They play in place of its note, chord, ratchet and length, which it then leaves plain. |

### machine

What a track plays: one drum note, notes on a scale, or a kit's pads.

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

**`kind`: `"kit"`**: A kit track: a step's notes are pads, each a sound of its own.

No other fields.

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

**`kind`: `"kit"`**: A kit track: a step's notes are pads, each a sound of its own.

| Field | Type | Meaning |
|---|---|---|
| `name` | text of 1 to 8 characters | Its name. |
| `id` | ID | Its ID, unused in the song. |
| `instrument` | ID | The instrument it plays, by block ID. |

### instrument

The instrument at the head of a voice.

| Field | Type | Meaning |
|---|---|---|
| `id` | ID | Its block ID, unused in the song. |
| `module` | [sound module](#modules) | Its module. |

### key

What a ducker or a compressor follows: a track's notes, its sound before the mixer, or a return's sound. A return keys only the master's pedals and other returns, and nothing follows itself.

**`notes`: ID**: The track whose notes it follows.

No other fields.

**`sound`: ID**: The track whose sound it follows.

No other fields.

**`return`: integer in [0, 7]**: The return it follows, by send, from 0 (A).

No other fields.

### insert

An effect in a chain.

| Field | Type | Meaning |
|---|---|---|
| `id` | ID | Its block ID, unused in the song. |
| `module` | [effect module](#modules) | Its module. |
| `bypass` | boolean (optional) | Switched off: it keeps its settings and the signal goes around it. |
| `trails` | boolean (optional) | When bypassed, its tail rings out instead of stopping. |
| `key` | [key](#key) (optional) | What a ducker or a compressor follows in place of its input. |

### voice

A mixer channel with its instrument and inserts.

| Field | Type | Meaning |
|---|---|---|
| `channel` | integer in [0, 15] | Mixer channel, from 0. |
| `instrument` | [instrument](#instrument) | The instrument. |
| `effects` | list: at most 256 × [insert](#insert) | Inserts in signal order. |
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

A recording in the song's media, by content hash.

| Field | Type | Meaning |
|---|---|---|
| `hash` | SHA-256 as 64 lowercase hex digits | SHA-256 of the canonical file. |
| `name` | text of 1 to 120 characters | File name to show. |
| `bytes` | integer in [20, 100663312] bytes, a multiple of 4 | Size of the canonical file, header included. |

### region

A piece of a recording, on a pad or over the keys.

| Field | Type | Meaning |
|---|---|---|
| `pad` | integer in [0, 63] (optional) | The pad that plays it; absent plays it over the keys, at pitch from C4. |
| `recording` | integer in [0, 255] | The recording, by number. |
| `start` | integer in [0, 16777215] frames (optional) | Its first frame; absent is the recording's first. |
| `end` | integer in [1, 16777216] frames (optional) | The frame it ends before; absent is the recording's end. |
| `tune` | number in [-48, 48] semitones (optional) | From the pitch it was recorded at. |
| `gain` | number in [0, 4] (optional) | Its level. |

### sound

What a sampler plays: a loop in pieces, a kit, or a recording over the keys.

| Field | Type | Meaning |
|---|---|---|
| `name` | text of 1 to 120 characters | Its name. |
| `regions` | list: at most 64 × [region](#region) | Its pieces, ascending by pad, the one over the keys first. |

### curve

Its points alone, or an object with `points`, and `every`, "bar" or "beat", where a pattern's curve goes round that often from the pattern's start, and `off`, true where it is kept but not played.

Type: [points](#points) or object.

### points

Points ascending in steps, below 64 in a pattern, or in sixteenths of a whole section, with values in the control's own unit, as `setParam` takes them. `[at, value]` draws a line to the next point, a third item from -1 to 1 bends it, `[at, value, "hold"]` stays, and `[at, null]` lets go: the control's own value rules until the next point. The first value counts from the loop's start and the last to its end. Switches and choices always hold.

Type: list: 1 to 256 × tuple (number in [0, 1920) steps; number or `null`), tuple (number in [0, 1920) steps; number; number in [-1, 1]) or tuple (number in [0, 1920) steps; number; `"hold"`).

### shape

One cycle as breakpoints `[at, value, tension]`, ascending in `at`; tension bends the segment after it.

Type: list: 1 to 32 × tuple (number in [0, 1); number in [-1, 1]; number in [-1, 1]).

### modulator

A block that makes no sound: `setRoute` joins it to the params it moves.

| Field | Type | Meaning |
|---|---|---|
| `id` | ID | Its block ID, unused in the song. |
| `module` | `"confu.lfo"` | Its module. |
| `track` | ID | The track whose notes it hears, by ID. |
| `shape` | [shape](#shape) | Its wave. |

### stick

What each way of the stick moves; one left out moves nothing.

| Field | Type | Meaning |
|---|---|---|
| `up` | object (optional) | Pushed up. |
| `up.param` | param ID | A param of the track's instrument. |
| `up.amount` | number in [-1, 1] | How much of the param's range the whole way moves it. |
| `down` | object (optional) | Pushed down. |
| `down.param` | param ID | A param of the track's instrument. |
| `down.amount` | number in [-1, 1] | How much of the param's range the whole way moves it. |
| `left` | object (optional) | Pushed left. |
| `left.param` | param ID | A param of the track's instrument. |
| `left.amount` | number in [-1, 1] | How much of the param's range the whole way moves it. |
| `right` | object (optional) | Pushed right. |
| `right.param` | param ID | A param of the track's instrument. |
| `right.amount` | number in [-1, 1] | How much of the param's range the whole way moves it. |

### turned

A control a knob of MIDI gear turns.

| Field | Type | Meaning |
|---|---|---|
| `block` | ID (optional) | Its block; left out, it is the playing song's `tempo` or `swing`. |
| `param` | param ID | The param, or the `swing` of a track or a group. |

### dice

What a track rolls in a pattern; one left out rolls nothing.

| Field | Type | Meaning |
|---|---|---|
| `deal` | object (optional) | The rhythm its steps were dealt. It changes no step itself: `setSteps` does. |
| `deal.random` | boolean | On any steps, else evenly spread. |
| `deal.hits` | integer in [1, 64] steps | Steps that play. |
| `deal.turn` | integer in [0, 63] | Steps the rhythm is turned later by. |
| `deal.notes` | boolean | Notes from the song's scale. |
| `deal.seed` | integer in [0, 4294967295] | What the random steps and notes come from. |
| `vary` | object (optional) | How its steps vary as they play; the steps stay as they are. |
| `vary.velocity` | number in [0, 1] | How much louder and softer. |
| `vary.timing` | number in [0, 1] | How much early and late. |
| `vary.length` | number in [0, 1] | How much longer and shorter. |
| `vary.seed` | integer in [0, 4294967295] | What the variation comes from: the same always plays the same. |

### scale

A key and the scale on it, for every melodic track.

| Field | Type | Meaning |
|---|---|---|
| `key` | integer in [0, 11] semitones | The key's note, from C. |
| `shape` | `"chromatic"`, `"major"`, `"minor"`, `"dorian"`, `"phrygian"`, `"lydian"`, `"mixolydian"`, `"locrian"`, `"harmonicMinor"`, `"melodicMinor"`, `"majorPentatonic"`, `"minorPentatonic"`, `"blues"`, `"harmonicMajor"`, `"phrygianDominant"`, `"lydianDominant"`, `"altered"`, `"hungarianMinor"`, `"ukrainianDorian"`, `"doubleHarmonic"`, `"wholeTone"`, `"diminishedWhole"`, `"diminishedHalf"`, `"hirajoshi"`, `"inSen"`, `"iwato"`, `"kumoi"` or `"pelog"` | The scale. |

### tuning

A scale and the keys that play it, as `.scl` and `.kbm` files tell them.

| Field | Type | Meaning |
|---|---|---|
| `name` | text of 1 to 120 characters | What it is called. |
| `cents` | list: 1 to 1024 × number in [-12000, 12000] cents | Its notes above the first; the last is the period, 1200 for an octave. |
| `keys` | [keymap](#keymap) (optional) | Which key plays which note; left out, each plays the next from middle C up. |

### keymap

Which key plays which note of a tuning.

| Field | Type | Meaning |
|---|---|---|
| `first` | integer in [0, 127] | The first key it tunes; those below stay. |
| `last` | integer in [0, 127] | The last key it tunes; those above stay. |
| `middle` | integer in [0, 127] | The key of the scale's first note. |
| `reference` | integer in [0, 127] | The key whose pitch is known. |
| `turn` | integer in [0, 1024] | The notes from one turn of `notes` to the next: an octave's. |
| `hertz` | number in [1, 20000] Hz | The known pitch. |
| `notes` | list: at most 128 × integer in [0, 1024] or `null` | The note each key plays from the middle up, over and over; `null` plays nothing. Empty: every key plays the next note. |

### params

Param values: block ID → param ID → value in the param's range.

Type: map: ID → map: param ID → number.

### row

A row of a song: a pattern played for some bars.

| Field | Type | Meaning |
|---|---|---|
| `pattern` | integer in [0, 63] | The pattern, by ID. |
| `bars` | integer in [1, 64] bars | Length. |
| `signature` | `"2/4"`, `"3/4"`, `"4/4"`, `"5/4"`, `"6/4"`, `"7/4"`, `"4/8"`, `"5/8"`, `"6/8"`, `"7/8"`, `"8/8"`, `"9/8"`, `"10/8"`, `"11/8"`, `"12/8"`, `"13/8"`, `"14/8"` or `"15/8"` (optional) | Its own time signature; absent follows the song's. |
| `tracks` | map: ID → integer in [0, 63] (optional) | The tracks that play another pattern here: track ID → pattern. |
| `curves` | map: ID → map: param ID → [curve](#curve) (optional) | Its own curves, which play over the pattern's: block ID → param ID → curve. |

## Modules

| Family | Module IDs |
|---|---|
| sound | `confu.osc`, `confu.synth`, `confu.drums`, `confu.kit`, `confu.acid`, `confu.mono`, `confu.poly`, `confu.piano`, `confu.sampler`, `confu.midi_out`, `confu.strings` |
| effect | `confu.delay`, `confu.reverb`, `confu.punch`, `confu.compressor`, `confu.ducker`, `confu.eq`, `confu.overdrive`, `confu.saturator`, `confu.distortion`, `confu.fuzz`, `confu.ensemble`, `confu.echo`, `confu.autopan`, `confu.multiband` |
