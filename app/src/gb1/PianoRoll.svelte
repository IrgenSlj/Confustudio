<script lang="ts" module>
  /** Scales as semitone sets above the key note. */
  export const SCALES: Record<string, number[]> = {
    Chromatic: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
    Major: [0, 2, 4, 5, 7, 9, 11],
    Minor: [0, 2, 3, 5, 7, 8, 10],
    Dorian: [0, 2, 3, 5, 7, 9, 10],
    Phrygian: [0, 1, 3, 5, 7, 8, 10],
    'Minor pent.': [0, 3, 5, 7, 10],
    'Major pent.': [0, 2, 4, 7, 9],
    Blues: [0, 3, 5, 6, 7, 10],
  };
  export const KEYS = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
</script>

<script lang="ts">
  import { tick, untrack } from 'svelte';
  import Segments from './Segments.svelte';
  import { light, noteName, toneOf, type Track } from './controls';

  let { track, pattern, selected, playhead, octave, phone, scale = $bindable({ key: 0, name: 'Chromatic' }), onSelect, onPlace, onRemove, onVelocity, onLength, onPlay, onOctave }: {
    track: Track | undefined;
    pattern: number;
    selected: number;
    playhead: number;
    octave: number;
    phone: boolean;
    /** Highlighted key and scale. A view aid: notes outside stay playable. */
    scale?: { key: number; name: string };
    onSelect: (step: number) => void;
    onPlace: (step: number, row: number, from?: number) => boolean;
    onRemove: (step: number) => void;
    onVelocity: (step: number, velocity: number) => void;
    /** A note's own gate in steps; `null` goes back to the track's. */
    onLength: (step: number, length: number | null) => void;
    onPlay: (row: number) => void;
    onOctave: (octave: number) => void;
  } = $props();

  const bindings = 'ZSXDCVGBHNJM';
  const lane = $derived(track?.kind === 'melodic' ? track : null);
  const steps = $derived(lane?.patterns[pattern] ?? []);
  const length = $derived(lane?.length ?? 0);
  const pageSize = 16;
  const firstStep = $derived(Math.floor(selected / pageSize) * pageSize);
  const columns = $derived(Array.from({ length: pageSize }, (_, i) => firstStep + i));
  const visibleSteps = $derived(steps.slice(firstStep, Math.min(firstStep + pageSize, length)));
  const columnWidth = 100 / pageSize;
  const current = $derived(steps[selected]);
  const start = $derived(octave * 12);
  // The roll spans the track's own rows: pitches the track cannot play are
  // not worth a screen of empty lanes. Chromatic gaps inside the range stay,
  // greyed, so the keyboard reads like a keyboard.
  const lowest = $derived(Math.min(...(lane?.rows ?? [0]).map(Math.floor)));
  const highest = $derived(Math.max(lowest + 11, ...(lane?.rows ?? [0]).map(Math.ceil)));
  const pitches = $derived(Array.from({ length: highest - lowest + 1 }, (_, i) => highest - i));
  const rowOf = (pitch: number) => lane?.rows.indexOf(pitch) ?? -1;
  const keys = $derived(Array.from({ length: phone ? 12 : 24 }, (_, i) => ({ i, row: rowOf(start + i) })));
  const pitchClass = (pitch: number) => ((Math.round((lane?.root ?? 0) * 12 + pitch) % 12) + 12) % 12;
  const dark = (pitch: number) => [1, 3, 6, 8, 10].includes(pitchClass(pitch));
  const inScale = (pitch: number) => scale.name !== 'Chromatic' && (SCALES[scale.name] ?? []).includes((pitchClass(pitch) - scale.key + 12) % 12);
  const isKey = (pitch: number) => scale.name !== 'Chromatic' && pitchClass(pitch) === scale.key;
  let bodyHeight = $state(0);
  /** Rows share the roll's height (never thinner than a fingertip lane). */
  const rowHeight = $derived(Math.max(phone ? 18 : 15, Math.floor(bodyHeight / Math.max(1, pitches.length))));
  let grid = $state<HTMLDivElement>();
  let scroll = $state<HTMLDivElement>();
  let drag = $state<{ pointer: number; from: number; x: number; y: number; step: number; row: number } | null>(null);
  let velocityPointer: number | null = null;
  /** Dragging a note's end: its gate follows the finger in quarter steps. */
  let resize = $state<{ pointer: number; step: number; left: number; column: number; length: number } | null>(null);
  const LENGTH_SNAP = 0.25;
  const gateOf = (index: number) => resize?.step === index ? resize.length : steps[index]?.length ?? lane?.gate ?? 1;
  const fmtLength = (steps: number) => `${+steps.toFixed(2)} step${steps === 1 ? '' : 's'}`;

  function resizeStart(event: PointerEvent, index: number) {
    if (event.button !== 0 || !grid) return;
    event.stopPropagation();
    event.preventDefault();
    const rect = grid.getBoundingClientRect();
    const column = rect.width / pageSize;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    resize = { pointer: event.pointerId, step: index, left: rect.left + (index - firstStep) * column, column, length: gateOf(index) };
    onSelect(index);
  }
  function resizeMove(event: PointerEvent) {
    if (resize?.pointer !== event.pointerId) return;
    const raw = (event.clientX - resize.left) / resize.column;
    resize.length = Math.max(LENGTH_SNAP, Math.min(64, Math.round(raw / LENGTH_SNAP) * LENGTH_SNAP));
  }
  function resizeEnd(event: PointerEvent) {
    if (resize?.pointer !== event.pointerId) return;
    const done = resize;
    resize = null;
    if (done.length !== (steps[done.step]?.length ?? lane?.gate)) onLength(done.step, done.length);
  }
  function resizeKey(event: KeyboardEvent, index: number) {
    const delta = event.key === 'ArrowRight' || event.key === 'ArrowUp' ? LENGTH_SNAP
      : event.key === 'ArrowLeft' || event.key === 'ArrowDown' ? -LENGTH_SNAP : 0;
    if (event.key === 'Delete' || event.key === 'Backspace') onLength(index, null);
    else if (delta) onLength(index, Math.max(LENGTH_SNAP, Math.min(64, gateOf(index) + delta)));
    else return;
    event.preventDefault();
    event.stopPropagation();
  }

  $effect(() => {
    const trackId = lane?.id;
    const element = scroll;
    const bound = start;
    if (trackId === undefined || !element) return;
    untrack(() => {
      const row = lane?.patterns[pattern]?.[selected]?.row;
      const pitch = row === undefined ? bound + 5 : lane?.rows[row] ?? bound;
      element.scrollTop = Math.max(0, (highest - pitch) * rowHeight - element.clientHeight / 2);
    });
  });

  function selectOrMove(step: number, row: number, from?: number, focus = false) {
    if (row < 0 || !onPlace(step, row, from) || !focus) return;
    void tick().then(() => grid?.querySelector<HTMLButtonElement>(`[data-note-index="${step}"]`)?.focus());
  }

  function pointerMove(event: PointerEvent) {
    if (!grid || drag?.pointer !== event.pointerId) return;
    const rect = grid.getBoundingClientRect();
    drag.step = Math.max(firstStep, Math.min(length - 1, firstStep + Math.floor((event.clientX - rect.left) / rect.width * pageSize)));
    const rowPixels = rect.height / pitches.length;
    const pitch = pitches[Math.max(0, Math.min(pitches.length - 1, Math.floor((event.clientY - rect.top) / rowPixels)))];
    if (pitch !== undefined) drag.row = rowOf(pitch);
  }

  function key(event: KeyboardEvent, step: number, row: number) {
    if (!lane) return;
    const direction = event.key === 'ArrowUp' || event.key === 'ArrowRight' ? 1 : -1;
    const activeStep = steps[step];
    switch (event.key) {
      case 'ArrowLeft':
      case 'ArrowRight':
        if (!event.shiftKey && step + direction >= 0 && step + direction < length) selectOrMove(step + direction, row, step, true);
        break;
      case 'ArrowUp':
      case 'ArrowDown': {
        const pitch = lane.rows[row]!;
        if (event.altKey && activeStep) onVelocity(step, activeStep.velocity + direction * 0.05);
        else selectOrMove(step, rowOf(pitch + direction), step);
        break;
      }
      case 'Backspace':
      case 'Delete':
        onRemove(step);
        break;
      default: return;
    }
    event.preventDefault();
    event.stopPropagation();
  }
