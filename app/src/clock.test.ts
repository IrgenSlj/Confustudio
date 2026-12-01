import { describe, expect, it } from 'vitest';
import { arrangementPattern, nextBar, stepAt, TICKS_PER_BAR } from './clock';

describe('musical time', () => {
  it('counts sixteenth steps within a bar', () => {
    expect(stepAt(0)).toBe(0);
    expect(stepAt(239)).toBe(0);
    expect(stepAt(240)).toBe(1);
    expect(stepAt(TICKS_PER_BAR + 480)).toBe(2);
  });

  it('queues to the next bar line, even from one', () => {
    expect(nextBar(0)).toBe(3840);
    expect(nextBar(3839)).toBe(3840);
    expect(nextBar(3840)).toBe(7680);
  });

  it('follows a looping arrangement', () => {
    const rows = [{ pattern: 2, bars: 2 }, { pattern: 5, bars: 1 }];
    expect([0, 1, 2, 3, 4].map((bar) => arrangementPattern(rows, bar * TICKS_PER_BAR))).toEqual([2, 2, 5, 2, 2]);
    expect(arrangementPattern([], 0)).toBeUndefined();
  });
});
