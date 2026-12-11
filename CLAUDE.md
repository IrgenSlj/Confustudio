# Working on CONFUstudio

Start with the [session queue](docs/PLAN.md#session-queue)
and the [status table](docs/PLAN.md#8-status). Update the plan when a release
milestone changes and update [Systems](docs/SYSTEMS.md) when signal flow
or browser wiring changes.

GB-1 is the browser instrument. Rust owns the song, migrations, edit
history, graph, transport and DSP. TypeScript handles browser APIs and
the host/worklet bridge. Svelte and CSS render the application. The
original JavaScript prototype is available via
`git show prototype-final:<path>`. The editable reference songs live in
`examples/`.

## Running checks

See [Contributing](CONTRIBUTING.md) for the local check commands and the
[CI workflow](.github/workflows/ci.yml) for parity, CPU and browser gates.
`npm run dev` from `app/` builds the WASM modules and descriptors and
serves on port 5291. Use [browser audio](docs/BROWSER-AUDIO.md) for the
production trace workflow and physical-device capture. Use
[instrument acoustics](docs/INSTRUMENT-ACOUSTICS.md) for matched piano and
AcidLove renders.

## Boundaries that changes must preserve

- Keep allocation, locks, I/O and unbounded work out of Rust `process`.
  Preserve the two lifetimes in `ProcessContext` so hosts can reuse port
  arrays. Use `confu_dsp::math` for transcendental math and snap decaying
  state before it becomes subnormal.
- Convert time through the anchored engine clock (`tick_at` and
  `frame_of`). Keep transport, meters, selection and live performance
  gestures out of saved song data. Scene capture is an undoable edit.
- Keep the worklet WASM import-free. Worker preparation resolves patch
  data and graph order. Live commit preserves carried slots and applies
  initialization records for new slots. View WASM memory through fresh
  typed arrays after operations that can grow memory.
- Keep binary protocol changes synchronized across the Rust decoder, the
  TypeScript encoder and `tests/protocol/fixture.hex`. Bump a module
  descriptor version when params or ports change. Add a song migration
  when persisted shape changes and preserve legacy fixtures.
- Use the Rust document API for graph fit and write validation. The app
  draws the Rust reply and retains one parsed snapshot per revision.
  Report measurement scope when moving work between Rust and JavaScript.
- Reuse the integrated [instrument face](docs/INSTRUMENT-FACES.md) and
  pedal controls for touch and keyboard, and follow the
  [touch rules](docs/TOUCH.md): every finger independent, one owner per
  finger. Measure layout and paint during
  playback and keep identity-setting choices with the owner.
