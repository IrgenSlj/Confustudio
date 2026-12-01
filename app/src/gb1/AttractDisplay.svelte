<script lang="ts">
  import type { Track } from './controls';

  let { tracks, hits, silenced, playing, beat, tip, onWake }: {
    tracks: Track[];
    hits: ReadonlyMap<number, number>;
    silenced: ReadonlySet<number>;
    playing: boolean;
    beat: number;
    tip: string;
    onWake: () => void;
  } = $props();
</script>

<button type="button" class="cx-attract" class:is-playing={playing} onclick={onWake} aria-label="Wake screen" aria-describedby="gb-attract-tip">
  <span class="cx-attract-clock" aria-hidden="true">
    {#each [1, 2, 3, 4] as marker (marker)}<i class:is-beat={playing && beat === marker}></i>{/each}
  </span>
  <span class="cx-attract-band" aria-hidden="true">
    {#each tracks as item, index (item.id)}
      <span class="cx-band-member" class:is-drum={item.kind === 'drum'} class:is-muted={silenced.has(item.id)}
        class:is-hit={playing && hits.has(item.id)} style:--band-index={index}>
        <i></i><b>{item.name}</b>
      </span>
    {/each}
  </span>
  <span id="gb-attract-tip" class="cx-attract-tip">{tip}</span>
  <span class="cx-attract-wake">Tap to return</span>
</button>
