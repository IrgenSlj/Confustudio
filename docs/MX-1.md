# MX-1, the mixer

MX-1 (CONFUmixer) is a DJ mixer with one to four channels. It is made by
[the recipe](PRODUCTS.md#the-recipe) every product follows; this page
holds only what is its own.


One module, four channels in its descriptor. The 1-, 2- and 3-channel
faces drive the first channels and leave the rest unconnected, which
rests and costs nothing; the 1-channel face also holds assign at THRU.

Every strip takes a stereo pair. Its source can be the GB-1 master bus
after master processing, a PL-1 stereo output, another graph source, or
a stereo pair from the host's [logical inputs](PLATFORM.md#audio-and-midi-io).
The set patch chooses the source: the selector at the top of a channel
takes its own deck, which is the rest, or the device's input. A deck
whose channel plays the input runs on unheard. The input opens behind a
closed fader, for one channel at a time, and no song or studio keeps it.
GB-1 plays on its own channel from the first control that moves, with or
without a take beside it; until then the song plays as if it were alone,
to the bit. CUE brings the headphones in. GB-1 feeds the mixer before
final output protection, and the set limiter protects the combined
program. More than one input pair is tracked in
`audio-host.device-cue-and-inputs`.

## Channel (×4)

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
  drives that effect instead, and the centre is still off. One key serves
  every channel; each channel keeps its own state, and one effect fades out
  before another comes in, and so does one side of the centre before the
  other. A knob that is thrown glides there.

  | Key | Knob left | Knob right | PARAMETER |
  | --- | --- | --- | --- |
  | FILTER | low-pass | high-pass | resonance |
  | SWEEP | cuts a hole, wider as it turns | leaves only a band, narrower | where, 200 Hz to 8 kHz |
  | NOISE | adds dark noise | adds thin, bright noise | how loud |
  | DUB ECHO | echoes the lows | echoes the highs | how long it repeats |

  DUB ECHO is GB-1's tape echo at 3/4 of a beat of the channel's tempo, in
  front of the fader. It rings out when the knob or the key goes back.
- **A module of its own.** What stands before the insert is
  `confu.clubstrip`, one for each channel with a source; the mixer has the
  rest. Pedals go between the two like anywhere in a graph.
- **S/R insert** runs the rack's insert chain on the slot channel: the
  strip's send, the pedals, then `confu.clubreturn`, which gives the channel's
  own sound way to theirs by LEVEL. ON put out stops the send alone, so the
  pedals ring out. The graph lines both ways up in time, whatever a pedal
  needs, and an edit carries every pedal that stays.
- **The cue and meter tap** sits after the insert and before mute, so a
  muted or closed channel can still be cued and read.
- **Mute** sits at the fader: an echo already in the beat-effect slot
  rings out.
- **Beat FX** is post-fader, on one slot at a time (a channel or the
  master). The slot changes over 5 ms.

## Laws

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

## Master, mic, phones

```
 Σ MUSIC ─► TALK-OVER DUCK ─► + MIC ─► [BEAT FX master] ─► MASTER FILTER ─┬─► × BOOTH ─► limiter ─► BOOTH
                                                                          └─► × MASTER × ATT ─┬─► limiter ─► MASTER · REC
                                                                                              └─► meter, phones
 MIC ─► LEVEL ─► LOW CUT ─► HI · LOW ─► OFF · ON · TALK ──(level ≥ −10 dB)──► duck depth
 Σ CUE (channel cues + master cue) ─► MIXING (cue ↔ master) ─► SPLIT L | BOTH | R ─► LEVEL ─► PHONES
```

- **Talk over** ducks the music, never the mic: by the chosen depth
  (−6, −12, −18 default, −24 dB) on the whole band, or only the mids (the
  default mode). The detector follows the mic after its level.
- **ATT** joins the master gain before the limiter, so lowering it
  lowers the limiting too.
- **Limiters** are `confu.limiter`, one for the master, one for the
  booth, as the next modules in the graph.
- **Phones** take the master before the limiter, so cue and master line
  up with no delay line. SPLIT CUE at L, where it starts, or R puts
  the cue in that ear and the master in the other, each in mono: the same
  [split cue](PLATFORM.md#dj-cue) the pocket DJ uses. At BOTH, Headphone
  Mix runs from cue through an equal-gain balance to master; split, the
  mix knob has no effect. Level and its soft clip apply in every place.
  The browser plays this phones bus on outputs 3–4 of a device that has
  four, and on any other in place of the master while a CUE is on.

## Outputs

| Port | Carries |
| --- | --- |
| master | program, after the limiter; also recorded |
| booth | the booth feed, after its limiter |
| cue | the stereo cue bus for the host, before headphone mixing and level |
| phones | the monitor mix after stereo or mono-split routing and level |
| send | the slot's send, for an external effect |

## The rack


A rack holds child modules inside a parent module and runs them on the
parent's buffers. Children are made off the audio thread and carried with
the parent through installs; each gets its own parameters and a transport
whose tempo is the slot's tempo, so a synced pedal follows the deck it
sits on.

- **Beat FX:** one child per type. DELAY, ECHO and REVERB are GB-1's
  pedals; FLANGER and PHASER are parts of `confu-dsp` that GB-1's pedals to
  come share. The slot's signal is *sent* to the chosen child, after LOW,
  MID and HI, and what returns is added, scaled by LEVEL: the dry sound
  never passes through, and an effect turned off rings out. TRANS returns
  the sound upside down, so it cuts. Only the chosen child and any still
  ringing run; with none, the mixer is what it is without a rack, bit for
  bit.
- **Time:** ◀ and ▶ choose 1/4 to 2 beats: the time between repeats, one
  cut of TRANS (open, then shut), or a quarter of the hall's decay and of a
  sweep of FLANGER and PHASER. TRANS and the sweeps start their round when
  the effect comes on. The tempo is the slot's: a deck says its own on a
  cable to its channel, GB-1 has its song's, the master has the leading
  deck's or the song's. A deck that stops keeps the last. TAP sets another
  after four taps, AUTO goes back.
- **S/R:** a short chain of any pedals, as an insert on the slot channel, three
  at most. The words SEND / RETURN open their panel; ON without a pedal opens
  it too. The first pedal lights ON, the last one gone puts it out. With the
  slot on MASTER, which has no way out, the pedals stay on their channel. They
  are a document of their own, with its own undo, and the studio keeps it: no
  song has them.

