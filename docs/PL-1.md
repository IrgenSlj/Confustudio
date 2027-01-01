# PL-1, the player

PL-1 (CONFUplayer) is a DJ player: one deck, its jog, its cues and
loops. It is made by [the recipe](PRODUCTS.md#the-recipe) every product
follows; this page holds only what is its own.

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
  Built in the engine: a deck plays a whole take or one in pages, 32 at once
  (8 MiB in stereo), the same sound to the bit. The deck says which page it
  needs next: where it plays and the two pages ahead, its loop's ends, its
  cues, then the rest nearby. The browser page fetches that one alone, at
  most four at a time, and asks again after half a second for one that did
  not come. A new page goes over the farthest one that is neither needed nor
  fading out.
  Before a page that is not there it fades out in 5 ms, keeps its time, and
  fades in once the page has come. A jump to a page that is not there waits
  while the deck plays on; a deck that stands goes there and starts when it
  can. The deck tells which cues are not there yet and whether it waits: such
  a cue's pad is dark and its chip on CUES grey, with its time, and after 0.3 s
  the screen says LOADING.
  A place past frame 2^24 (5.8 minutes at 48 kHz) goes to the deck in two
  floats that add up, as one no longer names every frame.
  A PCM WAV, a FLAC, an MP3 or an M4A longer than the device takes whole, up
  to 20 minutes, comes in such pages (`long.js`). The importer's worker reads the
  file page by page for its wave and keeps each in the browser under the
  take's name and the page's number, as the file has it. The audio thread asks
  a worker of its own (`pager.js`) for each, which turns it into samples, so a
  browser page busy drawing holds no deck up; without that worker the browser
  page does it. The name is the digest of the pages' digests. An import that is cut short leaves nothing behind. With no room to
  keep it, the take plays from its file until the page closes.
  A FLAC's page (`flac.js`) is the frames that hold it, read by our own reader,
  so any browser plays one of 24 bits and two channels at most.
  An MP3's or M4A's page (`packets.js`) is its packets and a few before them, ten
  of an MP3 and two of an M4A, which the browser's `AudioDecoder` makes the
  same sound of as of the whole file. Some MP3 decoders put 529 frames of
  silence first; a built-in click tells how many. An M4A has plain AAC above
  24 kHz: browsers differ on the kinds for few bits. Those, and a browser
  without the decoder, keep the old limit.
- **Read** is the sampler's 32.32 phase and its windowed-sinc kernel,
  stretched for the speed. Faster than twice its own speed, as under a
  throw or SEARCH, a track reads with the 4-point Hermite kernel, as draft
  quality does (B10).
- **Two heads.** Every jump (cue, hot cue, loop wrap, beat jump, slip
  return) starts the new head and fades the old one out over 5 ms, so
  the transition limits discontinuities. Quantize chooses a grid line the
  engine can still meet. The target cue position is independent of when
  that jump runs.
- **Time / pitch.** One stage takes two ratios. While pitch equals speed,
  the read already did the work and the stage is skipped. Planned with
  `pl1.key-lock`: key lock (pitch
  1) and the joystick (bend on x, vibrato on y) set pitch apart from speed:
  then the read runs at the pitch ratio and a time-stretch makes up the
  speed. Scratching, or a speed outside 0.1–1.9, hands back to the plain
  read over a crossfade.
- **Rate.** `tempo` is the fader (up is faster), `range` is 6, 10, 16 or
  100 % (a tap on the screen over the fader goes to the next, from 10),
  `bend` is the jog's side ring through a leaky integrator, `sync`
  is the set clock's correction, `motor` is the platter: 1 while it
  plays, the hand's speed while the top is held with VINYL on, and the
  brake and start ramps between.
  A pause slows it in a straight line over the tape stop that Settings
  gives GB-1's Stop, at the song's tempo. CUE stops at once.
- **Share.** SHARE is GB-1's: the same take of what plays, with the
  length set there.
- **Slip shadow.** While slip is on and a hold lasts (scratch, loop,
  reverse, hot cue held), a position keeps running at the speed. Releasing
  jumps the play head to it through the two heads. It reads no audio.

## Jog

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
  longer to stop under the finger. Browsing tracks moves to the screen:
  BROWSE lists the library, newest first, with each take's wave, tempo and
  length. A tap picks one, LOAD loads it, OPEN FILE brings in a new
  one. The cross on the picked take asks, and DELETE takes it from the list:
  its file stays, and so does the recording while a deck or a song plays it.
- **Position mark:** a mark on the centre screen turns with the platter,
  so a still wheel shows where it stands.
- **Touch strength:** where a screen reports touch pressure or area, a
  harder press holds the platter firmer (less slip); elsewhere a touch is
  simply a hold.
- **Ring light:** white while the deck is off air, red while on air (its
  MX-1 channel open and on the crossfader's live side), blinking as the
  track nears its end (30 s, faster at 15 s), but for a loop and a device
  that holds still. The mixer says which settings let a channel through
  (`clubmixer::on_air`).

## Keys

- **CUE** paused: sets the cue. Playing: returns to the cue and pauses
  (back cue). Held at the cue: plays while held; PLAY while holding
  latches playback. CUE lit at the cue, PLAY flashing when paused.
- **Hot cues A–H:** an empty pad stores the position (and the loop, if
  one plays) in its colour; a stored pad plays from there, a paused deck
  too, and it plays on. Held in slip mode, the deck returns to the shadow
  on release. A cross on the CUES page takes away one set by hand.
- **AUTO CUE** fills the empty hot cues from the take and never moves one
  set by hand; pressed again, it takes its own away. The cues stand on the
  take's parts (the bar lines where its low, middle and high change most),
  every so many bars from the first sound, or on its strongest hits, 4, 8
  or 16 bars apart (beats for hits). A drag up or down changes what they
  stand on, sideways how far apart, and so do the keys on the CUES page.
  A short take has its parts closer together. One without bar lines is
  counted in the song's beat, each cue on the strongest hit nearby; a press
  before its wave is read waits for that.
- **Loops:** IN marks the start, OUT closes the loop; with no start marked
  it plays the last loop, as EXIT/RELOOP does. 4 and 8 loop so many beats;
  in a loop 4 halves it and 8 doubles it. IN and OUT are lit in a loop: a
  press trims that end by the wheel or SEARCH, its key flashing and the
  other dark, until pressed again or left alone for ten seconds. Beat jump moves by the jump size,
  counted on the take's own bar lines through every change of tempo; a deck
  keeps 1,200 of them. A beat is the take's own, and the song's for a file
  without bar lines.
- **SYNC** plays at the song's tempo, from half to twice the take's own;
  the fader waits. PLAY and every jump land in the song's beat (a take whose
  sound is still to come starts on it once it is there), and the
  deck leans back in, 2 % at most, when it drifts. While a loop plays it
  keeps the loop's own length.
- **QUANTIZE** puts a cue and a loop's ends on the take's nearest beat;
  a jump to a cue waits for the next one. Paused, a cue stays where the
  finger put it. SYNC and QUANTIZE need a take that knows its bars, and
  stay dark without them.
- **The beat of an opened track** that brings no bar lines is found in its
  wave when it is read: one steady tempo between 70 and 180, in bars of
  four. A track slower than about 85 may count double. When its parts
  disagree on the beat (a tempo that moves, no clear beat, under 32 beats),
  it has none: a wrong beat is worse than no beat.
- **The key of a track** is found in its sound when it is read: how much each
  note rings, held against the 24 major and minor keys. Where two keys fit
  almost as well, or nothing rings as notes, it has none: a wrong key is
  worse than no key. The screen names the key the deck sounds in now, so the
  tempo fader moves it: `Am` and its place on the wheel of fifths, `8A`. Its
  plate lights when another deck's goes with it: the same key, its relative
  or a fifth away, and no more than 0.3 of a semitone apart. BROWSE lists
  each track's own.
- **MASTER** makes the player the one the others' SYNC follows, tempo and
  beat, whether the song plays or not. One player leads at a time; it may
  keep to the song itself. Paused, it holds the others at its tempo. Alone
  or without bars it stays dark.
- **Search:** SEARCH scans with sound while held, at eight times the
  speed; paused, it steps like the jog. TRACK ◀◀ goes to the track's
  start; TRACK ▶▶ loads the library's next take.
- **Direction:** FWD, REV (the jog reverses too), SLIP REV (reverse
  while held; with slip on, the shadow runs forward and the deck ends up
  where it would have been; ends by itself after 8 beats).
