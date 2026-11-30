import { expect, test, vi } from 'vitest';
import { ActionMap, MidiActions } from './actions';

test('a held action releases only when every input source has released', () => {
  const run = vi.fn();
  const map = new ActionMap([{ id: 'fill', label: 'Fill', kind: 'hold', run }]);
  map.dispatch('fill', 'keyboard:F', 'press');
  map.dispatch('fill', 'pointer:1', 'press');
  map.releaseSources((source) => source.startsWith('pointer:'));
  expect(run.mock.calls).toEqual([[1]]);
  map.dispatch('fill', 'keyboard:F', 'release');
  expect(run.mock.calls).toEqual([[1], [0]]);
});

test('MIDI learn and disconnect honor momentary controls and continuous values', () => {
  const repeat = vi.fn();
  const morph = vi.fn();
  const map = new ActionMap([
    { id: 'repeat', label: 'Repeat', kind: 'hold', run: repeat },
    { id: 'morph', label: 'Morph', kind: 'continuous', run: morph },
  ]);
  const midi = new MidiActions(map);
  const transmit = (...bytes: number[]) => midi.receive('controller-1', new Uint8Array(bytes));
  const learned = vi.fn();
  midi.learn('repeat', learned);
  transmit(0x91, 40, 100);
  expect(learned).toHaveBeenCalledWith({ kind: 'note', channel: 1, number: 40, action: 'repeat' });
  expect(repeat).not.toHaveBeenCalled();
  transmit(0x91, 40, 0);
  transmit(0x91, 40, 127);
  expect(repeat.mock.calls).toEqual([[1]]);
  midi.disconnect('controller-1');
  expect(repeat.mock.calls).toEqual([[1], [0]]);

  midi.bind({ kind: 'cc', channel: 0, number: 33, action: 'morph' });
  transmit(0xb0, 33, 99);
  transmit(0xb0, 33, 0);
  expect(morph.mock.calls).toEqual([[99 / 127], [0]]);
});
