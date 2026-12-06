# ADR 0003: Ship releases of one product instead of building layers

Date: 2026-11-30. Status: accepted. Reorders milestones M4–M8 of `docs/PLAN.md`.

The original release numbers below record the decision at the time.
[The current roadmap](../PLAN.md#4-roadmap) includes R4 Blocks, R5 Sampler
and R6 Sound and character.

## Context

M0–M3 built the platform bottom-up and ended with a playable browser
prototype. The remaining plan continued bottom-up: document core, then UI
framework, then instruments, then products. That put two milestones of
plumbing before the next audible change, which is how the earlier prototype
went shallow. A review found further gaps: no way to turn loops into songs,
no sampler until late, no testing on Safari or phones, nothing deployed, a
UI-framework rewrite without a measured need, and no stated audience.

## Decision

- The first product is a groovebox its owner makes tracks on, on phone and
  desktop: producer-level engineering and sound, a beginner-friendly
  interface, features designed by use.
- Work ships as releases R1–R5 (live on phones, patterns into songs, sampler,
  sound pass, interface shell), then R6+ by demand. Each release is deployed,
  has a demo song, and changes something audible or usable.
- Infrastructure from the old M4–M8 is kept and built in the release whose
  feature needs it (the document core lands with songs in R2).
- A UI framework is adopted only when a stated trigger fires.

## Consequences

Risk is retired earlier (mobile audio and CPU in R1). The architecture in
PLAN §2 is unchanged. Product manifests and the second product move to R6+.

## Revision (same day, owner)

The owner set the product identity (PLAN §1) and chose the "feel-first"
order: R2 a sequencer you can feel, R3 performance, R4 sampler with
resampling, R5 sound and character. The interface shell became an owner-led
design track (Claude Design), replacing R5 "interface shell".
