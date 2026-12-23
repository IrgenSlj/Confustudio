// device.press-budgets: what a press may cost on the reference load, the
// full example song playing on a computer slowed to a phone's pace. Two
// budgets, each its own: one never makes up for the other.

/** Milliseconds from the press to the interface's frame, drawn, and from
 * the press to the engine's queue. Measured at 10.0 and 9.5 on the
 * development computer, slowed down; four times that leaves a slower
 * runner room and still catches a press that waits. */
export const BUDGETS = { drawn: 40, queued: 38 };

/** The same where the browser has no graphics chip and draws in software,
 * as CI's runners do: 303.8 and 302.9 measured there, and half as much
 * again. They catch a press that got much slower, no more. */
export const SOFTWARE = { drawn: 460, queued: 455 };

/** The budgets for a browser whose graphics are drawn by `renderer`. */
export const budgetsFor = (renderer) => (/swiftshader|llvmpipe|software/i.test(renderer) ? SOFTWARE : BUDGETS);

const median = (all) => all.toSorted((a, b) => a - b)[all.length >> 1];

/** Judges presses measured as `{drawn, queued}`, each by its median.
 * Returns what they took and which of the budgets they are over. */
export function judge(presses, budgets = BUDGETS) {
  const took = Object.fromEntries(Object.keys(budgets).map((name) => [name, median(presses.map((p) => p[name]))]));
  const over = Object.keys(budgets).filter((name) => !(took[name] <= budgets[name]));
  return { took, over };
}
