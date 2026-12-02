<script lang="ts">
  import type { Snippet } from 'svelte';
  import { MAX_STEPS, type Step, type StepEdit, type StepLight } from '../document';
  import { cap, light, noteName, toneOf, type Track } from './controls';

  /**
   * The sequencer: one pad per step of the selected track.
   *
   * Tap toggles a step. Double tap resets it (root note, normal velocity).
   * Hold selects it and opens its options on the screen. Press and drag up or
   * down sets velocity; left or right sets the note (melodic), the pitch
   * (drums with a tune) or the timing. A pad's brightness is its velocity;
   * conditional steps flash in their own rhythm and go solid on loops where
   * they play.
   */
  let { actions, track, lane, length, selected, held, playhead, lights, pitchParam, pitchBase, keyHints, onToggle, onReset, onEdit, onHold, onLength, onReadout, onPage }: {
    /** Pattern keys (copy, paste…) at the end of the length bar. */
    actions?: Snippet;
    track: Track;
    lane: (Step | null)[];
    length: number;
    selected: number;
    held: number | null;
    /** Step under this track's playhead, or -1. */
    playhead: number;
    lights: StepLight[];
    /** The param a drum pitch drag locks (Rust `Track::pitch_param`). */
    pitchParam: string | null;
    /** Its current value, the reference for semitones. */
    pitchBase: number | null;
    keyHints: string;
    onToggle: (index: number) => void;
    onReset: (index: number) => void;
    onEdit: (index: number, edit: StepEdit, coalesce: boolean) => void;
    onHold: (index: number) => void;
    onLength: (length: number, everyTrack: boolean) => void;
    onPage: (first: number) => void;
    onReadout: (caption: string, value: string) => void;
  } = $props();

  const HOLD_MS = 360;
  const DOUBLE_MS = 300;
  const SLOP = 8;
  const PAGE = 16;
  const bars = [1, 2, 3, 4];
  let page = $state(0);
  let pinnedPage = $state(false);
  const paged = $derived(length > 32);
  const pages = $derived(paged ? Math.ceil(length / PAGE) : 1);
  $effect(() => {
    // Follow the playhead across pages unless the player picked one.
    if (paged && !pinnedPage && playhead >= 0) page = Math.floor(playhead / PAGE);
    if (page >= pages) page = pages - 1;
  });
  $effect(() => { if (playhead < 0) pinnedPage = false; });
  const first = $derived(paged ? page * PAGE : 0);
  $effect(() => onPage(first));
  const visible = $derived(Array.from({ length: paged ? Math.min(PAGE, length - first) : length }, (_, i) => first + i));
  const rows = $derived(Math.ceil(visible.length / 8));
  const tone = $derived(toneOf(track));

  type Press = { index: number; pointer: number; x: number; y: number; axis: 'x' | 'y' | null; held: boolean; timer: ReturnType<typeof setTimeout>; start: Step | null };
  let press: Press | null = null;
  let lastTap = { index: -1, at: 0 };

  function semitones(step: Step | null): number {
    const locked = pitchParam && step?.locks[pitchParam];
    return locked && pitchBase ? Math.round(12 * Math.log2(locked / pitchBase)) : 0;
  }

  function down(event: PointerEvent, index: number) {
    if (event.button !== 0 || press) return;
    const element = event.currentTarget as HTMLElement;
    // Capture keeps the drag on this pad; never let it abort the gesture.
    try { element.setPointerCapture(event.pointerId); } catch { /* pointer already gone */ }
    const start = lane[index] ?? null;
    press = {
      index, pointer: event.pointerId, x: event.clientX, y: event.clientY, axis: null, held: false, start,
      timer: setTimeout(() => {
        if (!press || press.axis) return;
        press.held = true;
        onHold(index);
      }, HOLD_MS),
    };
  }

  function move(event: PointerEvent) {
    if (!press || press.pointer !== event.pointerId) return;
    const dx = event.clientX - press.x;
    const dy = press.y - event.clientY;
    if (!press.axis) {
      if (Math.max(Math.abs(dx), Math.abs(dy)) < SLOP) return;
      press.axis = Math.abs(dx) > Math.abs(dy) ? 'x' : 'y';
      clearTimeout(press.timer);
    }
    const { index, start } = press;
    if (press.axis === 'y') {
      const velocity = Math.max(0.05, Math.min(1, Math.round(((start?.velocity ?? 0.8) + dy / 160) * 100) / 100));
      onEdit(index, { velocity }, true);
      onReadout('VELO', `${Math.round(velocity * 100)}%`);
    } else if (track.kind === 'melodic') {
      const row = Math.max(0, Math.min(track.rows.length - 1, (start?.row ?? 0) + Math.round(dx / 26)));
      onEdit(index, { row }, true);
      onReadout('NOTE', noteName(track, row));
    } else if (pitchParam && pitchBase) {
      const pitch = Math.max(-24, Math.min(24, semitones(start) + Math.round(dx / 18)));
      onEdit(index, { pitch }, true);
      onReadout('PITCH', `${pitch > 0 ? '+' : ''}${pitch} st`);
    } else {
      const micro = Math.max(-0.5, Math.min(0.5, Math.round(((start?.micro ?? 0) + dx / 400) * 100) / 100));
      onEdit(index, { micro }, true);
      onReadout('MICRO', `${micro > 0 ? '+' : ''}${Math.round(micro * 100)}%`);
    }
  }

  function up(event: PointerEvent) {
    if (!press || press.pointer !== event.pointerId) return;
    clearTimeout(press.timer);
    const { index, axis, held: wasHeld } = press;
    press = null;
    if (axis || wasHeld || event.type === 'pointercancel') return;
    if (lastTap.index === index && event.timeStamp - lastTap.at < DOUBLE_MS) {
      lastTap = { index: -1, at: 0 };
      onReset(index);
    } else {
      lastTap = { index, at: event.timeStamp };
      onToggle(index);
    }
  }

  function key(event: KeyboardEvent, index: number) {
    if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); onToggle(index); }
    else if (event.key === 'Backspace' || event.key === 'Delete') { event.preventDefault(); onReset(index); }
    else if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
      event.preventDefault();
      event.stopPropagation();
      const v = Math.max(0.05, Math.min(1, (lane[index]?.velocity ?? 0.8) + (event.key === 'ArrowUp' ? 0.05 : -0.05)));
      onEdit(index, { velocity: Math.round(v * 100) / 100 }, true);
    }
  }

  /** Bar keys: tap sets this track, hold sets every track. */
  let barPress: { bar: number; timer: ReturnType<typeof setTimeout>; fired: boolean } | null = null;
  function barDown(event: PointerEvent, bar: number) {
    if (event.button !== 0) return;
    const state = { bar, fired: false, timer: setTimeout(() => { state.fired = true; onLength(bar * 16, true); }, 500) };
    barPress = state;
  }
  function barUp(bar: number) {
    if (!barPress || barPress.bar !== bar) return;
    clearTimeout(barPress.timer);
    if (!barPress.fired) onLength(bar * 16, false);
    barPress = null;
  }
