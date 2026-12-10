# CONFUstudio systems

Signal and data flow of every subsystem, first as a whole and then one by
one. Each section names the files and the tests that hold it to its
contract. `PLAN.md` says what is next; this file says how what exists works.
Update a schematic in the same change that alters the circuit it draws.

## 1. The whole

```
                 MAIN THREAD                                  AUDIO THREAD (AudioWorklet)
 ┌──────────────────────────────────────────┐          ┌──────────────────────────────────────┐
 │ Svelte view (app/src/gb1)                │          │ worklet.ts                           │
 │   gestures ─► DocumentCore.apply(cmd)    │          │   confu_web.wasm  (confu-engine)     │
 │                  │                       │ records  │     Engine::process(quantum)         │
 │ confu_doc_web.wasm (confu-doc, Rust)     │ ───────► │       ▲ control records between      │
 │   Song ───── compile ─► Patch + diff      │  patch   │       │ blocks (protocol.rs)         │
 │   history (exact undo), previews         │ ───────► │       ▼                              │
 │                                          │          │   display taps ─► telemetry frame    │
 │ EngineHost (engine.ts) ◄─────────────────┼──────────┤   (~30 Hz, output-clock stamped)     │
 │   output-telemetry.ts → screen, meters   │ telemetry│                                      │
 │ store.ts → IndexedDB (document only)     │          └──────────────────────────────────────┘
 └──────────────────────────────────────────┘
```

- **One brain, one source of truth.** The song lives in Rust (`confu-doc`).
  The view sends commands and draws what Rust answers. Runtime state (play
  state, playhead, meters, performance gestures) never enters the document.
- **Two paths into the engine.** A param edit becomes a few binary records
  (`protocol.rs` ⇄ `protocol.ts`, pinned by `tests/protocol/fixture.hex`). A
  graph edit becomes a patch with `carry`. The patch worker resolves the
  graph and execution order, then sends prepared bytes for a live commit.
  `Engine::replace` preserves carried modules and transport. The worklet
  applies initial runtime controls to new sequencers ahead of their first
  render and acknowledges the graph on success. A fresh song starts stopped.
  See [browser audio](BROWSER-AUDIO.md) for ordering, recovery and budgets.
- **Keep takes.** KEEP records the next N bars (up to two hours) from the
  next bar line that `confu_capture_clock` reports, and ends on the bar line
  that completes the take, when the transport stops, on a new song or when
  pressed again. The worklet's `TakeRecorder` (`app/src/take.ts`) fills
  stereo chunks the page lends it over the take's own port and returns
  after use; it never allocates sample memory, and frames it cannot place
  are counted as dropped. The page's `TakeWriter` turns each chunk into
  24-bit PCM in its own Blob part, so a long take never needs one buffer,
  and writes a `cue ` point at every bar line.
- **Transport and repeat recording.** Play and Stop act on press. Stop
  stops, seeks to the start and lets tails ring; Stop while stopped posts
  `silence`: the worklet fades that block to zero and calls `confu_reset`
  (every voice, tail, delay line and held repeat cleared). A sequencer
  remembers the tick it restarted on and fires no step before it, so a
  resume plays each step once on its own tick. While recording, the
  worklet answers `repeatHits` from `confu_repeat_hits` / `confu_hits_ptr`:
  the notes the repeater and arpeggiator played (frame, note, velocity),
  which the host resolves to steps and writes as one undo step. The engine
  logs 1024 hits; an answer holds 64, whole chords only, and the host asks
  again while answers come back nearly full, so no hit is lost.
- **Step locks.** A held or picked pad shows NOTE (a drum's PITCH), VELO,
  MICRO and COND. An edit is one `batch` of `editStep` commands, one per
  picked step that plays; Rust gives a batch of step edits on one pattern
  a `Steps` target, so a drag across picks is one undo step. A note moves
  every pick by the held step's interval. COPY clones whole steps (locks,
  chance, ratchet, micro, length, chord): the picked pads, else the shown
  bar of every track; a copied bar pastes whole even with pads picked.
- **Keys.** `app/src/gb1/keys.ts` holds every bindable command, its
  default combination and the fixed note keys; Settings → Keyboard
  rebinds them and stores only the differences in `localStorage`
  (`confu.gb1.keys`). Mod is ⌘ on a Mac and Ctrl elsewhere.
- **Metronome beside the program.** `Click` and `CountIn` records
  (types 10 and 11) drive `confu-engine/src/metronome.rs`. The click renders
  into its own buffer on the anchored clock; the worklet adds it to the
  device output after a Keep take reads the program, so it never passes the
  master chain, Keep or an export. A count-in clicks four beats and starts the
  transport on the exact frame of the fifth (the block splits there). Play
  and Stop cancel it. Runtime only, never in the song.
- **Note repeat on the clock.** A `Repeat` record (type 12) gives a slot a
  grid in ticks (`confu-engine/src/repeat.rs`). The slot follows its live
  host notes (up to sixteen). Every grid line retriggers them inside the
  block, at a sample-accurate offset: the release sorts before the restart.
  A line within 30% of an interval after a press is skipped, so there is no
  flam; the guard follows the clock through a restart or locate, so held
  notes keep repeating. Stopped, the grid runs from the press at the tempo. The record's
  `u16` pattern field turns it into an arpeggiator (1 up, 2 down, 3 up-down,
  4 random, 5 as played; 0 repeats): each line releases the chord and plays
  one held note. The host re-sends the grid to slots a new patch creates. The strip's
  REPEAT and ARP keys set it for the selected track when the song is
  stopped or recording; pads and roll keys feed it held notes.
  Runtime only, never in the song.
- **Determinism.** Musical time is anchored (`Transport::tick_at` /
  `frame_of`), all transcendental math goes through `libm`, and nothing in
  `process` allocates. Native and WASM renders are bit-identical
  (`scripts/check-wasm.mjs`).

## 2. Engine graph (`confu-engine`)

