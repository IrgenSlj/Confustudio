import assert from 'node:assert/strict';
import test from 'node:test';

import { BUDGETS, SOFTWARE, budgetsFor, judge } from './press.js';

test('device.press-budgets: over either budget alone fails, whatever the other has to spare', () => {
  const budgets = { drawn: 20, queued: 10 };
  const verdict = (drawn, queued) => judge([{ drawn, queued }, { drawn, queued }, { drawn: 900, queued: 900 }], budgets).over;
  assert.deepEqual(verdict(20, 10), []);
  assert.deepEqual(verdict(21, 0), ['drawn']);
  assert.deepEqual(verdict(0, 11), ['queued']);
  assert.deepEqual(verdict(21, 11), ['drawn', 'queued']);
  // A press that never reached one of them is over it.
  assert.deepEqual(verdict(5, NaN), ['queued']);
});

test('device.press-budgets: only a browser that draws in software gets its wider budgets', () => {
  assert.equal(budgetsFor('ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device (Subzero)), SwiftShader driver)'), SOFTWARE);
  assert.equal(budgetsFor('llvmpipe (LLVM 15.0.7, 256 bits)'), SOFTWARE);
  assert.equal(budgetsFor('ANGLE (Apple, ANGLE Metal Renderer: Apple M2, Unspecified Version)'), BUDGETS);
  assert.equal(budgetsFor(''), BUDGETS);
});
