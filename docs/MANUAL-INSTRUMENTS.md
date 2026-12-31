## The instruments

### A kit on one track

Shift N, then **Kit**: 16 drums on one track, one to a pad. Turn
**Chromatic** on and play them; turn it off and the pads are the steps
of the drum you played last. Tap in its beat, then play another drum and
tap in that one. Every knob is listed in
[the 16 drums](MANUAL-REFERENCE.md#the-16-drums).

<!-- more -->

- The dot display names the drum in hand as you leave Chromatic. A step
  tapped off takes that drum away and leaves the others on it.
- In the piano roll a row is a sound, by its name. A touch adds it to a step,
  a drag moves it, and two quick taps take it away; the others stay.
- A sampler's track can be a kit too: **Replace instrument**, then **Kit**.
  Each piece of its sound has a pad, sixteen at a time.
- The sliders and the instrument panel show the knobs of the drum in hand.
- All the sounds share the track's fader, pedals and sends. For a fader
  and pedals of its own, give a drum its own track.

### Drums

A track for one drum: kick, snare, closed hat, open hat or clap.
Start with **Kick Tune** and **Kick Decay**, then **Snare Snap** for crack.

<!-- more -->

| Page | Controls |
|---|---|
| Kick | Tune (30 to 120 Hz), Decay, Punch |
| Snare and clap | Snare Tune, Snare Decay, Snap, Clap Decay |
| Hats | Hat Tone, Hat Decay, Open Hat Decay |
| Output | Drive, Level |

A closed hat chokes the open hat, as on a real kit. Retriggered drums carry
on from where they were instead of restarting from silence, so fast rolls
stay smooth. **Drive** warms the whole kit through a gentle saturator. On a
keyboard, Z X C V B play kick, snare, hat, open hat and clap.

### Synth

The all-rounder: eight voices, two oscillators each, a filter and an
envelope. Pick a **Waveform**, set **Cutoff** and **Resonance**, then shape
the notes with **Attack** and **Release**.

<!-- more -->

| Page | Controls |
|---|---|
| Oscillator | Waveform (saw, pulse, triangle, sine), Pulse Width, Detune (up to a semitone), Level |
| Filter | Cutoff, Resonance, Filter Env (how far the filter opens), Filter Decay |
| Envelope | Attack, Decay, Sustain, Release |
| Expression | Pitch Bend (two semitones), Vibrato, Glide |

The stick plays Pitch Bend and Vibrato live. A little Detune thickens a
lead; Glide slides each note from the last.

### AcidLove

A squelchy bass voice with a mind of its own. Program a line, mark some
steps with **Accent**, stretch a few steps into the next for slides, then
turn **Cutoff** and **Resonance** while it plays.

<!-- more -->

| Page | Controls |
|---|---|
| Voice | Tuning (an octave either way), Slide (how long a glide takes), Waveform (saw or square), Voicing |
| Filter | Cutoff, Resonance, Env Mod, Decay |
| Accent | Accent (how strong), Accent Note (marks the selected step) |
| Output | Level |

- **Accents stack.** Each accent snaps the filter shut faster and charges a
  sweep that opens it further. Several accents in a row make the cutoff
  climb, and more Resonance makes the climb longer.
- **Slides.** A note that starts while the last is still held glides there
  without restarting.
- **Env Mod** opens the filter up to four octaves per note, and pulls its
  resting point down as you turn it up.
- **Voicing**: Original is tidy. Circuit follows the electronics more
  closely: accents also kick the amplifier, and the filter always moves a
  little, even with Env Mod at zero.
- **Velocity does nothing here, on purpose.** Accent is the dynamics.

### MonoCeros

A big one-note synth: three oscillators, noise and a feedback loop into a
filter that can sing on its own. For a fat bass, set two oscillators a
little apart with **Osc 2 Tune**, and turn **Cutoff** down and **Contour**
up.

<!-- more -->

| Page | Controls |
|---|---|
| Controllers | Glide, Mod Mix, Mod Amount |
| Oscillators | Range and Wave for each, Osc 2 and Osc 3 Tune (seven semitones either way), Osc 3 Keys, Drift |
| Mixer | Three levels, Noise (white or pink), Loop |
| Filter | Cutoff, Emphasis, Contour, Key Track (off, 1/3, 2/3, full), Mod Filter, Attack, Decay, Sustain |
| Loudness | Attack, Decay, Sustain, Decay Release |
| Output | Level |
| Strip | Mod sources, an LFO (triangle or square), note priority, Legato or Retrig, velocity amounts, Bend and its range |

- **Ranges** are in organ feet: 8' plays the note, 16' an octave lower,
  4' an octave higher. **Lo** is a slow range for wobbles.
- **Osc 3 Keys off** makes the third oscillator ignore the keys: in Lo,
  it becomes a modulator you can hear and route.
- **Loop** feeds the output back into the mixer. Past two thirds it
  saturates hard; at full it can howl.
- The **mixer overdrives**: one oscillator at full is clean, two at full
  start to growl.
- **Emphasis** near full makes the filter ring by itself, in tune. With
  Key Track on full, you can play the filter as a fourth oscillator.
- **Modulation**: Mod Mix blends source A (oscillator 3 or the contour)
  with source B (noise, the LFO or sample and hold); Mod Amount sends it to
  the pitch, the filter or both. Hold notes and turn Mod Amount for vibrato
  and growl.
- **Priority** decides which note wins in a chord: the lowest, the last or
  the highest.
- **Decay Release** on lets a released note fade with the decay time.

### PolyPragmon

Eight voices of warm, wide chords with a built-in chorus and arpeggiator.
Play a chord, switch **Chorus** to I or II, and lengthen **Attack** and
**Release** for pads. Turn on **Arpeggio** to turn chords into figures.

<!-- more -->

| Page | Controls |
|---|---|
| LFO | Rate, Delay (fades the LFO in), Sync |
| Oscillator | Range (16', 8', 4'), Osc LFO, Pulse Width, PWM Source (LFO, manual, envelope), Pulse, Saw, Sub, Noise |
| High-pass | Boost, Flat, 240, 720 |
| Filter | Cutoff, Resonance, Env Polarity, Env Amount, Filter LFO, Key Track, Vel Cutoff |
| Amp | Envelope or Gate, Level, Vel Level |
| Envelope | Attack, Decay, Sustain, Release |
| Voice | Poly, Unison or Mono, Detune, Glide |
| Arpeggio | Off, Up, Down, Up-Down, Random; Range (1 to 4 octaves); Rate; Hold |
| Chorus | Off, I, II, I+II |
| Bender | Bend, Range, Bend Filter |

- Each voice has one oscillator with switchable saw and pulse plus a sub an
  octave below: mix them for anything from glass to brass.
- **PWM** from the LFO makes the pulse shimmer; from the envelope, it
  sweeps once per note.
- **High-pass Boost** lifts the lows; 240 and 720 thin the sound out so it
  sits above a bass.
- **Unison** stacks six voices on one note, spread by Detune.
- The **arpeggiator** follows the song's tempo and turns a chord step into
  a pattern.
- **Chorus I** is gentle, **II** deeper, **I+II** both at once. The screen
  shows the left and right delay times over one modulation cycle.

### Piano

A grand piano made of modelled strings, hammers and soundboard: no
recordings inside. Play softly for a dark tone and hard for a bright one.
**Sustain Pedal** holds notes, and can be locked on single steps.

<!-- more -->

| Control | What it does |
|---|---|
| Felt Hardness | Soft felt for a mellow tone, hard for a bright attack. |
| Soundboard | How much the body resonates around the strings. |
| Stereo Width | Spreads the keyboard across the speakers: low notes left, high notes right. |
| Bridge Coupling | Lets a note's strings share their bridge, for the real piano's two-stage decay: a quicker first drop, then a long singing tail. |
| Sustain Pedal | Up or Down. Lock it on a step or automate it. |
| Level | Output level. |

Eight notes play at once. Low notes have one string, the middle two, the
top three, as on a real piano, and the whole instrument is stretch-tuned
like one: see [fun facts](MANUAL-REFERENCE.md#fun-facts).

### Strings

A violin, a viola, a cello or a double bass, bowed or plucked: a modelled
string on a modelled body, with no recordings inside. Play one note for a
soloist and a chord for a section. Start from a sound in the bar on top.

<!-- more -->

| Control | What it does |
|---|---|
| Instrument | Violin, viola, cello or bass. Every one plays every note. |
| Bow Pressure | Light for a soft, round tone, heavy for one that bites. |
| Bow Place | Over the fingerboard for a veiled tone, near the bridge for a bright one. |
| Body | How much the wood sounds around the string. |
| Level | Output level. |
| Stroke | Bow holds a note as long as you do; Pluck lets it die away. Lock it on a step for one plucked note. |
| Attack, Release | How fast a note swells, and how long it rings after you let go. |
| Glide | Slides into a note that starts while another is held. A chord never slides. |
| Players | One to six on each note. |
| Drift | How far the players stray from each other in pitch and time. |
| Stereo Width | Seats the players across the speakers. |
| Vibrato, Vibrato Speed | How far and how fast the hand rocks. It sets in after the note does. |

Eight notes play at once and share eighteen strings, so a big chord has
fewer players on each note. Harder notes are louder and brighter.

### Sampler

Plays your own sound. In the instrument panel, press **Load sound** and
choose a sound file, or **Mic** and record one. Play it with **Chromatic** on the pads, or sequence it
there and in the piano roll: C4 plays it at its original pitch.

<!-- more -->

| Control | What it does |
|---|---|
| Start, Length | Which part of the sample plays. |
| Tune | Moves the sample up to two octaves either way. |
| Reverse | Plays that part backwards. |
| Playback | One shot plays the whole part; Gate plays while the note is held. |
| Attack | The fade in. |
| Release | The fade when a Gate note ends. |
| Voices | Many lets up to eight notes ring together; with One a new note cuts the last. |
| Level | Output level, and velocity scales it. |

- Mono and stereo WAV files from 8 to 192 kHz load as they are, and MP3,
  M4A, OGG and FLAC where the browser reads them: up to 4 minutes long on a
  computer and 1 on a phone.
- The sound is kept in this browser, and **Export** puts it in the song's
  file. A song that plays a sound this browser lost stays silent there: load
  the same file again and it plays.
- Pitched notes stay clean: the sample is read through a high-quality
  filter that follows the speed, and C4 returns the file sample for
  sample.
- A song with samples saves as a project file that carries the audio, so
  it opens complete on another device.

### MIDI

Plays other gear. **MIDI**, in the instrument picker, adds a track whose
steps, chords and pads leave on a MIDI out instead of sounding here.

<!-- more -->

| Control | What it does |
|---|---|
| Port | Which MIDI out: **Settings**, **Audio/MIDI** shows the number of each. |
| Channel | The channel your gear listens on. A new track takes the lowest one free. |
| Control A to D | Turns a knob on the gear, 0 to 127. **Off** leaves it alone. |
| A CC to D CC | Which knob, by its number in the gear's manual: 74, 71, 73 and 72 are cutoff, resonance, attack and release on most. |

- Hold a step and turn a control to lock it: the gear gets it just before
  that step's note.
- Give a drum track MIDI with **Replace instrument** and it stays a drum:
  it plays the key most drum machines have that sound on.
- The track makes no sound here; plug the gear into your mixer or
  speakers.
