<script lang="ts">
  import { cap, light, toneOf, type Track } from './controls';
  import type { SongDocument } from '../document';
  import drumIcon from './design/icons/drum.svg';
  import synthIcon from './design/icons/saw.svg';
  import plusIcon from './design/icons/plus.svg';

  let { song, track, muted, solo, levels, busy, columns, onScroll, rail = $bindable(), onSelect, onMute, onMove, onAdd, onReturns, onMaster }: {
    song: SongDocument;
    track: Track | undefined;
    muted: Set<number>;
    solo: Set<number>;
    levels: Record<number, number>;
    busy: boolean;
    /** Key width, shared with the mixer strips above so they line up. */
    columns: { width: number; gap: number };
    onScroll: (left: number) => void;
    /** The scrolling key rail, so the mixer can keep it in step. */
    rail?: HTMLDivElement | undefined;
    onSelect: (id: number) => void;
    onMute: (lane: Track, immediate: boolean) => void;
    onMove: (id: number, index: number) => void;
    onAdd: (trigger: HTMLButtonElement) => void;
    onReturns: (bus: 'Delay' | 'Reverb') => void;
    onMaster: (trigger: HTMLButtonElement) => void;
  } = $props();

  const HOLD_MS = 380;
  const DOUBLE_MS = 320;
  let press: { id: number; pointer: number; x: number; timer: ReturnType<typeof setTimeout> } | null = null;
  let drag = $state<{ id: number; pointer: number; x: number; dx: number; target: number; centres: number[] } | null>(null);
  let lastTap = { id: -1, at: 0 };

  function down(event: PointerEvent, lane: Track) {
    if (event.button !== 0) return;
    const pointer = event.pointerId;
    const x = event.clientX;
    const element = event.currentTarget as HTMLElement;
    clearTimeout(press?.timer);
    press = {
      id: lane.id, pointer, x,
      timer: setTimeout(() => {
        if (busy || song.tracks.length < 2) return;
        element.setPointerCapture(pointer);
        // Measured once: the drop gap moves the keys while dragging.
        const centres = [...(rail?.querySelectorAll<HTMLElement>('[data-lane]') ?? [])]
          .filter((key) => Number(key.dataset.lane) !== lane.id)
          .map((key) => { const box = key.getBoundingClientRect(); return box.left + box.width / 2; });
        drag = { id: lane.id, pointer, x, dx: 0, target: song.tracks.indexOf(lane), centres };
        press = null;
      }, HOLD_MS),
    };
  }

  function move(event: PointerEvent) {
    if (press?.pointer === event.pointerId && Math.abs(event.clientX - press.x) > 8) {
      // A swipe scrolls the strip instead of becoming a hold.
      clearTimeout(press.timer);
      press = null;
    }
    if (!drag || drag.pointer !== event.pointerId || !rail) return;
    drag.dx = event.clientX - drag.x;
    drag.target = drag.centres.filter((centre) => centre < event.clientX).length;
  }

  function up(event: PointerEvent, lane: Track) {
    if (drag?.pointer === event.pointerId) {
      const { id, target } = drag;
      drag = null;
      if (target !== song.tracks.findIndex((candidate) => candidate.id === id)) onMove(id, target);
      return;
    }
    if (press?.pointer !== event.pointerId) return;
    clearTimeout(press.timer);
    press = null;
    const now = event.timeStamp;
    if (lastTap.id === lane.id && now - lastTap.at < DOUBLE_MS) {
      lastTap = { id: -1, at: 0 };
      onMute(lane, event.shiftKey);
    } else {
      lastTap = { id: lane.id, at: now };
      onSelect(lane.id);
    }
  }

  function cancel() {
    clearTimeout(press?.timer);
    press = null;
    drag = null;
  }

  function keyboard(event: KeyboardEvent, lane: Track, index: number) {
    const key = event.key;
    if (key === 'Enter' || key === ' ') { event.preventDefault(); onSelect(lane.id); return; }
    if (key.toLowerCase() === 'm') { event.preventDefault(); event.stopPropagation(); onMute(lane, event.shiftKey); return; }
    const step = key === 'ArrowLeft' ? -1 : key === 'ArrowRight' ? 1 : 0;
    if (!step) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.altKey) {
      if (busy) return;
      refocus = lane.id;
      onMove(lane.id, Math.max(0, Math.min(song.tracks.length - 1, index + step)));
      return;
    }
    refocus = null;
    const next = song.tracks[index + step];
    if (!next) return;
    onSelect(next.id);
    rail?.querySelector<HTMLElement>(`[data-lane="${next.id}"]`)?.focus();
  }

  // Keep the current track in view by scrolling the strip only, never the page.
  $effect(() => {
    const id = track?.id;
    const element = rail;
    if (!element || id === undefined) return;
    const key = element.querySelector<HTMLElement>(`[data-lane="${id}"]`);
    if (!key) return;
    const start = key.offsetLeft - element.offsetLeft;
    const end = start + key.offsetWidth;
    if (start < element.scrollLeft) element.scrollLeft = start - 8;
    else if (end > element.scrollLeft + element.clientWidth) element.scrollLeft = end - element.clientWidth + 8;
  });

  // Moving a focused key re-inserts it, which drops focus; put it back.
  let refocus: number | null = null;
  $effect(() => {
    void song.tracks;
    if (refocus === null) return;
    rail?.querySelector<HTMLElement>(`[data-lane="${refocus}"]`)?.focus();
  });
