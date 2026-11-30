import { expect, test } from 'vitest';
import { descriptor, fits, format } from './params';

test('stepped params show their descriptor labels', () => {
  const waveform = descriptor('confu.synth').params.find((p) => p.id === 'waveform')!;
  expect(format(waveform, 2)).toBe('tri');
  const time = descriptor('confu.delay').params.find((p) => p.id === 'time')!;
  expect(format(time, 2)).toBe('3/16');
});

test('blocks fit by notch, as in Rust', () => {
  expect(fits(descriptor('confu.seq'), descriptor('confu.drums'))).toBe(true);
  expect(fits(descriptor('confu.synth'), descriptor('confu.delay'))).toBe(true);
  expect(fits(descriptor('confu.seq'), descriptor('confu.delay'))).toBe(false);
  expect(fits(descriptor('confu.delay'), descriptor('confu.synth'))).toBe(false);
});
