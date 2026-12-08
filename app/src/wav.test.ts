import { expect, test } from 'vitest';
import { pcm24 } from './wav';

test('24-bit PCM uses one scale for both polarities and clamps at full scale', () => {
  const read = (sample: number) => {
    const bytes = new Uint8Array(3);
    pcm24(bytes, 0, sample);
    return (bytes[0]! | bytes[1]! << 8 | bytes[2]! << 16) << 8 >> 8;
  };
  expect(read(0.5)).toBe(4194304);
  expect(read(-0.5)).toBe(-4194304);
  expect(read(-1)).toBe(-8388608);
  expect(read(1)).toBe(8388607);
  expect(read(2)).toBe(8388607);
  expect(read(-2)).toBe(-8388608);
  expect(read(0)).toBe(0);
});
