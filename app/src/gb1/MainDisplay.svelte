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
    <div class="cx-step-dots cx-pattern-score" role="img" aria-label={`Pattern score, ${steps.filter(Boolean).length} active steps`}>
      {#each steps as step, index (index)}
        <i class:is-on={!!step} class:is-cursor={index === selectedStep}></i>
      {/each}
    </div>
  {/if}
</div>
