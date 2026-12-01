// Musical time as the engine counts it. Mirrors `confu_sdk::PPQ` and the
// sequencer's 16 sixteenth steps per bar (`confu_modules::seq`).

import type { ArrangementRow } from './document';

export const PPQ = 960;
export const STEPS = 16;
export const TICKS_PER_STEP = PPQ / 4;
export const TICKS_PER_BAR = TICKS_PER_STEP * STEPS;
const BEATS_PER_BAR = TICKS_PER_BAR / PPQ;

/** The sixteenth step within a bar. */
export function stepAt(tick: number): number {
  return Math.floor(tick / TICKS_PER_STEP) % STEPS;
}

/** The one-based bar and beat at the transport position. */
export function positionAt(tick: number) {
  const beat = Math.floor(Math.max(0, tick) / PPQ);
  return { bar: Math.floor(beat / BEATS_PER_BAR) + 1, beat: beat % BEATS_PER_BAR + 1 };
}

/** The next bar line, where quantized mutes and solos land. */
export function nextBar(tick: number): number {
  return (Math.floor(tick / TICKS_PER_BAR) + 1) * TICKS_PER_BAR;
}

/** The section song mode plays at `tick`, and how far into it: the
 * arrangement loops, as in the engine. */
export function arrangementAt(rows: readonly ArrangementRow[], tick: number): { index: number; progress: number } | undefined {
  const bars = rows.reduce((total, row) => total + row.bars, 0);
  if (!bars) return undefined;
  let bar = (tick / TICKS_PER_BAR) % bars;
  for (const [index, row] of rows.entries()) {
    if (bar < row.bars) return { index, progress: bar / row.bars };
    bar -= row.bars;
  }
}

/** The pattern a track plays in a section. */
export function sectionPattern(row: ArrangementRow, track: number): number {
  return row.lanes?.[String(track)] ?? row.pattern;
}

/** The pattern song mode plays at `tick` on `track` (every track when none). */
export function arrangementPattern(rows: readonly ArrangementRow[], tick: number, track?: number): number | undefined {
  const at = arrangementAt(rows, tick);
  if (!at) return undefined;
  const row = rows[at.index]!;
  return track === undefined ? row.pattern : sectionPattern(row, track);
}