</script>

<section class="cx-strip" aria-label="Tracks" style:--col={`${columns.width}px`} style:--col-gap={`${columns.gap}px`}>
  <div class="cx-strip-rail" bind:this={rail} onscroll={() => { if (rail) onScroll(rail.scrollLeft); }}>
    {#each song.tracks as lane, index (lane.id)}
      {@const tone = toneOf(lane)}
      {@const off = muted.has(lane.id) || (solo.size > 0 && !solo.has(lane.id))}
      {@const dragging = drag?.id === lane.id}
      <button type="button" class="cx-tkey" data-lane={lane.id}
        class:is-current={track?.id === lane.id} class:is-off={off} class:is-dragging={dragging}
        class:is-gap-before={!!drag && !dragging && drag.target === index - (song.tracks.findIndex((l) => l.id === drag?.id) < index ? 1 : 0)}
        style:--cf-cap={cap(tone)} style:--cf-led={light(tone)} style:--level={levels[lane.instrument] ?? 0}
        style:--dx={dragging ? `${drag?.dx ?? 0}px` : '0px'}
        aria-pressed={track?.id === lane.id}
        aria-label={lane.name} title={`${lane.name}${off ? ' (muted)' : ''}: tap to select, double tap to mute, hold to move`}
        onpointerdown={(event) => down(event, lane)} onpointermove={move}
        onpointerup={(event) => up(event, lane)} onpointercancel={cancel} onlostpointercapture={() => { if (drag) cancel(); }}
        oncontextmenu={(event) => event.preventDefault()} onkeydown={(event) => keyboard(event, lane, index)}>
        <span class="cx-tkey-led" aria-hidden="true"></span>
        <span class="cx-tkey-num value-11">{String(index + 1).padStart(2, '0')}
          <img src={lane.kind === 'drum' ? drumIcon : synthIcon} alt="" width="12" height="12" draggable="false" /></span>
        <span class="cx-tkey-name label-11">{lane.name}</span>
      </button>
    {/each}
    <button type="button" class="cx-tkey is-add" aria-label="Add track" disabled={busy} onclick={(event) => onAdd(event.currentTarget)}>
      <img src={plusIcon} alt="" width="18" height="18" />
    </button>
  </div>
  <div class="cx-strip-pinned" role="group" aria-label="Sends and master">
    <button type="button" class="cx-tkey is-bus" onclick={() => onReturns('Delay')} aria-label="Delay return"><span class="cx-tkey-num value-11">A</span><span class="cx-tkey-name label-11">Delay</span></button>
    <button type="button" class="cx-tkey is-bus" onclick={() => onReturns('Reverb')} aria-label="Reverb return"><span class="cx-tkey-num value-11">B</span><span class="cx-tkey-name label-11">Rev</span></button>
    <button type="button" class="cx-tkey is-master" onclick={(event) => onMaster(event.currentTarget)} aria-label="Master chain"><span class="cx-tkey-num value-11">MST</span><span class="cx-tkey-name label-11">Main</span></button>
  </div>
</section>
