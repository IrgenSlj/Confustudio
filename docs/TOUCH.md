# Touch and gestures

**Status:** the principles are decided, and navigation is still open. A
glass screen is flat, and gestures are how we make up for it. Today's
gestures are the minimum, and the set will keep growing. Every new gesture
follows the rules below. The gesture kernel lives in `confu-surface`
([Platform](PLATFORM.md#crate-layers)), and tests drive it
through `ui.pointer` ([Control protocol](CONTROL-PROTOCOL.md#methods)).

## Ten fingers

1. **Every finger is independent.** The only limit is how many contacts
   the device reports. A device that stops at five plays five fingers, and
   nothing breaks.
   - No function needs more than two fingers to reach it.
   - Every action that uses several fingers also has a one-finger or
     keyboard path: hold to latch, or select then edit.
2. **A finger belongs to one owner, from down to up.**
   - The owner is the control the finger landed on, or the bench.
   - The finger keeps its owner when it slides off the control.
   - Ownership never passes to another finger.
   - A key takes its press from any finger, whatever the others hold: a
     thumb on the bench may just be carrying the tablet.
   - There is no global "active control".
3. **A second finger on an owned control** follows that control's policy:

   | Control | Policy |
   | --- | --- |
   | Pads, keys, roll | Each finger is its own note or step. |
   | Knob, fader, crossfader | The newest finger takes over from the current value, with no jump. The earlier finger goes idle until it lifts. The whole hold is one undo step. |
   | XY pad, joystick, morph | The first finger owns it. Later fingers are ignored. |
   | A deck's wave close up | The second finger zooms with the first, which lets the track go. Later fingers are ignored. |

4. **The sound answers the touch, not the frame.**
   - The kernel sends the live value to the engine on the input event and
     the document edit at commit. The drawing follows.
   - Drags read coalesced pointer events.
   - Predicted events are used only for drawing.
5. **Cancel is a normal ending.** The system can take fingers away (an
   edge swipe, a call, a notification). The gesture then ends as the
   protocol defines a cancel: the value returns to where it started, notes
   stop and holds release.
6. **Distances are pixels of the glass**, whatever the scale. A press
   that moves less than 8 is a tap.
7. **A thumb rolls as it presses.** What a control does waits until the
   finger has gone 8 pixels one way; then it follows with no jump. What
   scrolls waits for 8 pixels too, then stays under the finger; a finger
   that lands on a key there scrolls what the key lies on.
8. **Every control that holds a value obeys
   [one table](#a-control-that-holds-a-value)**, on every console.
9. **Contacts are filtered:**
   - Contacts larger than a finger count as a palm and are ignored, where
     the platform reports contact size.
   - A pen counts as a precise finger.

## A control that holds a value

A knob, a slider, a fader, and a key or a readout that shows a number:

| What the hand does | What happens |
| --- | --- |
| A tap, or a press that rolls a little | Nothing: the value stays. |
| A finger goes up or down | The value follows, from where it stood. |
| A finger goes sideways, twice as far as along | The value stays. What the control stands on scrolls: a row of pedals, the mixer's tracks, the screen's bank; else the view, zoomed in. |
| The wheel over it | It turns the value. A sideways swipe scrolls, as the finger does. |
| A double tap | It goes back to its default, as Delete does: one undo step. |

A control that lies across, as a crossfader, follows the finger across. One
test walks every screen of every console and tries each row on each control
it finds (`crates/confu-app/tests/app/gestures.rs`). What differs on purpose
stands there in one list, each with its reason.

## Waves

On a deck's screen, wherever a wave shows:

- **One finger close up** has the track once it has gone 8 pixels across. It
  works as the wheel's side does. Paused, the wave stays under the finger and
  the track goes with it by steps. Playing, it nudges the timing: to the left
  the deck runs ahead, to the right it falls behind, and it goes back to its
  own tempo when the finger lifts.
- **Two fingers** zoom in steps: 4, 8, 16 or 32 seconds across. Both decks
  on a screen keep one scale. A mouse's wheel over the wave does the same, as
  do the arrow keys.
- **A tap on the whole wave** jumps there. A deck that plays on air jumps only
  when the finger stays half a second: a line grows under it until it does.

## Navigation: zoom and pan

**Today:**
- The device scales and never reflows. A window taller than the device
  grows it, up to its reach, in the zones it names. GB-1 shares the
  height between its screen, its pads and its track bar, each until its
  keys are square. PL-1 has the same screen and strip; its hot cues grow
  as the pads do, and its wheel and tempo fader stay in the middle of
  what is left. MX-1 spreads its knobs and lengthens its meters and
  faders, its filters staying by the cue keys.
  Its reach ends where GB-1's pads are square; past it, it scales whole and
  the bench shows around it. Every product shows at the scale the
  widest fits, so a narrower mixer is narrower on screen, never closer.
  At rest the device is centred across; its side keys reach almost to the
  window's edges. The keys under it, DECKS, FIT and ZOOM IN, are as tall
  as the joystick, 36 pixels, and equally wide at every zoom and end at the right edge of the
  widest device in the middle; FIT shows while zoomed in, and ZOOM IN, the
  last, never moves. As much bench lies between them and the device as over
  the tapes, and twice that under them: a phone's browser keeps the taps
  along the page's foot for its own bar. A finger takes them down to that
  foot. A phone on its side has no height to spare: there they are as tall
  as the tapes. The tapes slide past the **+**, which stays at the device's right end. A narrower product centres where the widest would, so the bar
  stays put between products.
- A tape over one device acts on the press. A deck's **×** asks first; the second
  tap of a double tap never confirms, a keyboard or assistive press does.
  Over one device only the grip at a tape's left end moves it, so a drag
  never picks one. In the decks view a tape is its device's handle: a drag
  anywhere on it carries the device along the row, and a tap acts as the
  finger lifts.
- Where several devices show, a finger or a press on one takes it in hand
  and moves nothing: its tape lights, and the keyboard is its own. The
  keys the studio shares (play, metronome, undo, save, the views' zoom and
  settings) work whichever is in hand; the groovebox's note, step and track
  keys rest while another is.
- One finger on the bench pans while zoomed in.
- The joystick at the left of the keys under the device, there while
  zoomed in, glides the view the way it is pushed, faster the further, and
  stops soon after it is let go. Its first finger owns it and the others
  play on; the keys step aside for them, a held joystick does not. It
  changes no sound. In focus, the arrow keys move the view.
- Two fingers on the bench pinch.
- A double tap on bare space, the bench or the face's skin but never a
  control, zooms in there; zoomed in, it fits the view. Its two taps land
  within 48 pixels of each other, with no other tap between them.
- Ctrl-wheel and the zoom keys also work.
- A finger within 12 pixels of a control is on it, on the nearest if there
  are several, so a near miss never pans. A knob or a slider then turns,
  and a small key of the screen or the ribbon is pressed. One that clears
  or writes over steps, and any other key, is pressed only where it is. The
  mouse and a pen are exact.
- Zoomed in, the controls are larger and what lies between them is there to
  pan: the 12 pixels shrink with the square of the zoom (8 at the first
  step, 5 at the second), and only what turns or slides keeps them. Beside a
  key a drag moves the view, and a tap still presses a small one. A finger
  on a control answers at once, as ever.
- The gaps between the pads and a pad past the pattern's end are no bare
  space. A panel over the device keeps every finger off what is under it.
- The faces keep deliberate blank areas that act as the bench when zoomed
  in, so there is something to grab for panning.

**Rules (decided):**
- A finger on a control moves the view only sideways, where the control
  has no use for that and nothing under it scrolls.
- A finger on the bench never changes the sound.
- Grab areas are part of each face's layout, not leftover space.
  `confu-surface` records them as named zones, so every skin keeps them.

**The open problem.** Zoomed in, most of the screen is controls:
- The bench shrinks to the grab areas.
- A finger meant to pan can land on a control: one step in, a third of a
  phone's page pans, half of MX-1's and a fifth of GB-1's mixer.
- A pinch needs two fingers on the bench.

**Options to weigh, possibly combined:**

| Option | Gain | Cost |
| --- | --- | --- |
| Section jumps: tap a section's name plate to zoom it to fit; tap again to fit the device | Most navigation becomes one tap | A plate on every section |
| Overview: a small device outline with the view rectangle, dragged to pan | Always reachable, shows where you are | Screen space while zoomed |
| Edge rails: a thin strip along the screen edge that drags the view | Panning without grab areas | The system edge gestures compete; the native app can claim edges |
| Two fingers landing together pan from anywhere | Works over controls | Every control waits about 80 ms to know, which breaks rule 4 |
| View lock while playing: the view freezes and every finger goes to sound | No accidental pans mid-performance | One more state to show |

**What we measure:**
- The time to reach any control from the fitted view.
- Accidental edits per minute in a scripted performance.

## Beyond a flat screen

- **Per-finger expression on pads and keys.** Each finger is its own note,
  with its own expression:
  - the slide across the pad (pitch or timbre);
  - the vertical position;
  - the contact size or pressure, where the device reports them;
  - the release speed.

  The same expression goes out as per-note MIDI expression.
- **Hold and drag everywhere**, as already decided.
- **Latch.** A hold can latch a gesture, freeing that hand.
- **Haptics on native:** a tick at detents and step boundaries. Some
  phones' browsers have none.
- **Readouts away from the finger.** The status line shows the touched
  control's value. Zoomed views can float the value above the finger.

## Platforms

| | Browser | Native |
| --- | --- | --- |
| Contacts | Pointer Events with one ID per finger; the device's count from `maxTouchPoints` | Touch IDs from the host |
| System edge gestures | Cannot be claimed; keep critical controls off the edges | The host defers edge gestures or excludes zones |
| Pressure and size | Varies; optional | Varies; optional |
| Touch to sound | Extra compositor and frame stages | Shortest path |

The session records the reported contact count with its telemetry.

## Tests

- `ui.pointer` scripts with up to ten contacts. One example: a four-finger
  chord on pads while a fader, a knob and the crossfader move at once.
  - Each owner gets only its own fingers.
  - There are no stray stores.
  - Each gesture is one undo step.
- Edge cases:
  - a finger that leaves its control;
  - a cancel in the middle of a gesture;
  - a contact beyond the limit, which is ignored cleanly.
- Device runs on the oldest phone and on a tablet:
  - the reported contact count;
  - touch to sound, measured with a camera or a contact microphone;
  - accidental edits during a scripted performance.
