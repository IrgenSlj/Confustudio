# Sampler (R5): engineering scheme and plan

The design for R5. PLAN §4 says when it is built; this file says what and
how. When a phase lands, its circuit moves into `SYSTEMS.md` §13 and its row
in the status table changes. References and the products behind the
principles are in the local, gitignored research notes, not here.

## 0. What you can do, in the order it arrives

1. Drop a sound onto a track and play it from the steps and the pads, pitched
   and shaped, on phone and desktop, from the factory kit or your own files.
2. Shape it on the screen: start, length, loop and crossfade, reverse,
   envelope and filter, and change the sample or slice on any step.
3. Resample: catch the last bars you just played (Keep → pad), record any
   track, bus or the master on the next bar, or bounce a track with its pedals
   into one sample.
4. Chop: slice by grid, by transients or by hand, play the slices from the
   pads, and sequence them with per-step slice locks.
5. Fit the tempo: loops follow the song tempo by repitch or by slices.
6. Hi-fi when you need it, grit when you want it: a high-quality
   interpolator and a vintage converter colour.

## 1. Principles from the research

- **A sample bank per song, with lockable slots.** The song holds numbered
  sample slots. A track's sampler picks a slot, and any step can lock a
  different slot or slice. One track becomes a whole kit or a chopped break
  without adding tracks. Proven on hardware with 128 to 1024 slots per
  project.
- **Slices are data on the sample, and the choice of slice is a param.** Chop
  once, then sequence the slices with ordinary locks. Slices may overlap.
- **A track is monophonic by default.** Each new note chokes the one before,
  like the hardware the principle comes from, so open and closed hats on one
  track choke each other. Poly (up to 8 voices) is a param.
- **Resampling is the instrument's core loop, not an export.** Record the
  board into a pad, keep playing, chop it again.
- **Onsets come from spectral flux with an adaptive threshold.** The flux is
  the positive change of the log magnitude spectrum. A running median of it
  sets the threshold, peaks are kept at least 50 ms apart, and each cut snaps
  back to a zero crossing within 5 ms.
- **Time-stretch in tiers.** Repitch first; it costs nothing and sounds like
  records. Then slice retriggering on the grid, which keeps transients. A
  phase vocoder with identity phase locking comes last, for tonal material.
  It resets phase at onsets to keep attacks.

## 2. What the plan text in PLAN §4 got wrong (critique)

| PLAN said | Problem | Now |
| --- | --- | --- |
| Samples reach the engine as module data, like steps | Module data dies with every graph rebuild and is duplicated across tracks. A 20 MB break re-sent on every routing edit | An **engine-level sample pool** that survives `Engine::replace` and is shared by every module |
| `SampleChunk` control records | Megabytes through the record parser and the control queue | Pages copied straight into WASM memory, a bounded number per render quantum |
| Resample "through the Keep ring" | The ring lives in JS after the output: master only, not bar-aligned, and the CLI cannot render it | An **engine capture**: any tap, starting on a tick, sample-exact. The Keep ring moves into the engine and stays retroactive |
| Decode with the browser | `decodeAudioData` resamples to the context rate, and each browser resamples differently. That breaks native/WASM identity | Decode in Rust (WAV and AIFF). Store **canonical PCM**: the asset is the decoded floats, hashed. Compressed files decode in the browser once, then become canonical PCM |
| Assets in IndexedDB or OPFS | Safari may delete script-written storage after 7 days of use without a visit, unless the app is installed | Store there anyway, and ship **project export/import** (a song plus its samples) in phase S3, with a warning on Safari when the app is not installed |
| HQ sinc in the first phase | Players feel chopping and resampling long before the last dB of aliasing | Hermite ships first. Sinc gets its own phase with its golden metric |

## 3. Data model

```
 Song v13
 ├─ samples: [ SampleSlot; ≤128 ]          song-level bank, index = slot number
 │    SampleSlot { asset: Hash, name, root: semitones,
 │                 slices: [ (start, end) frames; ≤64 ],
 │                 tempo?: bpm (for warp) }
 └─ tracks[i] ─ target ─► sampler block   (confu.sampler)
                            params: sample (slot), slice, pitch, start, length,
                                    loop, xfade, reverse, env, filter, voices, …
                            locks per step: any param, so sample and slice too
```

