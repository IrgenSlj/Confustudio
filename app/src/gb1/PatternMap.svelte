<script lang="ts">
  import type { Step } from '../document';

  /** A pattern as the screen draws it: velocity is height, chance is
   * opacity, micro-timing shifts the bar, ratchets stack ticks above it and
   * a dot below marks a condition. Beats are ruled every four steps. */
  let { steps, selectedStep, playhead = -1, compact = false }: {
    steps: (Step | null)[];
    selectedStep: number;
    playhead?: number;
    compact?: boolean;
  } = $props();

  const W = 320;
  const H = 100;
  const FLOOR = 88;
  const column = $derived(W / Math.max(1, steps.length));
  const summary = $derived(`Pattern map, ${steps.filter(Boolean).length} of ${steps.length} steps on`);
</script>

<svg class="cx-pattern-map" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" role="img" aria-label={summary} class:is-compact={compact}>
  {#each steps as step, index (index)}
    {@const x = index * column}
    {#if index % 4 === 0}<line class="cx-map-beat" x1={x} x2={x} y1="4" y2={FLOOR} />{/if}
    {#if step}
      {@const width = Math.max(2, column * 0.56)}
      {@const left = x + (column - width) / 2 + step.micro * column}
      {@const height = Math.max(3, step.velocity * (FLOOR - 16))}
      <rect class="cx-map-bar" x={left} y={FLOOR - height} {width} {height} opacity={0.3 + 0.7 * step.chance} />
      {#each Array.from({ length: Math.min(step.ratchet, 8) - 1 }) as _, hit (hit)}
        <rect class="cx-map-bar" x={left} y={FLOOR - height - 4 - hit * 3} {width} height="1.5" />
      {/each}
      {#if step.condition}<circle class="cx-map-bar" cx={x + column / 2} cy={FLOOR + 6} r="1.6" />{/if}
    {/if}
    {#if index === playhead}<rect class="cx-map-now" x={x + 1} y={FLOOR + 3} width={column - 2} height="2" />{/if}
    {#if index === selectedStep}<rect class="cx-map-cursor" x={x + 1} y="2" width={column - 2} height={FLOOR + 8} />{/if}
  {/each}
  <line class="cx-map-beat" x1="0" x2={W} y1={FLOOR} y2={FLOOR} />
</svg>
