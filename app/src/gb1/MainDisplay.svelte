<script lang="ts">
  import type { Step } from '../document';
  import { light, toneOf, type Track } from './controls';

  let { track, tracks, lane, selectedStep, playing, hits, scope = $bindable() }: {
    track: Track;
    tracks: Track[];
    lane: (Step | null)[];
    selectedStep: number;
    playing: boolean;
    hits: ReadonlyMap<number, number>;
    scope?: HTMLCanvasElement | undefined;
  } = $props();

  const steps = $derived(lane.slice(0, track.length));
  /** Pattern map geometry: one column per step, bars rise from the floor. */
  const W = 320;
  const H = 100;
  const FLOOR = 88;
  const column = $derived(W / Math.max(1, steps.length));
  const summary = $derived(`Pattern map, ${steps.filter(Boolean).length} of ${steps.length} steps on`);
</script>

<div class="cx-main" class:is-playing={playing}>
  {#if playing}
    <div class="gb-scr-wave cx-main-wave">
      <canvas bind:this={scope} aria-label="Instrument output waveform"></canvas>
    </div>
    <div class="cx-track-hits" aria-hidden="true">
      {#each tracks as item, index (item.id)}
        <span class:is-hit={hits.has(item.id)} class:is-selected={item.id === track.id}
          style:--hit-colour={light(toneOf(item))} title={item.name}>{index + 1}</span>
      {/each}
    </div>
  {:else}
    <!-- Stopped: velocity is height, chance is opacity, micro-timing shifts
         the bar, ratchets stack ticks above it, a dot below marks a condition. -->
    <svg class="cx-pattern-map" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" role="img" aria-label={summary}>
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
        {#if index === selectedStep}<rect class="cx-map-cursor" x={x + 1} y="2" width={column - 2} height={FLOOR + 8} />{/if}
      {/each}
      <line class="cx-map-beat" x1="0" x2={W} y1={FLOOR} y2={FLOOR} />
    </svg>
  {/if}
</div>