```
 patch.json ─► Patch::from_json (validates ports, slots < 256, tempo range)
                 │
                 ▼
 Engine::build ─► slots: Vec<Option<Slot>>  + Kahn order (cycles read last block)
                 │
 per block:      ▼
   scheduled param changes due ─► Set events at their sample
   for slot in order:
     take() slot out of the vec  (others stay readable)
     inputs  = Σ sources' outputs           (cycle edge = previous block)
     events  = host notes + event sources (same block), sorted by offset
     split block at Lock/Unlock/Set offsets ─► module.process(piece)
     effective params = params ⊕ locks (clamped)
     effect slots: footswitch (bypass.rs) around process:
       on ─► module │ cut ─► 10 ms fade to dry, then idle: dry copied, module skipped
                    │ trails (the Trails switch on delay/reverb/echo; cut is the default)
                    │   ─► input fades, tail rings over dry,
                    │   switching Trails off fades a ringing tail over 10 ms
                    │   idle once silent 50 ms on the 1024-frame grid; waking resets
     guard (guard.rs), fused with the peaks of outputs 0/1 for meters:
       NaN, ±inf or > +80 dBFS ─► silent from the block's first sample, state reset
         insert: switches off at once, passes its input; switch-on wakes it
         other:  takes the params that last played 2 s clean, silent 500 ms
         a fault within 2 s of waking restores defaults; the host reads trips
     put slot back
   output slot (l, r) ─► host buffers
```

Tests: `confu-render/tests/engine.rs` (block-size invariance),
`realtime.rs` (zero allocations), `quality*.rs` (finite, DC, headroom at
44.1/48/96 kHz for every registered module).

## 3. Song graph as compiled (`confu-doc/src/compile.rs`)

```
 track N:  [seq N] ─events─► [instrument] ─► [insert 1] ─► … ─► mixer ch k (mono or stereo)
                                                                     │
 mixer (16 ch) ── main L/R ─────────────────────────────────────────┼─► [master bus] ─► [master inserts, e.g. punch] ─► [limiter] ─► out
               ── send A–H ─► [return pedal] ─ L/R ─► master return A–H  │        ▲
               ── bus A–D L/R ─► [group inserts] ─► [group strip] ───────────┘ (sums with main L/R)
               ── bus A–D sends ─────────────────────► [group strip] ─ sends A–H ─► return pedal in
```

- **Returns** (song v17): `routing.returns` holds up to eight
  `{send, effects:[block]}` entries, one pedal each, so a return costs one
  pedal of CPU. Any pedal can open one. Compile feeds the mixer's and the
  group strips' `send_x` into the pedal's mono `in` (or its L/R) and wires
  its output to master `return_x_l/r`; a return pedal starts fully wet
  (dry 0, mix 1). Only open returns are wired. Closing a return clears its
  send levels and return fader in the params and every scene. v16 songs
  migrate their delay and reverb into returns A and B. The mixer declares
  50 outputs, so the engine allows 64 ports per module.

- **Groups** (song v11, group tracks): a voice with `group` set
  routes its channel (`chN_bus`, written by compile, never by a knob) to the
  group's mixer bus instead of the main sum. The bus runs through the
  group's inserts (`Chain::Group`) and its `confu.group` strip: gain,
  balance, mute and two sends, then the master bus. The members' own sends
  also pass through the strip's fader and mute, so a group acts as one
  instrument: muted, its echoes stop too.
  At rest the strip is a wire; a song without groups compiles exactly as
  v10 did. Moving a channel between buses fades it out and in over ~5 ms.

- **Track colour**: a track may carry `colour`, a palette name
  (`green marine orange ember ice amber`) or a lowercase `#rrggbb`;
  without it the role picks the colour. `SetTrackColour` is undoable and
  validated in Rust; the field is optional, so no song version bump.
- Drum lanes may share one `confu.drums` voice (older saves) or own one
  each (`SplitTrack`, factory song). Notes pick the drum voice by semitone.
