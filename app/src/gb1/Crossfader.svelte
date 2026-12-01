<script lang="ts">
  /**
   * The performance crossfader: morphs every stored param from scene A to
   * scene B. Drag the cap either way along the slot (or up and down); tap A
   * or B to jump there; hold A or B to store the current sound in it.
   * Double tap the cap to centre it.
   */
  let { position, storedA, storedB, onMove, onStore }: {
    position: number;
    storedA: boolean;
    storedB: boolean;
    onMove: (position: number) => void;
    onStore: (side: 0 | 1) => void;
  } = $props();

  let slot = $state<HTMLDivElement>();
  let drag: { pointer: number; x: number; y: number; value: number } | null = null;
  let lastTap = 0;
  let stored = $state<0 | 1 | null>(null);

  function down(event: PointerEvent) {
    if (event.button !== 0) return;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    if (event.timeStamp - lastTap < 300) { lastTap = 0; onMove(0.5); return; }
    lastTap = event.timeStamp;
    drag = { pointer: event.pointerId, x: event.clientX, y: event.clientY, value: position };
  }

  function move(event: PointerEvent) {
    if (!drag || drag.pointer !== event.pointerId || !slot) return;
    const travel = slot.getBoundingClientRect().width;
    const delta = ((event.clientX - drag.x) + (drag.y - event.clientY)) / Math.max(1, travel - 40);
    if (Math.abs(delta) > 0.01) lastTap = 0;
    onMove(Math.max(0, Math.min(1, drag.value + delta)));
  }

  function up(event: PointerEvent) {
    if (drag?.pointer === event.pointerId) drag = null;
  }

  let hold: ReturnType<typeof setTimeout> | undefined;
  let held = false;
  function sideDown(event: PointerEvent, side: 0 | 1) {
    if (event.button !== 0) return;
    held = false;
    hold = setTimeout(() => {
      held = true;
      onStore(side);
      stored = side;
      setTimeout(() => { stored = null; }, 700);
    }, 550);
  }
  function sideUp(side: 0 | 1) {
    clearTimeout(hold);
    if (!held) onMove(side);
  }

  function key(event: KeyboardEvent) {
    const step = event.shiftKey ? 0.01 : 0.05;
    const next = { ArrowLeft: -step, ArrowDown: -step, ArrowRight: step, ArrowUp: step }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    event.stopPropagation();
    onMove(Math.max(0, Math.min(1, position + next)));
  }
</script>

<div class="cx-xfade" role="group" aria-label="Scene crossfader">
  <button type="button" class="cx-xfade-end" class:is-stored={storedA} class:is-flash={stored === 0} data-gesture
    aria-label="Scene A: tap to jump, hold to store the current sound"
    onpointerdown={(event) => sideDown(event, 0)} onpointerup={() => sideUp(0)} onpointercancel={() => clearTimeout(hold)}
    onkeydown={(event) => { if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); if (event.shiftKey) onStore(0); else onMove(0); } }}>A</button>
  <div class="cx-xfade-slot" bind:this={slot} role="slider" tabindex="0" aria-label="Morph from scene A to scene B" data-gesture
    aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(position * 100)} aria-orientation="horizontal"
    onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} onkeydown={key}>
    <span class="cx-xfade-ticks" aria-hidden="true">{#each Array(11) as _, i (i)}<i class:is-major={i % 5 === 0}></i>{/each}</span>
    <span class="cx-xfade-cap" aria-hidden="true" style:left={`calc(${position} * (100% - 40px))`}></span>
  </div>
  <button type="button" class="cx-xfade-end" class:is-stored={storedB} class:is-flash={stored === 1} data-gesture
    aria-label="Scene B: tap to jump, hold to store the current sound"
    onpointerdown={(event) => sideDown(event, 1)} onpointerup={() => sideUp(1)} onpointercancel={() => clearTimeout(hold)}
    onkeydown={(event) => { if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); if (event.shiftKey) onStore(1); else onMove(1); } }}>B</button>
</div>
