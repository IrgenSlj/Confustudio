// Musical time as the engine counts it. Mirrors `confu_sdk::PPQ` and the
// sequencer's 16 sixteenth steps per bar (`confu_modules::seq`).

import type { ArrangementRow } from './document';

export const PPQ = 960;
export const STEPS = 16;
export const TICKS_PER_STEP = PPQ / 4;
export const TICKS_PER_BAR = TICKS_PER_STEP * STEPS;

/** The step under the playhead. */
export function stepAt(tick: number): number {
  return Math.floor(tick / TICKS_PER_STEP) % STEPS;
}

/** The first tick of the bar after the one `tick` is in: where queued
 * pattern changes, mutes and solos land. */
export function nextBar(tick: number): number {
  return (Math.floor(tick / TICKS_PER_BAR) + 1) * TICKS_PER_BAR;
}

/** The pattern song mode plays at `tick`. The arrangement loops, as in the engine. */
export function arrangementPattern(rows: readonly ArrangementRow[], tick: number): number | undefined {
  const bars = rows.reduce((total, row) => total + row.bars, 0);
  if (!bars) return undefined;
  let bar = Math.floor(tick / TICKS_PER_BAR) % bars;
  for (const row of rows) {
    if (bar < row.bars) return row.pattern;
    bar -= row.bars;
  }
}
