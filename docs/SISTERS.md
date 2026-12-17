# PL-1 and MX-1

GB-1's sister products: **PL-1**, a DJ player, and **MX-1**, a DJ mixer
with one to four channels. They reuse GB-1's engine, modules, widgets and
art, and add only what a deck and a club mixer need. This page holds their
signal chains, the wiring onto GB-1's code, and the plan. The products'
place in the platform is in [Platform](PLATFORM.md#products).

The browser faces are a design preview. The engine can run the first
two-source set on resident PCM. To audition with the factory groove,
run `cargo run -p confu-cli -- audition-blend TAKE.wav OUT-DIR`.
The first bar has the incoming deck in cue. The second fades it into
program. The new directory gets stereo program and cue, plus a two-ear
split file with cue on the left and program on the right. Give the
command a project JSON file as a third argument to use it for GB-1.
The audition accepts mono or stereo WAV within the sampler's resident
PCM limit.


Terms: a **deck** is one playing track and its controls. A **set** is the
products on the bench together: up to four decks (PL-1s, GB-1s, or both)
into one MX-1. **On air** means a channel can be heard on the master.

## 1. Wiring principles

1. **One stage, one place.** Every stage below lives in exactly one
   function, and both products call the same one: the filter knob, the
   gain laws, the isolator, the limiter, the pedals.
2. **Fold gains.** Every gain after a channel's cue tap (mute, fader,
   crossfader, its curves) is one product, ramped once per sample.
   A channel costs its filters plus one multiply-add.
3. **Skip what rests.** A neutral stage passes its input bit for bit (B11).
   A paused deck, an empty channel and a closed cue send produce silence.
4. **Keep the signal taps visible.** A deck exposes stereo audio. The mixer
   exposes stereo program and pre-fader cue. The final limiter stays on
   the program path. Change strip gains with parameters and use a live
   graph edit when a device or route changes.
5. **Effects are pedals.** The mixer's beat effects and its send/return
   insert are GB-1 pedal modules held in a *rack* (section 4), so every
   new beat effect is also a GB-1 pedal and every pedal can be an insert.
6. **Tempo travels with the audio.** Each source publishes its tempo and
   beat phase to the set clock (section 5). The beat effects read the
   tempo of the channel they sit on; nothing detects what is already known.
7. **Displays read, never feed.** Meters, waveforms, lamps and the jog
   ring read engine telemetry; no display state reaches the audio.

## 2. PL-1: the deck

```
 track pages ─► READ ─────────────► TIME / PITCH ─────────► DECK OUT L/R
 (decoded,      two heads:           skipped while            to an MX-1 channel
  paged)        play + fade          pitch = speed            or a host port
                  ▲ position            ▲ speed, pitch
                  │                     │
 PLAYHEAD ────────┘          RATE ──────┘
 play, cue, hot cues A–H,    speed = (1 + tempo × range + bend + sync) × motor
 loops, beat jump, search,   pitch = key lock ? 1 : speed,
 direction, jog, quantize              × joystick bend × vibrato
   ▲ slip return
 SLIP SHADOW: a position only, running at speed while a hold lasts
```

