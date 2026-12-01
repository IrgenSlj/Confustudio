<script lang="ts">
  import Control from './Control.svelte';
  import { cap, light, mixerControl, paramControl, toneOf, type ControlModel, type Track } from './controls';
  import type { BlocksWorkspace } from '../blocks/workspace';
  import type { SongDocument } from '../document';
  import drumIcon from './design/icons/drum.svg';
  import synthIcon from './design/icons/saw.svg';
  import plusIcon from './design/icons/plus.svg';

  let { workspace, song, track, phone, keysOnly = false, levels, muted, solo, reduced, onSelect, onTrigger, onMute, onSolo, onAdd, onRename, onDelete, onMaster, onChange, onActive }: {
    workspace: BlocksWorkspace;
    song: SongDocument;
    track: Track | undefined;
    phone: boolean;
    keysOnly?: boolean;
    levels: Record<number, number>;
    muted: Set<number>;
    solo: Set<number>;
    reduced: boolean;
    onSelect: (id: number) => void;
    onTrigger?: (id: number) => void;
    onMute: (lane: Track, immediate: boolean) => void;
    onSolo: (lane: Track, immediate: boolean) => void;
    onAdd: () => void;
    onRename: () => void;
    onDelete: () => void;
    onMaster: () => void;
    onChange: (control: ControlModel, value: number | null) => void;
    onActive: (control: ControlModel, held: boolean) => void;
  } = $props();

  let rail = $state<HTMLDivElement>();
  let left = $state(false);
  let right = $state(false);
  let hidden = $state(0);
  let off = $state<'left' | 'right' | null>(null);
  const masterId = $derived(song.routing.master.at(-1)?.id ?? song.routing.limiter);
  const master = $derived(paramControl(workspace, song.routing.limiter, 'confu.master', 'gain', 'Master', 'ink', 'Master Fader'));
  const columns = $derived(song.tracks.map((lane) => {
    const voice = song.routing.voices.find((candidate) => candidate.instrument.id === lane.instrument)!;
    const siblings = song.tracks.filter((candidate) => candidate.instrument === lane.instrument);
    const shared = siblings.length > 1;
    const lead = siblings[0]?.id === lane.id;
    const name = shared ? 'Kit Fader' : `${lane.name} Fader`;
    const control = keysOnly ? null : mixerControl(workspace, song, voice.channel, 'gain', shared ? 'Kit' : 'Level', toneOf(lane, song), name);
    return { lane, shared, lead, control, tone: toneOf(lane, song) };
  }));

  function bounds() {
    if (!rail) return;
    const frame = rail.getBoundingClientRect();
    left = rail.scrollLeft > 2;
    right = rail.scrollLeft + rail.clientWidth < rail.scrollWidth - 2;
    let hiddenCount = 0;
    let offscreen: 'left' | 'right' | null = null;
    for (const column of rail.querySelectorAll<HTMLElement>('[data-track]')) {
      const box = column.getBoundingClientRect();
      const direction = box.left < frame.left - 2 ? 'left' : box.right > frame.right + 2 ? 'right' : null;
      if (direction) hiddenCount++;
      if (Number(column.dataset.track) === track?.id) offscreen = direction;
    }
    hidden = hiddenCount;
    off = offscreen;
  }

  function reveal(behavior: ScrollBehavior = 'instant') {
    const selected = rail?.querySelector<HTMLElement>('[data-selected]');
    if (!rail || !selected) return;
    const gap = Math.min(28, (rail.clientWidth - selected.offsetWidth) / 2);
    const start = selected.offsetLeft;
    const end = start + selected.offsetWidth;
    const scroll = rail.scrollLeft;
    if (start - gap < scroll) rail.scrollTo({ left: start - gap, behavior });
    else if (end + gap > scroll + rail.clientWidth) rail.scrollTo({ left: end + gap - rail.clientWidth, behavior });
    bounds();
  }

  $effect(() => {
    const element = rail;
    const selected = track?.id;
    const total = song.tracks.length;
    if (!element || selected === undefined || total === 0) return;
    const observer = new ResizeObserver(() => reveal());
    observer.observe(element);
    reveal();
    return () => observer.disconnect();
  });

  function navigate(event: KeyboardEvent, index: number, lane: Track) {
    const key = event.key.toLowerCase();
    const target = key === 'arrowleft' ? index - 1 : key === 'arrowright' ? index + 1
      : key === 'home' ? 0 : key === 'end' ? song.tracks.length - 1 : null;
    if (target === null && !['m', 's', 'f2', 'delete'].includes(key)) return;
    event.preventDefault();
    event.stopPropagation();
    if (target !== null) {
      const id = song.tracks[Math.max(0, Math.min(song.tracks.length - 1, target))]?.id;
      if (id !== undefined) {
        onSelect(id);
        rail?.querySelector<HTMLButtonElement>(`[data-track="${id}"] .cf-tkey`)?.focus({ preventScroll: true });
      }
    } else if (key === 'm') onMute(lane, event.shiftKey);
    else if (key === 's') onSolo(lane, event.shiftKey);
    else {
      onSelect(lane.id);
      if (key === 'f2') onRename();
      else onDelete();
    }
  }
