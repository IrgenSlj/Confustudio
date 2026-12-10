<script lang="ts">
  import Control from './Control.svelte';
  import EqCurve from './EqCurve.svelte';
  import { light, mixerControl, paramControl, toneOf, type ControlModel, type Track } from './controls';
  import type { BlocksWorkspace } from '../blocks/workspace';
  import type { Group, SongDocument } from '../document';
  import { BUS_NAMES, columnsOf, segments } from './groups';
  import { SEND_LETTERS } from '../document';
  import { freeSend, letterOf, returnName, stripKnobs } from './returns';
  import { ladder, type Meter, type MeterView } from './meter';
  import type { ClearTarget } from './clear';

  /**
   * The mixer, in the middle of the box: one console strip directly above
   * each track key, then the return channels and the master above their pinned
   * keys. A strip holds what a hand plays live: the channel's EQ shape and
   * level on its little screen, pan, mute and solo, and a long fader. The
   * strip you touch becomes current, and the six big knobs beside the screen
   * then edit its EQ and sends. A shared kit spans its lanes until it is
   * split into one channel per drum.
   */
  let { workspace, song, track, meters, clips, onClearClips, correlation, muted, solo, columns, canSplit, onSelect, onMute, onSolo, onChange, onActive, onSplit, onGroupEffects, onUngroup, onReturnEffects, onAddReturn, clear, clearing, onClear, onConfirmClear, onCancelClear, folded, mainsFolded = false, scroller = $bindable() }: {
    workspace: BlocksWorkspace;
    song: SongDocument;
    track: Track | undefined;
    meters: Record<string, Meter>;
    clips: ReadonlySet<string>;
    onClearClips: () => void;
    /** Master stereo correlation: −1 cancels on one speaker, +1 is mono-safe. */
    correlation: number;
    muted: Set<number>;
    solo: Set<number>;
    /** Track key column width, shared with the track strip. */
    columns: { width: number; gap: number };
    /** Whether a shared kit has free channels to split onto. */
    canSplit: (instrument: number) => boolean;
    onSelect: (id: number) => void;
    onMute: (lanes: Track[], immediate: boolean) => void;
    onSolo: (lanes: Track[], immediate: boolean) => void;
    onChange: (control: ControlModel, value: number | null) => void;
    onActive: (control: ControlModel, held: boolean) => void;
    onSplit: (instrument: number) => void;
    /** Open a group's inserts (its first track becomes current). */
    onGroupEffects: (group: Group, trigger: HTMLButtonElement) => void;
    onUngroup: (group: number) => void;
    /** Open a return channel's pedal (send 0..7 is A..H). */
    onReturnEffects: (send: number, trigger: HTMLButtonElement) => void;
    /** Open a new return channel on a free send and choose its pedal. */
    onAddReturn: (send: number, trigger: HTMLButtonElement) => void;
    /** The clear key's target (delete a track, group or return; reset the
     * mix on the master), or why it is off. */
    clear: ClearTarget | string;
    /** Waiting for confirmation: SHIFT becomes CANCEL and the two keys above
     * merge into one confirm key. */
    clearing: boolean;
    onClear: () => void;
    onConfirmClear: () => void;
    onCancelClear: () => void;
    /** Folded groups show only their own column. */
    folded: ReadonlySet<number>;
    /** The returns are folded into the master (the track stripe's mains group). */
    mainsFolded?: boolean;
    scroller?: HTMLElement | undefined;
  } = $props();

  /** Columns in rail order: a group's own column sits before its tracks. */
  const runs = $derived(segments(song, folded));
  const layout = $derived(columnsOf(runs));
  const columnOf = $derived(new Map(layout.flatMap((column, index) => column.kind === 'track' ? [[column.lane.id, index] as const] : [])));
  const groupColumns = $derived(layout.flatMap((column, index) => column.kind === 'group' ? [{ ...column, column: index,
    gain: paramControl(workspace, column.group.strip.id, 'confu.group', 'gain', 'Level', 'ink', `${column.group.name} Level`),
    pan: paramControl(workspace, column.group.strip.id, 'confu.group', 'pan', 'Bal', 'ink', `${column.group.name} Balance`) }] : []));
  /** Where each group's outline starts and how many columns it spans. */
  const outlines = $derived.by(() => {
    let at = 0;
    return runs.flatMap((run) => {
      const start = at;
      at += run.columns.length;
      return run.group ? [{ group: run.group, start, span: run.columns.length }] : [];
    });
  });

  const mixerValues = $derived(new Map(workspace.parameters(song.routing.mixer).map(({ id, value }) => [id, value])));
  const strips = $derived(song.routing.voices
    .map((voice) => {
      const lanes = song.tracks.filter((lane) => lane.instrument === voice.instrument.id);
      const first = lanes.length ? columnOf.get(lanes[0]!.id) ?? -1 : -1;
      const number = lanes.length ? song.tracks.indexOf(lanes[0]!) : -1;
      // A strip spans the contiguous run of its lanes from the first one.
      let span = 1;
      while (song.tracks[number + span]?.instrument === voice.instrument.id && columnOf.get(song.tracks[number + span]!.id) === first + span) span++;
      return { voice, lanes, first, number, span };
    })
    .filter(({ lanes, first }) => lanes.length > 0 && first >= 0)
    .map(({ voice, lanes, first, number, span }) => {
      const tone = toneOf(lanes[0]!);
      const name = lanes.length > 1 ? 'Kit' : lanes[0]!.name;
      const control = (id: string, label: string) => mixerControl(workspace, song, voice.channel, id, label, tone, `${name} ${label}`);
      return {
        voice, lanes, tone, name, first, number, span,
        gain: control('gain', 'Level'), pan: control('pan', 'Pan'),
        tone3: [control('eq_high', 'High'), control('eq_mid', 'Mid'), control('eq_low', 'Low'), control('filter', 'Filter')],
        sends: song.routing.returns.map((entry) => control(`send_${SEND_LETTERS[entry.send]}`, returnName(entry))),
        eq: eqSettings(voice.channel),
      };
    }));

  function eqSettings(channel: number) {
    const value = (id: string) => mixerValues.get(`ch${channel + 1}_${id}`) ?? 0;
    return {
      low: value('eq_low'), mid: value('eq_mid'), freq: value('eq_mid_freq') || 1000, high: value('eq_high'),
      lowFreq: value('eq_low_freq') || 120, q: value('eq_mid_q') || 0.8, highFreq: value('eq_high_freq') || 8000,
      filter: value('filter'),
    };
  }

  const CAPTIONS: Record<string, string> = { feedback: 'Fdbk', intensity: 'Inten', damping: 'Damp', suppress: 'Press' };
  const caption = (id: string) => CAPTIONS[id] ?? id[0]!.toUpperCase() + id.slice(1, 5).replace('_', ' ');
  /** One strip per return channel, in send order: its pedal's first two
   * knobs and its level on the master. */
  const returns = $derived(song.routing.returns.map((entry) => {
    const name = returnName(entry);
    const pedal = entry.effects[0];
    return {
      send: entry.send, name, letter: letterOf(entry.send), block: pedal?.id,
      fader: paramControl(workspace, song.routing.bus, 'confu.master', `return_${SEND_LETTERS[entry.send]}`, 'Return', 'ink', `${name} Return`),
      knobs: pedal ? stripKnobs(pedal.module).map((id) => paramControl(workspace, pedal.id, pedal.module, id, caption(id), 'ink', `${name} ${caption(id)}`)) : [],
    };
  }));
  const nextSend = $derived(freeSend(song));
  const reset = $derived(typeof clear === 'object' && clear.kind === 'reset');
  const master = $derived(paramControl(workspace, song.routing.bus, 'confu.master', 'gain', 'Master', 'ink', 'Master Level'));
  /** Mouse dragging on the channel surface pans like native touch scrolling. */
  function panRail(node: HTMLElement) {
    let start: { id: number; x: number; y: number; scroll: number } | null = null;
    let moved = false;
    function down(e: PointerEvent) {
      if (e.pointerType === 'touch' || e.button !== 0 || (e.target as Element).closest('[role=slider]')) return;
      start = { id: e.pointerId, x: e.clientX, y: e.clientY, scroll: node.scrollLeft };
      moved = false;
    }
    function move(e: PointerEvent) {
      if (e.pointerId !== start?.id) return;
      const dx = e.clientX - start.x;
      if (!moved && Math.abs(dx) < 6) return;
      if (!moved && Math.abs(e.clientY - start.y) > Math.abs(dx)) { start = null; return; }
      moved = true;
      node.setPointerCapture(e.pointerId);
      node.scrollLeft = start.scroll - dx * node.clientWidth / node.getBoundingClientRect().width;
    }
    function end() { start = null; }
    function click(e: MouseEvent) {
      if (moved && e.detail > 0) { e.preventDefault(); e.stopPropagation(); }
      moved = false;
    }
    node.addEventListener('pointerdown', down);
    node.addEventListener('pointermove', move);
    window.addEventListener('pointerup', end);
    window.addEventListener('pointercancel', end);
    window.addEventListener('blur', end);
    node.addEventListener('click', click, true);
    return { destroy() {
      node.removeEventListener('pointerdown', down);
      node.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', end);
      window.removeEventListener('pointercancel', end);
      window.removeEventListener('blur', end);
      node.removeEventListener('click', click, true);
    } };
  }
  /** Channels out of view on each side: the rail's edge keys show the
   * count and page there, so strips past the tenth column are found. */
  let more = $state({ left: 0, right: 0 });
  const stripsOf = (node: HTMLElement) => [...node.querySelectorAll<HTMLElement>('.cx-console > .cx-strip-ch:not(.is-shared-link)')];
  function hidden(node: HTMLElement) {
    let frame = 0;
    const count = () => {
      frame = 0;
      const rail = node.getBoundingClientRect();
      let left = 0, right = 0;
      for (const strip of stripsOf(node)) {
        const box = strip.getBoundingClientRect();
        if (box.left < rail.left - 2) left++;
        else if (box.right > rail.right + 2) right++;
      }
      if (left !== more.left || right !== more.right) more = { left, right };
    };
    const later = () => { if (!frame) frame = requestAnimationFrame(count); };
    const resize = new ResizeObserver(later);
    const changes = new MutationObserver(later);
    resize.observe(node);
    changes.observe(node, { childList: true, subtree: true });
    node.addEventListener('scroll', later, { passive: true });
    later();
    return { destroy() { cancelAnimationFrame(frame); resize.disconnect(); changes.disconnect(); node.removeEventListener('scroll', later); } };
  }
  /** Scrolls one view of whole strips, less one so the edge strip stays as a landmark. */
  function page(direction: -1 | 1) {
    if (!scroller) return;
    const step = Math.max(1, Math.floor(scroller.clientWidth / (columns.width + columns.gap)) - 1) * (columns.width + columns.gap);
    // Instant: the track keys follow this rail, and a smooth scroll would fight them.
    scroller.scrollLeft += direction * step;
  }
  const view = (key: string): MeterView | undefined => {
    const value = meters[key];
    return value && { level: value.level, hold: value.hold, clip: clips.has(key) };
  };
  /** SHIFT on the master steps every channel's fader place through its tone
   * knobs, then its send knobs, then back to the fader. */
  const SHIFT_MODES = ['fader', 'tone', 'sends'] as const;
  let shift = $state<(typeof SHIFT_MODES)[number]>('fader');
  const SHIFT_LABEL = { fader: 'Shift', tone: 'EQ', sends: 'Send' };