</script>

{#if lane}
  <div class="cf-roll" style:--cf-led={light(toneOf(lane))} style:--gb-row={rowHeight + 'px'}>
    <div class="cf-roll-top" aria-hidden="true">
      <span class="cf-roll-corner value-11">{current ? noteName(lane, current.row ?? 0) : 'PITCH'}</span>
      <div class="cf-roll-beats">
        {#each columns as step (step)}
          <span class="cf-roll-step" class:is-beat={step % 4 === 0} class:is-end={step === length - 1} class:is-now={playhead === step}>
            {#if step < length}
              {#if step % 4 === 0}<span class="value-11">{step / 4 + 1}</span>{:else}<i></i>{/if}
            {/if}
          </span>
        {/each}
        {#if length === firstStep + pageSize}<span class="cf-roll-endmark value-11">END</span>{/if}
      </div>
    </div>
    <div class="cf-roll-body" bind:this={scroll} bind:clientHeight={bodyHeight}>
      <div class="cf-roll-inner">
        <div class="cf-roll-gutter">
          {#each pitches as pitch (pitch)}
            {@const row = rowOf(pitch)}
            <button type="button" class="cf-roll-key" class:is-black={dark(pitch)} class:is-white={!dark(pitch)} class:is-scale={inScale(pitch)} class:is-key={isKey(pitch)} class:is-bound={pitch >= start && pitch < start + 12}
              style:height={rowHeight + 'px'} aria-label={row >= 0 ? `Play ${noteName(lane, row)}` : 'Outside track scale'} tabindex="-1"
              disabled={row < 0} onclick={() => onPlay(row)}>
              <span class="value-11">{row >= 0 ? noteName(lane, row) : ''}</span>
              {#if row >= 0}<span class="cf-roll-bind value-11" aria-hidden="true">{bindings[pitch - start] ?? ''}</span>{/if}
            </button>
          {/each}
        </div>
        <div class="cf-roll-grid gb-roll-grid" bind:this={grid}>
          {#each pitches as pitch (pitch)}
            {@const row = rowOf(pitch)}
            <div class="gb-roll-row" class:is-black={dark(pitch)} class:is-scale={inScale(pitch)} class:is-key={isKey(pitch)}>
              {#each columns as step (step)}
                <button type="button" tabindex="-1" disabled={row < 0 || step >= length} class:is-beat={step % 4 === 0} class:is-end={step === length - 1}
                  aria-label={step >= length ? 'Outside track length' : row >= 0 ? `Add ${noteName(lane, row)} at step ${step + 1}` : 'Outside track scale'}
                  onclick={() => selectOrMove(step, row)}></button>
              {/each}
            </div>
          {/each}
          {#if playhead >= firstStep && playhead < firstStep + pageSize}
            <div class="cf-roll-head" style:left={`${(playhead - firstStep) * columnWidth}%`} style:width={`${columnWidth}%`}></div>
          {/if}
          {#each visibleSteps as step, offset (firstStep + offset)}
            {#if step}
              {@const index = firstStep + offset}
              {@const row = step.row ?? 0}
              {@const pitch = lane.rows[row] ?? 0}
              {@const moving = drag?.from === index ? drag : null}
              <button type="button" class="cf-note" class:is-selected={selected === index} class:is-sounding={playhead === index} data-note-index={index}
                aria-label={`${noteName(lane, row)}, step ${index + 1}`} aria-pressed={selected === index}
                style:--vel={step.velocity} style:left={`${((moving?.step ?? index) - firstStep) * columnWidth}%`}
                style:top={`${(highest - (moving && moving.row >= 0 ? lane.rows[moving.row]! : pitch)) * rowHeight + 2}px`}
                style:width={`min(${(Math.min(firstStep + pageSize, length) - (moving?.step ?? index)) * columnWidth}%, ${gateOf(index) * columnWidth}%)`} style:height={`${rowHeight - 4}px`}
                onclick={() => { if (!drag) onSelect(index); }}
                onkeydown={(event) => key(event, index, row)}
                onpointerdown={(event) => {
                  if (event.button !== 0) return;
                  event.currentTarget.setPointerCapture(event.pointerId);
                  drag = { pointer: event.pointerId, from: index, x: event.clientX, y: event.clientY, step: index, row };
                  onSelect(index);
                }} onpointermove={pointerMove} onpointercancel={() => { drag = null; }}
                onpointerup={(event) => {
                  if (drag?.pointer !== event.pointerId) return;
                  const dragEnd = drag;
                  drag = null;
                  if (Math.hypot(event.clientX - dragEnd.x, event.clientY - dragEnd.y) > 5) selectOrMove(dragEnd.step, dragEnd.row, index);
                  if (dragEnd.step !== index) event.preventDefault();
                }}></button>
              {#if !moving}
                <span class="cf-note-end" role="slider" tabindex="-1" data-gesture
                  aria-label={`Length of ${noteName(lane, row)}, step ${index + 1}`} aria-valuemin={LENGTH_SNAP} aria-valuemax={64}
                  aria-valuenow={gateOf(index)} aria-valuetext={fmtLength(gateOf(index))}
                  style:left={`calc(${(index - firstStep + Math.min(gateOf(index), Math.min(firstStep + pageSize, length) - index)) * columnWidth}% - 7px)`}
                  style:top={`${(highest - pitch) * rowHeight + 2}px`} style:height={`${rowHeight - 4}px`}
                  onpointerdown={(event) => resizeStart(event, index)} onpointermove={resizeMove}
                  onpointerup={resizeEnd} onpointercancel={() => { resize = null; }}
                  onkeydown={(event) => resizeKey(event, index)}></span>
              {/if}
            {/if}
          {/each}
        </div>
      </div>
    </div>
    <div class="cf-roll-vel">
      <span class="cf-roll-corner value-11">VELO</span>
      <div class="cf-roll-lane">
        {#each [0, 25, 50, 75] as beat (beat)}<i class="cf-roll-lane-beat" style:left={beat + '%'}></i>{/each}
        {#each visibleSteps as step, offset (firstStep + offset)}
          {#if step}
            {@const index = firstStep + offset}
            <button type="button" class="cf-vel" class:is-selected={selected === index} aria-label={`Adjust velocity of step ${index + 1}`}
              style:left={`calc(${offset * columnWidth}% + 8px)`} style:height={`${step.velocity * 80}%`}
              onpointerdown={(event) => {
                if (event.button !== 0) return;
                event.currentTarget.setPointerCapture(event.pointerId);
                velocityPointer = event.pointerId;
                onSelect(index);
              }} onpointermove={(event) => {
                if (velocityPointer !== event.pointerId) return;
                const rect = event.currentTarget.parentElement!.getBoundingClientRect();
                onVelocity(index, (rect.bottom - 6 - event.clientY) / (rect.height - 12));
              }} onpointerup={() => { velocityPointer = null; }} onpointercancel={() => { velocityPointer = null; }}
              onkeydown={(event) => key(event, index, step.row ?? 0)}></button>
          {/if}
        {/each}
      </div>
    </div>
  </div>

  <div class="gb-roll-lower">
    <div class="gb-piano" style:--cf-led={light(toneOf(lane))} aria-label="Piano keyboard" role="group">
      {#each keys as { i, row } (i)}
        <button type="button" class="gb-piano-key" class:is-black={dark(start + i)}
          disabled={row < 0} aria-label={row >= 0 ? `Keyboard ${noteName(lane, row)}` : 'Outside track scale'} onclick={() => onPlay(row)}>
          <kbd aria-hidden="true">{bindings[i] ?? ''}</kbd>
        </button>
      {/each}
    </div>
    <div class="gb-roll-scale" role="group" aria-label="Scale">
      <label><span class="label-11">Key</span>
        <select value={scale.key} onchange={(event) => { scale = { ...scale, key: Number(event.currentTarget.value) }; }}>
          {#each KEYS as name, index (name)}<option value={index}>{name}</option>{/each}
        </select></label>
      <label><span class="label-11">Scale</span>
        <select value={scale.name} onchange={(event) => { scale = { ...scale, name: event.currentTarget.value }; }}>
          {#each Object.keys(SCALES) as name (name)}<option value={name}>{name}</option>{/each}
        </select></label>
    </div>
    <div class="gb-octave">
      <button type="button" class="gb-text-key" aria-label="Octave down" disabled={octave <= -2} onclick={() => onOctave(octave - 1)}>−</button>
      <span class="cf-screen gb-octave-readout" aria-label={`Keyboard octave ${octave}`}><Segments value={`${octave > 0 ? '+' : ''}${octave}`} height={22} /></span>
      <button type="button" class="gb-text-key" aria-label="Octave up" disabled={octave >= 2} onclick={() => onOctave(octave + 1)}>+</button>
    </div>
    <div class="gb-roll-selection cf-screen" aria-label="Selected note">
      <span class="cf-doto cf-doto--13">NOTE {current ? noteName(lane, current.row ?? 0) : '—'}</span>
      {#if current}
        <div class="gb-roll-fields">
          <label>Pitch <select value={current.row ?? 0} onchange={(event) => selectOrMove(selected, Number(event.currentTarget.value), selected)}>
            {#each lane.rows as _, row (row)}<option value={row}>{noteName(lane, row)}</option>{/each}
          </select></label>
          <label>Step <input type="number" min="1" max={length} value={selected + 1}
            onchange={(event) => selectOrMove(event.currentTarget.valueAsNumber - 1, current.row ?? 0, selected)} /></label>
          <label>Velocity <input type="number" min="1" max="100" value={Math.round(current.velocity * 100)}
            onchange={(event) => onVelocity(selected, event.currentTarget.valueAsNumber / 100)} /></label>
          <label>Length <input type="number" min={LENGTH_SNAP} max="64" step={LENGTH_SNAP} value={current.length ?? lane.gate}
            aria-label="Note length in steps"
            onchange={(event) => { const v = event.currentTarget.valueAsNumber; if (Number.isFinite(v)) onLength(selected, Math.max(0.05, Math.min(64, v))); }} /></label>
          {#if current.length !== undefined}<button type="button" class="gb-text-key" onclick={() => onLength(selected, null)}
            title={`Back to the track's ${fmtLength(lane.gate)}`}>Track length</button>{/if}
        </div>
      {/if}
    </div>
  </div>
  {#if length > pageSize}
    <div class="cx-roll-pages" role="group" aria-label="Piano roll steps">
      {#each Array(Math.ceil(length / pageSize)) as _, index (index)}
        {@const first = index * pageSize}
        <button type="button" class="gb-text-key" aria-pressed={firstStep === first}
          aria-label={`Steps ${first + 1} to ${Math.min(first + pageSize, length)}`}
          onclick={() => onSelect(first)}>{first + 1}–{Math.min(first + pageSize, length)}</button>
      {/each}
    </div>
  {/if}
{:else}
  <div class="gb-roll-unavailable cf-screen"><span class="cf-label label-11">Piano roll</span><p>Select a melodic track to edit notes.</p></div>
{/if}