- A bypassed insert (song v10, the pedal's footswitch) keeps its slot and
  settings but is left out of the cables: the signal goes around it bit for
  bit, and switching it back on is a rewire that carries its state.
- A missing pedal (an insert whose module this build doesn't know, from a
  newer version) loads as the doc-only `confu.missing` stand-in. It gets no
  slot and no cables: a hole in its chain, so the song compiles exactly as if
  it weren't there. `Topology::missing` keeps its module ID; its params and
  scene values stay as stored and are written back unchanged. Edits can't
  set its params or add a stand-in; removing it works and undoes.
- Slots are assigned by `compile::slots`, so the same song always compiles
  to the same patch; `EngineState::carried` computes the live-edit carry.

## 4. Sequencer (`confu-modules/src/seq.rs`)

```
 transport tick ─► global step k = ⌊tick / step_ticks(rate)⌋
                      │
 decide(k):  pattern switch only on a loop boundary (or song row) ─► (pattern, index, lap)
                      │      memory of 64 decided steps, so a step seen by two blocks is decided once
                      ▼
 step = steps[pattern][index]  (pitch, velocity, chance, micro, length, condition, ratchet, 4 locks, chord)
   time   = k·st + swing(odd steps) + micro·st,  ratchet hits spaced st / n
   plays  = condition.passes(lap, fill) ∧ roll(seed, lap, k) < chance ∧ ¬mute   (once per step)
   emit   Lock/Unlock at the trig, NoteOn at the hit for the note and each chord note
          (pitch + n/12, same velocity), NoteOff for each at time + gate
 held notes (≤ 32) release on time, on retrigger, or on stop/restart
```

- Song mode reads the arrangement row from the playhead (4/4 bars), so every
  track agrees and seeking lands correctly.
- Chords (v13, descriptor v6): up to five extra notes in semitones from the
  step's note, ±24. The record is 15 values without a chord and 20 with one;
  a short record decodes with no chord, so pre-chord patches keep their bytes
  and a live edit that removes a chord simply writes the short record. A
  mono instrument receives the whole chord and its note priority picks one.
- Telemetry: pattern, step index and lap of the step under the playhead.
- Tests: `confu-modules` seq tests, `confu-render/tests/engine.rs`
  (identical at any block size), `confu-doc` fixtures.

## 5. Synth voice (`confu-modules/src/synth.rs`)

```
           ┌────────── per voice (8; confu_dsp::voice: steal quietest release, then oldest, 3 ms fade-out) ──────────┐
 note ─►   │ osc A (BLEP saw/pulse/tri/sine, −detune/2) ─┐                              │
 pitch     │ osc B (same, +detune/2)  both start at 0 ───┴─ ×0.5 ─► ladder LP 24 dB ─► ×amp ADSR ×vel ─┐
 bend/vib  │ filter env (attack, filter_decay, sus 0) ─► cutoff·2^(env·amount·vel)  (every 16 samples)   │
           └──────────────────────────────────────────────────────────────────────────────────────────┘
 Σ voices ─► ×(1 + ½·k) resonance makeup ─► ×0.6·level ─► DC blocker (10 Hz) ─► out
```

- Glide (v4): constant time. A note starts from the last note played (or
  from where its voice still sounds) and moves linearly in pitch to the
  new one over Glide ms, at the control rate. At 0 the pitch is the note's
  exactly, so older songs render bit-identically.

- Displays: `filter_response_db` (exact ladder response, rest and envelope
  peak) and `amp_curve` (the real `Adsr`), served to the screen as
  `soundPreview`. Tests: `synth::tests`, `dsp_metrics.rs` (bend, vibrato,
  unison pitch and level for every waveform).

## 5b. Acid bass (`confu-modules/src/acid.rs`, `confu-dsp/src/diode.rs`)

See [AcidLove calibration](INSTRUMENT-ACOUSTICS.md#acidlove) for the articulation, oscillator and coupling comparisons.

```
 notes ─► held stack (8, last-note priority) ─┬─ first note: pitch jumps, envelopes retrigger
                                              └─ note while one is held: slide, no retrigger
 pitch ─► one-pole glide (Slide = 3τ, 60 ms default; snaps within 0.1 cent)

 BLEP saw | square ─► HP 44 Hz (coupling, gives the square its droop)
   ─► 2× ─► diode ladder: 4 coupled RC stages, u = tanh(x − k·HP150(v4)), k ≤ 18.39
   ─► ½× ─► ×amp (1.5 ms attack, τ 1.2 s decay while held, τ 4 ms release)
   ─► ×(1 + accent·env) on accented notes ─► ×(1 + 0.22·k) makeup ─► ×0.55·level ─► DC blocker 20 Hz ─► out

 cutoff = Cutoff · 2^(EnvMod·(4·env − 1) + 2.5·sweep)      (every 8 samples)
 env:   1 at a note, decays to 1% in Decay (accented: 200 ms)
 sweep: charges toward accent·env during accented notes (τ 10–50 ms with
        resonance) and drains otherwise (τ 0.25–1 s), so accents in a row stack
```

- Accent reaches the voice as a step lock on `accented`: `compile` turns
  a step's accent flag into that lock for any instrument with the param
  (`ACCENT_PARAM`). Slide is gate overlap: a step whose Length reaches the
  next note slides into it. The AcidLove step editor links this to Length.
- The AcidLove filter screen plots rest, envelope peak and the first
  accent sweep from a discharged capacitor. The Accent panel previews the
  amplifier contour using the same attack, decay, release and accent lift
  as the voice.
- `cutoff` names the frequency where full resonance rings (1.195·ωc). The
  ladder's −3 dB point sits far below it, which is why the makeup gain
  exists.
- Circuit voicing adds an accent feed to the VCA with an approximately 1.55 ms
  time constant. At minimum resonance the filter sees a direct accent feed.
  As resonance rises, a diode-charged capacitor becomes the main feed. Its
  release continues through silence. The base Envelope Mod control leaves a
  small residual sweep at zero. Original uses the signal path above.
- Tests: `diode::tests` (response within 0.1 dB of the analog model,
  critical feedback, bounded self-oscillation), `acid::tests` (slide
  timing and no retrigger, stacking accents, shortest decay on accent,
  level held across resonance), golden `filter.diode.model_error_db`, and
  `examples/acid.json` bit-identical in WASM (CI).

## 5c. Mono synth (`confu-modules/src/mono.rs`, `TransistorLadder` in `confu-dsp/src/filter.rs`)

```
 keys ─► held stack (8) ─► priority Low | Last | High ─► single trigger (first key starts the contours)
 pitch ─► RC glide (Glide = 3τ, on every note)

 osc 1 (range, wave) ───────────┐            noise (white | pink) ──┐
 osc 2 (range, wave, tune) ─────┼─ ×levels ──────────────────────────┼─► Σ ─► 2× [ tanh ADAA (mixer overload)
 osc 3 (range, wave, tune, keys)┘                                     │          ─► transistor ladder, tanh per stage ]
   └─ mod: (1−mix)·A + mix·B, ×amount ─► pitch 1+2 (±½ oct) | cutoff (±3 oct)
        A = osc 3 | filter contour;  B = noise | LFO | S&H(noise, clocked by the LFO)
        LFO: tri | square, free 0.05–50 Hz or synced (phase = tick_at / division while playing)
 velocity (off by default): −vel_cutoff·2 oct·(1−v), contour ×(1−vel_contour·(1−v)),
                            loudness ×(1−vel_loudness·(1−v));  bend ±range st on keyed oscs
 Loop: out ─► HP 30 Hz ─► ×2·loop ─────────────────────────────────┘
 ─► ×(1 + ½·k) makeup ─► ×loudness contour ─► ×0.5·level ─► DC blocker 10 Hz ─► out

 cutoff = Cutoff · 2^(5·contour·env + track·pitch + mod)      (every 4 samples)
 contours: ADS; release = decay with Decay Release on, else 8 ms
 drift: per oscillator, a seeded target every 0.25 s, ±4 cents at full
```

- `TransistorLadder`: each stage integrates `tanh(in) − tanh(out)`
  (Huovilainen). It is solved without a unit delay by taking each `tanh`'s
  secant gain at the stage state, which leaves a closed-form linear ladder.
  Small signals match `Ladder` within 0.05 dB. Far below cutoff the
  stages cancel their own `tanh`, which is why the mixer stage carries the
  overdrive. Above the oscillation threshold the cutoff is raised by up
  to 15.75 cents. The saturated loop otherwise rings flat, and with the
  correction it rings within 3.5 cents of the cutoff from 220 Hz to
  1.76 kHz.
- Version 2 appended the modulation sources, LFO, retrigger (legato or
  retrig), velocity and bend. At their defaults it renders bit-identically
  to version 1 (checked on the reference phrase and on a patch using the
  old modulation path).
- Tests: `filter::tests::transistor_ladder_*`, `mono::tests` (priority and
  single trigger, glide on every note, osc 3 off the keys as an LFO, mixer
  compression, a full loop bounded and silent after release; v2: velocity
  off is velocity-blind, retrigger, bend in tune, contour as a source,
  sample-and-hold once per cycle, the synced LFO identical at any block
  size), and
  `examples/mono.json` bit-identical in WASM (CI).

## 5d. Polysynth (`confu-modules/src/poly.rs`, `OtaLadder` in `filter.rs`, `confu-dsp/src/chorus.rs`)

The PolyPragmon Chorus panel plots one cycle of the actual left and right
delay modulation. Modes I and II move in antiphase, and I+II vibrato moves
both channels together.

```
 keys ─► [arpeggio: up | down | up-down | random, 1–4 oct, anchored clock] ─► voice mode
          Poly: 6 voices round-robin (steal fade 3 ms) | Unison: all 6, ±25 cents·detune | Mono: legato
 per voice: saw + pulse (PW manual | LFO | env) + sub (−1 oct) + shared noise, one locked counter,
            start phase seeded per note
          ─► ×0.5 ─► OTA LP 24 dB (tanh per stage difference, tanh in the loop; cutoff ×spread[i])
          ─► ×(1 + ½·k) ─► ×(env | gate) ×amp level ×velocity
          cutoff = Cutoff·2^(±6·env·amount + 2·LFO·amount + keys·pitch − 2·vel·(1−v) + 2·bend·amount)
 Σ ─► (×0.57 unison) ─► high-pass: boost (+LP 100 Hz ×0.5) | flat | 240 Hz | 720 Hz (12 dB)
   ─► ×0.8·level ─► DC blocker ─► chorus ─► l, r
 chorus: two 128-bucket lines (256-stage), clock 128/delay
   I 0.513 Hz tri, II 0.863 Hz tri: 1.66–5.35 ms, right inverted;  I+II 9.75 Hz sine 3.3–3.7 ms, in phase
   out = (dry + 0.83·wet) / 1.83;  hiss −87 dBFS while voices sound; exact zero 20 ms after the last
 LFO: triangle, free 0.1–30 Hz or synced, faded in over Delay after the first key from silence
```

- Measured: small signals match the linear ladder (golden
  `filter.ota.model_error_db` 0.0000). Self-oscillation rings within 3.1
  cents over three octaves. Summing the chorus to mono costs at most
  1.12 dB against its channels (golden `chorus.mono_sum_loss_db`).
- CPU is 3.28% of a core worst case: six voices, every source, full
  resonance and modulation.
- The chord reference (`examples/poly.json`) peaks at −3.8 dBFS and
  −16.2 LUFS, level with `confu.synth` on the same chords. Every chord
  tone is present, and non-chord bins sit at −89 dB.
- Tests: `poly::tests` (a six-note chord and a clean steal, round-robin
  tails, no octave cancellation, unison and mono legato, arpeggio orders,
  hold, the arpeggio and synced LFO identical at any block size, exact
  silence after the tail, velocity, LFO delay), `chorus::tests`,
  `filter::tests::ota_ladder_*`, `blocks.rs` (a stereo instrument wired
  on both sides), and `examples/poly.json` and `poly-arp.json`
  bit-identical in WASM (CI).

## 5e. Piano (`confu-modules/src/piano.rs`)

See the [grand piano calibration sequence](INSTRUMENT-ACOUSTICS.md#grand-piano) for the bridge, register fits and polyphony tests.

```
notes ─► eight-voice allocator and steal fades ─► velocity-shaped felt strike
  ─► one to three detuned strings ─► per-key stereo position ─► stereo sum
                            └──────► shared soundboard modes ─► center sum
sustain and note-off ─► damped string feedback and smooth release
```

Each string has an integer ring delay, an allpass fine delay tuned at the
fundamental, four dispersion allpasses and a per-key loss pole. The first
model fits the dispersion near one upper partial. Delay memory is allocated
in prepare, and reusing a voice reads unwritten samples as silence.
The hammer is a finite-duration cubic force pulse. Faster strikes shorten
contact and brighten the spectrum. The current parallel soundboard modes
receive string energy. Feedback coupling into other open strings and the
separate mechanical key-off sound are open.

The waveguide and hammer architecture follows the decomposition described
by [Bank and Sujbert](https://dafx.de/papers/DAFX02_Bank_Sujbert_piano_synthesis.pdf).


## 6. Drums (`confu-modules/src/drums.rs`)

```
 note (semitone above C4) ─► voice
   kick : sine, pitch = tune·(1 + (2+6·punch)·bend²), bend decays 40 ms; + noise click (punch)
   snare: two sines (f, 1.63 f) + noise ─► SVF HP (9·tune); snap balances them
   hats : noise ─► SVF BP (tone) ─► SVF HP (0.7·tone); closed chokes open over 8 ms
   clap : noise ─► SVF BP 1.1 kHz, three 11 ms bursts then a tail
   kick/snare retrigger: last value handed to a 2 ms declick (continuous waveform)
 Σ ─► oversampled saturator (drive) ×√drive makeup ─► level ─► out
```

Display: `voice_curve` renders the voice at full velocity over
`voice_seconds` (its 60 dB ring time). Tests: `drums::tests`.

## 7. Mixer and EQ (`confu-modules/src/mixer.rs`, `confu-dsp/src/eq.rs`)

```
 ch input (mono port, or stereo pair) ─► EQ: low shelf (30–450 Hz) ─► bell (200 Hz–6 kHz, Q 0.3–6)
                                              ─► high shelf (1.5–16 kHz), each ±15 dB
                                              (bands at 0 dB are skipped: bit-exact when flat)
   ─► fader (console law: unity at 75 %, off at the bottom) × pan ─► main L/R, or group bus A–D
        mono  : constant power (−3 dB per side at centre)
        stereo: balance (unity at centre, the far side only falls)
        mono-origin stereo (a mono voice its pedals made stereo; compile
          writes the flags as mixer data at offset 0): the mono law, the far
          side folding into the near one as it pans; dual mono is bit-exact
          with the mono port, so adding a pedal never changes the level
   ─► post-fader sends A, B (stereo summed to mono)
 mute/solo/gain/pan/sends: one-pole 8 ms; EQ settings smoothed, coefficients every 16 samples
```

The drawn curve is `EqSettings::response_db`, the exact biquad response.
The screen's Mix page has three banks: EQ gain with the fader, EQ
frequency and width, then the sends and pan. Tests: `mixer::tests`.

## 8. Master bus, Punch and the limiter (`master.rs`, `punch.rs`, `limiter.rs`)

```
 bus    : main + Σ return X·gainX (A–H) ─► gain (dB)
 inserts: punch: Repeat (beat slice loop, 1/32–1/4 and 1/16T, 1/32T;
                 `arp` pitches passes after the first to +7/+12/+19 st,
                 each pass and inner loop gated) ─► Tape stop ─► Crush
                 ─► one-knob Filter; bit-exact passthrough at rest
          host: strip REPEAT/ARP hold it while playing; Stop holds the
                tape for `tape_time`, then stops the transport
 limiter: 4× oversampled peak detector ─► sliding min ─► 2 ms ─► 2 ms averages
          (S-curve attack); audio delayed 4 ms + 24 samples (216 at 48 kHz);
          ceiling glides over 30 ms; detector targets
          0.2 dB below the setting; envelope = min(fast, slow):
          fast holds 20 ms then releases over 80 ms, slow follows sustained
          reduction (1 s) and releases over 500 ms
```

The limiter is always the last block in current songs and targets −1 dBTP
by default. The ceiling test measures a driven master after Punch with an
independent 8× windowed-sinc reconstruction at 44.1, 48 and 96 kHz.
Factory gain staging uses channel peaks around −10 to
−6 dBFS, the mix bus keeps ~6 dB of headroom, and the master gain makes it
up into the limiter (about −16 LUFS integrated, ~1 dB of limiting).
Tests: `engine.rs` (`the_final_limiter_holds_the_true_peak_ceiling_after_punch`),
`punch::tests`, `migrate::tests` (v7 → v8 moves the ceiling).

## 9. Effects (`delay.rs`, `reverb.rs`)

```
 delay : mono in ─► L line ─► R line ─► damping LP ─► feedback into L; tempo-synced, time glides
 reverb: mono in ─► low cut (12 dB/oct, 100 Hz) ─► pre-delay ─► 4 series all-pass (scale with Size)
         ─► 8-line FDN (Householder), each line drifting ±0.3 ms (Hermite read), LP per line ─► L/R
         size and pre-delay glide the line lengths (60 ms) instead of jumping
```

## 9b. Partizan compressor (`compressor.rs`)

```
 in L/R ─┬──────────────────────────────────────────── × gain ─► mix (dry/wet) ─► out L/R
         │ Comrade (feed-forward)          ▲                        │
         └► [HPF 20–300 Hz] ─► max|L|,|R| ─► dB ─► soft-knee curve ─► attack/release (log domain)
            Iron (feedback): the detector reads the last output instead ──┘
            Auto: max(fast follower 50 ms, slow follower 0.4 s / 1.5 s)
```

- The threshold goes from 0 to −40 dBFS as Suppress turns. The ratios are
  2, 4, 10 and 30 ("Purge"), with a 6 dB soft knee. Output is make-up gain.
- Below the knee the gain is exactly 1, so quiet material passes bit-exact.
- `display_gain` feeds the pedal's GR meter through a display tap.
- Tests: `compressor::tests` (static curve within 0.1 dB, settling, the
  regimes, Auto, Mix).

## 9b2. Fabulous EQ (`eq.rs`, `confu-dsp/src/matched.rs`, `app/src/gb1/EqScreen.svelte`)

```
 in L/R ─► low cut ─► low shelf ─► bell ×4 ─► high shelf ─► high cut ─► × output ─► out L/R
           (1/2/4 matched) (matched) (matched)  (matched)   (1/2/4 matched)
 params ─► glide 20 ms, redesign every 32 frames on the engine grid
 params ─► eq::response_db ─► doc-web blockCurve ─► pedal screen (nodes, curve)
```

- Matched sections: impulse-invariant poles, zeros solved from the squared
  magnitude to match the analog prototype at DC and the centre (Vicanek
  2016), designed and run in f64 (transposed direct form II).
- Shelves (`low_shelf`, `high_shelf`): impulse-invariant poles at the
  prototype's (corner moved by √A, damping 1/(2Q)); the squared numerator
  matches the analog curve at DC, Nyquist and the corner. 0.07 dB from the
  prototype at 8 kHz (bilinear 0.62); near Nyquist the three terms run
  out (16 kHz: 0.83 vs 1.45 dB).
- Cuts cascade Butterworth Qs; the Q knob scales the last section.
- **Dynamic bands** (descriptor v2): shelves and bells (bands 2–7) carry
  `bN_dyn` (±24 dB) and `bN_thresh` (−60…0 dB). A band-matched SVF on the
  mid (band-pass ÷ Q for a bell, low- or high-pass for a shelf) feeds a
  3 ms / 100 ms peak envelope; above threshold the band moves 1 dB per
  2 dB through a 6 dB soft knee, capped at |Dyn| with Dyn's sign (cut or
  lift). The move adds to the band's gain at the 32-frame redesign. Dyn 0
  is the static EQ bit for bit; v1 songs need no migration.
  CPU 0.44% of a core with every band on and six dynamic.
- An off or flat band is skipped, so every band out of the way and Output
  at 0 dB passes bit-exact.
- Tests: `matched::tests` (prototype match, slopes, the section plays its
  response) and `eq::tests` (passthrough, measured = drawn within 0.1 dB,
  slopes, block-size invariance while gliding, a clickless switch-on).

## 9b3. Drive pedals (`overdrive.rs`, `distortion.rs`, `confu-dsp/src/saturate.rs`)

```
 BadDog: x ─┬───────────────────────────────────────────────(+)─► tone LP ─► DC ─► level
            └► [4×: HP 720 Hz ─► gain 21–41 dB ─► LP 60→5.7 kHz ─► ADAA tanh] ┘
 BatCat: x ─► [4×: ADAA tanh(boost + bias) ─► gain 1–22× ─► LP ─► ADAA2 cubic clip]
              ─► (1−t)·LP 723 Hz + t·HP 1.06 kHz ─► DC ─► level
```

- First-order ADAA (Parker, Zavalishin and Le Bivic 2016) on every
  waveshaper, in f64; `reset_at` starts a biased stage at its rest point so
  silence stays exactly silent. BatCat's hard clip uses second-order ADAA
  (`Adaa2`, Bilbao et al. 2017; one sample of delay): −75 dB flat out at
  5 kHz, where first order gave −53 dB and 8× −66 dB.
- Corners retune every 16 frames on the engine grid (block-size invariant).
- Metrics: `pedal.*.audible_aliasing_db` (report.rs, golden ratchet).

## 9b4. Marsattacks tape echo (`echo.rs`, `confu-dsp/src/interp.rs`)

```
 l,r ─┬──────────────────────────── × dry ───────────────────────────(+)─► l, r
      └► ½(l+r) ─(+)─► record: ADAA tanh ─► [tape loop, ≤ 4 s]               │
                  ▲                          heads 1×,2×,3× Time (Hermite)   │
                  │                          × (1 + wear·(wow + flutter))    │
                  │                          spread: head 1 L, head 2 R,     │
                  │                          weights (1∓p, 1±p), Σ / √n      │
                  │                                  ▼                       │
                  └─ intensity · HP 90 Hz ◄─ ½(L+R) ◄─ playback LP L, R ─► × echo × gain
```

- Time is tempo-synced (head 1, the delay's divisions); heads 2 and 3 sit at
  2× and 3×. Any combination of heads plays and feeds back. Time changes
  glide over ~150 ms, so the repeats bend in pitch as tape would.
- `bandwidth(seconds, tone, wear)`: ~10 kHz at 0.125 s, ~3.5 kHz at 1 s
  (gap loss on slower tape), ±1.5 octaves with Tone, halved at full Wear.
- Record saturation holds Intensity above 100% at a steady self-oscillation.
- Wow (0.6 Hz sine plus a seeded drift) and flutter (7.1 Hz) scale the
  travel time, so longer echoes warble more. Silence stays exactly silent;
  Echo at 0 is bit-exact dry.
- **BBD mode** (`confu-dsp/src/bbd.rs`, Holters and Parker 2018): the same
  loop through a clocked bucket line instead of tape. 3 × 4 096 buckets,
  heads are taps at 4 096, 8 192 and 12 288; the clock is 4 096 / Time and
  wobbles with Wear. Input and output filters are 4th-order Butterworth
  modes (zero-order-hold input read at each tick, step-exact output),
  cut at 0.6 × clock up to 9 kHz, so long times lose top and alias a
  little, as a long BBD echo does.
- **Spread** (v3) pans head 1 left and head 2 right; head 3 stays centred.
  Each head's side weights sum to 2, so the loop hears ½(L+R), the
  centred mix, at any spread: repeats decay alike. The output gain
  `√(n / Σ(1 + p²))` keeps the active heads' power. At zero the sides
  share one filter and the echo is the mono echo bit for bit; the BBD's
  outputs (`BbdLine<2>`) likewise mirror one reconstruction filter.
  **Dry** (default 1) at 0 leaves only the repeats, for a send return.
- Tests: head positions (tape and BBD), wire at Echo 0, bounded
  self-oscillation, darker with time, block-size invariance, spread at
  equal power in both modes, loop decay independent of spread, wet only;
  `bbd::tests` (unity at DC, delay = taps / clock, aliasing of a slow
  clock, silence, split outputs against single-tap lines).
  CPU: 0.37% of a core on tape, 0.90% BBD at 1/16 with every tap.

## 9b5. BananaMontana saturator (`saturator.rs`, `confu-dsp/src/saturate.rs`)

```
 x ─► [4×: pre-tone ─► Mode core ─► blend with dry (same closure) ] ─► tilt ±6 dB @1 kHz ─► Output
       Tape: Langevin core (ADAA) + ⅙ Jiles–Atherton loop (RK4) ─► 90 Hz head bump
       Tube: tanh(u + b) − tanh(b), b follows the envelope (grid conduction)
       Iron: low-shelf pre-emphasis ─► soft clip ─► exact de-emphasis
```

- Drive is level-matched by `MAKEUP_DB` (a −18 dBFS sine keeps its dry
  RMS); a test re-measures the table. Mode changes crossfade over 10 ms.
- Full-drive aliasing: −86 dB tape, −61 tube, −62 iron. CPU 3.3% of a core.

## 9b6. Psychotonic fuzz (`fuzz.rs`)

```
 x ─► [4×: input coupling ─► + Octave (polyBLAMP full-wave fold) ─► gain 12–54 dB
           ─► Transistor(u + bias − shift) (ADAA2) ] ─► 2-pole Tone LP 1–14 kHz ─► DC 20 Hz ─► makeup
 shift: peak follower, 1 ms charge / 150 ms discharge, scaled by Bias
```

- The transistor curve is piecewise quadratic (hard saturation knee, soft
  cutoff toe), so both antiderivatives are exact. Starved bias gates and
  sputters on decays. The dry path is delayed two 4× samples.
- Full-fuzz aliasing at 5 kHz: −92 dB fat, −77 starved, −63 octave.
  CPU 2.1% of a core.

## 9b7. Ensemble chorus (`ensemble.rs`, `confu-dsp/src/bbd.rs`)

```
 mid ─► HP 150 Hz 12 dB/oct ─► 3 BBD lines (256 stages, clock 128/delay) ─► equal-power pans (Width) ─┐
        delay = centre + slow LFO + ~6 Hz LFO, lines 120° apart (Wide: 2 at 180°)                     │
 L/R dry ───────────────────────────────────────────────────────── × Dry ──(+ wet · Mix)·norm ──────┴─► L/R
```

- Modes Strings, Wide and Deep set centre, sweeps and filter corners. The
  sum is power-normalised, `1/√(1 + (0.83·mix·dry)²)`, so chords keep their
  loudness. Dry 0 leaves the lines alone for a return.
- A seeded hiss about 85 dB down plays only while sound comes in; one
  second after silence the lines clear and the pedal sleeps.
  CPU 1.2% of a core (Strings, full mix).

## 9c. RonaldDuck ducker (`ducker.rs`, `app/src/gb1/duck.ts`)

```
 transport tick ─► phase in the Rate period (1/16 … bar) ─► curve(phase) ─► × gain ─► out L/R
                    curve: smoothstep down (≥ 1 ms) · hold · release with tension k = 8^Curve − 1
 Play/Stop ─► 5 ms engage fade · Depth and Mix smoothed 20 ms
```

- The gain is a pure function of the musical position: bit-identical at any
  block size, and the pedal screen draws the same curve (`duck.ts` mirrors
  it) with a dot riding it from the playhead.
- Source Notes: a key track (`Block::key`, v12) gets an event cable from
  its sequencer to the ducker; each note-on restarts the curve, which plays
  over the Rate's length and then rests at unity. The pedal shows the live
  gain from a display tap.
- Stopped, at Depth 0 or Mix 0, the signal passes bit-exact.
- Stage times are fractions of the period, so the duck ends where the next
  one starts at any tempo.
- Tests: `ducker::tests` (passthrough, floor and return, block-size
  invariance, the Curve knob, no click on the fade down).

## 10. Screen and telemetry (`confu-dsp/src/display.rs`, `targets/confu-web/src/display.rs`)

```
 engine output of a tapped slot ─► Scope ring (4096) ─► 160 min/max columns,
                                    rising zero-crossing trigger at the note's period
                                 ─► Spectrum: 2048 Hann FFT ─► 64 log bands, 4.5 dB/oct tilt
 limiter (last block) ─► output peaks, true peak, LUFS, limiter reduction
 mixer and master bus (`Module::channel_meter`) ─► per channel/return: post-EQ, post-fader,
   post-pan, post-mute peaks and energy, measured in the same loop that sums the output
 ballistics (display.rs): peak bar instant attack, falls 20 dB in 1.7 s; hold 2 s, then follows
   the bar; overs count full-scale display frames; RMS 300 ms, sine-calibrated; the master bar
   is max(sample, true peak); master correlation from 300 ms-smoothed L·R, L², R²
 frame (8 METRICS + scope + spectrum + 16×4 channel meters) per tap at ~30 Hz, stamped with
   the output clock
   ─► worklet postMessage ─► output-telemetry.ts (getOutputTimestamp, with latency fallback)
   ─► MainDisplay (scope, hits, pattern score), Mix meters, Speaker kick pulse
 mix meters (gb1/meter.ts): one channels tap on the mixer and one on the bus feed every track
   and return; scale 0..−12 dBFS top 40%, −12..−30 next 35%, −30..−60 bottom 25%; track colour
   below −6 dBFS, warning colour above, a −18 dBFS notch; the red clip light latches until play
   or a tap on the master screen; the master's mono dot sits under its meter (−1 cancels, +1 safe)
 sound graphics on touch: Rust `soundPreview` (filter, envelope, drum voice) and `eqCurve`
 sound taps: Module::telemetry of the selected instrument (synth: live cutoff, amp level)
   ─► `sounds` in the telemetry message ─► the live cutoff line on the filter graphic
            + `confu_modulated`: [param, value] the slot's automation last applied
   ─► `sounds[].modulated` ─► a warm-white dot on the knob ring / line on the screen slider (while playing)
```

The screen is one surface, no pages: the display on the left, the slider
wheel on the right under the thumb.

```
 wheel  : banks of four sliders  [held step] ─ Perform ─ Source ─ Filter ─ Envelope ─ EQ gain ─ EQ shape ─ Sends & pan ─╮
          (Mixer tab starts on EQ gain)  ◄──────────────────── wraps ───────────────────────────────────────────────────╯
          vertical drag = value (relative), sideways swipe or scroll = turn; the first 8 px decide the axis
 display: the current bank's graphic (scope + hits playing, pattern map stopped, filter/envelope/voice curves,
          EQ + spectrum + meters, held step), and a status line that follows the tab below:
          Seq pattern and step · Mixer output, LUFS, limiting (sends on the EQ banks) · Roll note and rows ·
          Automation locked steps · Song mode and sections
```

Touching a control shows its readout on the status line.

**The Band** (`band.ts`, `BandDisplay.svelte`) is the playful layer: one dot
character per track (drum voice, or bass/lead by register), drawn on canvas
from the same output-clock note-ons as the hit lights. Idle (60 s playing,
30 s stopped) brings the Band screensaver: members hop on their hits, open
their mouths while a note sounds, nod on the beat and glance along the bar;
muted ones rest; stopped, one member at a time blinks, looks, stretches,
hops, yawns or waves; a section change slides in a banner. While playing,
the selected track's member surfs the scope trace. Tapping a member wakes
the screen on that member's track, with an ember ripple from the tap. Reduced motion keeps
everyone still (hits light a bar instead). The speaker grille speaks like a
bandmate ("Scene A stored. Hold on to that one."). It also takes hidden
gestures: a tap auditions the selected track (`audition` ─► worklet
audition message), a short horizontal swipe left or right calls the same
`workspace.undo` / `workspace.redo` as the Undo and Redo keys.

## 11. Piano roll and step editing (`app/src/gb1/PianoRoll.svelte`, `PadGrid.svelte`)

```
 pad / roll gesture ─► setStep, editStep (StepEdit), moveNote ─► DocumentCore.apply
 note end drag / held-step Len ─► editStep{length} (steps, 0.05–64; absent = track gate) ─► seq field 4
   ─► Rust validates, records the inverse for undo ─► encode_step ─► seq write_data record
 piano-roll rows select pitches; each saved note is a semitone offset from the track's root
```

Pads (`PadGrid.svelte`): a 4×4 page of steps and four function keys:
page or octave up and down, Chromatic, and Vel 90 (Chords in Chromatic).
Chromatic keys play semitones from the track's root, including pitches
outside the display scale. Armed taps use one Rust step edit to replace
the root note, chord intervals and velocity while keeping the step's
timing, chance, conditions and sound locks. A single note clears the
previous chord. While stopped, pad entry writes the selected step and
advances the selection. During playback, the current record target uses
the lane's output-timed visible sequencer head.

## 11b. Sound presets (`app/src/presets.ts`, `PresetBar.svelte`)

```
 save   : current params of a block ─► capture (only values ≠ default) ─► IndexedDB `presets` (user library)
 load   : preset ─► presetCommand: one batch of setParam over every param (preset value clamped, or default)
          ─► Rust validates ─► one undo step; params the module no longer has are skipped
 factory: app/src/presets/factory.json (read-only), filled from an owner's Export file
 files  : Export / Import  {"format": "confustudio-presets", "version": 1, "presets": [...]}, validated on read
```

Presets are a library, never part of a song (a song stores its params).

## 12. Automation and LFOs (`confu-engine/src/modulation.rs`, `confu-doc/src/automation.rs`)

```
 song v9, per track: ≤ 4 lanes (breakpoints [step, normalized, tension]) + ≤ 2 LFOs
                     (drawn cycle [phase, -1..1, tension], rate in steps, depth, phase,
                      retrigger free / bar / note), on the track instrument's params
        │ compile: steps → ticks (240 per step), one entry per param, `modulation` on the module
        ▼
 engine slot: every 32 samples on the absolute frame grid (and when loaded):
   lane(tick mod span) ─┐
                        ├─► normalized = lock ? lock : lane ?? param ─► + Σ depth·shape(phase) ─► clamp
   LFOs(phase from tick, bar line or the slot's last note-on) ─┘                                  │
                                                       module params ◄── its own smoothers ◄──────┘
                                                       Live.shown ─► Engine::modulated ─► knob markers
 step locks: hold a step, turn a sound control ─► editStep{lock} ─► Lock/Unlock at the trig sample
```

- A step lock wins over a lane while it holds; LFOs add on top of both.
- Evaluation points never depend on block edges, so renders are identical
  at any block size; only arithmetic (Schlick bias for tension), so native
  and WASM agree bit for bit. Unmodulated params pass through untouched.
- A modulation change is a live patch (every module carried; modulation
  always travels), so the engine never misses one.
- Tests: `modulation::tests`, `engine.rs`
  (`modulation_renders_bit_identically_at_any_block_size`,
  `a_step_lock_wins_over_a_lane_while_it_holds`,
  `the_engine_reports_the_live_value_of_an_automated_param`), `realtime.rs`
  (`modulation_evaluates_without_allocating`), `blocks.rs`
  (`automation_round_trips_undoes_exactly_and_reaches_the_engine`).
- The window (`Automation.svelte`): marine lanes and red-orange LFOs on
  black; tap adds a point, drag moves it, double-tap removes it, the
  diamond bends the segment; a drag commits once on release.

## 13. Sampler

A sampler's C4 plays the source at its original pitch, including when source
and output sample rates differ. The voice advances a 32.32 phase, preserving
each decoded channel at unity in its unshaped region. Fractional reads use
four-point Hermite interpolation. The monophonic player fades the previous
note on retrigger, tapers a nonzero file ending, and can either play one
shot or follow the note gate with a release ramp. Velocity scales the audio
and the level control smooths during playback.

Each sampler voice holds an immutable reference to shared PCM. The engine
retains a single copy per digest and discards unreferenced allocations on a
graph change. A copy remains bound when a live edit carries the associated
module. Changing a sampler's digest replaces that voice and keeps the
sequencer running. A pending upload publishes only after all pages pass
validation. Up to 32 KiB is copied and checked per acknowledged message
between render calls. Neither asset lookup nor allocation runs per sample.

The v15 document includes a digest, name, size and instrument ID for each
sampler assignment; `samples` is optional from v15 on. Every project now
writes v16, which switches EQ bands 2, 4, 5 and 7 off on load from older
versions, in params and scenes.
The web app stores canonical PCM in IndexedDB and uses the same WASM
loader for live and offline WAV export. Asset-bearing project files carry
the song and PCM. Native CLI verifies the same hashes and reads the same
PCM layout. [Sampler workflow and remaining phases](SAMPLER.md)
