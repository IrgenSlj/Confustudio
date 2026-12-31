# The rewrite: state files, loop and milestone gates

The legacy app is frozen at the tag `legacy-final`,
and stays live at the site root until the new app reaches parity. The new
app deploys to `/next`. The ledger orders work on all three products. The
[engineering review](ENGINEERING-REVIEW.md) explains the choices and
risks behind that order.

**State files.** Git is the log; these hold only current truth.
- `rewrite/ledger.json` lists every behaviour as `{id, area, behaviour,
  source, decision: keep|change|drop|new, spec, check, milestone, needs,
  passes}`. Only `cargo xtask ledger pass <id>...` sets `passes` after
  a successful check. Several rows can share a step and retain separate
  proofs. CI reruns the checks.
- The ledger is the plan: finished rows go in milestone order, and after
  them the open ones, in the order they are worked. `needs` lists the rows
  that must pass first; `status` prints the open rows in that order, with
  what each waits for and what the owner is asked.
  Every product's rows sit in these milestones: a row only one product
  has is in the area named by its code (`pl1`, `mx1`), a row across
  products in `studio` ([Products](PRODUCTS.md#the-recipe)).
- `rewrite/state.json` records `{milestone, blocked: [{row,
  question}]}`. It is overwritten, never appended.
- G1 governs changes to `tests/oracle/`. For a `keep` row, use
  `git log legacy-final` to investigate the original behaviour.

**Session loop.** Follow [the loop](../CONTRIBUTING.md#the-loop) for
selection, batching, checks and handoff. Start each step with the first ready
row. Keep unrelated work and independent risks separate.

At a milestone's end, a fresh reviewer compares the diff to the cited
pattern ids.

**Milestone gates**

- Every row through the milestone passes.
- Every reference has an expected G1 verdict, with no proposals by cutover.
  Where a null test is specified, the residual also meets its limit.
- `cargo xtask check` is green.
- No test was removed.
- The [milestone's own gate](ENGINEERING-REVIEW.md#delivery-by-milestone) holds.
