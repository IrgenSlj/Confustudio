<script lang="ts">
  import { letterOf, returnName } from './returns';
  import type { ChainTarget } from './Pedalboard.svelte';
  import { cap, light, toneOf, type Track } from './controls';
  import { MAX_RETURNS, type BlockId, type Group, type SongDocument } from '../document';
  import { BUS_NAMES, groupOf, segments } from './groups';
  import drumIcon from './design/icons/drum.svg';
  import synthIcon from './design/icons/saw.svg';
  import plusIcon from './design/icons/plus.svg';

  let { song, track, chain = 'voice', mainsFolded = $bindable(false), muted, solo, levels, busy, columns, folded, onScroll, rail = $bindable(), onSelect, onMute, onMove, onAdd, onReturns, returnSend = 0, onMaster, onGroup, onGroupKey, onMoveGroup, onResizeGroup, onFold, onUngroup }: {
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
    /** Group these tracks. */
    onGroup: (tracks: BlockId[]) => void;
    /** Move a group by this many places (each past a track or a whole group). */
    onMoveGroup: (group: BlockId, steps: number) => void;
    /** Grow a group by the next track on its right, or shrink it by its last. */
    onResizeGroup: (group: BlockId, grow: boolean) => void;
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

  /** The group bar's handle: drag sideways, release to move by whole places. */
  let groupDrag = $state<{ id: BlockId; pointer: number; x: number; dx: number; scale: number } | null>(null);
  const place = $derived(columns.width + columns.gap);
  function handleDown(event: PointerEvent, id: BlockId) {
    if (event.button !== 0 || busy) return;
    const handle = event.currentTarget as HTMLElement;
    handle.setPointerCapture(event.pointerId);
    // The device may be drawn scaled: work in its own pixels.
    const scale = handle.getBoundingClientRect().width / (handle.offsetWidth || 1) || 1;
    groupDrag = { id, pointer: event.pointerId, x: event.clientX, dx: 0, scale };
  }
  function handleMove(event: PointerEvent) {
    if (groupDrag?.pointer === event.pointerId) groupDrag.dx = (event.clientX - groupDrag.x) / groupDrag.scale;
  }
  function handleUp(event: PointerEvent, commit: boolean) {
    if (groupDrag?.pointer !== event.pointerId) return;
    const { id, dx } = groupDrag;
    groupDrag = null;
    const steps = Math.round(dx / place);
    if (commit && steps) onMoveGroup(id, steps);
  }
  function handleKey(event: KeyboardEvent, id: BlockId) {
    const step = event.key === 'ArrowLeft' ? -1 : event.key === 'ArrowRight' ? 1 : 0;
    if (!step || busy) return;
    event.preventDefault();
    event.stopPropagation();
    onMoveGroup(id, step);
  }
  /** Delete asks once: CANCEL takes the place of the first click. */
  let deleting = $state<BlockId | null>(null);

  const HOLD_MS = 380;
  const DOUBLE_MS = 320;
  let press: { id: number; pointer: number; x: number; timer: ReturnType<typeof setTimeout> } | null = null;
  let drag = $state<{ id: number; pointer: number; x: number; dx: number; target: number; centres: number[] } | null>(null);
  let lastTap = { id: -1, at: 0 };
  let chord = $state(false);

  function down(event: PointerEvent, lane: Track) {
    if (event.button !== 0) return;
    if (drag && drag.pointer !== event.pointerId && Math.abs(drag.dx) < 8) {
      // A key held still, another tapped: pick both for a group.
      picked = new Set([...picked, drag.id]);
      toggle(lane.id);
      chord = true;
      return;
    }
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
      if (chord) { chord = false; return; }
      if (target !== song.tracks.findIndex((candidate) => candidate.id === id)) onMove(id, target);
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
  }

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
  {@const dragging = drag?.id === lane.id}
  <button type="button" class="cx-tkey" data-lane={lane.id}
    class:is-current={chain === 'voice' && track?.id === lane.id} class:is-off={off} class:is-dragging={dragging} class:is-picked={pick.includes(lane.id)}
    class:is-gap-before={!!drag && !dragging && !chord && drag.target === index - (song.tracks.findIndex((l) => l.id === drag?.id) < index ? 1 : 0)}
    style:--cf-cap={cap(tone)} style:--cf-led={light(tone)}
    style:--dx={dragging && !chord ? `${drag?.dx ?? 0}px` : '0px'}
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
      aria-label={`${group.name} group, bus ${BUS_NAMES[bus]}`} title={`${group.name}: tap to pick its effects for the FX key, double tap to mute its tracks`}
      onclick={(event) => tapGroup(event, group)}>
      <span class="cx-tkey-led" aria-hidden="true" style:--level={levels[group.strip.id] ?? 0}></span>
      <span class="cx-tkey-num value-11">GRP {BUS_NAMES[bus]}{#if shut} · {lanes.length}{/if}</span>
      <span class="cx-tkey-name label-11">{group.name}</span>
    </button>
  </div>
{/snippet}

{#snippet groupBar(group: Group, lanes: Track[])}
  {@const shut = folded.has(group.strip.id)}
  {@const right = lanes.length ? song.tracks[song.tracks.indexOf(lanes.at(-1)!) + 1] : undefined}
  {@const id = group.strip.id}
  <!-- The group's black bar floats under its keys: fold, move, delete,
       shrink by the last track, grow by the next one. -->
  <div class="cx-group-bar" class:is-folded={shut} role="toolbar" aria-label={`${group.name} group keys`}>
    <button type="button" aria-expanded={!shut} aria-label={`${shut ? 'Unfold' : 'Fold'} ${group.name}`}
      title={shut ? 'Show the group\'s tracks' : 'Fold the group to its own key'} onclick={() => onFold(id)}>{shut ? '▸' : '◂'}</button>
    <button type="button" class="is-handle" disabled={busy} aria-label={`Move ${group.name}`} title="Hold and drag sideways to move the group (or arrow keys)"
      style:touch-action="none" onpointerdown={(event) => handleDown(event, id)} onpointermove={handleMove}
      onpointerup={(event) => handleUp(event, true)} onpointercancel={(event) => handleUp(event, false)} onkeydown={(event) => handleKey(event, id)}>
      <svg viewBox="0 0 16 10" width="16" height="10" aria-hidden="true"><g fill="currentColor">{#each [2, 8, 14] as x (x)}<circle cx={x} cy="2.5" r="1.4" /><circle cx={x} cy="7.5" r="1.4" />{/each}</g></svg></button>
    {#if deleting === id}
      <button type="button" class="is-cancel" aria-label="Cancel" onclick={() => { deleting = null; }}>Cancel</button>
      <button type="button" class="is-delete" disabled={busy} aria-label={`Delete ${group.name} group`}
        onclick={() => { deleting = null; onUngroup(id); }}>Delete</button>
    {:else}
      <button type="button" class="is-x" disabled={busy} aria-label={`Delete ${group.name}`} title="Ungroup: the tracks stay, the group bus goes (undoable)"
        onclick={() => { deleting = id; }}>×</button>
      {#if !shut}
        <button type="button" disabled={busy || lanes.length < 2} aria-label={`Shorten ${group.name}`}
          title="Let the right-most track out of the group" onclick={() => onResizeGroup(id, false)}>−</button>
        <button type="button" disabled={busy || !right || !!groupOf(song, right)} aria-label={`Extend ${group.name} right`}
          title="Add the next track on the right" onclick={() => onResizeGroup(id, true)}>+</button>
      {/if}
    {/if}
  </div>
{/snippet}

<section class="cx-strip" aria-label="Tracks" style:--col={`${columns.width}px`} style:--col-gap={`${columns.gap}px`}>
  <div class="cx-strip-rail" data-wheel-x bind:this={rail} onscroll={() => { if (rail) onScroll(rail.scrollLeft); }}>
    {#each runs as run, r (run.group ? `g${run.group.strip.id}` : `t${run.columns[0]?.kind === 'track' ? run.columns[0].lane.id : r}`)}
      {#if run.group}
        <div class="cx-group" class:is-moving={groupDrag?.id === run.group.strip.id} role="group" aria-label={`${run.group.name} group`}
          style:--dx={groupDrag?.id === run.group.strip.id ? `${groupDrag.dx}px` : undefined}>
          <div class="cx-group-keys">
            {#each run.columns as column (column.kind === 'group' ? `h${column.group.strip.id}` : column.lane.id)}
              {#if column.kind === 'group'}{@render groupKey(column.group, column.bus, column.members)}{:else}{@render key(column.lane, column.index)}{/if}
            {/each}
          </div>
          {@render groupBar(run.group, run.columns.flatMap((column) => column.kind === 'group' ? column.members : []))}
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
          {#if song.routing.returns.length < MAX_RETURNS}<span class="cx-return-gap" aria-hidden="true"></span>{/if}
        {/if}
        <button type="button" class="cx-tkey is-master" class:is-current={chain === 'master'} aria-pressed={chain === 'master'} onclick={(event) => onMaster(event.currentTarget)} aria-label="Master chain"><span class="cx-tkey-num value-11">MST</span><span class="cx-tkey-name label-11">Main</span></button>
      </div>
      <div class="cx-group-bar" role="toolbar" aria-label="Returns and main keys">
        <button type="button" aria-label={mainsFolded ? 'Show the returns' : 'Fold the returns'} aria-expanded={!mainsFolded}
          onclick={() => { mainsFolded = !mainsFolded; }}>{mainsFolded ? '◂' : '▸'}</button>
      </div>
    </div>
  </div>
</section>