- **Asset ID** = SHA-256 of the canonical encoding: a 16-byte header (rate,
  channels, frames) followed by planar little-endian `f32` PCM. WebCrypto
  computes it on the web, a tooling crate natively; both give the same bytes.
- The song stores hashes, never audio, so undo, scenes, diffs and live graph
  edits stay as cheap as today.
- Track kind: a sampler track is melodic. Its root is the slot's `root`, and
  a step with no note plays the root. Drum-kind lanes can still point several
  lanes at one sampler, like the drum kit.
- `migrate` v12 → v13 adds an empty bank. A missing asset loads as silence
  with a "missing sample" badge and saves back unchanged, the same rule as
  the unknown-insert stand-in.

## 4. Engine scheme

### 4.1 Sample pool (`confu-engine`, read by modules through `confu-sdk`)

```
 WASM memory
 ┌────────────────────────────────────────────────────────────────────┐
 │ engine │ modules │ pool pages ┌G┬──── 32768 frames ────┬G┐ ┌G┬─ … │
 └────────────────────────────────────────────────────────────────────┘
                                  G = 32 guard frames (copied neighbours)

 SamplePool
   samples: [Option<SampleRef>; 1024]     pool id → { rate, channels, frames,
                                                       page list per channel }
   pages:   free list of fixed pages (no fragmentation, no compaction)
```

- **Fixed pages** of 32,768 frames per channel plus 32 guard frames on each
  side, about 128 KiB each. A read is `page = i >> 15` and `offset = i &
  32767`. The guards hold copies of the neighbouring pages' edges, so a
  32-tap kernel never branches at a page edge. Freeing returns pages and
  nothing has to move. Recording appends pages.
- **Budget:** a 64 MiB pool by default (about 2.9 min of stereo at 48 kHz),
  growing on desktop up to 512 MiB. Growth happens between blocks in the
  worklet's message handler, never in `process`. Phase S1 measures the cost
  of `memory.grow`; if one grow takes more than 1 ms, the pool is reserved at
  boot instead.
- **Loading:** the main thread transfers an `ArrayBuffer` to the worklet. The
  worklet calls `confu_pool_alloc(id, rate, channels, frames)`, then copies up
  to 8 pages per quantum into `confu_pool_page_ptr(id, ch, page)`. Last,
  `confu_pool_commit(id)` writes the guards and publishes the sample. Before
  the commit, any voice on that slot plays silence, never half a sample.
- **SDK:** `ProcessContext` gains `samples: &'a SamplePool`, read-only.
  Two consumers justify it under the "serves two modules" rule: the sampler,
  and the cab impulse responses and wavetables already on the roadmap.
- The patch JSON maps bank slots to pool ids (`"samples": {"3": 17}`), so a
  routing edit never touches audio. `Engine::replace` keeps the pool.

### 4.2 Capture (resampling)

```
 tap (slot output l/r, or the master) ──► Capture
        armed: start tick (next bar) and length in bars, or open until stop
        writes block outputs into pool pages reserved before arming
 retro: a master ring of the last 8 bars, always on while playing
        "Keep → pad" copies the last N whole bars into a new sample
```

- Capture runs inside `Engine::process` after the tapped slot, so it is
  sample-exact and starts on the exact frame of the tick. A track can be
  captured before or after its inserts, so bounce-in-place prints its pedals.
- Reserved pages are allocated when you arm. The audio thread only fills
  pages; it never allocates.
- When a capture finishes, telemetry reports it. The worklet copies the pages
  out, and the main thread hashes and stores the new asset, which becomes a
  slot.

### 4.3 The sampler voice (`confu.sampler`)

```
 note/velocity ─► voice core (confu-dsp, shared with the synths)
                   mono-choke | poly ≤8, oldest steal, 3 ms steal fade
                    │
 per voice:        ▼
   phase  u64 32.32 fixed point  (integer frame + fraction; bit-exact steps)
   step = ratio · 2³²,  ratio = (sample rate / output rate) · 2^(pitch/12)
   ├─ region: start, length, slice, reverse, loop fwd/ping-pong, crossfade
   ├─ read ─► interpolator: Hermite | HQ sinc | vintage converter
   ├─ declick: 1 ms fade at a region end, cut or steal (none at the start:
   │           the start keeps the transient)
   ├─ amp: AHDSR × velocity curve
   ├─ filter: Svf LP/BP/HP, cutoff ← env amount, velocity, key
   └─ pan ─► sum ─► out L/R (mono samples are panned, stereo keeps its image)
```

