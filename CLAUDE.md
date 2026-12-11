# Working on CONFUstudio

This branch is the rewrite of GB-1 in Rust, interface in egui. Start with
`cargo xtask status`, then follow [the loop](CONTRIBUTING.md#the-loop).
The patterns, crates and milestones are in
[Architecture](docs/ARCHITECTURE.md); the product and its I/O in
[Platform](docs/PLATFORM.md).

The first version is the reference: `git show legacy-final:<path>`, and
`git log legacy-final` for why things are as they are. Its renders are
the oracle (`tests/oracle/`). Port behaviour, not code shape: each port
lands with the pattern its ledger row names.

## Boundaries that changes must preserve

- Keep allocation, locks, I/O and unbounded work out of `process`. Use
  `confu_dsp::math` for transcendental math and snap decaying state
  before it becomes subnormal.
- Convert time through the one engine clock. Keep transport, meters,
  selection and live gestures out of saved song data. Scene capture is
  an undoable edit.
- Keep the worklet WASM import-free. Keep protocol changes synchronized
  with their fixtures. Bump a descriptor version when params or ports
  change; add a migration when the saved shape changes.
- Follow the [touch rules](docs/TOUCH.md): every finger independent, one
  owner per finger.
- Push each green step to `main`. Park owner questions in
  `rewrite/state.json`. No other companies' brand names in tracked files,
  commits or pull requests.
