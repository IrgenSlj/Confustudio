<script lang="ts">
  import { letterOf, returnName } from './returns';
  import type { ChainTarget } from './Pedalboard.svelte';
  import { cap, light, toneOf, type Track } from './controls';
  import { type BlockId, type Group, type SongDocument } from '../document';
  import { BUS_NAMES, segments } from './groups';
  import drumIcon from './design/icons/drum.svg';
  import synthIcon from './design/icons/saw.svg';
  import plusIcon from './design/icons/plus.svg';

  let { song, track, chain = 'voice', mainsFolded = false, foldable = false, onParty, muted, solo, levels, busy, columns, folded, onScroll, rail = $bindable(), onSelect, onMute, onMove, onAdd, onReturns, returnSend = 0, onMaster, onGroup, onGroupKey, onMoveGroup, onFold, onUngroup }: {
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
    /** A return channel's key (send 0..7 is A..H). */
    onReturns: (send: number) => void;
    /** The current return, lit when `chain` is 'return'. */
    returnSend?: number;
    onMaster: (trigger: HTMLButtonElement) => void;
    /** Whose effects the FX key opens: the master and group keys light when theirs. */
    chain?: ChainTarget;
    /** The returns and main fold to MST, here and in the mixer. */
    mainsFolded?: boolean;
    /** In the mixer a tap on MST also opens or folds the returns. */
    foldable?: boolean;
    /** Holding MST: the party. */
    onParty: () => void;
    /** Group these tracks. */
    onGroup: (tracks: BlockId[]) => void;
    /** Move a group by this many places (each past a track or a whole group). */
    onMoveGroup: (group: BlockId, steps: number) => void;
    onUngroup: (group: BlockId) => void;
    /** A group's own key: tap opens its effects, double tap mutes its tracks. */
    onGroupKey: (group: Group, gesture: 'tap' | 'double', trigger: HTMLButtonElement, immediate: boolean) => void;
    /** Groups shown folded to their own key (a view setting, not the song). */
    folded: ReadonlySet<BlockId>;
    onFold: (group: BlockId) => void;
  } = $props();

  const runs = $derived(segments(song, folded));
  /** The returns fold behind MST (a view setting). */
  /** Tracks picked for grouping: ⇧-click picks the range
   * from the current track, Ctrl/⌘-click adds or removes one, and on touch
   * hold one key and tap others. The current track joins the pick. */
  let picked = $state(new Set<BlockId>());
  const pick = $derived(picked.size ? [...song.tracks.filter((lane) => picked.has(lane.id) || lane.id === track?.id)].map((lane) => lane.id) : []);
  function toggle(id: BlockId) {
    const next = new Set(picked);
    if (next.has(id)) next.delete(id); else next.add(id);
    picked = next;
  }
  function group() {
    if (!pick.length || busy) return;
    onGroup(pick);
    picked = new Set();
  }
  let groupTap = { id: -1, at: 0 };
  function tapGroup(event: MouseEvent, group: Group) {
    const button = event.currentTarget as HTMLButtonElement;
    const now = event.timeStamp;
    if (groupTap.id === group.strip.id && now - groupTap.at < DOUBLE_MS) {
      groupTap = { id: -1, at: 0 };
      onGroupKey(group, 'double', button, event.shiftKey);
    } else {
      groupTap = { id: group.strip.id, at: now };
      onGroupKey(group, 'tap', button, false);
    }
  }

  /** Delete asks once: CANCEL takes the place of the first click. */
  let deleting = $state<BlockId | null>(null);

  const HOLD_MS = 380;
  const PARTY_MS = 700;
  const DOUBLE_MS = 320;
  /** A hold on a key or a group key: a short hold drags it, a swipe scrolls instead. */
  let press: { id: number; pointer: number; x: number; timer: ReturnType<typeof setTimeout> } | null = null;
  let lastTap = { id: -1, at: 0 };
  let chord = $state(false);
  /** Set when a hold took over a press, so the click that follows does nothing. */
  let swallowClick = false;

  /** A drag sorts the rail's units: track keys (`lane`), or whole groups and
   * loose keys (`group`). Measured once in the rail's own pixels (the device
   * may be drawn scaled, the rail may scroll while dragging). */
  type Sort = { kind: 'lane' | 'group'; id: number; pointer: number; scale: number; start: number; x: number;
    dx: number; lefts: number[]; widths: number[]; ids: string[]; from: number; to: number };
  let drag = $state<Sort | null>(null);

  function railX(clientX: number, scale: number) {
    const box = rail!.getBoundingClientRect();
    return (clientX - box.left) / scale + rail!.scrollLeft;
  }
  function begin(kind: Sort['kind'], id: number, element: HTMLElement, pointer: number, clientX: number) {
    const strip = rail;
    if (!strip || busy) return;
    element.setPointerCapture(pointer);
    const scale = strip.getBoundingClientRect().width / (strip.offsetWidth || 1) || 1;
    const units = kind === 'lane'
      ? [...strip.querySelectorAll<HTMLElement>('[data-lane]')]
      : [...strip.children].filter((child): child is HTMLElement => child instanceof HTMLElement && (child.matches('.cx-group') || child.matches('[data-lane]')));
    const rails = strip.getBoundingClientRect();
    const boxes = units.map((unit) => unit.getBoundingClientRect());
    // Track keys and groups keep separate ids: `l` and `g` keep them apart.
    const ids = units.map((unit) => unit.dataset.lane ? `l${unit.dataset.lane}` : `g${unit.dataset.unit}`);
    const from = units.findIndex((unit) => unit === element || unit.contains(element));
    if (from < 0) return;
    drag = { kind, id, pointer, scale, start: railX(clientX, scale), x: clientX, dx: 0, ids, from, to: from,
      lefts: boxes.map((box) => (box.left - rails.left) / scale + strip.scrollLeft), widths: boxes.map((box) => box.width / scale) };
    swallowClick = true;
    scrollLoop();
  }
  /** Where the dragged unit lands: past every unit whose middle it crossed. */
  function follow(clientX: number) {
    if (!drag || !rail) return;
    drag.x = clientX;
    drag.dx = railX(clientX, drag.scale) - drag.start;
    const { lefts, widths, from } = drag;
    const left = lefts[from]! + drag.dx;
    const right = left + widths[from]!;
    let to = from;
    for (let j = from + 1; j < lefts.length && lefts[j]! + widths[j]! / 2 < right; j++) to = j;
    for (let j = from - 1; j >= 0 && lefts[j]! + widths[j]! / 2 > left; j--) to = j;
    drag.to = to;
  }
  /** How far a unit slides aside to open the dragged unit's place. */
  function shiftOf(j: number) {
    if (!drag || chord || j === drag.from) return 0;
    const { lefts, widths, from, to } = drag;
    const room = (lefts[from + 1] ?? lefts[from]! + widths[from]! + columns.gap) - lefts[from]!;
    const back = from > 0 ? lefts[from]! - lefts[from - 1]! - widths[from - 1]! + widths[from]! : room;
    if (to > from && j > from && j <= to) return drag.kind === 'lane' ? lefts[j - 1]! - lefts[j]! : -room;
    if (to < from && j >= to && j < from) return drag.kind === 'lane' ? lefts[j + 1]! - lefts[j]! : back;
    return 0;
  }
  const shifts = $derived.by(() => {
    const map = new Map<string, number>();
    if (drag) drag.ids.forEach((id, j) => { const shift = shiftOf(j); if (shift) map.set(id, shift); });
    return map;
  });
  /** Near either end of the rail, the rail scrolls under the held key. */
  function scrollLoop() {
    const step = () => {
      if (!drag || !rail) return;
      const box = rail.getBoundingClientRect();
      const edge = 40 * drag.scale;
      const speed = drag.x < box.left + edge ? -(box.left + edge - drag.x) : drag.x > box.right - edge ? drag.x - (box.right - edge) : 0;
      if (speed) { rail.scrollLeft += Math.max(-14, Math.min(14, speed / 3)); follow(drag.x); }
      requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  }
  function finish(commit: boolean) {
    const done = drag;
    drag = null;
    if (!done || !commit || chord || done.to === done.from) return;
    if (done.kind === 'group') { onMoveGroup(done.id, done.to - done.from); return; }
    // Visible keys only (a folded group hides its tracks): land next to the
    // key the drop is beside, counted in the whole song.
    const rest = song.tracks.filter((lane) => lane.id !== done.id).map((lane) => lane.id);
    const others = done.ids.filter((id) => id !== `l${done.id}`).map((id) => Number(id.slice(1)));
    const slot = done.to > done.from ? done.to - 1 : done.to;
    const index = done.to > done.from ? rest.indexOf(others[slot]!) + 1 : rest.indexOf(others[slot]!);
    if (index >= 0) onMove(done.id, index);
  }

  function hold(event: PointerEvent, id: number, then: (element: HTMLElement) => void, ms = HOLD_MS) {
    const element = event.currentTarget as HTMLElement;
    clearTimeout(press?.timer);
    swallowClick = false;
    press = { id, pointer: event.pointerId, x: event.clientX, timer: setTimeout(() => { press = null; then(element); }, ms) };
  }

  function down(event: PointerEvent, lane: Track) {
    if (event.button !== 0) return;
    if (drag?.kind === 'lane' && drag.pointer !== event.pointerId && Math.abs(drag.dx) < 8) {
      // A key held still, another tapped: pick both for a group.
      picked = new Set([...picked, drag.id]);
      toggle(lane.id);
      chord = true;
      return;
    }
    const { pointerId, clientX } = event;
    hold(event, lane.id, (element) => { if (song.tracks.length > 1) begin('lane', lane.id, element, pointerId, clientX); });
  }

  function move(event: PointerEvent) {
    if (press?.pointer === event.pointerId && Math.abs(event.clientX - press.x) > 8) {
      // A swipe scrolls the strip instead of becoming a hold.
      clearTimeout(press.timer);
      press = null;
    }
    if (drag?.pointer === event.pointerId) follow(event.clientX);
  }

  function up(event: PointerEvent, lane: Track) {
    if (drag?.pointer === event.pointerId) {
      finish(true);
      chord = false;
      return;
    }
    if (press?.pointer !== event.pointerId) return;
    clearTimeout(press.timer);
    press = null;
    if (event.metaKey || event.ctrlKey) {
      toggle(lane.id);
      return;
    }
    if (event.shiftKey) {
      const from = song.tracks.findIndex((candidate) => candidate.id === track?.id);
      const to = song.tracks.indexOf(lane);
      if (from >= 0 && to >= 0) {
        const [a, b] = from < to ? [from, to] : [to, from];
        picked = new Set([...picked, ...song.tracks.slice(a, b + 1).map((candidate) => candidate.id)]);
        return;
      }
    }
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
    chord = false;
  }
  /** Group keys and the master key: a tap is a click; a hold drags the group or throws the party. */
  function groupDown(event: PointerEvent, group: Group) {
    if (event.button !== 0) return;
    const { pointerId, clientX } = event;
    hold(event, group.strip.id, (element) => begin('group', group.strip.id, element, pointerId, clientX));
  }
  function release(event: PointerEvent) {
    if (drag?.pointer === event.pointerId) { finish(true); return; }
    if (press?.pointer === event.pointerId) { clearTimeout(press.timer); press = null; }
  }
  function clicked() {
    if (!swallowClick) return true;
    swallowClick = false;
    return false;
  }
  function groupKeyboard(event: KeyboardEvent, id: BlockId) {
    const step = event.altKey ? (event.key === 'ArrowLeft' ? -1 : event.key === 'ArrowRight' ? 1 : 0) : 0;
    if (!step || busy) return;
    event.preventDefault();
    event.stopPropagation();
    onMoveGroup(id, step);
  }
  // Once a key is held, a touch slide drags it instead of scrolling anything.
  $effect(() => {
    const element = rail;
    if (!element) return;
    const stop = (event: TouchEvent) => { if (drag && event.cancelable) event.preventDefault(); };
    element.addEventListener('touchmove', stop, { passive: false });
    return () => element.removeEventListener('touchmove', stop);
  });

  function keyboard(event: KeyboardEvent, lane: Track, index: number) {
    const key = event.key;
    if (key === 'Escape' && picked.size) { event.preventDefault(); picked = new Set(); return; }
    if (key.toLowerCase() === 'g' && (event.metaKey || event.ctrlKey) && !event.shiftKey) {
      event.preventDefault();
      event.stopPropagation();
      if (!busy) { onGroup(pick.length ? pick : [lane.id]); picked = new Set(); }
      return;
    }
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
  // Keyed on the id alone: every edit makes a new `track` object, and
  // measuring the strip on each knob step forced a layout per frame.
  const currentId = $derived(track?.id);
  $effect(() => {
    const id = currentId;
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

{#snippet key(lane: Track, index: number)}
  {@const tone = toneOf(lane)}
  {@const off = muted.has(lane.id) || (solo.size > 0 && !solo.has(lane.id))}
  {@const dragging = drag?.kind === 'lane' && drag.id === lane.id}
  <button type="button" class="cx-tkey" data-lane={lane.id}
    class:is-current={chain === 'voice' && track?.id === lane.id} class:is-off={off} class:is-dragging={dragging} class:is-picked={pick.includes(lane.id)}
    style:--cf-cap={cap(tone)} style:--cf-led={light(tone)}
    style:--dx={dragging && !chord ? `${drag?.dx ?? 0}px` : '0px'} style:--kshift={`${shifts.get(`l${lane.id}`) ?? 0}px`}
    aria-pressed={track?.id === lane.id}
    aria-label={lane.name} title={`${lane.name}${off ? ' (muted)' : ''}: tap to select, double tap to mute, hold to move; ⇧-click picks a range, Ctrl/⌘-click adds one (touch: hold and tap others)`}
    onpointerdown={(event) => down(event, lane)} onpointermove={move}
    onpointerup={(event) => up(event, lane)} onpointercancel={cancel} onlostpointercapture={() => { if (drag) cancel(); }}
    oncontextmenu={(event) => event.preventDefault()} onkeydown={(event) => keyboard(event, lane, index)}>
    <span class="cx-tkey-led" aria-hidden="true" style:--level={levels[lane.instrument] ?? 0}></span>
    <span class="cx-tkey-num value-11">{String(index + 1).padStart(2, '0')}
      <img src={lane.kind === 'drum' ? drumIcon : synthIcon} alt="" width="12" height="12" draggable="false" /></span>
    <span class="cx-tkey-name label-11">{lane.name}</span>
  </button>
{/snippet}

{#snippet groupKey(group: Group, bus: number, lanes: Track[])}
  {@const off = lanes.length > 0 && lanes.every((lane) => muted.has(lane.id))}
  {@const shut = folded.has(group.strip.id)}
  <div class="cx-group-key" class:is-folded={shut}>
    <button type="button" class="cx-tkey is-group-key" class:is-off={off} data-group={group.strip.id}
      class:is-current={chain === 'group' && lanes.some((lane) => lane.id === track?.id)} aria-pressed={chain === 'group' && lanes.some((lane) => lane.id === track?.id)}
      aria-label={`${group.name} group, bus ${BUS_NAMES[bus]}`} title={`${group.name}: tap to pick its effects for the FX key, double tap to mute its tracks, hold and drag to move the group (Alt+arrows)`}
      style:touch-action="pan-x" onpointerdown={(event) => groupDown(event, group)} onpointermove={move} onpointerup={release} onpointercancel={cancel}
      onlostpointercapture={() => { if (drag) cancel(); }} oncontextmenu={(event) => event.preventDefault()}
      onkeydown={(event) => groupKeyboard(event, group.strip.id)} onclick={(event) => { if (clicked()) tapGroup(event, group); }}>
      <span class="cx-tkey-led" aria-hidden="true" style:--level={levels[group.strip.id] ?? 0}></span>
      <span class="cx-tkey-num value-11">GRP {BUS_NAMES[bus]}{#if shut} · {lanes.length}{/if}</span>
      <span class="cx-tkey-name label-11">{group.name}</span>
    </button>
  </div>
{/snippet}

{#snippet groupBar(group: Group)}
  {@const shut = folded.has(group.strip.id)}
  {@const id = group.strip.id}
  <!-- The group's black bar floats under its keys: open, it only folds the
       group; folded, it also ungroups (the tracks stay). Hold the group key to move it. -->
  <div class="cx-group-bar" class:is-folded={shut} role="toolbar" aria-label={`${group.name} group keys`}>
    {#if deleting === id}
      <button type="button" class="is-cancel" aria-label="Cancel" onclick={() => { deleting = null; }}>Cancel</button>
      <button type="button" class="is-delete" disabled={busy} aria-label={`Ungroup ${group.name}`}
        onclick={() => { deleting = null; onUngroup(id); }}>Ungroup</button>
    {:else}
      <button type="button" aria-expanded={!shut} aria-label={`${shut ? 'Unfold' : 'Fold'} ${group.name}`}
        title={shut ? 'Show the group\'s tracks' : 'Fold the group to its own key'} onclick={() => onFold(id)}>{shut ? '▸' : '◂'}</button>
      {#if shut}
        <button type="button" class="is-x" disabled={busy} aria-label={`Delete ${group.name}`} title="Ungroup: the tracks stay, the group bus goes (undoable)"
          onclick={() => { deleting = id; }}>×</button>
      {/if}
    {/if}
  </div>
{/snippet}

<section class="cx-strip" aria-label="Tracks" style:--col={`${columns.width}px`} style:--col-gap={`${columns.gap}px`}>
  <div class="cx-strip-rail" class:is-sorting={!!drag} data-wheel-x bind:this={rail} onscroll={() => { if (rail) onScroll(rail.scrollLeft); }}>
    {#each runs as run, r (run.group ? `g${run.group.strip.id}` : `t${run.columns[0]?.kind === 'track' ? run.columns[0].lane.id : r}`)}
      {#if run.group}
        {@const moving = drag?.kind === 'group' && drag.id === run.group.strip.id}
        <div class="cx-group" class:is-moving={moving} role="group" aria-label={`${run.group.name} group`} data-unit={run.group.strip.id}
          style:--dx={moving ? `${drag?.dx ?? 0}px` : undefined} style:--gshift={drag ? `${shifts.get(`g${run.group.strip.id}`) ?? 0}px` : undefined}>
          <div class="cx-group-keys">
            {#each run.columns as column (column.kind === 'group' ? `h${column.group.strip.id}` : column.lane.id)}
              {#if column.kind === 'group'}{@render groupKey(column.group, column.bus, column.members)}{:else}{@render key(column.lane, column.index)}{/if}
            {/each}
          </div>
          {@render groupBar(run.group)}
        </div>
      {:else}
        {#each run.columns as column (column.kind === 'group' ? `h${column.group.strip.id}` : column.lane.id)}
          {#if column.kind === 'track'}{@render key(column.lane, column.index)}{/if}
        {/each}
      {/if}
    {/each}
    <button type="button" class="cx-tkey is-add" aria-label="Add track" disabled={busy} onclick={(event) => onAdd(event.currentTarget)}>
      <img src={plusIcon} alt="" width="18" height="18" />
    </button>
  </div>
  <div class="cx-strip-pinned" role="group" aria-label="Sends and master">
    {#if pick.length}
      <button type="button" class="cx-tkey is-group-action" disabled={busy || (song.routing.groups?.length ?? 0) >= 4}
        aria-label={`Group ${pick.length} track${pick.length === 1 ? '' : 's'}`} title="Group the picked tracks (⌘G); Esc clears the pick"
        onclick={group}><span class="cx-tkey-num value-11">⌘G</span><span class="cx-tkey-name label-11">Group {pick.length}</span></button>
    {/if}
    <!-- The returns and the main out: a permanent group, folding to MST. -->
    <div class="cx-group is-mains" role="group" aria-label="Returns and main">
      <div class="cx-group-keys">
        {#if !mainsFolded}
          {#each song.routing.returns as entry (entry.send)}
            {@const current = chain === 'return' && returnSend === entry.send}
            <button type="button" class="cx-tkey is-bus" class:is-current={current} aria-pressed={current} onclick={() => onReturns(entry.send)}
              aria-label={`Return ${letterOf(entry.send)}, ${returnName(entry)}`}><span class="cx-tkey-num value-11">{letterOf(entry.send)}</span><span class="cx-tkey-name label-11">{returnName(entry)}</span></button>
          {/each}
        {/if}
        <button type="button" class="cx-tkey is-master" class:is-current={chain === 'master'} aria-pressed={chain === 'master'} aria-expanded={foldable ? !mainsFolded : undefined}
          aria-label="Master chain" title={foldable ? 'Master: tap for its effects and to show or fold the returns' : 'Master: tap for its effects'}
          onpointerdown={(event) => { if (event.button === 0) hold(event, -1, () => { swallowClick = true; onParty(); }, PARTY_MS); }} onpointerup={release} onpointercancel={cancel} onpointerleave={release}
          oncontextmenu={(event) => event.preventDefault()} onclick={(event) => { if (clicked()) onMaster(event.currentTarget); }}>
          <span class="cx-tkey-num value-11">MST{#if foldable}<i aria-hidden="true">{mainsFolded ? '◂' : '▸'}</i>{/if}</span><span class="cx-tkey-name label-11">Main</span></button>
      </div>
    </div>
  </div>
</section>