- **Fixed-point phase.** An `f32` position loses its fraction after a few
  minutes, and `f64` math costs more on phones. A 32.32 phase is exact and
  deterministic. At ratio 1 the step is exactly 2³² with a zero fraction, so
  the output is the stored samples bit for bit (an acceptance test).
- **The HQ interpolator** is a polyphase windowed sinc: 32 taps, 256 phases,
  a Kaiser window, and linear interpolation between phases. `build.rs` makes
  the table with `libm`, like the BLEP tables. When pitched up (ratio > 1),
  the kernel stretches and its cutoff follows 1/ratio, up to 64 taps
  (ratio 2). Above that the cutoff stays put, and the aliasing metric
  records what is left.
- **The vintage converter** (the boutique colour): the voice output is held
  at a low rate (26 or 32 kHz), quantised to 12 bits with companding, and
  then passed through a gentle anti-imaging low-pass, as on early hardware
  samplers. It is a per-track mode, not an insert, because the colour depends
  on the pitch ratio.
- Zero allocations; everything is sized in `prepare`. A missing slot or one
  still loading plays silence. The `quality` and `realtime` suites iterate
  the registry, so the generic tests get a fixture sample from a pool built
  in the test harness.

### 4.4 Assets pipeline

```
 file ──► sniff ─┬─ WAV/AIFF ─► Rust decode (confu-assets, no_std + alloc)
                 └─ mp3/m4a/ogg/flac ─► browser decode, once
                                  │
                                  ▼
                   canonical PCM (planar f32, native rate) ─► SHA-256 = asset id
                                  │
       ┌──────────────────────────┼─────────────────────────────┐
       ▼                          ▼                             ▼
 OPFS samples/<id>.f32    IndexedDB meta: name, rate,     worklet pool
 (raw: loads with no      channels, frames, peak pyramid,  (pages, §4.1)
  decode)                 onset cache
 native: --assets <dir>/<id>.f32, the same bytes, so renders are bit-identical
```

- **Peak pyramid:** min/max per 64-frame bin, then halving levels. It is
  computed in Rust at import and drawn on one canvas, which keeps the frame
  budget.
- **Project bundle** (S3): a store-only zip of `song.json` plus
  `samples/<id>.wav` (32-bit float, so the hash round-trips), written and read
  by a short TS zip module with no dependency.
- **The factory kit** is our drum synth resampled at build time
  (`confu-cli kit`), plus CC0 recordings the owner confirms one by one. It
  costs no licences and says who we are.

## 5. Interface scheme

- **The screen band** becomes the sample editor when a sampler track is
  selected. It draws the waveform from the pyramid on one canvas, the region,
  loop and slice markers as one SVG path, and the playheads as composited
  transforms. Drag moves a marker and pinch zooms. A marker drag commits once,
  on release.
- **Pads:**
  - Steps behave as on every other track.
  - The function column's chromatic pad cycles **Chromatic → Slices**. In
    Slices, the 16 pads play slices 1–16 (paging reaches 64).
  - Recording in Slices mode writes slice locks.
- **Loading:** drop a file on a track or on the screen, or pick from the
  bank. Holding Keep offers "Keep → pad", "Record next bar" and "Bounce
  track".
- **The sampler's face** is an instrument block, so it needs a look. That is
  an identity decision for the owner (see §9).

## 6. Quality bar and tests

- **Exactness:** ratio-1 playback is bit-exact. Native and WASM render a
  sample song bit-identically (`check-wasm.mjs` gets a song with a sample).
  Captured audio replays bit-exact.
- **Golden metrics** (lower is better):
  - Interpolation aliasing in the audible band for a 1–20 kHz sweep at ratios
    1.5 and 2, per interpolator.
  - Passband droop at 10 kHz for ratio 0.5.
  - Loop-seam click energy.
- **Real-time:** zero allocations in `process`, voice steal and loop. The CPU
  test runs 8 voices at the worst params with HQ on. The phone budget for
  voices comes from that test.
