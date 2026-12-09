import { describe, expect, it } from 'vitest';
import { moved, ordered } from './section-order';

describe('instrument section order', () => {
  const names = ['Voice', 'Filter', 'Accent', 'Output'];
  const same = (name: string) => name;

  it('puts saved names first and keeps the rest in design order', () => {
    expect(ordered(names, same, ['Output', 'Filter'])).toEqual(['Output', 'Filter', 'Voice', 'Accent']);
    expect(ordered(names, same, ['Gone', 'Accent'])).toEqual(['Accent', 'Voice', 'Filter', 'Output']);
    expect(ordered(names, same, [])).toEqual(names);
  });

  it('moves one name and clamps the target', () => {
    expect(moved(names, 3, 1)).toEqual(['Voice', 'Output', 'Filter', 'Accent']);
    expect(moved(names, 0, 9)).toEqual(['Filter', 'Accent', 'Output', 'Voice']);
    expect(moved(names, 2, -3)).toEqual(['Accent', 'Voice', 'Filter', 'Output']);
  });
});