</script>

{#snippet meter(key: string, name: string)}
  {@const value = view(key) ?? { level: 0, hold: 0, clip: false }}
  <span class="cx-meter" role="meter" aria-label={name} aria-valuemin={0} aria-valuemax={1} aria-valuenow={value.level}>
    <i class="is-clip" class:is-on={value.clip}></i>
    {#each ladder(value, 15) as light, i (i)}<i class:is-on={light.on} class:is-warn={light.warn} class:is-ref={light.reference}></i>{/each}
  </span>
{/snippet}

{#snippet fader(control: ControlModel, meter: MeterView | undefined)}
  <Control {control} phone={false} fader compact length="var(--fader-len)" {meter}
    onPan={(dx) => { if (scroller) scroller.scrollLeft -= dx; }}
    onChange={(value) => onChange(control, value)} onActive={(held) => onActive(control, held)} />
{/snippet}

{#snippet knob(control: ControlModel)}
  <Control {control} phone={false} compact onChange={(value) => onChange(control, value)} onActive={(held) => onActive(control, held)} />
{/snippet}

<div class="cx-mixer-area" class:is-narrow={columns.width < 80} style:--col={`${columns.width}px`} style:--col-gap={`${columns.gap}px`}>
  <div class="cx-console-wrap">
  <div class="cx-console-rail" bind:this={scroller} use:panRail use:hidden data-wheel-x>
  <section class="cx-console" aria-label="Mixer channels" style:--lanes={layout.length}>
    {#each outlines as outline (outline.group.strip.id)}
      <div class="cx-group-outline" style:grid-column={`${outline.start + 1} / span ${outline.span}`} aria-hidden="true"></div>
    {/each}
    {#each groupColumns as column (column.group.strip.id)}
      {@const lanes = column.members}
      {@const isMuted = lanes.length > 0 && lanes.every((lane) => muted.has(lane.id))}
      {@const isSolo = lanes.some((lane) => solo.has(lane.id))}
      <div class="cx-strip-ch is-group" class:is-off={isMuted} style:grid-column={column.column + 1} role="group" aria-label={`${column.group.name} group`}>
        <button type="button" class="cx-ch-screen cf-screen" aria-label={`${column.group.name}: open the group's effects`}
          onclick={(event) => onGroupEffects(column.group, event.currentTarget)}>
          <span class="cx-ch-head cf-doto"><b>{column.group.name.toUpperCase()}</b><i>GRP {BUS_NAMES[column.bus]}</i></span>
          {@render meter(`group:${column.group.strip.id}`, `${column.group.name} level`)}
        </button>
        <div class="cx-ch-pan">{@render knob(column.pan)}</div>
        <div class="cx-ms">
          <button type="button" class="is-mute" aria-pressed={isMuted} disabled={!lanes.length} aria-label={`Mute ${column.group.name} group`} onclick={(event) => onMute(lanes, event.shiftKey)}>Mute</button>
          <button type="button" class="is-solo" aria-pressed={isSolo} disabled={!lanes.length} aria-label={`Solo ${column.group.name} group`} onclick={(event) => onSolo(lanes, event.shiftKey)}>Solo</button>
        </div>
        {@render fader(column.gain, view(`group:${column.group.strip.id}`))}
        {#if !lanes.length}
          <button type="button" class="cx-split cx-screen-key" onclick={() => onUngroup(column.group.strip.id)}>Ungroup</button>
        {/if}
      </div>
    {/each}
    {#each strips as strip (strip.voice.instrument.id)}
      {@const current = strip.lanes.some((lane) => lane.id === track?.id)}
      {@const isMuted = strip.lanes.every((lane) => muted.has(lane.id))}
      {@const isSolo = strip.lanes.some((lane) => solo.has(lane.id))}
      <div class="cx-strip-ch" class:is-current={current} class:is-off={isMuted} class:is-wide={strip.lanes.length > 1} style:--cf-led={light(strip.tone)}
        style:grid-column={`${strip.first + 1} / span ${strip.span}`} role="group" aria-label={`${strip.name} channel`}>
        <button type="button" class="cx-ch-screen cf-screen" aria-label={`${strip.name}: edit EQ and sends with the screen knobs`}
          aria-pressed={current} onclick={() => onSelect(current ? track!.id : strip.lanes[0]!.id)}>
          <span class="cx-ch-head cf-doto"><b>{strip.name.toUpperCase()}</b><i title={`Mixer channel ${strip.voice.channel + 1}`}>{String(strip.number + 1).padStart(2, '0')}</i></span>
          <EqCurve {workspace} settings={strip.eq} compact />
        </button>
        {#if strip.lanes.length > 1}
          <button type="button" class="cx-split cx-screen-key" disabled={!canSplit(strip.voice.instrument.id)}
            title="Give every drum in the kit its own mixer channel" onclick={() => onSplit(strip.voice.instrument.id)}>Split kit</button>
        {/if}
        <div class="cx-ch-pan">{@render knob(strip.pan)}</div>
        <div class="cx-ms">
          <button type="button" class="is-mute" aria-pressed={isMuted} aria-label={`Mute ${strip.name} channel`} onclick={(event) => onMute(strip.lanes, event.shiftKey)}>Mute</button>
          <button type="button" class="is-solo" aria-pressed={isSolo} aria-label={`Solo ${strip.name} channel`} onclick={(event) => onSolo(strip.lanes, event.shiftKey)}>Solo</button>
        </div>
        {#if shift === 'tone'}
          <div class="cx-ch-tone" role="group" aria-label={`${strip.name} tone`}>{#each strip.tone3 as control (control.id)}{@render knob(control)}{/each}</div>
        {:else if shift === 'sends'}
          <div class="cx-ch-tone is-sends" class:is-many={strip.sends.length > 4} role="group" aria-label={`${strip.name} sends`}>{#each strip.sends as control (control.id)}{@render knob(control)}{/each}</div>
        {:else}
          {@render fader(strip.gain, view(`track:${strip.voice.instrument.id}`))}
        {/if}
      </div>
      {#each strip.lanes.slice(strip.span).filter((lane) => columnOf.has(lane.id)) as lane (lane.id)}
        <div class="cx-strip-ch is-shared-link" style:grid-column={(columnOf.get(lane.id) ?? 0) + 1}>
          <button type="button" class="cx-shared-link cx-screen-key" aria-label={`Select ${lane.name}, shared kit channel`} onclick={() => onSelect(lane.id)}>Kit {String(strip.voice.channel + 1).padStart(2, '0')}</button>
        </div>
      {/each}
    {/each}
  </section>
  </div>
  {#if more.left}
    <button type="button" class="cx-rail-more is-left" aria-label={`${more.left} more to the left`} onclick={() => page(-1)}><span aria-hidden="true">‹</span><b>{more.left}</b></button>
  {/if}
  {#if more.right}
    <button type="button" class="cx-rail-more is-right" aria-label={`${more.right} more to the right`} onclick={() => page(1)}><span aria-hidden="true">›</span><b>{more.right}</b></button>
  {/if}
  </div>
  <section class="cx-console-pinned" aria-label="Returns and master">
    {#each mainsFolded ? [] : returns as bus (bus.send)}
      <div class="cx-strip-ch is-bus" data-return={bus.letter} role="group" aria-label={`Return ${bus.letter}, ${bus.name}`}>
        <button type="button" class="cx-ch-screen cf-screen" aria-label={`Return ${bus.letter}: open its pedal`}
          onclick={(event) => onReturnEffects(bus.send, event.currentTarget)}>
          <span class="cx-ch-head cf-doto"><b>{bus.name.toUpperCase()}</b><i>RTN {bus.letter}</i></span>
        </button>
        <div class="cx-ch-bus">{#each bus.knobs as control (control.id)}{@render knob(control)}{/each}</div>
        {@render fader(bus.fader, view(`return:${bus.send}`))}
      </div>
    {/each}
    <div class="cx-strip-ch is-master" role="group" aria-label="Master">
      <button type="button" class="cx-ch-screen cf-screen" aria-label="Master output: clear the clip lights" title="Clip lights stay on until you tap here or press play"
        onclick={onClearClips}>
        <span class="cx-ch-head cf-doto"><b>MASTER</b><i>LR</i></span>{@render meter('master', 'Output level')}
        <span class="cx-corr" class:is-out={correlation < 0} class:is-idle={!meters.master?.level} role="meter" aria-label="Mono compatibility"
          aria-valuemin={-1} aria-valuemax={1} aria-valuenow={correlation}
          title="Mono check: right of centre plays well on one speaker, left of centre cancels"><i style:left={`${(correlation + 1) * 50}%`}></i></span>
      </button>
      <div class="cx-master-keys" class:is-reset={reset}>
        {#if clearing && typeof clear === 'object'}
          <button type="button" class="cx-master-key is-confirm" aria-label={reset ? 'Confirm: reset the mix' : `Confirm: delete ${clear.name}`}
            onclick={onConfirmClear}>{reset ? 'Reset' : 'Delete'}<small>Confirm</small></button>
          <button type="button" class="cx-master-key is-cancel" onclick={onCancelClear}>Cancel</button>
        {:else}
          <button type="button" class="cx-master-key is-clear" disabled={typeof clear === 'string'}
            aria-label={typeof clear === 'string' ? clear : reset ? 'Reset the mix' : `Delete ${clear.name}`}
            title={typeof clear === 'string' ? clear : reset ? 'Start the mix fresh: faders, EQ, sends and pedal settings to neutral, the music keeps playing (undoable)' : `Delete ${clear.name} (undoable)`}
            onclick={onClear}>{reset ? 'Reset' : 'Delete'}</button>
          <button type="button" class="cx-master-key is-return" disabled={nextSend === null}
            aria-label={nextSend === null ? 'All eight returns are open' : `Open return ${letterOf(nextSend)} with a pedal of your choice`}
            title="A new return channel: pick any pedal, then send to it from each channel (Shift → Send)"
            onclick={(event) => { if (nextSend !== null) onAddReturn(nextSend, event.currentTarget); }}>+ Rtn</button>
          <button type="button" class="cx-master-key cx-shift" aria-pressed={shift !== 'fader'} data-mode={shift}
            aria-label={`Shift: ${shift === 'fader' ? 'faders' : shift === 'tone' ? 'tone knobs' : 'send knobs'}`}
            title="Shift: every channel's fader becomes its High, Mid, Low and Filter knobs, then its send knobs, then the fader again"
            onclick={() => { shift = SHIFT_MODES[(SHIFT_MODES.indexOf(shift) + 1) % SHIFT_MODES.length]!; }}>{SHIFT_LABEL[shift]}</button>
        {/if}
      </div>
      {@render fader(master, view('master'))}
    </div>
  </section>
</div>