- **Analysis:** the onset detector is scored against a hand-labelled set of
  our own renders (F-measure with a 50 ms window).
- **e2e:** load a file, play it from a step, lock a slice, resample a bar,
  reload the page and hear the same thing.

## 7. Phases (one branch each, `r5/<name>`; each PR is audible)

| Phase | You can | Builds | Accept |
| --- | --- | --- | --- |
| **S1 play** | Add a sampler track, drop a WAV or pick the factory kit, play it from steps and pads, pitch and envelope it | Pool + exports; `confu.sampler` v1 (slot, pitch, start, length, reverse, AHDSR, gain, pan, voices); voice core in `confu-dsp` (also serves the synths); `confu-assets` WAV/AIFF decode, peaks; OPFS/IDB store; song v13 bank; CLI `--assets`; kit render | Ratio-1 bit-exact; native = WASM with samples; zero allocations; reload keeps the sample |
| **S2 shape** | Edit region, loop and crossfade on the screen; filter; velocity; lock sample per step; mono choke | Editor canvas; loop fwd/ping-pong + crossfade; Svf; sample locks | Loop-seam metric; editor holds the frame budget at 4× slowdown |
| **S3 resample** | Keep → pad; record any tap on the next bar; bounce a track with its pedals | Engine capture + retro ring; telemetry; page read-back; project export/import | A capture replays bit-exact; bundle round-trips byte-exact |
| **S4 chop** | Slice by grid, transients or hand; play slices on pads; record slice locks | FFT moves to `confu-dsp`; spectral-flux onsets + zero-cross snap; Slices pad mode | Onset F-measure ≥ 0.9 on our set |
| **S5 tempo** | Loops follow the song tempo | Tempo estimate; repitch-to-tempo; slice-retrigger warp | A 4-bar loop at ±20 % tempo stays bar-locked over 64 bars |
| **S6 hi-fi + grit** | HQ playback; the vintage converter | Polyphase sinc table; converter mode | Aliasing metric in the golden file; HQ CPU within budget |
| **S7 later** | Multisample zones with round-robin; record the mic or line input; tonal stretch | Zones; worklet input with latency compensation; phase vocoder | By demand |

## 8. Risks

- **Phone memory:** iOS kills tabs over roughly 1–1.5 GB. A 64 MiB pool is
  safe, and the budget is shown in the bank ("31 / 64 MB").
- **Safari storage eviction:** exports and an install hint (S3). Ask for
  `persist()` too, though Safari mostly grants it only to installed apps.
- **`memory.grow` stalls on the audio thread:** measured in S1, with a
  reserve at boot as the fallback.
- **SDK churn:** `samples` is the only contract change. Capture stays inside
  the engine.

## 9. Owner decisions (2026-12-04)

1. **Track model:** one sample per track, with sample and slice locks per
   step (§3).
2. **Pads:** on a sampler track the chromatic function pad cycles
   Chromatic → Slices (§5).
3. **Order:** the sampler is fully planned now and built after R6 and the
   open R4 items are finished. That work includes a wiring and signal-chain
   quality audit.
4. **No sampler device:** the sampler is not another box or pedal. It is a
   track source, built into the instrument:
   - It is edited on the main screen and played and programmed on the pads,
     like every other track.
   - Every track's source is one of **Empty, Sampler, Synth or MIDI out**.
     The drum synth and the planned synths are Synth models.
   - Choosing a source swaps the track's instrument block. The sequencer,
     the locks that still apply and the pedals all stay.

## 10. Track sources (follows from decision 4)

```
 track ── seq ──► source ──► inserts (pedals) ──► mixer channel
                  ├─ Empty     no block; steps are kept, nothing sounds
                  ├─ Sampler   confu.sampler (this file)
                  ├─ Synth     confu.synth / confu.drums / later models
                  └─ MIDI out  confu.midi_out (R4 MIDI work), no audio
```

- **A source change is one undoable command.** It replaces the target block
  through the topology's existing block swap, so the engine carries
  everything else live. Locks on params the new source lacks are kept in
  the document and ignored by compile, so switching back restores them.
- **Empty** is the default for a new track. The screen offers the three
  sources as large buttons.
- The MIDI out source arrives with the R4 MIDI work. The `Empty` and
  `Sampler` sources land in S1.
