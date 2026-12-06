import { describe, expect, it } from 'vitest';
import { arrangementAt, nextBar, positionAt, TICKS_PER_BAR } from './clock';

describe('musical time', () => {
  it('queues to the next bar line, even from one', () => {
    expect(nextBar(0)).toBe(3840);
    expect(nextBar(3839)).toBe(3840);
    expect(nextBar(3840)).toBe(7680);
  });

  it('reports one-based bars and beats at transport boundaries', () => {
    expect(positionAt(0)).toEqual({ bar: 1, beat: 1 });
    expect(positionAt(TICKS_PER_BAR - 1)).toEqual({ bar: 1, beat: 4 });
    expect(positionAt(TICKS_PER_BAR)).toEqual({ bar: 2, beat: 1 });
  });

  it('follows a looping arrangement', () => {
    const rows = [{ pattern: 2, bars: 2 }, { pattern: 5, bars: 1 }];
    expect([0, 1, 2, 3, 4].map((bar) => arrangementAt(rows, bar * TICKS_PER_BAR))).toEqual([
      { index: 0, progress: 0 },
      { index: 0, progress: 0.5 },
      { index: 1, progress: 0 },
      { index: 0, progress: 0 },
      { index: 0, progress: 0.5 },
    ]);
    expect(arrangementAt([], 0)).toBeUndefined();
  });
});
