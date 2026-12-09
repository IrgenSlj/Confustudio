<script lang="ts">
  import { cap, light, paleCap, toneOf, type Track } from './controls';
  import type { SongDocument } from '../document';
  import drumIcon from './design/icons/drum.svg';
  import synthIcon from './design/icons/saw.svg';

  let { track, song, onAudition }: { track: Track; song: SongDocument; onAudition?: () => void } = $props();
  const number = $derived(String(song.tracks.findIndex((lane) => lane.id === track.id) + 1).padStart(2, '0'));
  const tone = $derived(toneOf(track));
</script>

<span class="cf-chip is-compact" class:tone-lead={paleCap(tone)} style:--cf-cap={cap(tone)} style:--cf-led={light(tone)}>
  {#if onAudition}<button type="button" class="cf-chip-cap" aria-label={`Audition track ${track.name}`} title="Audition" onclick={onAudition}>{number}</button>
  {:else}<span class="cf-chip-cap" aria-hidden="true">{number}</span>{/if}
  <span class="cf-chip-text">
    <span class="cf-label label-11 cf-chip-kind"><img src={track.kind === 'drum' ? drumIcon : synthIcon} alt="" width="14" height="14" />{track.kind === 'drum' ? 'Drum' : 'Synth'}</span>
    <strong class="cf-chip-name">{track.name}</strong>
  </span>
</span>
