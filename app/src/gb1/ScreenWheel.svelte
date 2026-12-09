<script lang="ts">
  import Control from './Control.svelte';
  import type { Bank, ControlModel } from './controls';

  /** The screen's slider wheel, on the right for the thumb: a vertical drag
   * changes a slider, a sideways drag (or scroll) turns to the next bank of
   * four, and the carousel strip below turns it too, by tap or drag. The wheel wraps. */
  let { banks, index, controls, linkedControl, onTurn, onChange, onActive }: {
    banks: Bank[];
    /** The bank showing. */
    index: number;
    /** That bank's controls, as the screen shows them (step locks, live values). */
    controls: ControlModel[];
    linkedControl: string | null;
    onTurn: (id: string) => void;
    onChange: (control: ControlModel, value: number | null) => void;
    onActive: (control: ControlModel, held: boolean) => void;
  } = $props();

  const bank = $derived(banks[index]);
  let swipe = $state(0);
  let settling = $state(false);

  function turnWheel(direction: number) {
    if (banks.length < 2) return;
    const n = banks.length;
    onTurn(banks[(((index + direction) % n) + n) % n]!.id);
  }

  /** A sideways drag on a slider: the bank follows the finger, and past a
   * third of a slider's width it turns to the next one (left) or the
   * previous one (right), sliding in from the far side. */
  function swipeBanks(dx: number, done: boolean) {
    settling = false;
    if (!done) {
      swipe = banks.length > 1 ? dx : dx / 4;
      return;
    }
    const turn = Math.abs(dx) > 36 && banks.length > 1 ? (dx < 0 ? 1 : -1) : 0;
    if (turn) {
      turnWheel(turn);
      swipe = turn * 48;
    }
    requestAnimationFrame(() => {
      settling = true;
      swipe = 0;
    });
  }

  let rail = $state<HTMLDivElement>();
  let drag: { pointer: number; x: number; stride: number } | null = null;
  let suppressClick = false;
  $effect(() => {
    const current = index;
    const strip = rail;
    const tab = strip?.querySelectorAll<HTMLElement>('.cx-bank-tab')[current];
    if (!strip || !tab) return;
    strip.scrollLeft = tab.offsetLeft - (strip.clientWidth - tab.offsetWidth) / 2;
  });

  function grab(event: PointerEvent) {
    if (event.button !== 0 || drag) return;
    const first = rail?.querySelector('.cx-bank-tab');
    if (!first) return;
    (event.target as Element).setPointerCapture(event.pointerId);
    suppressClick = false;
    drag = { pointer: event.pointerId, x: event.clientX, stride: first.getBoundingClientRect().width };
  }

  function rotate(event: PointerEvent) {
    if (!drag || event.pointerId !== drag.pointer) return;
    const travel = drag.x - event.clientX;
    const stride = drag.stride * 0.65;
    const steps = Math.trunc(travel / stride);
    if (!steps) return;
    suppressClick = true;
    drag.x -= steps * stride;
    turnWheel(steps);
  }

  function release(event: PointerEvent) {
    if (drag?.pointer === event.pointerId) drag = null;
  }

  /** The LED arrows turn one bank per press and keep turning while held. */
  let repeat: ReturnType<typeof setTimeout> | undefined;
  function holdArrow(direction: number, event: PointerEvent) {
    if (event.button !== 0) return;
    stopArrow();
    turnWheel(direction);
    const again = (delay: number) => { repeat = setTimeout(() => { turnWheel(direction); again(180); }, delay); };
    again(420);
  }
  function stopArrow() { clearTimeout(repeat); repeat = undefined; }
  $effect(() => stopArrow);

  function pick(id: string, event: MouseEvent) {
    if (suppressClick && event.detail > 0) { suppressClick = false; return; }
    onTurn(id);
  }

  /** Trackpads and mice turn the wheel with a sideways scroll. */
  function wheelBanks(node: HTMLElement) {
    let travel = 0;
    let last = 0;
    const listener = (event: WheelEvent) => {
      if (event.ctrlKey || event.metaKey) return;
      const railTarget = event.target instanceof Node && rail?.contains(event.target);
      if (!railTarget && Math.abs(event.deltaX) <= Math.abs(event.deltaY)) return;
      event.preventDefault();
      if (event.timeStamp - last > 400) travel = 0;
      last = event.timeStamp;
      const delta = Math.abs(event.deltaX) > Math.abs(event.deltaY) ? event.deltaX : event.deltaY;
      travel += delta * (event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? node.clientWidth : 1);
      if (Math.abs(travel) < 60) return;
      const steps = Math.trunc(travel / 60);
      turnWheel(steps);
      travel -= steps * 60;

    };
    node.addEventListener('wheel', listener, { passive: false });
    return { destroy: () => node.removeEventListener('wheel', listener) };
  }
</script>

<div class="cx-screen-controls" role="group" aria-roledescription="wheel" aria-label={`Screen sliders: ${bank?.name ?? ''}`}
  use:wheelBanks>
  <div class="cx-screen-sliders" class:is-settling={settling} style:transform={swipe ? `translateX(${swipe}px)` : undefined}
    style:opacity={swipe ? Math.max(0.35, 1 - Math.abs(swipe) / 240) : undefined}>
    {#each controls as control (control.id)}
      <div class="cx-slide">
        <Control {control} phone={false} touchscreen active={linkedControl === control.id} onSwipe={swipeBanks}
          onChange={(value) => onChange(control, value)} onActive={(held) => onActive(control, held)} />
      </div>
    {/each}
  </div>
  <!-- The bank wheel: three banks showing, the current one centred, LED
       arrows either side. It turns as the finger passes each detent, by a
       sideways scroll, or by tapping (or holding) an arrow. -->
  <div class="cx-bank-wheel">
    {#snippet arrow(direction: number)}
      <button type="button" class="cx-bank-arrow" aria-label={direction < 0 ? 'Previous bank' : 'Next bank'} disabled={banks.length < 2}
        onpointerdown={(event) => holdArrow(direction, event)} onpointerup={stopArrow} onpointerleave={stopArrow} onpointercancel={stopArrow}
        onclick={(event) => { if (event.detail === 0) turnWheel(direction); }}>
        <svg viewBox="0 0 20 16" aria-hidden="true"><path d={direction < 0 ? 'M10 2L4 8l6 6M16 2l-6 6 6 6' : 'M4 2l6 6-6 6M10 2l6 6-6 6'} /></svg>
      </button>
    {/snippet}
    {@render arrow(-1)}
    <div class="cx-bank-rail" role="tablist" tabindex="-1" aria-label="Slider banks" bind:this={rail}
      onpointerdown={grab} onpointermove={rotate} onpointerup={release} onpointercancel={release} onlostpointercapture={release}>
      {#each banks as entry, i (entry.id)}
        <button type="button" role="tab" class="cx-bank-tab" aria-selected={i === index} aria-label={`${entry.name} bank`}
          onclick={(event) => pick(entry.id, event)}>{entry.name}</button>
      {/each}
    </div>
    {@render arrow(1)}
  </div>
</div>
