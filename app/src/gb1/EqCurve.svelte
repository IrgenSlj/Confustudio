<script lang="ts">
  import type { BlocksWorkspace } from '../blocks/workspace';
  import type { EqSettings } from '../document';

  /** A channel EQ's exact response (Rust `mixer::eq_response_db`), drawn as
   * an LCD trace from 20 Hz to 20 kHz over ±15 dB. */
  let { workspace, settings, compact = false }: {
    workspace: BlocksWorkspace;
    settings: EqSettings;
    compact?: boolean;
  } = $props();

  const POINTS = 48;
  const RANGE = 15;
  const width = $derived(compact ? 72 : 240);
  const height = $derived(compact ? 30 : 90);
  const curve = $derived(workspace.eqCurve(settings, POINTS));
  const path = $derived(curve.map((db, i) => {
    const x = (i / (POINTS - 1)) * width;
    const y = height / 2 - (Math.max(-RANGE, Math.min(RANGE, db)) / RANGE) * (height / 2 - 2);
    return `${i ? 'L' : 'M'}${x.toFixed(1)} ${y.toFixed(1)}`;
  }).join(' '));
  const flat = $derived(curve.every((db) => db === 0));
  /** Octave gridlines at 100 Hz, 1 kHz and 10 kHz. */
  const grid = [100, 1000, 10000].map((f) => Math.log10(f / 20) / 3);
</script>

<svg class="cx-eq-curve" class:is-flat={flat} class:is-compact={compact} viewBox={`0 0 ${width} ${height}`} aria-hidden="true" preserveAspectRatio="none">
  {#each grid as g (g)}<line x1={g * width} x2={g * width} y1="0" y2={height} class="cx-eq-grid" />{/each}
  <line x1="0" x2={width} y1={height / 2} y2={height / 2} class="cx-eq-zero" />
  <path d={path} class="cx-eq-trace" />
</svg>