- **Track pages.** A decoded track lives in fixed pages, as samples do
  ([Sampler](SAMPLER.md#41-sample-pool-confu-engine-read-by-modules-through-confu-sdk)).
  Decoding starts at the cue point, then fills outward, so a deck plays
  within a page of loading. Under memory pressure, pages far from the
  playhead and stored cues are the first candidates for eviction. Reserve
  memory to keep admitted hot cues ready. If a cue cannot be kept resident,
  show its readiness and prefetch it before use.
- **Read** is the sampler's 32.32 phase and its windowed-sinc kernel,
  stretched for the speed. While the hand scratches, it reads with the
  4-point Hermite kernel, as draft quality does (B10).
- **Two heads.** Every jump (cue, hot cue, loop wrap, beat jump, slip
  return) starts the new head and fades the old one out over 5 ms, so
  the transition limits discontinuities. Quantize chooses a grid line the
  engine can still meet. The target cue position is independent of when
  that jump runs.
- **Time / pitch.** One stage takes two ratios. While pitch equals speed,
  the read already did the work and the stage is skipped. Key lock (pitch
  1) and the joystick (bend on x, vibrato on y) set pitch apart from speed:
  then the read runs at the pitch ratio and a time-stretch makes up the
  speed. Scratching, or a speed outside 0.1–1.9, hands back to the plain
  read over a crossfade.
- **Rate.** `tempo` is the fader (top is minus), `range` is 6, 10, 16 or
  100 %, `bend` is the jog's side ring through a leaky integrator, `sync`
  is the set clock's correction, `motor` is the platter: 1 while it
  plays, the hand's speed while the top is held with VINYL on, and the
  brake and start ramps between.
- **Slip shadow.** While slip is on and a hold lasts (scratch, loop,
  reverse, hot cue held), a position keeps running at the speed. Releasing
  jumps the play head to it through the two heads. It reads no audio.

### Jog

The jog is one state machine over one velocity filter: Motor, Touch,
Release, Brake, Spinback, Start and Search are the same filter fed
different targets. The figures come from a reference deck: one turn moves
1.8 s of audio; paused, the jog moves the cue in steps of 6.7 ms.

| Touch | VINYL on | VINYL off | Paused |
| --- | --- | --- | --- |
| Top (platter) | holds and scratches; the hand's angle drives the play head | bends | moves the cue in 6.7 ms steps |
| Side (ring) | bends | bends | moves the cue |

The deck plays only when told to: it starts paused, after a load too.

- **Finger and mouse drags are absolute:** the platter follows the
  finger's angle through a position follower, so a slow drag is a slow
  scratch. A flick throws the platter and its weight carries it.
- **Weight** (the simulated resistance) is the jog weight knob above
  the wheel: platter mass, dry and viscous friction, how much the finger
  slips. Heavier means the platter keeps turning after a throw and takes
  longer to stop under the finger. Browsing tracks moves to the screen.
- **Position mark:** a mark on the centre screen turns with the platter,
  so a still wheel shows where it stands.
- **Touch strength:** where a screen reports touch pressure or area, a
  harder press holds the platter firmer (less slip); elsewhere a touch is
  simply a hold.
- **Ring light:** white while the deck is off air, red while on air (its
  MX-1 channel open and on the crossfader's live side), blinking as the
  track nears its end (30 s, faster at 15 s). The mixer publishes on-air
  per channel; the app maps channel to deck.

### Keys

- **CUE** paused: sets the cue. Playing: returns to the cue and pauses
  (back cue). Held at the cue: plays while held; PLAY while holding
  latches playback. CUE lit at the cue, PLAY flashing when paused.
- **Hot cues A–H:** an empty pad stores the position (and the loop, if
  one plays) in its colour; a stored pad jumps there. Held in slip mode,
  the deck returns to the shadow on release.
- **Loops:** IN, OUT, EXIT/RELOOP; beat loops 4 and 8; IN or OUT held
  during a loop adjusts that end. Beat jump moves by the jump size.
- **Search:** SEARCH scans with sound while held; paused, it steps like
  the jog. TRACK ◀◀ ▶▶ goes to the track's start or the next track.
- **Direction:** FWD, REV (the jog reverses too), SLIP REV (reverse
  while held; with slip on, the shadow runs forward and the deck ends up
  where it would have been; ends by itself after 8 beats).

## 3. MX-1: the mixer

One module, four channels in its descriptor. The 1-, 2- and 3-channel
faces drive the first channels and leave the rest unconnected, which
rests and costs nothing; the 1-channel face also holds assign at THRU.

### Channel (×4)

```
 IN ─► TRIM·EQ ─► FILTER / COLOUR FX ─► S/R INSERT ─┬─► g ─► [BEAT FX] ─► g' ─► Σ MUSIC
                                                     ├─► meter
                                                     └─► CUE ─► Σ CUE
 g  = mute × fader(CH CURVE)        on the slot channel: g before, g' after the effect
 g' = crossfader(assign, XF CURVE)  elsewhere g × g' is one ramp
```

- **Trim and EQ** are one pass: the trim is the EQ's output gain.
- **EQ** is an isolator: three bands split by fourth-order crossovers
  (crossover points set by ear), each band from +6 dB down to −26 dB,
  and silent on the knob's last dot. All flat, the split is skipped; it
  fades in over 5 ms when a band leaves 0 dB. The same isolator splits the
  beat effects' LOW, MID and HI bands.
- **Filter** is GB-1's filter knob: low-pass left, high-pass right,
  skipped in the dead zone at the centre. With a colour key on, the knob
  drives that effect instead: DUB ECHO, SWEEP, NOISE or FILTER (resonant;
  PARAMETER is the resonance). One key serves every channel; each channel
  keeps its own state.
- **S/R insert** runs the rack's insert chain on the slot channel.
- **The cue and meter tap** sits after the insert and before mute, so a
  muted or closed channel can still be cued and read.
- **Mute** sits at the fader: an echo already in the beat-effect slot
  rings out.
- **Beat FX** is post-fader, on one slot at a time (a channel or the
  master). The slot changes over 5 ms.

### Laws

All gains are amplitudes from position `x` in 0..1.

| Control | Curve | Law |
| --- | --- | --- |
| Channel fader | long (gentle start) | `x³` |
| | middle | `x²` |
| | fast (full early) | `1 − (1 − x)³` |
| Crossfader, side A (B mirrors) | smooth | `cos(πx/2)`: constant power |
| | middle | `min(1, 2(1 − x))`: both full at the centre |
| | cut | 1 until the last 3 % of travel, then a straight fall to 0 |

The laws are tuned by ear against these shapes; tests hold the ends,
monotony and the cut width.

### Master, mic, phones

```
 Σ MUSIC ─► TALK-OVER DUCK ─► + MIC ─► [BEAT FX master] ─► MASTER FILTER ─┬─► × BOOTH ─► limiter ─► BOOTH
                                                                          └─► × MASTER × ATT ─┬─► limiter ─► MASTER · REC
                                                                                              └─► meter, phones
 MIC ─► LEVEL ─► LOW CUT ─► HI · LOW ─► OFF · ON · TALK ──(level ≥ −10 dB)──► duck depth
 Σ CUE (channel cues + master cue) ─► MIXING (cue ↔ master) ─► MONO SPLIT | STEREO ─► LEVEL ─► PHONES
```

- **Talk over** ducks the music, never the mic: by the chosen depth
  (−6, −12, −18 default, −24 dB) on the whole band, or only the mids (the
  default mode). The detector follows the mic after its level.
- **ATT** joins the master gain before the limiter, so lowering it
  lowers the limiting too.
- **Limiters** are `confu.limiter`, one for the master, one for the
  booth, as the next modules in the graph.
- **Phones** take the master before the limiter, so cue and master line
  up with no delay line. MONO SPLIT puts the cue on the left and the
  master on the right: the same [split cue](PLATFORM.md#dj-cue) the
  pocket DJ uses. A soft clip guards the phones level.

### Outputs

| Port | Carries |
| --- | --- |
| master | program, after the limiter; also recorded |
| booth | the booth feed, after its limiter |
| cue | the phones mix |
| send | the slot's send, for an external effect |

## 4. The rack

A rack holds child modules inside a parent module and runs them on the
parent's buffers. Children are made off the audio thread and carried with
the parent through installs; each gets its own parameters and a transport
whose tempo is the slot's tempo, so a synced pedal follows the deck it
sits on.

- **Beat FX:** one child per type (DELAY, ECHO, REVERB, TRANS, FLANGER,
  PHASER). Only the selected one and any still ringing out run; a child
  at rest is skipped. DELAY, ECHO and REVERB are GB-1's pedals; TRANS,
  FLANGER and PHASER are new pedals that GB-1 gains too.
- **S/R:** a short chain of any pedals, as an insert on the slot channel.

## 5. The set clock

Each deck publishes its tempo, its beat phase and whether it is the tempo
master into one engine table, written before the mixer runs. SYNC on a
deck corrects its speed and phase toward the master. The mixer reads a
channel's tempo for its beat effects; TAP overrides it. A GB-1 on a
channel publishes its song tempo. Following a tempo master is a later
step for GB-1.

## 6. The set

The bar above the console is the set: GB-1 on MX-1's first channel and
PL-1 on its second, all three ready to play. **+** adds a GB-1 or a PL-1,
up to four decks; MX-1 has one channel for each deck, so it widens from
one to four channels as decks come and go. Selecting a console is view
state. Routing and track references belong to the set; playback positions
and active gestures stay live.

- **Transparent at rest.** Every MX-1 control starts at rest: trim 0 dB,
  EQ flat, filter centred, faders at unity, crossfader assign THRU, beat
  effects off, master at 0 dB. Null a flat strip before output protection,
  or compare standalone and set program with the same limiter and latency.
  The two-source audition closes the incoming fader to exercise pre-fader cue.
- **One engine.** The set compiles to one patch: each GB-1's song graph,
  each deck module and the mixer module, on one clock. Adding a deck is a
  live edit: what already plays keeps running.
- **One GB-1 as two decks (A/B).** A second GB-1 deck may follow the
  first's song with its own transport and scene: two takes of one song on
  two channels. It costs a second song graph while both play. After S8.
- **Views.** Two configurations:
  - *One console*: one device fills the screen, the bar picks which, and
    a zoom goes inside it. Built.
  - *The whole set*: the devices side by side at one scale, as on a DJ
    booth, MX-1 in the middle with a deck on each side. Zoom in and
    scroll horizontally across them; a device keeps its own controls
    wherever it sits. At most two decks are in view: with four, tabs on
    each player's left switch it in place, DECK 1/2 on the left side and
    DECK 3/4 on the right.
  Later, the screen split between two or three devices where the device
  is fast enough.

  ![Set-ups. A: GB-1 with a one-channel MX-1 beside it. B: GB-1 left, PL-1 right, a two-channel MX-1 in the middle. C: two PL-1s around a four-channel MX-1, each switching between two decks with tabs on its left](images/set-ups.webp)

- **Colour studies.** Candidate finishes for the set, not yet chosen:
  studio (the current look), pale blue, sage, ochre, salmon, one colour
  per device, a stage-coloured MX-1 between studio devices, and two
  night finishes, umber and forest. A finish is a board look, so it
  costs a palette, not new drawing code.

  ![Colour studies D0 to D8 for GB-1, a four-channel MX-1 and PL-1: studio, pale blue, sage, ochre, salmon, a mix of ochre, pale blue and salmon, studio with a stage MX-1, umber night and forest night](images/colour-studies.webp)

## 7. The loop

Make it on GB-1, play it on PL-1, mix it on MX-1, all in the box.

- **SHARE** (GB-1's capture key) records the next bars of what you hear
  into a 24-bit WAV, at most two hours, so a take at 96 kHz stereo still
  fits a plain WAV (4 GiB), which every program opens. The take then goes where you send it: PL-1,
  a download, a pad, or another app through the system's share sheet.
- **The take carries its tempo.** A cue marker on every bar (the
  standard `cue ` and `labl` chunks) and the tempo map in a chunk of our
  own, which other programs skip. Scene changes become named cues. A
  deck reads its grid from the file: SYNC, beat jump and quantised cues
  are exact from the first play, with no analysis.
- **One library.** Takes are written in chunks by the recording worker
  into the browser's private storage ([Platform](PLATFORM.md#recording)),
  and GB-1's sampler and PL-1 list the same library. The app asks for
  persistent storage.
- **Streaming.** A take is never loaded whole: pages stream from storage
  into the pool, 24-bit to float as each page arrives.
- **Exports.** The song and its stems, from SONG and PROJECT, offer the
  same choices as SHARE.
- **Later sources.** Outside WAV and AIFF need analysis (S4). Compressed
  formats, and video, are chosen later: the browser's decoders cost no
  code, our own (through the code factory) run everywhere. Every source
  ends as float pages plus an optional grid, so a format is one reader.

## 8. Code

| Where | What | New or shared |
| --- | --- | --- |
| `confu-dsp` | gain laws, isolator, filter knob, time-stretch | laws, isolator and stretch new; the filter knob moves out of the mixer |
| `confu-modules` `dj` family | `confu.deck` (`deck/`: playhead, jog, slip), `confu.clubmixer` (`clubmixer/`: channel, colour, talk, phones), `Rack` | new |
| `confu-modules` `fx` family | `confu.trans`, `confu.flanger`, `confu.phaser` | new pedals, shared with GB-1 |
| `confu-modules` | the sampler's read and phase | moves to `confu-dsp` for the deck |
| `confu-media` | decode into pages, beat grid, tempo, key, waveform bands | new, in workers, cached by source digest |
| `confu-engine` | set clock table; booth and cue ports | new |
| `confu-widgets` | board painter (built), control states from the design hand-off | painter built |
| `confu-app` | the PL-1 and MX-1 faces, their gestures | faces built |
| session schemas | deck library (cues, loops, grids), mixer settings, set layout | later |

## 9. Plan

Run `cargo xtask status S` for the ready sisters rows. The GB-1
milestones and their owner playtest continue on their own line.

| Step | Ships | Done when |
| --- | --- | --- |
| Preview | Set bar and product faces on the browser bench | GB-1 playback commands act on the visible console, and a failed face can retry |
| Stereo buses | Named program, cue and capture on one engine timeline | Native render and prepared patch tests keep cue out of program and preserve the unaffected source across a live change |
| Resident blend | A paused-by-default PL-1 and a four-strip MX-1 used as a two-source mixer with GB-1's limiter | Cue through a closed strip while GB-1 continues. Fade the deck in and verify the stereo capture follows program |
| Browser blend | One prepared take, independent Play, cue, channel fader and wired split monitoring | A DJ can reach the deck and fader in one view. Verify both ears, a clean stereo record feed, and continuity on the floor device |
| First recorded blend | GB-1 SHARE into a take with an exact grid, a bounded PCM stream and a deck load | Record a real section, cue and blend it. Reopen or export it. Keep the other source going through a page miss |
| Perform | Hot cues, loop and slip boundaries, SYNC handoff, the two-zone jog | Repeated cues are clean, tempo changes preserve the intended slip position, and two fingers can jog and cut together |
| Extend | Key lock, mic and talk-over, full mixer isolator, Beat FX and inserts, larger rigs and further formats | Label the supported devices and load. Compare aligned paths and audition each DSP transition |

The mixer gain, cue and crossfader core is in the first blend. Key lock
and inserted effects also need the B5 summing and monitoring delay
contract. Streaming PCM and analysis of unknown grids are separate tasks:
CONFU takes already carry their grid once SHARE writes it.
