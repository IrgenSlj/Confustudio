<script lang="ts">
  import type { Step } from '../document';
  import { light, toneOf, type Track } from './controls';

  let { track, tracks, lane, selectedStep, pattern, playing, songMode, heardPattern, position, section, hits, onPattern, scope = $bindable() }: {
    track: Track;
    tracks: Track[];
    lane: (Step | null)[];
    selectedStep: number;
    pattern: number;
    playing: boolean;
    songMode: boolean;
    heardPattern: number | undefined;
    position: { bar: number; beat: number };
    section: number | undefined;
    hits: ReadonlyMap<number, number>;
    onPattern: (pattern: number) => void;
    scope?: HTMLCanvasElement | undefined;
  } = $props();

  const label = (value: number) => `A${String(value + 1).padStart(2, '0')}`;
  const steps = $derived(lane.slice(0, track.length));
  const queued = $derived(playing && !songMode && heardPattern !== undefined && heardPattern !== pattern);
</script>

<div class="cx-main" class:is-playing={playing}>
  <div class="cx-main-head">
    <span class="cx-position" role="group" aria-label="Transport position">
      <span class="cx-position-label">Bar · Beat</span>
      <strong>{position.bar}.{position.beat}</strong>
    </span>
    <div class="gb-live-pattern" role="group" aria-label="Pattern being edited">
      <button type="button" aria-label="Previous pattern" onclick={() => onPattern(pattern - 1)}>‹</button>
      <span class="value-13" aria-label={`Pattern ${pattern + 1}`}>{label(pattern)}</span>
      <button type="button" aria-label="Next pattern" onclick={() => onPattern(pattern + 1)}>›</button>
    </div>
  </div>
  {#if playing}
    <div class="cx-main-playback" role="group" aria-label="Playback">
      {#if section !== undefined}<span>Section {section + 1}</span>{/if}
      {#if heardPattern !== undefined}<span>Playing {label(heardPattern)}</span>{/if}
      {#if queued}<span>Queued {label(pattern)}</span>{/if}
    </div>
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
