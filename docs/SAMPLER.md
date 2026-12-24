# Sampler (R5)

## S1, the first version's sampler

This section describes the first version. In the new app **Load sound** opens
a WAV on a sampler track and the song's `.confu` file carries it
([E1](ARCHITECTURE.md)).

Add a **Sampler** track and select **Load WAV** in its instrument panel.
**Audition sample** plays the loaded sound. Sequence it with the pads or
piano roll. C4 plays the file at its original pitch. Tune offsets pitched
notes, Playback switches between one-shot and gate, and Release sets
the gate's fade. Export song downloads a .confu-project when there are
sample assignments. Import that file on a fresh browser to recover the
editable song and its audio. Arrangement WAV export includes sampler tracks.

- Mono and stereo WAV from 8 to 192 kHz. Import supports 8-, 16-, 24- and
  32-bit integer PCM and 32-bit float, including extensible headers. Compressed
  WAV, multichannel sources, RF64 and AIFF are outside this first workflow.
  [Microsoft RIFF specification](https://www.mmsp.ece.mcgill.ca/Documents/AudioFormats/WAVE/Docs/riffmci.pdf)
- One sample per sampler instrument, mono choke, fixed-point playback, stereo
  preserved (the new app's sampler plays up to 64 pieces, see 3 and 4.3). Playback reads through a 64-tap Kaiser-windowed sinc whose
  cutoff follows the speed up to two octaves (`confu_dsp::sinc`); unity
  speed returns the stored samples bit for bit.
- The decoder uses a worker and preserves source rate. A 16-byte header
  (CFP1, rate, channel count, frame count) plus planar little-endian f32
  determines the SHA-256 asset ID. The browser stores blobs by digest in
  IndexedDB. A portable bundle begins with CFP-BND1, a little-endian 32-bit
  manifest size, then UTF-8 JSON and the canonical assets in manifest order.
  Import verifies sizes, hashes and PCM before publishing the stored assets. WAV import normalizes signed zero.
- The engine accepts acknowledged 128 KiB PCM pages, publishes complete assets
  and shares them by digest. A song may hold 96 MiB per recording (4 minutes of
  48 kHz stereo) and 256 MiB in all. A device takes what it has room for
  (`ROOM` in `host.js`): 4 minutes a recording and 256 MiB on a computer,
  1 minute and 64 MiB on a phone. The phone still opens the larger song; what
  finds no room is silent there, and it says so. A missing asset is silent and
  has a label in the instrument panel. Overwritten assets remain in the
  browser store for undo and other songs; a full disk drops only the packed
  copies of them. Clearing recordings no song uses waits for a page that
  shows them.
- The current writer emits song v17. Keep migration fixtures for the
  earlier sample-bearing v15 and sample-free v13 songs.
- The native CLI reads a bundle directly with
  `cargo run --release --locked -p confu-cli -- render Take.confu --seconds 8 --out take.wav`.
- Tests cover unity stereo output, gated release across block sizes, partial
  upload silence, realtime allocation and a clean-browser portable project
  round-trip through arrangement WAV export. A 44.1 kHz stereo fixture
  played at three pitches and rendered at 48 kHz matched native and WASM
  over 192,000 stereo frames. On ARM64 Node, 16 fresh maximum-size loads
  took up to 0.065 ms to reserve, 0.015 ms p95 per 32 KiB page and
  0.098 ms to publish in the measured run. The longest page took 0.384 ms.
  This measures WASM calls and heap growth between renders. Physical
  device dropout and upload timing remain open. The active stereo sampler,
  including fractional reads and frequent retriggers, measured 0.05% of one
  native ARM64 core against the 0.5% regression budget.

[S1 engine details](https://github.com/IrgenSlj/Confustudio/blob/legacy-final/docs/SYSTEMS.md#13-sampler)

The remaining sections describe the later multi-slot, shaping and capture
design. The first release uses bounded contiguous assets, per-instrument
assignment and an IndexedDB store. The fixed-page pool, shared sample
selection and OPFS options below are candidates for the later phases.

## Live replacement and storage

**S1 acceptance.** During a live swap the host currently activates the graph
before uploading cold PCM. A hit in that interval plays silence. Prepare
the candidate generation against the active one. Pin required digests,
reuse resident samples, upload missing pages and publish only after every
required sample and initial control is ready. Switch at a render-block
boundary while preserving the transport, carried voices and note releases.
The host can acknowledge a pending edit immediately; “ready” means the
first scheduled hit can actually render.

Budget distinct active and candidate PCM together, including unfinished
uploads. On cancel or failure discard candidate references and keep the
active graph playable. If both sets exceed the budget, explain the required
stop-and-load action. A missing file on initial project open still uses the
existing labelled missing-sample workflow. Test live replacement separately:
delay acknowledgements across a downbeat, remove an asset, supersede a
pending edit, rebuild the processor, and reference one digest from two
slots. Check first-hit audio, transport phase, peak bytes and release of
obsolete pins after commit. Compare warm and cold loads on the wired gate.

**Library storage.** Account for unique referenced bytes and collectible
bytes independently of the per-song and engine limits. Before reclaiming
a digest, account for saved songs, conflict-recovery copies, undoable
edits, other live tabs and pending saves/imports. If ownership cannot be
established, retain it. Test replacement followed by undo, an interrupted
save and two tabs sharing the same WAV. A playback eviction releases RAM;
deleting a library blob can remove the user's only persistent copy.

## 0. What you can do, in the order it arrives

1. Drop a sound onto a track and play it from the steps and the pads, pitched
   and shaped, on phone and desktop, from the factory kit or your own files.
2. Shape it on the screen: start, length, loop and crossfade, reverse,
   envelope and filter, and change the sample or slice on any step.
3. Resample: catch the last bars you just played (Share → pad), record any
   track, bus or the master on the next bar, or bounce a track with its pedals
   into one sample.
   The microphone records too, over what plays: as it sounds, without the
   browser's echo or noise cleaning, and open only while it records (`mic.js`,
   `ear.js`). While the song plays it begins and ends on a bar line, taken as
   late as the sound takes out of the device and back in, as far as the
   browser says. A tap up to a quarter of a second after a line means that
   line.
4. Chop: slice by grid, by transients, by tapping along or by hand, play the
   slices from the pads, and sequence them with per-step slice locks.
5. Fit the tempo: loops follow the song tempo by repitch or by slices.
6. Hi-fi when you need it, grit when you want it: a high-quality
   interpolator, and two characters: HARD and CRUNCH beside CLEAN.

## 1. Principles from the research

- **A bank of sounds per song.** A sound is a set of pieces of recordings, on
  pads or over the keys. A chopped loop, a kit and one recording over the
  keys are the same thing, so one editor and one saved shape serve all three,
  and samplers may share a sound.
- **A pad is a piece's identity.** A step on a kit track names pads, so it
  keeps its pad when the recording is cut again, and a slice needs no lock of
  its own. Until a step plays the sound, pads follow the recording's order.
  Pieces may overlap.
- **A pad cuts itself, the others ring on.** Voices at One makes every note
  cut the last, so open and closed hats choke each other.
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

## 2. Boundaries

An engine-owned sample pool survives graph replacement and shares audio
across tracks. Transfer PCM directly to WASM in bounded pages. Small
control records carry slot choices and parameters.

Use the same canonical PCM in browser and native tools. Decode WAV and
AIFF in Rust. Compressed imports may use browser decoding before
canonicalization. Include samples in S1 project interchange so local
storage eviction does not destroy the only copy.
[Web Audio decoding and resampling](https://www.w3.org/TR/webaudio/#dom-baseaudiocontext-decodeaudiodata)

The first version's [Keep WAV](https://github.com/IrgenSlj/Confustudio/blob/legacy-final/docs/BROWSER-AUDIO.md#storage-and-document-wiring) uses a rolling
master ring in the worklet with engine-timed bar cues. S3 adds engine tap
capture and exact whole-bar extraction for Share → pad.

## 3. Data model

```
 Project (format 26; each list is saved only when the song has any)
 ├─ recordings: [ { id < 256, hash, name, bytes } ]    each file once
 ├─ sounds:     [ { id < 128, name, regions } ]        the bank
 │    region { pad?: 0..63, recording, start?, end?, tune?, gain? }
 │    absent: no pad = over the keys from C4; all of the recording, as it is
 └─ samplers:   [ { block, sound } ]                   who plays what
```

- **A kit track** (`"kind":"kit"`) has pads for notes: note `n` sounds `n`
  semitones above C4, which is pad `n` of a sampler and drum `n` of
  `confu.drums`. Making a one-drum track a kit keeps its beat, on that drum's
  pad.
- A recording that a sound uses, and a sound that a sampler plays, cannot be
  taken out. Only the recordings a sampler plays are sent to the engine.
- **Asset ID** = SHA-256 of the canonical encoding: a 16-byte header (rate,
  channels, frames) followed by planar little-endian `f32` PCM. WebCrypto
  computes it on the web, a tooling crate natively; both give the same bytes.
- The song stores hashes, never audio, so undo, scenes, diffs and live graph
  edits stay as cheap as today.
- A sampler of an older save (v15 to v25) had one sample of its own: that
  becomes a recording and a sound that plays it over the keys.
- A missing asset stays silent with its original reference intact.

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
 retro: a master ring of the last 24 s, always on while playing (built:
        `confu-web/src/recall.rs`); SHARE set to LAST 1 to 8 hands out the
        last whole bars, bit for bit, as a take like any other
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
                   8 notes, a pad cuts itself; past 8 the oldest let go
                    │
 per voice:        ▼
   phase  u64 32.32 fixed point  (integer frame + fraction; bit-exact steps)
   step = ratio · 2³²,  ratio = (sample rate / output rate) · 2^(pitch/12)
   ├─ region: start, length, slice, reverse, loop fwd/ping-pong, crossfade
   ├─ read ─► interpolator: Hermite | HQ sinc | character
   ├─ declick: 1 ms fade at a region end, cut or steal (none at the start:
   │           the start keeps the transient)
   ├─ amp: AHDSR × velocity curve
   ├─ filter: Svf LP/BP/HP, cutoff ← env amount, velocity, key
   └─ pan ─► sum ─► out L/R (mono samples are panned, stereo keeps its image)
```

- **The loop** (built) begins a part of the way into the piece and ends where
  the piece ends, 64 frames long at least. Going round, the end of each round
  fades into the frames before the loop's start, evenly, for as long as Blend
  says or as many as there are; with none it fades out in a millisecond and
  the start keeps its hit. There and back sounds the first and last frame once
  a turn, so it has no seam. All three characters read the loop alike. A note
  that loops ends when it is let go, whatever Playback says.
- **Fixed-point phase.** An `f32` position loses its fraction after a few
  minutes, and `f64` math costs more on phones. A 32.32 phase is exact and
  deterministic. At ratio 1 the step is exactly 2³² with a zero fraction, so
  the output is the stored samples bit for bit (an acceptance test).
- **The HQ interpolator** (built) is a windowed sinc: 64 taps, a 512-point
  per-sample table, a Kaiser window (β 9) and linear interpolation between
  points, normalized to unity DC gain. `sinc::init` computes the table with
  `libm` in `prepare`, into zeroed memory, so it adds nothing to the WASM
  download. When played faster than the source rate the
  kernel stretches and its cutoff follows 1/ratio, up to 256 taps (ratio 4);
  above that the cutoff stays put. Golden metrics: a 44.1 kHz source at
  48 kHz shows images at -105 dB and no top-end loss (Hermite: -14 dB and
  1.65 dB); an octave up, a 15 kHz partial aliases at -89 dB (Hermite: -1 dB).
- **Character** (built) is one control per track, taken by each note as it
  starts, so a step can lock its own. CLEAN is the interpolator above. HARD
  closes the top at 40 kHz's and keeps 12 bits on an uneven scale (a sign,
  three bits of loudness, eight of place): its noise stays about 65 dB below
  the sound, loud or quiet. CRUNCH keeps 26 kHz and 12 even bits, and tunes
  by dropping or repeating samples: its noise stays while the sound falls,
  71 dB below a loud tone and 42 dB below one at 2 %. Each kept sample is
  held until the next and its edge is rounded over two output frames, so
  only the machine's own images are heard. Neither costs more than CLEAN two
  octaves up.
- Zero allocations; everything is sized in `prepare`. A missing slot or one
  still loading plays silence. The `quality` and `realtime` suites iterate
  the registry, so the generic tests get a fixture sample from a pool built
  in the test harness.

### 4.4 Assets pipeline

```
 file ──► sniff ─┬─ WAV ──────► Rust decode (confu-assets, no_std + alloc)
                 └─ mp3/m4a/ogg/flac ─► browser decode, once, at the file's rate
                                  │
                                  ▼
          24 bits once, canonical PCM (planar f32, native rate) ─► SHA-256 = asset id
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
- **Project bundle** (S1): a versioned archive of `song.json`, the asset
  manifest and canonical asset bytes. Verify declared sizes and hashes
  before committing the project.
- **The factory kit** is our own instruments resampled at build time
  (`confu-cli kit`); the owner's recordings take their place later. Only our
  own samples ship. It costs no licences and says who we are.

## 5. Interface scheme

- **The screen band** becomes the sample editor when a sampler track is
  selected. It draws the waveform from the pyramid on one canvas, the region,
  loop and slice markers as one SVG path, and the playheads as composited
  transforms. Drag moves a marker and pinch zooms. A marker drag commits once,
  on release.
- **Pads:**
  - Steps behave as on every other track.
  - On a kit track, Chromatic gives each piece a pad, 16 at a time. Recording
    writes the pads into the steps.
- **Loading:** drop a file on a track or on the screen, or pick from the
  bank. Holding Share offers "Share → pad", "Record next bar" and "Bounce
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

## 7. Sampler phases

| Phase | You can | Builds | Accept |
| --- | --- | --- | --- |
| **S1 play** | Load, audition and sequence a mono or stereo WAV. Save, reopen and share the editable project | S1 test release above. Factory kit, waveform overview and AIFF remain follow-ups | Unity PCM, native/WASM parity, realtime allocation and browser round-trip passed. Physical playback and large-upload regression runs remain open |
| **S2 shape** | Edit region, loop and crossfade on the screen; filter; velocity; lock sample per step; mono choke | Editor canvas; loop fwd/ping-pong + crossfade; Svf; sample locks | Loop-seam metric; editor holds the frame budget at 4× slowdown |
| **S3 resample** | Share → pad; record any tap on the next bar; bounce a track with its pedals | Engine capture + retro ring; telemetry; page read-back | A capture replays bit-exact and survives project round-trip |
| **S4 chop** | Slice by grid, transients or hand; play slices on pads; record them | FFT moves to `confu-dsp`; spectral-flux onsets + zero-cross snap; kit track (saved shape done) | Onset F-measure ≥ 0.9 on our set |
| **S5 tempo** | Loops follow the song tempo | Tempo estimate; repitch-to-tempo; slice-retrigger warp | A 4-bar loop at ±20 % tempo stays bar-locked over 64 bars |
| **S6 hi-fi + grit** | Done: sinc reader, golden aliasing metrics; HARD and CRUNCH | Character | Aliasing metric in the golden file; HQ CPU within budget |
| **S7 later** | Multisample zones with round-robin; record the mic or line input; tonal stretch | Zones; worklet input with latency compensation; phase vocoder | By demand |

## 8. Risks

- **Phone memory:** measure a 64 MiB starting pool alongside decoded files,
  transfer buffers, capture reserves and retained pages. Set supported
  limits using physical iOS and Android phones and tablets.
- **Storage eviction:** ship export in S1 and request persistent storage
  where available: browsers may evict a site's storage unless it is
  persistent.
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
- The sampler source is available in S1. Empty and MIDI output remain planned.
