<script lang="ts">
  import { on } from 'svelte/events';
  import { capClass, type ControlModel } from './controls';
  import KnobArtwork from './KnobArtwork.svelte';
  import { dialOf, type KnobCap } from './knob-library';
  import './design/dials.css';
  import type { FaceKind, FaceKit } from './faces';
  import Segments from './Segments.svelte';
  import { ladder, type MeterView } from './meter';
  let { control, phone, fader = false, cell = false, compact = false, touchscreen = false, large = false, bare = false, hideValue = false, hint = '', active = false, length, meter, onChange, onActive, onPress, onSwipe, onPan, skin, face }: {
    control: ControlModel; phone: boolean; fader?: boolean; cell?: boolean; compact?: boolean; touchscreen?: boolean;
    hideValue?: boolean;
    onPan?: (dx: number) => void;
    /** A fader's travel, any CSS length. */
    length?: string;
    /** A live level, 0–1: the fader's LED ladder shows it instead of the setting. */
    meter?: MeterView | undefined;
    /** The big knobs beside the screen. */
    large?: boolean;
    /** No legend under the knob (the screen labels it). */
    bare?: boolean;
    hint?: string; active?: boolean;
    onPress?: () => void;
    /** Touchscreen sliders: a sideways drag goes here (pixels from the
     * touch, then `done` on release) instead of changing the value. */
    onSwipe?: (dx: number, done: boolean) => void;
    skin?: KnobCap | undefined;
    face?: { kit: FaceKit; kind: FaceKind; encoder: boolean; labels: string[]; printDetents?: 'range' | 'wave' | undefined };
    onChange: (value: number | null) => void; onActive: (held: boolean) => void;
  } = $props();

  const dial = $derived(dialOf(skin));
  const wing = $derived(skin?.id === 'wing' || ((!skin || skin.id === 'factory') && control.stepped));
  /** Where a drag has the control right now: it shows this, and the host
   * plays it live, until the release commits it to the document. */
  let live = $state<number | null>(null);
  const view = $derived.by((): ControlModel => {
    if (live === null) return control;
    const text = control.param?.display(live) ?? control.text;
    return { ...control, normal: live, text, segment: text };
  });
  const intervals = $derived(face?.kind === 'selector' ? face.labels.length - 1
    : face?.kit === 'acid' ? 10 : phone ? 12 : 16);
  const position = $derived(Math.round(view.normal * intervals));
  const dots = $derived(Array.from({ length: intervals + 1 }, (_, i) => {
    const angle = (-225 + 270 * i / intervals) * Math.PI / 180;
    return { x: 50 + 45 * Math.cos(angle), y: 50 + 45 * Math.sin(angle), i,
      legendX: 50 + 62 * Math.cos(angle), legendY: 50 + 62 * Math.sin(angle),
      tick: `M${50 + 40 * Math.cos(angle)} ${50 + 40 * Math.sin(angle)}l${7 * Math.cos(angle)} ${7 * Math.sin(angle)}` };
  }));
  const ticks = $derived(dots.map((dot) => dot.tick).join(''));
  const litTicks = $derived(dots.filter(({ i }) => lit(i)).map((dot) => dot.tick).join(''));
  /** The ring dot automation has the param on right now. */
  const liveDot = $derived(control.live === undefined || control.disabled ? undefined
    : dots[Math.round(control.live * intervals)]);
  function lit(i: number) {
    if (control.disabled) return false;
    if (control.stepped) return i === position;
    const center = intervals / 2;
    return control.bipolar ? i >= Math.min(center, position) && i <= Math.max(center, position) : i <= position;
  }
  /** The lit dots as one path (a turn redraws one element, not a dozen). */
  const litPath = $derived.by(() => {
    const r = phone ? 3.6 : 3.1;
    return dots.filter(({ i }) => lit(i)).map(({ x, y }) => `M${(x - r).toFixed(2)} ${y.toFixed(2)}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0`).join('');
  });

  const waveMarks: Record<string, string> = {
    Triangle: 'M-6 3L0-4L6 3', 'Tri-Saw': 'M-6 3L-2-4L1 1L6-4V3',
    Saw: 'M-6 3L6-4V3', 'Rev Saw': 'M-6 3V-4L6 3',
    Square: 'M-6 3H-4V-3H2V3H6', Wide: 'M-6 3H-5V-3H4V3H6', Narrow: 'M-6 3H-2V-3H1V3H6',
  };
  const selected = $derived(Math.round(view.normal * ((face?.labels.length ?? 1) - 1)));
  function choose(index: number) {
    if (face && index !== selected) onChange(index / (face.labels.length - 1));
  }

  let drag: { pointer: number; x: number; y: number; value: number; start?: number; rect?: DOMRect; moved?: boolean; axis?: 'horizontal' | 'vertical' } | null = null;
  // Mixer drag deltas use the centroid. Re-anchor it when a finger joins or leaves.
  const fingers = new Map<number, { x: number; y: number }>();
  function centroid() {
    let x = 0, y = 0;
    for (const point of fingers.values()) { x += point.x; y += point.y; }
    return { x: x / fingers.size, y: y / fingers.size };
  }
  function reanchor() {
    if (drag && fingers.size) Object.assign(drag, centroid());
  }
  let slideFrame = 0;
  let keyEdit: { id: string; at: number; value: number } | null = null;
  let lastTap = 0;
  function flushSlide() {
    if (slideFrame) cancelAnimationFrame(slideFrame);
    slideFrame = 0;
    if (drag) {
      if (control.param) live = drag.value;
      onChange(drag.value);
    }
  }

  /** Touchscreen sliders move relative to where the finger lands, so
   * touching one never jumps the sound: 90% of its height is the full range. */
  function slide(y: number, immediate = false) {
    if (!drag?.rect || drag.start === undefined) return;
    const travel = (drag.y - y) / (0.9 * drag.rect.height);
    const value = Math.max(0, Math.min(1, drag.start + travel));
    if (value === drag.value) return;
    drag.value = value;
    if (immediate) flushSlide();
    else if (!slideFrame) slideFrame = requestAnimationFrame(flushSlide);
  }

  $effect(() => () => { if (slideFrame) cancelAnimationFrame(slideFrame); });

  function down(event: PointerEvent) {
    if (event.button !== 0 || control.disabled) return;
    if (drag) {
      if (onPan && event.pointerType === 'touch' && fingers.size > 0) {
        (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
        fingers.set(event.pointerId, { x: event.clientX, y: event.clientY });
        reanchor();
      }
      return;
    }
    keyEdit = null;
    const target = event.currentTarget as HTMLElement;
    if (!cell) event.preventDefault();
    target.focus({ preventScroll: true });
    if (!onPress && !touchscreen && event.timeStamp - lastTap < 300 && lastTap !== 0) {
      lastTap = 0;
      onChange(null);
      return;
    }
    lastTap = event.timeStamp;
    target.setPointerCapture(event.pointerId);
    drag = { pointer: event.pointerId, x: event.clientX, y: event.clientY, value: control.normal,
      ...(touchscreen || fader ? { rect: target.getBoundingClientRect(), start: control.normal } : {}) };
    if (onPan && event.pointerType === 'touch') fingers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    onActive(true);
  }

  function move(event: PointerEvent) {
    if (!drag || (drag.pointer !== event.pointerId && !fingers.has(event.pointerId))) return;
    if (touchscreen) {
      // The first 8 px decide: up/down sets the value, sideways turns the
      // wheel, so a swipe never nudges the sound.
      if (!drag.axis) {
        const x = event.clientX - drag.x;
        const y = event.clientY - drag.y;
        if (Math.max(Math.abs(x), Math.abs(y)) < 8) return;
        drag.axis = onSwipe && Math.abs(x) > Math.abs(y) ? 'horizontal' : 'vertical';
        // Only the dead zone is discounted, so a fast flick keeps its travel.
        if (drag.axis === 'vertical') drag.y += Math.sign(y) * 8;
      }
      if (drag.axis === 'horizontal') onSwipe?.(event.clientX - drag.x, false);
      else slide(event.clientY);
      return;
    }
    if (onPan) {
      const point = { x: event.clientX, y: event.clientY };
      if (fingers.has(event.pointerId)) fingers.set(event.pointerId, point);
      const position = fingers.size ? centroid() : point;
      const x = position.x - drag.x;
      const y = position.y - drag.y;
      if (!drag.axis) {
        if (Math.max(Math.abs(x), Math.abs(y)) < 6) return;
        drag.axis = Math.abs(x) > Math.abs(y) ? 'horizontal' : 'vertical';
      }
      if (drag.axis === 'horizontal') {
        onPan(x * (event.currentTarget as HTMLElement).clientHeight / (drag.rect?.height || 1));
      } else {
        const delta = -y / Math.max(1, (drag.rect?.height ?? 170) * 0.9);
        drag.value = Math.max(0, Math.min(1, drag.value + delta * (event.shiftKey ? 0.1 : 1)));
        if (!slideFrame) slideFrame = requestAnimationFrame(flushSlide);
      }
      lastTap = 0;
      drag.moved = true;
      drag.x = position.x;
      drag.y = position.y;
      return;
    }
    if (cell && !drag.axis) {
      const x = Math.abs(event.clientX - drag.x);
      const y = Math.abs(event.clientY - drag.y);
      if (Math.max(x, y) < 8) return;
      drag.axis = x >= y ? 'horizontal' : 'vertical';
      lastTap = 0;
    }
    if (drag.axis === 'vertical') return;
    // One value, two axes: up or right raises it, down or left lowers it,
    // so a thumb can drag whichever way the hand already moves.
    const travel = (event.clientX - drag.x) + (drag.y - event.clientY);
    const delta = face && fader ? (drag.y - event.clientY) / (drag.rect?.height || 170)
      : cell ? (event.clientX - drag.x) / 220 : fader ? travel / (compact ? 120 : 170) : travel / 180;
    if (onPress && !drag.moved && Math.abs(travel) < 4) return;
    if (Math.abs(delta) > 0) { lastTap = 0; drag.moved = true; }
    drag.value = Math.max(0, Math.min(1, drag.value + delta * (event.shiftKey ? 0.1 : 1)));
    // One edit a frame: a fast drag sends several moves per frame, and each
    // edit runs the document, the engine and the readout. The last value
    // lands with the frame (and on release, see `finish`).
    if (!slideFrame) slideFrame = requestAnimationFrame(flushSlide);
    drag.x = event.clientX;
    drag.y = event.clientY;
  }

  function finish(event: PointerEvent) {
    if (!drag) return;
    if (fingers.delete(event.pointerId)) {
      if (fingers.size) {
        drag.pointer = fingers.keys().next().value!;
        reanchor();
        return;
      }
    } else if (drag.pointer !== event.pointerId) return;
    if (touchscreen && drag.axis === 'horizontal') {
      onSwipe?.(event.type === 'pointerup' ? event.clientX - drag.x : 0, true);
      drag.moved = true;
    } else if (touchscreen && drag.axis === 'vertical' && event.type === 'pointerup') slide(event.clientY, true);
    if (slideFrame) flushSlide();
    const pressed = event.type === 'pointerup' && !drag.moved;
    drag = null;
    onActive(false);
    live = null;
    if (pressed) onPress?.();
  }

  function cancelDrag() {
    if (!drag) return;
    if (slideFrame) flushSlide();
    fingers.clear();
    drag = null;
    live = null;
    onActive(false);
  }

  function wheelControl(node: HTMLElement) {
    let last = 0;
    let pending = 0;
    let remainder = 0;
    let lastId: string | undefined;
    let wheelFrame = 0;
    const stopBlur = on(window, 'blur', cancelDrag);
    const stop = on(node, 'wheel', (event) => {
      if (control.disabled || cell || (fader && !face && !onPan) || event.ctrlKey || event.metaKey) return;
      if (onPan && Math.abs(event.deltaX) > Math.abs(event.deltaY)) {
        event.preventDefault();
        onPan(-event.deltaX);
        return;
      }
      // A sideways scroll over a touchscreen slider turns the wheel instead.
      if (touchscreen && onSwipe && Math.abs(event.deltaX) > Math.abs(event.deltaY)) return;
      const axis = Math.abs(event.deltaY) >= Math.abs(event.deltaX) ? -event.deltaY : event.deltaX;
      if (!axis) return;
      keyEdit = null;
      event.preventDefault();
      event.stopPropagation();
      if (event.timeStamp - last > 180 || lastId !== control.id) {
        pending = control.normal;
        remainder = 0;
      }
      last = event.timeStamp;
      lastId = control.id;
      const pixels = axis * (event.deltaMode === WheelEvent.DOM_DELTA_LINE ? 16
        : event.deltaMode === WheelEvent.DOM_DELTA_PAGE ? node.clientHeight : 1);
      remainder += pixels;
      const unit = event.shiftKey && !control.stepped ? 80 : 8;
      const ticks = Math.trunc(remainder / unit);
      if (!ticks) return;
      remainder -= ticks * unit;
      pending = Math.max(0, Math.min(1, pending + ticks * control.increment));
      // A trackpad scrolls many events a frame: one edit a frame.
      if (!wheelFrame) wheelFrame = requestAnimationFrame(() => { wheelFrame = 0; onChange(pending); });
    }, { passive: false });
    return { destroy: () => { stopBlur(); stop(); if (wheelFrame) cancelAnimationFrame(wheelFrame); } };
  }

  function key(event: KeyboardEvent) {
    if (onPress && (event.key === 'Enter' || event.key === ' ')) {
      event.preventDefault();
      event.stopPropagation();
      if (!event.repeat) onPress();
      return;
    }
    const step = control.increment * (event.shiftKey && !control.stepped ? 0.1 : 1);
    const pageStep = face && control.stepped ? step : 0.1;
    const deltas: Record<string, number> = { ArrowUp: step, ArrowRight: step, ArrowDown: -step, ArrowLeft: -step, PageUp: pageStep, PageDown: -pageStep };
    const delta = deltas[event.key];
    if (delta === undefined && !['Home', 'End', 'Delete', 'Backspace'].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    if (control.disabled) return;
    if (event.key === 'Delete' || event.key === 'Backspace') {
      keyEdit = null;
      onChange(null);
      return;
    }
    const previous = keyEdit?.id === control.id && event.timeStamp - keyEdit.at < 180 ? keyEdit.value : control.normal;
    const value = event.key === 'Home' ? 0 : event.key === 'End' ? 1 : Math.max(0, Math.min(1, previous + (delta ?? 0)));
    keyEdit = { id: control.id, at: event.timeStamp, value };
    onChange(value);
  }
</script>

{#snippet surface(className: string)}
  <div class={className} role="slider" tabindex={control.disabled ? -1 : 0}
    aria-label={cell ? `${control.name} screen cell` : control.name} aria-orientation={fader || touchscreen ? 'vertical' : 'horizontal'} data-gesture
    aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(view.normal * 100)}
    aria-valuetext={view.text} aria-disabled={control.disabled} use:wheelControl
    onfocus={() => { if (!control.disabled) onActive(false); }} onblur={() => { keyEdit = null; }}
    onpointerdown={down} onpointermove={move} onpointerup={finish}
    onpointercancel={finish} onlostpointercapture={finish} onkeydown={key}>
    {#if cell}
      <span class="gb-cell-label cf-doto cf-doto--13"><span>{control.label.toUpperCase()}</span><span>{hint}</span></span>
      <Segments value={view.segment} kind={14} height={phone ? 17 : 19} digits={5} align="left" />
      <span class="cf-parameter-bar" aria-hidden="true"><i style:width={`${view.normal * 100}%`}></i></span>
    {:else if touchscreen}
      <span class="cx-touch-track" aria-hidden="true"><i></i>{#if control.live !== undefined && !control.disabled}<b class="cx-touch-live" style:bottom={`${control.live * 100}%`}></b>{/if}</span>
    {:else if face && fader}
      <span class="cf-face-fader-slot" aria-hidden="true"></span>
      <span class="cf-face-fader-scale" aria-hidden="true"></span>
      <span class="cf-face-fader-travel" aria-hidden="true">
        <span class="cf-face-fader-position" style:transform={`translateY(${(1 - view.normal) * 100}%)`}>
          <span class="cf-face-blade"><i></i></span>
        </span>
        {#if control.live !== undefined}
          <span class="cf-face-fader-position" style:transform={`translateY(${(1 - control.live) * 100}%)`}><i class="cf-face-fader-live"></i></span>
        {/if}
      </span>
    {:else if face}
      <svg class="cf-face-ring" viewBox="0 0 100 100" aria-hidden="true">
        {#if face.kit === 'acid'}
          <path class="cf-face-ticks" d={ticks} />
          <path class="cf-face-ticks is-lit" d={litTicks} />
        {:else}
          {#each dots as { x, y, i } (i)}<circle cx={x} cy={y} r={phone ? 3 : 2.7} />{/each}
          <path class="cf-face-dots" d={litPath} />
        {/if}
        {#if face.printDetents}
          {#each dots as { i, legendX, legendY } (i)}
            {@const label = face.labels[i] ?? ''}
            {@const wave = face.printDetents === 'wave' ? waveMarks[label] : undefined}
            {#if wave}
              <path class="cf-face-wave-mark" class:is-selected={i === position} d={wave} transform={`translate(${legendX} ${legendY})`} />
            {:else}
              <text class="cf-face-detent-mark" class:is-selected={i === position} x={legendX} y={legendY}
                dominant-baseline="central" text-anchor="middle">{label}</text>
            {/if}
          {/each}
        {/if}
        {#if liveDot}<circle class="cf-face-live-dot" cx={liveDot.x} cy={liveDot.y} r="4.3" />{/if}
      </svg>
      {#if skin?.kind === 'art'}<KnobArtwork cap={skin} value={view.normal} />
      {:else if skin?.id === 'round' || skin?.id === 'wing'}
        <div class="cf-knob-cap" aria-hidden="true"><span class={wing ? 'cf-knob-wing' : 'cf-knob-turn'}><span class="cf-knob-ptr"></span></span></div>
      {:else}<span class="cf-face-cap" class:is-skin={!!dial} data-dial={dial ?? face?.kit} aria-hidden="true"><span class="cf-face-dial"><i></i></span></span>{/if}
    {:else if fader}
      {#if control.marks}
        <span class="cf-fader-ticks is-scale" aria-hidden="true">{#each control.marks as mark (mark.at)}<i class:is-major={mark.major} class:is-unity={onPan && mark.major} style:bottom={`${mark.at * 100}%`}></i>{/each}</span>
      {:else}
        <span class="cf-fader-ticks" aria-hidden="true">{#each Array(9) as _, i (i)}<i class:is-major={i % 4 === 0}></i>{/each}</span>
      {/if}
      <span class="cf-fader-slot" aria-hidden="true"></span>
      <span class="cf-fader-ladder" aria-hidden="true">{#if meter}<i class="is-clip" class:is-on={meter.clip}></i>{#each ladder(meter, 11) as light, i (i)}<i class:is-on={light.on} class:is-warn={light.warn} class:is-ref={light.reference}></i>{/each}{:else}{#each Array(12) as _, i (i)}<i class:is-on={12 - i <= view.normal * 12} class:is-hot={i < 3}></i>{/each}{/if}</span>
      <span class="cf-fader-cap" aria-hidden="true" style:bottom={`calc((100% - 26px) * ${view.normal})`}></span>
    {:else}
      <svg class="cf-knob-ring" viewBox="0 0 100 100" aria-hidden="true">
        {#each dots as { x, y, i } (i)}<circle cx={x} cy={y} r={phone ? 3.6 : 3.1} />{/each}
      </svg>
      <svg class="cf-knob-ring is-lit" viewBox="0 0 100 100" aria-hidden="true">
        <path class="cf-knob-halo" d={litPath} /><path d={litPath} />
      </svg>
      {#if liveDot}<svg class="cf-knob-ring is-live" viewBox="0 0 100 100" aria-hidden="true"><circle cx={liveDot.x} cy={liveDot.y} r={phone ? 4.6 : 4.1} /></svg>{/if}
      {#if skin?.kind === 'art'}
        <KnobArtwork cap={skin} value={view.normal} />
      {:else if dial}
        <span class="cf-face-cap is-skin" data-dial={dial} aria-hidden="true"><span class="cf-face-dial"><i></i></span></span>
      {:else}
        <div class="cf-knob-cap" aria-hidden="true">
          <span class={wing ? 'cf-knob-wing' : 'cf-knob-turn'}><span class="cf-knob-ptr"></span></span>
        </div>
      {/if}
    {/if}
    {#if hint && !cell}<kbd class="gb-control-letter value-11" aria-hidden="true">{hint}</kbd>{/if}
  </div>
{/snippet}

{#if face}
  <div class={`cf-face-control is-${face.kind}`} class:is-encoder={face.encoder} class:has-printed-detents={!!face.printDetents} style:--cf-cap={control.cap}
    style:--cf-angle={`${-135 + 270 * (control.stepped ? position / intervals : view.normal)}deg`}>
    <span class="cf-face-legend">{control.label}</span>
    {#if face.kind === 'lamp'}
      <button type="button" class="cf-face-lamp" role="switch" aria-label={control.name} aria-checked={selected === 1}
        disabled={control.disabled} onclick={() => choose(1 - selected)}><i aria-hidden="true"></i></button>
    {:else if face.kind === 'switch'}
      <div class="cf-face-choices" role="group" aria-label={control.name}>
        {#each face.labels as label, index (index)}
          <button type="button" class="cf-face-choice" aria-label={`${control.name}: ${label}`} aria-pressed={selected === index}
            disabled={control.disabled} onclick={() => choose(index)}><i aria-hidden="true"></i>{label}</button>
        {/each}
      </div>
    {:else}
      {@render surface(fader ? 'cf-face-fader' : 'cf-face-knob')}
      {#if face.kind === 'selector' && !face.printDetents}
        <span class="cf-face-detents" aria-hidden="true">{face.labels[0]} <b>·</b> {face.labels.at(-1)}</span>
      {/if}
    {/if}
    <span class="cf-face-value">{view.text}</span>
  </div>
{:else if cell}
  <div class="gb-cell" class:is-active={active} style:--cf-led={control.light}>
    {@render surface('gb-cell-body')}
  </div>
{:else if touchscreen}
  <div class="cx-touch-slider" class:is-active={active} class:is-bipolar={control.bipolar} style:--slide-colour={control.light}
    style:--slide-start={`${control.bipolar ? Math.min(view.normal, 0.5) * 100 : 0}%`}
    style:--slide-length={`${(control.bipolar ? Math.abs(view.normal - 0.5) : view.normal) * 100}%`}>
    <span class="cx-touch-label">{control.label}</span>
    {@render surface('cx-touch-surface')}
    <span class="cx-touch-value">{control.disabled ? '—' : view.segment}</span>
  </div>
{:else if fader}
  <div class="cf-fader" class:is-active={active} style:--cf-len={length ?? (compact ? (phone ? '72px' : '96px') : (phone ? '176px' : '196px'))} style:--cf-led={control.light}>
    {@render surface('cf-fader-body')}
    <div class="cf-legend-block"><span class="value-11">{view.text}</span>{#if !compact}<span class="label-11 cf-label cf-legend">{control.label}</span>{/if}</div>
  </div>
{:else}
  <div class={`cf-knob cf-knob--${large ? 'lg' : phone || compact ? 'sm' : 'md'} cf-cap--${capClass(control.tone)} cf-show--never`}
    class:is-active={active} class:is-disabled={control.disabled} class:cf-knob--stepped={wing}
    style:--cf-angle={`${-135 + 270 * view.normal}deg`} style:--cf-led={control.light} style:--cf-cap={control.cap}>
    {@render surface('cf-knob-body')}
    {#if !bare}<div class="cf-legend-block"><span class="label-11 cf-label cf-legend">{control.label}</span>{#if compact && !hideValue && !control.disabled}<span class="gb-knob-value value-11">{view.text}</span>{/if}</div>{/if}
  </div>
{/if}
