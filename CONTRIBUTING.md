# Contributing to CONFUstudio

Read [`docs/PLAN.md`](./docs/PLAN.md) first. It defines the architecture, the
module contract, the quality bar and the milestone you should be working in.
Participation is governed by [`CODE_OF_CONDUCT.md`](./CODE_OF_CONDUCT.md).

## Checks

Run the Rust checks from the repository root.

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p confu-web --target wasm32-unknown-unknown --release
cargo run -p confu-cli --release -- render examples/beat.json --seconds 8 --out target/beat.wav
node scripts/check-wasm.mjs target/wasm32-unknown-unknown/release/confu_web.wasm target/beat.wav examples/beat.json
```

Run the browser checks from `app/`. Local Playwright uses the installed Chrome channel for both desktop and
phone emulation. CI uses Node 22 and also installs Firefox and WebKit.

```bash
npm ci
npm test
npm run build
npx playwright test
```

See the [CI workflow](./.github/workflows/ci.yml) for the full parity,
performance and browser matrix.

## Rules

- Work happens one milestone at a time, on branches named `m<N>/<short-name>`.
  Each PR says which acceptance criteria in `docs/PLAN.md` it moves forward and
  updates the status table there when a milestone changes state.
- Tests come with the change. A bug fix starts with a failing test.
- `process` never allocates, locks, blocks or does I/O. `confu-dsp` and
  `confu-sdk` are `no_std` so this is hard to break by accident, and
  `confu-render/tests/realtime.rs` checks every registered module.
- All transcendental math goes through `confu_dsp::math` (`libm`), so native and
  WASM renders stay bit-identical.
- New dependencies are justified in the PR that adds them. Engine crates aim for
  `libm` and nothing else.
- Changing a param or port of an existing module bumps its descriptor
  `version`.
- Commit subjects are imperative and at most 72 characters; reference issues
  with `Refs #N` or `Fixes #N`.

## Adding a module

1. Create `crates/confu-modules/src/<name>.rs` with a `DESCRIPTOR` and a type
   implementing `confu_sdk::Module`.
2. Register it in `REGISTRY` and `create` in `crates/confu-modules/src/lib.rs`.
3. Run `cargo test --workspace`. The registry, quality and realtime tests cover
   it automatically; add tests for anything specific to the module.

## Knob design challenge

Design, test and share a cap for the GB-1 knob library. Follow the [knob design guide](./docs/KNOB-DESIGN.md).
