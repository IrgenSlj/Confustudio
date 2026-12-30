# Protocols

How CONFUstudio speaks to other gear and programs: H1 to H7 of the
[architecture](ARCHITECTURE.md).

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
module (port and channel params, silent outputs) standing where a track's
instrument would, so live notes, note repeat and sequencer cables reach it
as they reach any instrument. Its four controls send a control change on the
frame they change, ahead of its notes, at most one per 5 ms each, so step
locks and lanes play the gear's own knobs. A drum's number is the key it
plays there. Its encoder writes MIDI 1.0 channel messages
and keeps one note per key per channel: a retrigger sends the off first;
a stop, a target change, leaving the graph or `release_midi` releases
every held key. The engine stamps each message with its absolute frame,
merges a block's by frame (slot order at equal frames, O(n log n)) into
a queue of fixed capacity. A full queue loses and counts starts, but owes
a release: it goes out at the first block with room, before any newer
start on its key, so no key stays held. The host drains after
every block and install and converts frames to device time with a
per-port offset (A1). Every message waits for the program's latency once,
so gear plays with what is heard. Clock out (`clock.rs`: 24 PPQN, start,
stop, song position) goes the same way to each port that is set to hear it;
a port that joins a playing song is told the next sixteenth and continues on
it. Clock in (`follow.rs`) follows one input: a line through the last four
beats of pulses, each with the frame heard as it came, gives tempo and
place, and the engine leans its tempo toward that place by at most a tenth,
jumping only when a beat apart. The song's saved tempo stays; the status
says what plays and how often the gear started or stopped it.
- Check: three sequenced notes leave on their exact frames at block sizes
  1 to 1000; stop, removal and release leave no key held, even past a
  full queue; sending touches no heap.

**H3 Audio files.** Our own RIFF writer in `confu-media` (M2): PCM 16 and
24 bit, 32-bit float; the extensible format for PCM above 16 bits and above
two channels (float stereo keeps format 3); `fact` with float; `cue `
markers with labels. 16-bit is TPDF-dithered from counter-based noise, so a
render is the same file every time. The 24-bit writer rounds. Stems carry
a broadcast `bext` with their `TimeReference`, and an export past 4 GiB is
RF64: one that long keeps a `JUNK` chunk, which becomes `ds64`. Tests read
every file back with a strict reader. Media in `.confu` is FLAC
(RFC 9639); a compressed file is decoded by the browser once, on import, at
the rate it was made in, and stored as FLAC, so renders stay deterministic.
One whose decoder overshoots is turned down to full scale, never cut. The codec is our own (`confu_media::flac`): mono
and stereo, 16 or 24 bit, exact or refused, block by block.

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
  Its cost is polyphony × unison.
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
