<script lang="ts">
  import { cap, light, toneOf, type Track } from './controls';
  import type { SongDocument } from '../document';
  import drumIcon from './design/icons/drum.svg';
  import synthIcon from './design/icons/saw.svg';

  let { track, song }: { track: Track; song: SongDocument } = $props();
  const tone = $derived(toneOf(track, song));
</script>

<span class="cf-chip is-compact" class:tone-lead={tone === 'lead'} style:--cf-cap={cap(tone)} style:--cf-led={light(tone)}>
  <span class="cf-chip-cap" aria-hidden="true">{String(song.tracks.findIndex((lane) => lane.id === track.id) + 1).padStart(2, '0')}</span>
  <span class="cf-chip-text">
    <span class="cf-label label-11 cf-chip-kind"><img src={track.kind === 'drum' ? drumIcon : synthIcon} alt="" width="14" height="14" />{track.kind === 'drum' ? 'Drum' : 'Synth'}</span>
    <strong class="cf-chip-name">{track.name}</strong>
  </span>
</span>
