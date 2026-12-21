# GB-1 instrument faces

Selecting an instrument shows its controls in the left rack. On touch layouts,
**Sound** opens that rack. Tap the track name at the top to hear its sound
with the transport stopped.
Sections stack vertically in the narrow panel and scroll at their normal
control size. The faces share the pedal rack's enclosure, inset plates, screws
and Confu name decals.

| Face | Module | Control layout |
| --- | --- | --- |
| AcidLove Bass synth | `confu.acid` | Voice and voicing, a large cutoff knob and filter preview, accent and output |
| MonoCeros Mono synth | `confu.mono` | Controllers, three oscillator rows, mixer, filter and loudness contours, output and modulation strip |
| PolyPragmon Polyphonic synth | `confu.poly` | Short faders for modulation, oscillator mix and envelope, with selectors for chorus and voice mode |
| Piano | `confu.piano` | Tone controls, including Bridge Coupling, and sustain pedal |

Blank areas on a face are deliberate grab areas for panning when zoomed
in. Keep them clear of controls ([Touch](TOUCH.md#navigation-zoom-and-pan)).

Hold a lit pad to select its step, then move an instrument control to save a
step lock. Use **Remove a step lock** to restore the sound's value for one
control, or **Done** to return to editing the sound. AcidLove's **Accent Note**
switch marks the selected step as accented.

## Implementation

The first version, which the egui faces port:

- [Face layout](https://github.com/IrgenSlj/Confustudio/blob/legacy-final/app/src/gb1/faces.ts) maps module IDs to sections, rows
  and presentation. Each control binds to a descriptor parameter. The layout
  test checks parameter coverage. Generic controls remain available for other
  instruments.
- [InstrumentFace](https://github.com/IrgenSlj/Confustudio/blob/legacy-final/app/src/gb1/InstrumentFace.svelte) renders the face and
  [InstrumentPanel](https://github.com/IrgenSlj/Confustudio/blob/legacy-final/app/src/gb1/InstrumentPanel.svelte) wires it to track
  edits, presets and step locks. Shared controls handle drag, wheel and keyboard
  input and expose the descriptor name to assistive technology.
- [Face CSS](../assets/faces/face-kits.css) defines the material
  and texture of each face. Use the shared rack and pedal tokens for spacing
  and typography. Preserve clear labels and reachable controls while scrolling.

The [face browser tests](https://github.com/IrgenSlj/Confustudio/blob/legacy-final/app/e2e/faces.spec.ts) cover desktop and touch
entry points, edits and reload. Use the
[browser profiling procedure](https://github.com/IrgenSlj/Confustudio/blob/legacy-final/docs/BROWSER-AUDIO.md#browser-interaction-profile)
for layout changes during playback. Physical audio acceptance and instrument
listening are tracked in the ledger (`rewrite/ledger.json`) and the
[acoustic calibration notes](INSTRUMENT-ACOUSTICS.md).
