import { describe, expect, it, test } from 'vitest';
import { descriptor, fits, format, fromNormalized, toNormalized } from './params';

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

describe('fader law', () => {
  const gain = { id: 'gain', name: 'Gain', unit: 'db', min: -60, max: 12, default: 0, curve: { type: 'fader' }, labels: [] } as const;
  const send = { id: 'return_a', name: 'Return', unit: 'percent', min: 0, max: 1, default: 1, curve: { type: 'fader' }, labels: [] } as const;

  it('puts unity at three quarters and off at the bottom', () => {
    expect(fromNormalized(gain, 0.75)).toBe(0);
    expect(fromNormalized(gain, 1)).toBe(12);
    expect(format(gain, fromNormalized(gain, 0))).toBe('−∞ dB');
    expect(toNormalized(gain, -10)).toBeCloseTo(0.54, 6);
  });

  it('round-trips and reads a linear gain in dB', () => {
    for (const v of [-50, -20, -3, 0, 6]) expect(fromNormalized(gain, toNormalized(gain, v))).toBeCloseTo(v, 4);
    expect(fromNormalized(send, 1)).toBeCloseTo(1, 6);
    expect(fromNormalized(send, 0)).toBe(0);
    expect(format(send, 0.5)).toBe('-6.0 dB');
  });
});
