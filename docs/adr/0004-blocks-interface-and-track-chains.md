# ADR 0004: Blocks: an interlocking interface over per-track chains

Date: 2026-11-30. Status: accepted (owner decision). Replaces the fixed
patch layout of `docs/PLAN.md` §2 and the "modular patch view" of R6+.

## Context

Songs compile to a fixed slot layout (`confu-doc/src/layout.rs`): five drum
sequencers, bass, lead, one mixer, two sends, master, punch. Users cannot
add an effect to a track or change what a track plays. The plan deferred
flexibility to a "modular patch view" (cables), which suits experts and
scares beginners, against the beginner-friendly, playful identity (§1).

The owner wants the interface to be viral, playful and intuitive, in the
spirit of cubism, modernism and the Russian avant-garde: interlocking
shapes, not "modules" with cables.

## Decision

- **Blocks.** Every part of the instrument is a block. A track is a tower
  of blocks (pattern on top, sound below, effects under it) standing on a
  shared floor (the mix). Blocks interlock by notch shape, and the shape
  means the signal: square = rhythm/events, round = sound, triangle =
  modulation. If it fits, it works. Colour is the family; size follows one
  modular grid. Tap a block for its big controls, hold to open it.
- **Per-track chains in the document.** A track owns its sequencer, one
  instrument and an ordered list of effects; the master has its own chain.
  `compile` builds the engine graph from the chains. Slot numbers become a
  compile detail instead of a document concept.
- **Rust decides what fits.** Notch kinds come from module descriptors (port
  kinds plus a block family). One Rust rule drives the drawing, the snapping
  and the command that refuses an invalid drop.
- **Rails** (horizontal chains) was considered and is the same data; Blocks
  wins on play and identity. **Cables** stay out of the product surface; an
  expert patch view may come later, by demand.

## Consequences

- New release R4 "Blocks" (Rust first, design-independent): descriptor
  metadata (family, notch, big controls, labels), song v5 with chains and
  chain commands, compile from chains, the `confu-doc` WASM bridge, live
  level/scope data per block. The Svelte UI lands on it at design handover.
- Sampler and sound move to R5 and R6.
- Songs migrate v4 → v5 by turning the fixed layout into the equivalent
  chains (renders stay bit-identical; a test proves it).
