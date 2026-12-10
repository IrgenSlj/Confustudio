import { describe, expect, it } from 'vitest';
import { commands, comboOf, defaults, isReserved, label, lookup, rebind } from './keys';

const press = (code: string, extra: Partial<KeyboardEvent> = {}) => ({ code, shiftKey: false, altKey: false, ctrlKey: false, metaKey: false, ...extra });

describe('keyboard shortcuts', () => {
  it('numbers the tracks: 0 the master, Shift 0 track 10, Shift 1–9 tracks 11–19', () => {
    const table = lookup(defaults());
    expect(table.get('Digit0')).toBe('track.master');
    expect(table.get('Digit3')).toBe('track.3');
    expect(table.get('Shift+Digit0')).toBe('track.10');
    expect(table.get('Shift+Digit9')).toBe('track.19');
  });

  it('puts the views on the top letter row and the transport on space', () => {
    const table = lookup(defaults());
    expect(['KeyQ', 'KeyW', 'KeyE', 'KeyR', 'KeyT', 'KeyY', 'KeyU'].map((code) => table.get(code)))
      .toEqual(['view.seq', 'view.mixer', 'view.roll', 'view.automation', 'view.fx', 'view.project', 'view.settings']);
    expect(table.get('Space')).toBe('play');
    expect(table.get('Shift+Space')).toBe('restart');
  });

  it('never binds a default to a piano or held-effect key, and no combo twice', () => {
    const all = commands.flatMap((command) => command.keys);
    expect(all.filter(isReserved)).toEqual([]);
    expect(new Set(all).size).toBe(all.length);
  });

  it('reads modifiers and ignores a lone modifier', () => {
    expect(comboOf(press('ShiftLeft', { shiftKey: true }))).toBe('');
    expect(comboOf(press('Digit1', { shiftKey: true }))).toBe('Shift+Digit1');
    expect(comboOf(press('KeyZ', { ctrlKey: true, metaKey: true, shiftKey: true }))).toMatch(/^Mod\+(Ctrl|Meta)\+Shift\+KeyZ$/);
  });

  it('moves a key from the command that had it', () => {
    const { bindings, taken } = rebind(defaults(), 'view.fx', 'KeyQ');
    expect(taken).toBe('view.seq');
    expect(bindings['view.fx']).toEqual(['KeyQ']);
    expect(bindings['view.seq']).toEqual([]);
    expect(label('Shift+Digit0')).toBe('Shift 0');
  });
});
