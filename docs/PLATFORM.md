# Platform: architecture, products and reach

Where CONFU goes after GB-1: one Rust core on every host, a family of
products, studio and DJ I/O, sources, files and the community. The
[rewrite](../CONTRIBUTING.md#the-loop) comes first; each step here earns its
place with a measurement. Editing by every caller is specified in
[Control protocol](CONTROL-PROTOCOL.md), which includes the assistant.
Fingers and navigation are in [Touch](TOUCH.md).

## Decisions

- **One Rust interface on every platform.** egui provides input, text and
  drawing; our own instrument widgets live in `confu-widgets`;
  accessibility comes from AccessKit on native and from a generated
  semantic DOM layer on the web. The interface and the song run in one
  Rust module, so views read the document directly instead of a JSON
  snapshot per revision.
- **All in Rust.** The interface is egui drawn with today's art, fonts
  and layout. The browser keeps only its unavoidable glue: page loader,
  worklet shim. Svelte stays in the legacy app. The
  rewrite's order is in the [ledger](../rewrite/ledger.json).
- **One core, two kinds of host.** Features live in Rust. The browser is
  the instant, no-install path and keeps GB-1 fully featured. The native
  app (desktop, then phones) is the full studio: multichannel interfaces,
  independent cue, MIDI everywhere, background playback, large libraries,
  low latency. A feature a host cannot reach says why and offers the
  alternative; it is never silently missing.
- **The bar, each enforced by a check:**

  | Requirement | Enforced by |
  | --- | --- |
  | Boutique design and UX | Owner review at playing distance per region, the generated control inventory, design tokens in `confu-surface`, layout and paint measured during playback. |
  | Modular, fast engineering | Crate layers with one direction of dependency, per-build size and cold-start budgets, the conformance suite, one registry. |
  | Top audio quality | Golden renders and parity gates, no allocation or locks in `process`, CPU and missed-deadline gates, level-matched listening passes. |

## Why egui

| Fact | Measured or sourced |
| --- | --- |
| Already Rust | ~47k lines: DSP, engine, song schema, migrations, undo, graph compile, offline render; 22 locked crates. Not Rust: ~9.3k Svelte, 6.2k TypeScript, 2.4k CSS, 3.2k e2e. |
| Today's measured problems | Graph install on the audio thread, samples arriving after the graph, a scene-hold timer outliving its finger, an 81 ms mixer mount. Only the last is a UI-technology problem. |
| Frame cost, a 10-strip mixer (7 knobs, fader, 48 LEDs, labels each) | 0.23 ms native, 0.36 ms WASM median (p95 0.39 ms). |
| Web download, minimal app before wasm-opt | egui alone in an import-free module, ten mixer rows: 687 KB brotli (2.5 MB raw), most of it egui's text stack (shaping, font parsing, glyph rasterizing). The same app on eframe: 1.03 MB with the GL renderer, 1.73 MB with wgpu. The shipped interface, with the session, song and four font subsets: 1.40 MB gzip (3.9 MB raw), budgeted in CI; by `cargo xtask web size`, shaping is 29% of it, egui 24%, the document 12%, the interface's own code 11%, std 8%, the renderer 7%, the fonts 4%. The first version: UI 183 KB JS + 32 KB CSS gzip; engine 199 KB and document 239 KB brotli. |
| Touch | One pointer state. Stock widgets follow one finger; further fingers arrive as raw touch events with IDs. Hence `confu-surface`. |
| Platforms | egui runs wherever Rust does; each host owns a thin glue. Ours on the web and iOS; eframe covers Linux, macOS, Windows and Android if the native host takes it. |
| Accessibility | AccessKit on native; on the web a parallel hidden DOM tree with real roles. |
| Licence | egui `MIT OR Apache-2.0`, the same as this workspace. Its 70 crates are permissive: MIT, Apache-2.0, Zlib, BSD-2-Clause, Unicode-3.0 (one dual `Apache-2.0 OR GPL-2.0` crate: take Apache). Paid and store releases allowed; ship licence texts. Default fonts off, our own OFL fonts. CI runs a licence check. |

Criteria in order: the owner's art and feel; every platform, native
phones included; compiler-checked code; accessibility and text input;
cold load; migration risk; one codebase long term.

| Option | Verdict |
| --- | --- |
| **egui with our own widgets** | **Chosen.** The identity is a fixed device that zooms and pans: a drawn scene. Costs: ~1 MB more first download, our own multitouch widgets, a web semantic layer. |
| Svelte for good, Rust underneath | Best accessibility and lightest load today; no native UI, UI code outside the compiler. |
| Rust DOM framework | Keeps the DOM's style and layout cost that makes the mixer mount slow; phones only through a web view. |
| Our own GPU widget set | egui minus a mature text, input and platform base. |
| DOM pages plus a canvas device | Two UI technologies for good. |
| Svelte in native web-view shells | Zero UI work, native audio; the baseline spike for native hosting. |

**Per platform:**
- **Web.** One page, one canvas. The interface and the session run in
  one import-free Rust module, as the engine does in the worklet: egui
  itself, no eframe or bindings layer. The page's own glue sends pointer
  events with their IDs, keys, wheel and text as binary records, and draws
  egui's meshes with a small WebGL2 painter. Against eframe: a third less
  to download, about 45 fewer crates, and the interface runs headless in
  tests, natively and in node, so scenario scripts need no browser. A
  text field becomes a real input over the canvas while focused.
  Content-hashed WASM makes the extra download a first-visit cost; a
  service worker, for work offline, is planned.
- **iOS.** An Xcode app links a Rust `staticlib`; a Metal-backed view runs
  egui with `egui-wgpu`; the host forwards touches with IDs, safe area,
  lifecycle and text input, opens the audio session and calls
  `confu-engine` from the render callback: the same `process`, no
  worklet. Accessibility mirrors `confu-surface` as native elements.
- **Desktop and Android.** Decided at the native host by the same
  measure (dependencies, size, tests without a window): eframe and an
  audio crate, or our own glue as on the web and iOS.
- **Renderer.** wgpu on native (Metal, Vulkan, DX12). Our WebGL2 painter on the web:
  0.7 MB smaller and works everywhere we support, while WebGPU on phones
  is new. Widgets draw through egui shapes and meshes, the same on both.
  Custom shaders wait for a measured need. Switching the web to wgpu is a
  build flag once WebGPU is dependable.
- **Screens.** Waveforms and browser previews are texture strips that
  Rust draws: each column a fixed slice of the track, stored as one
  texture row so a redraw is run fills; playing uploads only the new
  columns, and the strip scrolls by texture offset, snapped to device
  pixels, in tiles at most 2048 px wide (the size WebGL2 guarantees).
  Everything sparse stays egui shapes on top: grid, cues, loops,
  playhead, text, meters, curves, spectrum. Four decks, each a zoomed
  and an overview wave, measured native: as shapes 0.2 ms and 2 MB of
  vertices a frame at 800 px wide, 1.15 ms and 7 MB at 2880 px; as
  strips 0.02 ms and 7.5 KB. Analysis keeps three peak bands (low under
  600 Hz, mid, high over 4 kHz) as bytes at 441 columns a second, plus
  coarser levels, cached by source digest. Colour, gradient and glow are
  baked into each column once; zoom moves in steps; every deck reads one
  clock estimate a frame, shifted by output latency. A shader waits until
  a strip misses the phone budget: p95 frame under 8 ms at 60 Hz.

## Crate layers

Dependencies point down only. Names in *italics* are new.

| Layer | Crate | Owns | Shared by |
| --- | --- | --- | --- |
| 0 Primitives | `confu-dsp`, `confu-json`, `confu-rt`, `confu-assets` | no_std filters, smoothing, oversampling, saturation, metering math, strict JSON, real-time transfer primitives, canonical PCM by digest | all |
| 1 Contract | `confu-sdk`, `confu-graph` | `Module` trait, descriptors, units, ranges, latency, prepare/reset; the graph as data | all |
| 2 Modules | `confu-modules` in feature families | `fx`, `strip` (channel, group, master), `voices` (synths, drums, piano, strings, sampler), `seq` | each product takes its families |
| 2 Media | *`confu-media`* | decode, canonical PCM, resampling, seekable stream source with a bounded decoded window and seek generations, waveform, beat and key analysis, key-locked time-stretch | sampler, deck, radio |
| 3 Engine | `confu-engine` | graph, slots, anchored clock, transport, telemetry, host ports (inputs, program, cue, record, MIDI out) | all |
| 4 Session core | *`confu-session`* | revision, history with exact inverses, gestures, migrations, assets by digest, the [`.confu` container](#files-confu-and-interchange) | all |
| 4 Session schemas | `confu-song`, `confu-legacy` (every old format, and the `.confu` file), *mixer session*, *deck library*, *radio rundown* | each product's saved shape and commands, each compiling to an `EnginePatch` | one product each |
| 5 Control | *`confu-control`* | command registry, envelope, validation, jobs, permissions ([protocol](CONTROL-PROTOCOL.md)) | touch, keys, MIDI, CLI, agents, tests |
| 5 Render | `confu-render` | offline rendering, measurement and the module quality suite | CLI, tests |
| 5 Surface | *`confu-surface`* | pointer ownership by touch ID, gesture state machines, navigation zones, value mappings, layout geometry, focus, selection, semantic tree, design tokens ([Touch](TOUCH.md)) | every skin |
| 6 Hosts | `confu-web` + bridge; *`confu-host-native`*; `confu-cli`; *`confu-plugin`* | browser APIs and worklet; native audio and devices; headless render, serve, MCP; modules inside other DAWs | per platform |
| 7 Skins | *`confu-widgets`*, *`confu-app`* (egui) | pixels, art, text | — |

**Composition.** One Rust declaration per module yields its stable ID,
descriptor, factory and family; today the descriptor array and the
constructor match in `confu-modules` enumerate modules separately. Each
product build enables families by Cargo feature. Shipped IDs and parameter
order never change. A project needing an unavailable module lists the
missing IDs before it activates. Keep the per-module trait and block
dispatch until profiling says otherwise.

**Loading and caching.**
- Rust WASM has no practical dynamic linking and separate instances have
  separate heaps: one engine binary per product build, the hub as the
  union. Mode switches inside the hub keep the audio host running.
- Panels, analysis and decoder workers load on first use and warm on
  intent (drawer open, deck load). The audible path is ready before the
  first pad or cue press.
- Content-hashed WASM and assets; an offline service worker is planned. Media
  keyed by SHA-256; analysis by source digest plus analyzer version. Under
  memory pressure evict hidden art and unpinned analysis, then prefetch;
  never audible PCM.
- Budgets per build, checked in CI: compressed first load, cold time to
  first playable note, resident heap on a reference project, missed
  deadlines on the stress fixture. A bundle inspection per entry point
  catches one product's UI statically imported by another.

## Products

| Product | Modules | Session | Host needs |
| --- | --- | --- | --- |
| [GB-1 groovebox](MANUAL.md) | fx, strip, voices, seq, media (sampler) | song | web or native |
| Pro mixer | fx, strip | mixer session | device inputs, cue bus |
| [PL-1 player](PL-1.md) and [MX-1 DJ mixer](MX-1.md), up to four decks into one to four channels | fx, strip, dj, media (stream, stretch, analysis) | deck library, cue points, mixer settings | independent cue and program, booth |
| Radio | strip, limiter, media (stream) | rundown on a wall-clock schedule | long-running playback, fallback source |
| Hub | union | all | all |

The [studio plan](PRODUCTS.md#plan) exercises program, cue and capture
on one engine clock first. The browser blend offers stereo cue–master
monitoring and mono split.
Independent device outputs and live inputs follow in M10. Each product
owns its session format because the song's musical clock does not fit
decks or a radio schedule.

**What is shared, and what is not:**
- The DJ mixer channel shares GB-1's strip parts (filter knob, gain
  smoothing, meters, limiter, pedals, art) and adds an isolator EQ, fader
  and crossfader laws and a cue bus ([MX-1](MX-1.md)).
  GB-1's mixer today has 16 channels, eight post-fader sends and four
  groups, and the web node has one stereo input and two outputs, of two
  channels and of four.
- The deck crossfader and GB-1's scene morph share one gesture and issue
  different commands: one mixes two buses on a gain curve, the other
  interpolates saved parameters.
- Automation shares curve evaluation by stable block and parameter IDs.
  GB-1 resolves it from musical ticks; deck seek, mixer touch takeover and
  the radio's civil-time schedule bring their own clock conversion.
- Project I/O and recovery sit behind the session interface, so a mixer
  shell saves and recovers without mounting the groovebox.

## Studio I/O

| Capability | Leading desktop browsers | Other browsers and phones | Native |
| --- | --- | --- | --- |
| Choose output device | yes | no | yes |
| More than two output channels | yes, up to the device | no | yes |
| Independent headphone cue | on a 4-channel interface; split cue otherwise | split cue | any device or channels |
| Unprocessed input | yes | yes, stereo | yes, all channels |
| MIDI in, out and clock | yes | some browsers; none on phones | yes |
| Folder access to a library | yes | file picker only | yes |
| Background and long sessions | tab must stay open | limited | yes |
| Round-trip latency | about 10–30 ms | higher, varies | device buffer |

- **Ports.** `confu-engine` has named host ports; a device setup maps them
  to device channels ([Audio and MIDI I/O](#audio-and-midi-io)).
- **Browser.** The host picks the output device, raises the destination's
  channel count to four where the device has them, for the headphones. Inputs open with echo cancellation, noise suppression and gain
  control off.
- **Native.** `cpal` on desktop, on Windows through the system's shared
  and exclusive modes only; the platform audio session on phones. A second device with its own
  clock is joined by an adaptive resampler, for cue only, never program.

## Audio and MIDI I/O

Plug in and play; wire by hand only when wanted.

- **Standards.** USB audio class and USB MIDI class devices need no
  drivers on any host. A MIDI 2.0 device is read as MIDI 1.0 until MIDI
  2.0 input lands (H1).
- **Three layers.**
  1. *Engine ports*, fixed: program, cue and record outputs; inputs 1–32;
     MIDI inputs 1–16, each message tagged with its port and channel;
     MIDI outs 1–16.
  2. *Device setup*, one per device in the host's settings, never in a
     song: the device channels program and cue play on, the device channel
     behind each input and its name, which MIDI ports play notes, send or
     take clock, which port is each MIDI out, the auto channel, and each
     port's measured offset.
  3. *Song routing*, saved: the MIDI channel a track claims, its audio
     input (what it samples, or where the gear it plays comes back) and an
     external instrument's MIDI out and channel. Only logical names, so a
     song plays on any rig and a rig is set up once.
- **First connection.** A device with no setup gets the default: program
  on 1–2; cue on 3–4 when the device has four outputs, otherwise split cue,
  off; input n on device channel n; every MIDI input plays notes; clock in
  and out off; MIDI outs in the order the system lists the ports.
  A device is known by its name and its place among devices of that name,
  so two of one model stay apart; reconnecting restores its setup, and one
  that leaves ends the notes it holds.
- **MIDI receive.** A track follows the selection or claims a channel
  1–16. A note on a claimed channel plays every track that claims it; any
  other note plays the selected track when its channel matches the auto
  channel (omni by default). A note ends on the tracks it started on,
  whatever is selected by then. One keyboard plays whatever is selected;
  two keyboards on channels 1 and 2 play two tracks.
- **Settings › I/O** is the advanced view: device channels against ports
  and MIDI ports against roles, with a meter per input, a test tone per
  output pair and the round trip measured by loopback. The Audio/MIDI page
  lists each device by name: an input's notes on or off and its auto
  channel, the port behind each MIDI out. Rust owns the device settings
  and restores the channel, role and clock choices on reconnect. The page
  relays ports and bytes.
- **Tablets.** Stereo in and out works on every system. More channels
  depend on the system: the host reads the device's channel layout and
  offers what it allows, and the cue falls back to split. Some tablet
  browsers have no MIDI, so the native app is the tablet route.

## DJ cue

The engine always renders program and cue as separate buses. A cue-mix
knob blends program into the cue; the cue never reaches program or
recordings. The host picks how it is heard:

1. **Interface outputs:** program on 1–2, cue on 3–4. Native, or a
   leading desktop browser with a 4-channel interface.
2. **Second device:** a USB headphone adapter beside the main output,
   resampled. Native only.
3. **Split cue:** program and cue in mono, one per ear, on one output.
   Every host, phones included.

**Pocket DJ** is split cue as a mode in its own right: two decks and the
DJ mixer on a phone with one pair of earbuds.
- A key swaps the ears; split turns off for plain listening.
- The record and live ports always carry full stereo program, so the set
  records and streams properly while the DJ hears the split.
- Wireless earbuds delay both ears equally, so the split stays aligned,
  but not the screen. The host reads the output latency, shifts
  waveforms, beat lights and jog feedback by it and shows the figure.
  Wired earbuds are recommended for scratching.

## MIDI and external gear

- A sequencer track can target an **external instrument** (port and
  channel) with the same patterns, locks, conditions and arpeggiator.
  One channel per track, drum tracks too: a new MIDI track takes the
  lowest channel no other uses, so the first is 1, and its instrument
  panel shows the port and channel. Tracks with an instrument inside need
  no wiring: they follow the selection.
  Notes leave with sample-accurate timestamps: the host maps the anchored
  clock (`tick_at`, `frame_of`) to device time with a per-port offset.
- Clock out (24 PPQN, start, stop, song position) follows the engine
  clock with program latency applied once so gear follows the heard beat.
  Clock in smooths drift and follows tempo within 0.1 BPM. A song
  keeps which knob turns which control (`mapKnob`), learned by holding the
  control and turning the knob; no instrument hears a knob it has.
- The instrument's audio returns on an input pair, recorded and processed
  like a track, compensated by a measured round trip.

## Recording

- The worklet copies input frames into a lock-free ring; a worker writes
  chunked WAV into origin-private storage, so takes never grow memory.
  Native writes to disk. Each take is shifted by the measured round trip;
  loopback calibration is built in.
- Per-track arm, direct or software monitoring, punch on bars, loop takes
  as comps. Any input pair becomes an audio track; the deck records
  program as the set plays.
- System or tab audio capture is personal use only, marked as third-party
  material, and can never enter the open library.

## Sources for decks and radio

| Source | Mixing and effects | Notes |
| --- | --- | --- |
| Local files and folders | Full | Folder access natively or in desktop browsers, a picker elsewhere. Indexed by digest. |
| CONFU open library, creator uploads | Full | Licensed for remixing ([below](#open-library)). |
| Creator platforms with an open streaming API | Full where the terms allow | At least one offers a free API with per-track gating and sign-in. Commercial terms are checked per platform; credits travel with every play. |
| Creator platforms with restricted APIs | None without a deal | The largest forbids capturing audio, generally refuses commercial use and can revoke access. Without a deal: link out and show what's playing; artists bring their own tracks as files. |
| Internet radio | Listen only in the browser | Most streams lack the cross-origin headers that let audio into the engine. A relay would carry rebroadcast obligations. |
| Subscription catalogs | Only under a partner agreement | Their players deliver protected audio our engine cannot reach. Major catalogs now license named DJ apps, per tier, sometimes desktop only, sometimes with offline storage or bans on features such as stem separation. |

A partner catalog is a source with declared capabilities (search,
playback, PCM access, seek, mix, offline, record, broadcast), resolved per
account, item and territory and enforced again in the engine and export
path. Opening a file or connecting an account never establishes broadcast
rights. The radio launches on local libraries, the open library, open
creator APIs and internet radio; catalogs are a business track.

## Video and going live

- **In.** Video platforms play only in their own embedded players, which
  our engine cannot reach, and their terms forbid separating, changing or
  downloading audio. CONFU may show such a player beside the device; it
  never mixes, records or processes it.
- **Out.** A live port carries full-stereo program (cue excluded), an
  optional camera and a capture of the device. From the browser, WHIP
  (WebRTC ingest, H.264 and Opus) reaches platforms that accept it; the
  native app or a small relay sends RTMPS to the rest, several at once. An
  overlay shows what is playing with credits.
- **Stream-safe light.** Platforms scan streams for catalog music (muted
  replays, claims, strikes). A set built only from CONFU projects, the
  open library and the user's own recordings is safe by construction and
  the light says so before going live. Third-party material turns it amber
  and names the item. [Provenance](#open-library) backs any dispute.

## Files: `.confu` and interchange

No standard governs project files; standards apply at the edges (audio,
MIDI, metadata, licence tags). CONFU owns its format and meets other apps
through exports.

**`.confu` is one container** for everything saved or shared: a song, a
track, a kit, presets, a face, a module or a set's recording. Its layout,
versions and saving are in [E1](ARCHITECTURE.md#e-files-and-assets). A
sample used twice is stored once, and a song can name media it does not
carry. A cover and a short audio preview can travel with it.

It also exists as a plain folder for git. A recipe project without
recorded audio weighs a few KB and renders identically everywhere, so a
shared link opens it playable. Reading is strict: size caps, every digest
verified before storing, unknown kinds refused, canonical paths only.
Today's song, project bundle (`CFP-BND1`), track, preset and knob-cap
files keep opening and save as `.confu`.

| Tier | Interchange | Reaches |
| --- | --- | --- |
| 1 | Stems that null against the mix, a MIDI file per track, tempo map and markers, timestamped broadcast WAV | Every DAW |
| 2 | Export to the open DAW project exchange format (zip plus XML, MIT): tracks, clips, notes, automation, volume, pan; CONFU effects rendered or listed as placeholders | The DAWs that adopted it |
| 3 | Import of that format and of MIDI files | Work coming in |
| 4 | CONFU instruments and pedals as plugins, the open plugin format first | Any DAW |

Ruled out: writing other apps' private project files, and network tempo
sync for now (the common protocol is copyleft or commercial). MIDI clock
covers wired sync, and CONFU devices sync over the control protocol.

## Community extensions

| Package | Content | Runs code |
| --- | --- | --- |
| Faces | Knob, fader, pad and pedal art: layers plus a manifest mapping them to `confu-surface` roles and tokens; geometry from [Knob design](INSTRUMENTS.md#your-own-knob) | No |
| Sounds | Presets, kits, samples, scenes, songs, templates | No |
| Modules | Effects and instruments as WASM built against `confu-sdk` | Yes, sandboxed |

- Modules are import-free WASM, the rule our worklet follows, so they
  cannot do I/O. The host caps memory and per-block CPU and bypasses an
  overrun. Before listing, conformance checks silence, finite output under
  fuzzed input, determinism and declared latency.
- Packages are `.confu` files; projects reference them by digest. A
  missing package opens as a labelled bypass and the song still plays.
- A template per kind with local preview. A registry with signed uploads,
  module review, reports, takedown and author pages; our own modules ship
  the same way.

## Open library

Creators can **use it in their own content and earn from it, without
royalties**, and it grows as they share back.

- **Licences.** Sounds and songs CC0 or CC BY 4.0; code MIT or Apache-2.0.
  Nothing that forbids commercial use.
- **Provenance by re-rendering.** A song is a document plus
  content-addressed media and the render is deterministic, so an upload's
  audio is verified by rendering its project. Unverifiable material is
  labelled and cannot list as original.
- **Attribution is automatic.** Projects record the items they use; export
  writes credits into metadata; each item's page lists the works using it.
- **Against false claims.** Each item has a public record (digest,
  licence, author, date) to dispute automated claims with. Fingerprint
  registries wait for study; they can backfire on open licences.
- **Earning.** Creators keep what they earn. Inside CONFU: tips, featured
  sets and challenges first; paid packs and revenue shares along the
  attribution graph later.

## After parity

After the [ledger](../rewrite/ledger.json)'s rows to parity, one product at a time:

| Step | Ships | Acceptance |
| --- | --- | --- |
| Native host | `confu-host-native` on a desktop notebook, then the oldest phone, running the GB-1 demo. | Same render as offline; touch-to-sound and a 20-minute gap-free run against the browser on one device. |
| 9 Pro mixer | `confu-session` extracted; mixer session as the second schema. | One physical stereo input through a strip and aux send, monitored pre-fader on an independent cue while program records. Channel identity, phase, cue isolation and route-loss recovery verified. |
| 10 Deck | `confu-media` stream source, analysis, time-stretch; two decks and the DJ mixer. | Both decks play while one seeks repeatedly under memory pressure; seek-to-ready and heap high-water measured; stale frames never reach program. |
| 11 Radio | Rundown, schedule resolved to engine frames, primed next item, fallback. | Unattended soak across missing media, reconnect and restart: on-air and recording continuous, expired items never replay. |

**Time-stretch:** compare a pure-Rust implementation with a permissively
licensed C++ one on golden metrics and a level-matched listen. Prefer
Rust (C++ complicates the import-free WASM build). No copyleft, MPL-2.0
included.

**Scale later, same core.** A cloud render is `confu-render` on a headless
worker with engine version and seed recorded, so it equals the local one.
Projects sync as versioned documents plus content-addressed media. A
subscription adds storage, sync and render capacity, never the ability to
play offline. Agents act through `confu-control` with their own identity.

## Open questions

1. Phones: native app as the target, or the browser primary with native
   for the deck and pro mixer? Native before or after the deck?
2. One hub with modes, or separate apps sharing an account and library?
3. Which catalogs and partners first, for which use: personal listening,
   recorded mixes, live streams? Which open creator platform first?
4. Live streaming browser-first (WHIP) or with the native app?
5. Open library default licence: CC0 or CC BY?
6. Module listing: open after automated checks, or curated?

References: `lab/research/rust-stack/`, `lab/research/platform/` (local).
