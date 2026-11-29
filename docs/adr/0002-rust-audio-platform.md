# ADR 0002: Rebuild on a Rust audio engine

- **Status:** Accepted
- **Date:** 2026-11-29
- **Supersedes:** ADR 0001 "Foundation stack and migration boundaries"
  (`prototype-final:docs/adr/0001-foundation-stack.md`)

## Context

ADR 0001 chose to migrate the JavaScript prototype incrementally, with Web Audio
nodes as the DSP stack and no Rust/WASM "without measured need". After five
months and roughly 300 commits:

- Undo did not work in the live app. The replacement history existed, tested but
  switched off behind a flag, alongside the code it was meant to replace.
- Two audio engines competed. The sequencer was driven by `requestAnimationFrame`,
  so musical timing depended on screen refresh.
- Runtime state (`isPlaying`) was persisted, so every reload booted into a
  phantom transport.
- Since July, documentation changed as often as source code, and none of the
  Phase 2 work reached users.

Incremental migration kept the prototype's structural defects alive and made
every improvement pay for compatibility with them.

## Decision

1. Replace the prototype rather than migrate it. Tag the last prototype commit
   `prototype-final` and remove its code from `main`; port specific pieces from
   the tag on purpose.
2. Write the realtime engine in Rust, compiled to WASM for an AudioWorklet and
   natively for the CLI and later plugin targets.
3. One engine owns time and DSP. The document core and UI talk to it only
   through a message protocol, and the engine never reads the document.
4. Module descriptors in Rust are the single source of truth for params, ports,
   UI controls and schemas.
5. Progress is measured by runnable artifacts and acceptance commands in
   `docs/PLAN.md`, not by gate reviews.

## Why Rust over C++ and C

- The compiler rejects memory and data-race errors that in C/C++ compile and
  fail at runtime. With most code written by an AI agent, turning those bugs
  into build failures matters more than ecosystem size.
- One toolchain (`cargo`) covers build, test, lint, benchmarks and the WASM
  target, so the feedback loop is short and uniform.
- The same crates build to WASM (browser), native (CLI, CI renders) and plugins
  (nih-plug: CLAP/VST3).
- C++ has the larger DSP ecosystem (Surge, DaisySP, STK). Porting individual
  algorithms to Rust with tests is cheaper than living with C++'s failure modes.
  C++ would be the right choice if JUCE or near-term commercial VST delivery were
  required; neither is.
- C lacks the abstractions a module SDK needs.

## Consequences

- There is no usable app on `main` until M3. The prototype stays runnable from
  the tag.
- The engine avoids `wasm-bindgen` (its glue needs `TextDecoder`, missing in the
  AudioWorklet scope) and exposes plain `extern "C"` functions.
- Third-party modules cannot be loaded at runtime; modules are compiled in until
  demand justifies a plugin boundary.
- Contributors need Rust for engine work; feature and product work stays in
  TypeScript, descriptors and manifests.