</script>

<section class="cx-seq" aria-label={`${track.name} steps`} style:--cf-cap={cap(tone)} style:--cf-led={light(tone)}>
  <div class="cx-seq-bar" role="group" aria-label="Track length">
    <span class="label-11 cx-seq-caption">Length</span>
    {#each bars as bar (bar)}
      <button type="button" class="cx-bar-key" aria-pressed={length === bar * 16} data-gesture
        title={`${bar} bar${bar > 1 ? 's' : ''} (hold: every track)`}
        onpointerdown={(event) => barDown(event, bar)} onpointerup={() => barUp(bar)} onpointercancel={() => { clearTimeout(barPress?.timer); barPress = null; }}
        onkeydown={(event) => { if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); onLength(bar * 16, event.shiftKey); } }}>
        <i aria-hidden="true"></i><span class="value-13">{bar}</span><span class="label-11">bar</span>
      </button>
    {/each}
    <div class="cx-len-fine">
      <button type="button" class="cx-len-step" aria-label="One step shorter" disabled={length <= 1} onclick={() => onLength(length - 1, false)}>−</button>
      <output class="cf-screen cx-len-readout" aria-label={`${length} steps`}><span class="cf-doto cf-doto--13">{String(length).padStart(2, '0')}</span><small class="cf-doto">STEPS</small></output>
      <button type="button" class="cx-len-step" aria-label="One step longer" disabled={length >= MAX_STEPS} onclick={() => onLength(length + 1, false)}>+</button>
    </div>
    {@render actions?.()}
    {#if paged}
      <div class="cx-pages" role="group" aria-label="Step pages">
        {#each Array(pages) as _, i (i)}
          <button type="button" class="cx-page" aria-pressed={page === i} class:is-playing={playhead >= 0 && Math.floor(playhead / PAGE) === i}
            aria-label={`Steps ${i * PAGE + 1} to ${Math.min(length, (i + 1) * PAGE)}`} onclick={() => { page = i; pinnedPage = true; }}><i></i></button>
        {/each}
      </div>
    {/if}
  </div>
  <div class="cx-pads" style:--rows={rows} role="group" aria-label="Pads">
    {#each visible as index (index)}
      {@const trig = lane[index] ?? null}
      {@const [kind, plays] = lights[index] ?? ['empty', false]}
      <button type="button" class="cx-pad" data-gesture data-kind={kind} class:is-on={!!trig} class:is-plays={plays}
        class:is-selected={index === selected} class:is-held={index === held} class:is-now={index === playhead}
        class:is-beat={index % 4 === 0} class:is-accent={!!trig?.accent}
        style:--vel={trig?.velocity ?? 0} style:--micro={trig?.micro ?? 0}
        aria-pressed={!!trig}
        aria-label={`Step ${index + 1}${trig ? `, on, velocity ${Math.round(trig.velocity * 100)}%${kind !== 'plain' ? `, ${kind} condition` : ''}` : ', off'}`}
        onpointerdown={(event) => down(event, index)} onpointermove={move} onpointerup={up} onpointercancel={up}
        onkeydown={(event) => key(event, index)} oncontextmenu={(event) => event.preventDefault()}>
        <span class="cx-pad-glow" aria-hidden="true"></span>
        <span class="cx-pad-num value-11" aria-hidden="true">{String(index + 1).padStart(2, '0')}</span>
        {#if index % 4 === 0}<span class="cx-pad-beat value-11" aria-hidden="true">{Math.floor(index / 16) + 1}.{Math.floor(index / 4) % 4 + 1}</span>{/if}
        {#if trig && track.kind === 'melodic'}<span class="cx-pad-note value-13" aria-hidden="true">{noteName(track, trig.row ?? 0)}</span>{/if}
        {#if trig?.micro}<span class="cx-pad-micro" aria-hidden="true"></span>{/if}
        {#if keyHints[index - first]}<kbd class="cf-keyhint value-11" aria-hidden="true">{keyHints[index - first]?.toUpperCase()}</kbd>{/if}
      </button>
    {/each}
  </div>
</section>
