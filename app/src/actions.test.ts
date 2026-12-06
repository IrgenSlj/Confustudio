import { expect, test, vi } from 'vitest';
import { ActionMap, MidiActions, MidiNotes } from './actions';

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

test('MIDI notes keep their timestamp and release by channel, port and zero velocity', () => {
  const release = vi.fn<(port: number) => void>();
  const press = vi.fn((note: number, _velocity: number, _time: number) => () => release(note));
  const notes = new MidiNotes(press);
  const send = (port: string, ...data: number[]) => notes.receive(port, Uint8Array.from(data), 41.25);
  send('a', 0x92, 60, 64);
  send('a', 0x92, 60, 60);
  send('a', 0x90, 62, 127);
  send('b', 0x92, 65, 1);
  expect(press.mock.calls).toEqual([[60, 64 / 127, 41.25], [62, 1, 41.25], [65, 1 / 127, 41.25]]);
  send('a', 0x92, 60, 0);
  send('b', 0xb0, 123, 0);
  expect(release.mock.calls).toEqual([[60]]);
  send('b', 0xb2, 123, 0);
  notes.disconnect('a');
  notes.clear();
  expect(release.mock.calls).toEqual([[60], [65], [62]]);
});
