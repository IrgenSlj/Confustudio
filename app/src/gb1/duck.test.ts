import { expect, test } from 'vitest';
import { duckGain, duckShape, shapeAtMidpoint } from './duck';

test('the displayed duck follows mix, the 1 ms attack minimum and the editable midpoint', () => {
  for (const mix of [0, 0.3, 1]) {
    for (const shape of [-1, -0.5, 0, 0.7, 1]) {
      const params = { depth: 0.8, rate: 0, mix, shape, attack: 0, hold: 0.1, release: 0.6, source: 0 };
      const curve = duckShape(params, 120);
      expect(curve.attack).toBeCloseTo(0.001 / 0.125);
      expect(duckGain(curve, 0)).toEqual(1);
      expect(duckGain(curve, curve.hold)).toBeCloseTo(1 - 0.8 * mix);
      expect(duckGain(curve, curve.release)).toEqual(1);
      const mid = duckGain(curve, (curve.hold + curve.release) / 2);
      expect(shapeAtMidpoint(mid, curve.floor, shape)).toBeCloseTo(shape);
    }
  }
});
