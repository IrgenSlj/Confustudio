# Products

CONFUstudio is one studio of equal products. Each is made by the same
recipe from the same parts: a change to a shared part reaches every
product at once, and a next model adds only its difference.

| Code name | Name | What it is | Its own doc |
| --- | --- | --- | --- |
| GB-1 | CONFUgroover | A groovebox: synths, drums, a sampler, a sequencer, effect pedals and a mixer | [Manual](MANUAL.md) |
| PL-1 | CONFUplayer | A DJ player: one deck with its jog, cues and loops | [PL-1](PL-1.md) |
| MX-1 | CONFUmixer | A DJ mixer with one to four channels, narrower for each one fewer | [MX-1](MX-1.md) |

The code name names the product in code, the ledger and these docs; the
CONFU name is for people. A next model takes the next number (PL-2,
MX-3) and keeps its family's parts.


Terms: a **deck** is one playing track and its controls. A **set** is the
products on the bench together: up to four decks (PL-1s, GB-1s, or both)

## The recipe

1. **One chassis.** The body, its colours and textures, the screws, the
   CONFUstudio wordmark, the gear, the margins, and the speaker with its
   LED show are drawn by one piece of code (`chassis.rs` and `view.rs` in
   `confu-app`) from the tokens in `assets/tokens.css`. A product never
   redraws them, so a change there reaches every product. The speaker's
   grille fills the head beside the wordmark: a narrower product gets
   fewer holes, never a different speaker, and a head with room for fewer
   than eight letters has none. What they say comes from one place
   (`messages.rs`): a message goes to one console or to the set, an
   answer to the hand comes at once, and news waits for the line on show
   to end. No line says what a key or the screen already shows. Each
   product has its own lines for an idle moment. An agent that works in
   the window has its own
   ([`say`](CONTROL-PROTOCOL.md#a-song-in-the-persons-window)).
2. **Its own controls.** A board and a control sheet from the design
   hand-off (`assets/boards/<code>.json` and `<code>-controls.json`),
   painted by the board painter and worked by `confu-app`'s `faces`
   module ([Architecture](ARCHITECTURE.md), Boards). A board names a
   token rather than repeat its value. GB-1's controls are still its own
   widgets; it moves onto a board when the hand-off holds a whole one.
3. **Its zones.** How it grows in a taller window: the gaps, bands and
   round parts its face may stretch, named in `confu-app`'s `zones`
   module and applied by `confu_widgets::stretch` (GB-1's chassis and
   every board alike). The extra height goes in equal parts to what a
   finger works (GB-1's screen, pads and track bar, set in `chassis`);
   each stops when its keys are square and the rest go on. Nothing is
   only scaled, and every column of a face adds up to the same height, so
   the set stands level. The stage takes the tallest layout that fits at full
   width, in four equal steps from design height to full reach. Within a
   layout the board geometry is reused and its words follow the screen's
   pixel density.
4. **Shared parts for its sound.** Modules named by what they do, never
   by product: `confu.deck`, `confu.clubmixer`, the `fx` pedals, the
   strip. A product is a graph of them, and the set compiles every product
   on the bench into one patch on one clock.
5. **One wiring path.** A control is a module parameter, set through the
   session's commands as GB-1's are, so it undoes, answers over MCP and is
   tested the same way. Only live gestures stay outside the session.
 6. **Its own saved shape.** Each product owns its session format: the
   song for GB-1, the deck library for PL-1, the settings for MX-1.
7. **Its rows.** In the shared milestones. A row only one product has is
   in the area named by its code (`pl1`, `mx1`); a row across products is
   in `studio`. GB-1's rows keep the areas of the parts it built first.
8. **Its doc.** What the products share lives here; a product's own doc
   holds only its signal chain and controls.

## The studio

- **The wordmark.** CONFU is pressed into every body and the second word,
  STUDIO, PLAYER or MIXER, engraved beside it as an outline. Both are
  light-and-shade prints over the body's own colour (`relief.rs`). A tap
  switches the look; a hold switches full screen.
- **The speaker.** A plate level with the body: one thin line, one light
  point under its foot, and the holes the LEDs light.
- **The bench.** It opens on GB-1. The bar above the device is a row of
  paper tapes on the background, centred on the console: one for each
  kind in the set, then a **+**. They carry the names people use, never
  the codes: GROOVER, PLAYER and MIXER. Two or more of a kind are told
  apart in order, GROOVER A and B, PLAYER 1 and 2, and their tape names
  the one on show, or the last that was. A press puts it in view, and the
  band beside the grip turns red. A deck's **×** turns its tape into two
  halves, DELETE and CANCEL; **+** offers a GB-1 or a PL-1. The dotted
  grip moves a tape past the others, and its devices along the row; the
  mixer's channels stay as they are. What is in view is view state, never
  song data.
- **The right edge.** Everything that stands out past the device is on its
  right; nothing is past its left. From the top: the gear; with two or
  more of a kind in the set, the black switch key; on GB-1 the PROJECT
  tab, the loop sign, the other tabs, FX and the play sign. The switch
  reads the kind and its letters or numbers downward, the one on show
  bright over 70% of the key and the other dim over the rest; a press
  brings up the next. A small square key at its top shows two side by
  side, under one tape that names both, GROOVER A + B; then one key,
  MINIMIZE, goes back to the one that was on show. A whole setup shows no
  such key.
- **The two signs.** LEDs on a black body. The loop sign is a closed red
  band while the pattern repeats and a green arrow down while the song
  plays on. The play sign is a triangle, green while the track pads play
  and gray while they select.
- **Skins.** A second console of a kind takes the next letter or number and
  the next skin, a sheet of colours for the bright look and one for the
  dark (`assets/skins/`), and keeps it while it stays in the set. The
  second is Confu orange with cream keys in the bright look, forest green
  with cream pads in the dark. A skin's colours are palette colours, and it
  leaves the lit colours, the black keys and the key bar as they are.
  The player recolours all the consoles at once or one alone; one's own
  colours win over those for all, and those over its skin.
- **Views.** One key beside ZOOM IN and FIT, named for where it goes,
  switches between two:
  - *Console*: one device fits the screen, the bar picks which, and a
    zoom goes inside it.
  - *Decks*: the whole set side by side at one scale, MX-1 in the middle
    with a deck on each side, as on a DJ booth, until they are moved. It opens at full width;
    one zoom in shows a console as large as it is alone. There a drag or a
    swipe scrolls along the row alone and stays where it was let go, so two
    consoles can share the screen, and ends with the last console in the
    middle; one zoom further it goes both ways. Each console wears its own
    tape, which carries it along the row, and a **+** that adds a deck
    beside it. FIT shows the whole set again. Every
    face stays live, and a scroll moves the faces' shapes rather than
    rebuilding them.
  - Later: with four decks, the key at each player's left switches it
    between two decks in place, DECK 1/2 on the left and DECK 3/4 on the right;
    and the screen split between two or three devices where the device is
    fast enough.

  ![Set-ups. A: GB-1 with a one-channel MX-1 beside it. B: GB-1 left, PL-1 right, a two-channel MX-1 in the middle. C: two PL-1s around a four-channel MX-1, each switching between two decks with tabs on its left](images/set-ups.webp)

- **Finishes.** Candidate colour finishes for the set, not yet chosen:
  studio (the current look), pale blue, sage, ochre, salmon, one colour
  per device, a stage-coloured MX-1 between studio devices, and two
  night finishes, umber and forest. A finish is a board look, so it
  costs a palette, not new drawing code.

  ![Colour studies D0 to D8 for GB-1, a four-channel MX-1 and PL-1: studio, pale blue, sage, ochre, salmon, a mix of ochre, pale blue and salmon, studio with a stage MX-1, umber night and forest night](images/colour-studies.webp)


## Wiring principles


1. **One stage, one place.** Every stage below lives in exactly one
   function, and every product calls the same one: the filter knob, the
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
   insert are GB-1 pedal modules held in a *rack* ([MX-1](MX-1.md#the-rack)), so every
   new beat effect is also a GB-1 pedal and every pedal can be an insert.
6. **Tempo travels with the audio.** Each source publishes its tempo and
   beat phase to [the set clock](#the-set-clock). The beat effects read the
   tempo of the channel they sit on; nothing detects what is already known.
7. **Displays read, never feed.** Meters, waveforms, lamps and the jog
   ring read engine telemetry; no display state reaches the audio.


## The set clock


The song's transport is the clock until a deck becomes the tempo master.
That deck then says its tempo and beat frame by frame on two control
outputs, which the set cables to every other deck, so they run after it in
the same block; a set without a master has no such cables. SYNC on a
deck corrects its speed and phase toward the master, or the song. The mixer
reads a channel's tempo for its beat effects; TAP overrides it. A GB-1 on a
channel has its song's tempo. Following a tempo master is a later
step for GB-1.


## The set


The bar above the console is the set: GB-1 on MX-1's first channel and
PL-1 on its second, all three ready to play. **+** adds a GB-1 or a PL-1,
and a deck's **×** takes it away after asking,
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
  two channels. It costs a second song graph while both play. After the set plays.

## The loop


Make it on GB-1, play it on PL-1, mix it on MX-1, all in the box.

- **SHARE** (GB-1's capture key) records the next bars of what you hear
  into a 24-bit WAV, at most two hours, so a take at 96 kHz stereo still
  fits a plain WAV (4 GiB), which every program opens. Today one has at most 64 bars. The take then goes where you
  send it: PL-1, a download, a pad, or another app through the system's
  share sheet.
- **The take carries its tempo.** A cue marker on every bar (the
  standard `cue ` and `labl` chunks) and the bar lines with the length of
  each bar in ticks in a chunk of our own (`bars`, in
  `confu_assets::grid`), which other programs skip. Scene changes become named cues. A
  deck reads its grid from the file: SYNC, beat jump and quantised cues
  are exact from the first play, with no analysis.
- **One library.** Every take a deck or the sampler loads stays in the
  browser's storage, once per recording: its sound, its whole wave and a
  small one for lists (`sounds.js`, `library.js`). Without room, a take
  plays and the page says that it will not stay. Later, takes are written
  in chunks by the recording worker into the browser's private storage
  ([Platform](PLATFORM.md#recording)). GB-1's sampler (Load sound) and PL-1
  (BROWSE) list the same library. The app asks for persistent storage.
- **The next visit.** The page keeps one small text apart from every song and
  from the settings (`confu.studio` in the browser, written by
  `app/studio.rs`): which consoles there are and their order; the cues and
  loops of the last 256 recordings, by digest, so that a take brings its cues
  to any deck; each player's take and controls; and the mixer. After a reload
  every deck waits at its cue, paused. The microphone stays closed.
- **Take loading.** The player converts pages to float on demand, pins
  the playhead, loops and armed cues, and waits for a cold seek without
  interrupting the other deck.
- **Exports.** The song and its stems, from SONG and PROJECT, offer the
  same choices as SHARE.
- **Later sources.** Outside WAV and AIFF need analysis. Compressed
  formats, and video, are chosen later: the browser's decoders cost no
  code, our own (through the code factory) run everywhere. Every source
  ends as float pages plus an optional grid, so a format is one reader.


## Code

| Where | What |
| --- | --- |
| `assets/tokens.css`, `assets/boards/` | The chassis' colours and textures; each product's board and control sheet |
| `confu-dsp` | Gain laws, isolator, filter knob, shared by every product |
| `confu-modules` `dj` family | `confu.deck` (`deck/`: playhead, jog, slip), `confu.clubmixer` (`clubmixer/`: channel, colour, talk, phones), `Rack` |
| `confu-modules` `fx` family | The pedals, TRANS, FLANGER and PHASER among them, in GB-1's board and MX-1's rack alike |
| `confu-media` | Decode into pages, beat grid, tempo, key, waveform bands; in workers, cached by source digest |
| `confu-engine` | The set clock table; booth and cue ports |
| `confu-widgets` | The board painter |
| `confu-app` | `chassis` and `view` (the shared chassis), `product` (the range, the set, the bar), `faces` (board-drawn controls) |
| The studio's own text | The set, each recording's cues, the players' takes and controls, the mixer |

## Plan

The [ledger](../rewrite/ledger.json) sets the order for the shared
[milestones](ENGINEERING-REVIEW.md#delivery-by-milestone), which say
where the products must work together. Key lock and
inserted effects also need the B5 summing and
monitoring delay contract. Streaming PCM and analysis of unknown grids
are separate tasks: CONFU takes carry their own grid once SHARE writes it.

With GB-1 on channel 1 and PL-1 on channel 2, choose **LOAD TAKE** on
PL-1's screen. Open a prepared mono or stereo sound file within the
resident PCM limit. PL-1 loads paused, with channel 2's fader closed and
its cue enabled. Play the deck to hear it in the left ear and raise its
fader to mix it into the program heard in the right ear. Switch Headphone
Mode to Stereo to hear the Cue–Master blend in both ears. The mix knob
runs from full cue through equal gain for both sources at the centre to
full master. Headphone Level works in either mode. Deck Cue parks
the take at its start. The take stays in the current visit and recovery
reloads it if the audio processor fails.

The engine can already run the first two-source set on resident PCM. To
audition it with the factory groove, run
`cargo run -p confu-cli -- audition-blend TAKE.wav OUT-DIR`. The first bar
has the incoming deck in cue; the second fades it into program. The new
directory gets stereo program and cue, plus a two-ear split file with cue
on the left and program on the right. A project JSON file as a third
argument plays it on GB-1. The audition takes mono or stereo WAV within
the sampler's resident PCM limit.