</script>

{#snippet meter(value: number, name: string)}
  <div class="gb-track-meter" role="meter" aria-label={name} aria-valuemin={0} aria-valuemax={1} aria-valuenow={value}>
    {#each Array(12) as _, i (i)}<i class:is-on={12 - i <= value * 12} class:is-hot={i < 3}></i>{/each}
  </div>
{/snippet}

<section class="gb-track-bay" class:gb-track-bay-keys={keysOnly} aria-label={keysOnly ? 'Tracks' : 'Tracks and mixer'}>
  {#if !keysOnly}
  <header class="gb-track-toolbar">
    <span class="cf-label label-11">Tracks <span class="value-11">{String(song.tracks.length).padStart(2, '0')}</span></span>
    <button class="gb-text-key cf-pending-zone" type="button" disabled title="Group buses are proposed">Group</button>
  </header>
  {/if}
  <div class="cf-tracks" class:is-compact={phone}>
    <div class="cf-tracks-rail">
      <div class="gb-track-scroll" bind:this={rail} onscroll={bounds}>
        {#each columns as { lane, shared, lead, control, tone }, index (lane.id)}
          {@const active = track?.id === lane.id}
          {@const silenced = solo.size > 0 && !solo.has(lane.id)}
          <div class="gb-track-column" class:is-selected={active} class:is-muted={muted.has(lane.id) || silenced} data-track={lane.id} data-selected={active ? '' : undefined} style:--cf-led={light(tone)}>
            {#if control}
            <div class="gb-track-mix" class:is-muted={muted.has(lane.id)} class:is-silenced={silenced}>
              <div class="gb-strip-main">
                {#if lead}
                  <Control {control} {phone} fader compact onChange={(value) => onChange(control, value)} onActive={(held) => onActive(control, held)} />
                  {@render meter(levels[lane.instrument] ?? 0, shared ? 'Drum kit level' : `${lane.name} level`)}
                {:else}
                  <span class="gb-shared-strip" title="This lane shares the kit fader and meter">KIT</span>
                {/if}
              </div>
              <div class="gb-ms">
                <button type="button" aria-label={`Mute ${lane.name}`} aria-pressed={muted.has(lane.id)} onclick={(event) => onMute(lane, event.shiftKey)}>M</button>
                <button type="button" aria-label={`Solo ${lane.name}`} aria-pressed={solo.has(lane.id)} onclick={(event) => onSolo(lane, event.shiftKey)}>S</button>
              </div>
            </div>
            {/if}
            <button type="button" class="cf-tkey gb-track-key" aria-label={lane.name} aria-pressed={active} class:is-selected={active}
              style:--cf-cap={cap(tone)} onclick={() => (onTrigger ?? onSelect)(lane.id)} ondblclick={onRename} onkeydown={(event) => navigate(event, index, lane)}>
              <span class="cf-tkey-led" aria-hidden="true"></span>
              <span>{String(index + 1).padStart(2, '0')} <img src={lane.kind === 'drum' ? drumIcon : synthIcon} alt="" width="13" height="13" /></span>
            </button>
            <span class="gb-track-name cf-label label-11" title={lane.name}>{lane.name}</span>
          </div>
        {/each}
        {#if !keysOnly}<button class="cf-board-slot is-add gb-add-track" type="button" onclick={onAdd}><img src={plusIcon} alt="" width="22" height="22" /> Add track</button>{/if}
      </div>
      {#if left}<button type="button" class="cf-tracks-edge is-left" aria-label="Scroll tracks left" onclick={() => rail?.scrollBy({ left: -rail.clientWidth * .8, behavior: reduced ? 'instant' : 'smooth' })}>‹</button>{/if}
      {#if right}<button type="button" class="cf-tracks-edge is-right" aria-label="Scroll tracks right" onclick={() => rail?.scrollBy({ left: rail.clientWidth * .8, behavior: reduced ? 'instant' : 'smooth' })}>›</button>{/if}
      {#if hidden}<span class="cf-tracks-more value-11" aria-label={`${hidden} tracks outside the view`}>+{hidden}</span>{/if}
      {#if off && track}<button type="button" class={`cf-tracks-off is-${off}`} style:--cf-led={light(toneOf(track, song))}
        onclick={() => reveal(reduced ? 'instant' : 'smooth')}>{off === 'left' ? '‹ ' : ''}{track.name}{off === 'right' ? ' ›' : ''}</button>{/if}
    </div>
    {#if !keysOnly}<div class="cf-tracks-pinned gb-master-strip">
      <div class="gb-track-column">
        <div class="gb-strip-main">
          <Control control={master} {phone} fader compact onChange={(value) => onChange(master, value)} onActive={(held) => onActive(master, held)} />
          {@render meter(levels[masterId] ?? 0, 'Output level')}
        </div>
        <button type="button" class="gb-master-key" onclick={onMaster} aria-label="Master pedalboard"><span>MST</span> MAIN</button>
      </div>
    </div>{/if}
  </div>
</section>
