<script lang="ts">
  import { onMount, tick, type Snippet } from 'svelte';
  import { wheelOnControl } from './wheel';

  /**
   * The bench the instrument sits on. The device has a fixed design size and
   * is only ever scaled, never reflowed: at rest it fits the window, and a
   * pinch, ctrl-wheel or the zoom keys move in; a drag on the bench (not on
   * a control) pans; a double tap on the bench fits it again.
   *
   * Wide windows put the side gear beside the device, inside the same scaled
   * stage. Narrow (portrait) windows keep the device alone and show the side
   * gear as drawers at native size, so its controls stay finger-sized.
   */
  let { width, height: baseHeight, grow = 0, sideWidth, left, right, showLeft = true, showRight = true, device, onCloseDrawer, drawer = $bindable(null), sidesInline = $bindable(true), extra = $bindable(0) }: {
    width: number;
    /** The box's design height at rest. */
    height: number;
    /** Narrow windows may make the box up to this much taller, to fill a
     * tall screen with instrument instead of bench. */
    grow?: number;
    /** How much taller than `height` the box is now (out). */
    extra?: number;
    sideWidth: number;
    left?: Snippet;
    right?: Snippet;
    /** Wide windows: whether each side panel is open. Its place beside the
     * box stays reserved, so opening one never moves or rescales the box. */
    showLeft?: boolean;
    showRight?: boolean;
    device: Snippet;
    onCloseDrawer: () => void;
    drawer?: 'left' | 'right' | null;
    sidesInline?: boolean;
  } = $props();

  const GAP = 60;
  const MARGIN = 16;
  const MAX_ZOOM = 4;
  let viewport = $state({ w: window.innerWidth, h: window.innerHeight });
  let zoom = $state(1);
  let pan = $state({ x: 0, y: 0 });
  let element = $state<HTMLDivElement>();
  let touch = $state(false);
  onMount(() => {
    const pointer = matchMedia('(any-pointer: coarse)');
    const update = () => { touch = pointer.matches; };
    update();
    pointer.addEventListener('change', update);
    return () => pointer.removeEventListener('change', update);
  });


  $effect(() => {
    const ratio = viewport.w / Math.max(1, viewport.h);
    sidesInline = !touch && ratio > 1.15 && viewport.w >= 900;
    if (sidesInline) drawer = null;
  });
  /** The gear tabs hang this far off the box's right edge. */
  const TABS = 50;
  const contentWidth = $derived(sidesInline ? width + 2 * (sideWidth + GAP) : width + TABS);
  /** Narrow: as tall as the window's shape asks, within `grow`; whole pixels
   * so the box's rows never land between two. */
  /** Narrow windows keep a band of bench under the box for the zoom keys,
   * so they never cover the keys at the box's bottom edge. */
  const reserve = $derived(sidesInline ? 0 : 52);
  const height = $derived(sidesInline || !grow ? baseHeight : Math.round(Math.max(baseHeight, Math.min(baseHeight + grow,
    (viewport.h - 2 * MARGIN - reserve) * contentWidth / Math.max(1, viewport.w - 2 * MARGIN)))));
  $effect(() => { extra = height - baseHeight; });
  const fit = $derived(Math.min((viewport.w - 2 * MARGIN) / contentWidth, (viewport.h - 2 * MARGIN - reserve) / height));
  const scale = $derived(fit * zoom);
  /** Centred, then panned; panning is clamped so the device never leaves. */
  const offset = $derived.by(() => {
    const w = contentWidth * scale;
    const h = height * scale;
    const cx = (viewport.w - w) / 2;
    const cy = (viewport.h - reserve - h) / 2;
    const limitX = Math.max(0, (w - viewport.w) / 2 + MARGIN);
    const limitY = Math.max(0, (h - viewport.h) / 2 + MARGIN);
    return { x: cx + Math.max(-limitX, Math.min(limitX, pan.x)), y: cy + Math.max(-limitY, Math.min(limitY, pan.y)) };
  });

  $effect(() => {
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => {
      if (entry) viewport = { w: entry.contentRect.width, h: entry.contentRect.height };
    });
    observer.observe(element);
    return () => observer.disconnect();
  });

  /** Zoom to `next`, keeping the point under (x, y) still. */
  function zoomAt(next: number, x: number, y: number) {
    const clamped = Math.max(1, Math.min(MAX_ZOOM, next));
    if (clamped === 1) { zoom = 1; pan = { x: 0, y: 0 }; return; }
    const before = scale;
    const after = fit * clamped;
    // Content point under the cursor stays put.
    const px = (x - offset.x) / before;
    const py = (y - offset.y) / before;
    const w = contentWidth * after;
    const h = height * after;
    pan = { x: x - px * after - (viewport.w - w) / 2, y: y - py * after - (viewport.h - reserve - h) / 2 };
    zoom = clamped;
  }

  function onWheel(event: WheelEvent) {
    if (wheelOnControl(event) || drawer) return;
    if (event.ctrlKey || event.metaKey) {
      event.preventDefault();
      const box = element!.getBoundingClientRect();
      zoomAt(zoom * Math.exp(-event.deltaY * 0.01), event.clientX - box.left, event.clientY - box.top);
    } else if (zoom > 1 && !(event.target instanceof Element && event.target.closest('[data-stage-scroll]'))) {
      event.preventDefault();
      pan = { x: pan.x - event.deltaX, y: pan.y - event.deltaY };
    }
  }

  /** Pointers on the bench (not on a control): one pans, two pinch. */
  const pointers = new Map<number, { x: number; y: number }>();
  let pinch: { distance: number; zoom: number } | null = null;
  let lastTap = 0;
  const interactive = 'button, input, select, textarea, label, summary, a, [role="slider"], [role="button"], [data-gesture]';

  function down(event: PointerEvent) {
    if (drawer) return;
    const target = event.target as HTMLElement;
    if (target.closest(`${interactive}, [data-stage-scroll]`) && pointers.size === 0) return;
    pointers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    element?.setPointerCapture(event.pointerId);
    if (pointers.size === 2) {
      const [a, b] = [...pointers.values()];
      pinch = { distance: Math.hypot(a!.x - b!.x, a!.y - b!.y), zoom };
    } else if (event.timeStamp - lastTap < 300) {
      zoom = 1;
      pan = { x: 0, y: 0 };
      lastTap = 0;
    } else {
      lastTap = event.timeStamp;
    }
  }

  function move(event: PointerEvent) {
    const last = pointers.get(event.pointerId);
    if (!last) return;
    const next = { x: event.clientX, y: event.clientY };
    pointers.set(event.pointerId, next);
    if (pinch && pointers.size === 2) {
      const [a, b] = [...pointers.values()];
      const box = element!.getBoundingClientRect();
      zoomAt(pinch.zoom * Math.hypot(a!.x - b!.x, a!.y - b!.y) / pinch.distance, (a!.x + b!.x) / 2 - box.left, (a!.y + b!.y) / 2 - box.top);
    } else if (zoom > 1) {
      pan = { x: pan.x + next.x - last.x, y: pan.y + next.y - last.y };
    }
  }

  function up(event: PointerEvent) {
    pointers.delete(event.pointerId);
    if (pointers.size < 2) pinch = null;
  }

  /** Where the gear tabs start, from the bench's left edge: a drawer stops
   * short of them so Mixer, Seq and the rest stay in sight and in reach. */
  let tabEdge = $state<number | null>(null);
  $effect(() => {
    if (!drawer || !element) { tabEdge = null; return; }
    void viewport.w;
    const bench = element.getBoundingClientRect();
    const tabs = element.querySelector('.cx-tabs')?.getBoundingClientRect();
    const edge = tabs ? tabs.left - bench.left : null;
    // Only when the tabs are on screen and leave the drawer room to work.
    tabEdge = edge !== null && edge >= 260 && edge < bench.width ? edge : null;
  });

  /** A tap on the scrim closes the drawer; on a side tab (Mixer, Seq…)
   * it also goes through to the tab, so one tap changes the view. */
  async function scrimTap(event: MouseEvent) {
    const { clientX: x, clientY: y } = event;
    // Found by its box: the bench is inert under the scrim, so hit testing skips it.
    const below = [...document.querySelectorAll<HTMLButtonElement>('.cx-tab, .cx-fx-key')].find((key) => {
      const box = key.getBoundingClientRect();
      return x >= box.left && x <= box.right && y >= box.top && y <= box.bottom;
    });
    onCloseDrawer();
    await tick();
    if (below?.isConnected && !below.disabled) below.click();
  }

  function keys(event: KeyboardEvent) {
    // An open popover (the colour window) takes Escape for itself.
    if (event.defaultPrevented || document.querySelector('dialog:modal, :popover-open')) return;
    if (drawer) {
      // A drawer action can remove the focused element, leaving focus on the document.
      if (event.key === 'Escape') {
        event.preventDefault();
        onCloseDrawer();
      }
      return;
    }
    if (!(event.metaKey || event.ctrlKey)) return;
    const centre = [viewport.w / 2, viewport.h / 2] as const;
    if (event.key === '=' || event.key === '+') { event.preventDefault(); zoomAt(zoom * 1.25, ...centre); }
    else if (event.key === '-') { event.preventDefault(); zoomAt(zoom / 1.25, ...centre); }
    else if (event.key === '0') { event.preventDefault(); zoomAt(1, ...centre); }
  }
</script>

<svelte:window onkeydown={keys} />

<!-- svelte-ignore a11y_no_static_element_interactions (The bench only pans and zooms; every control inside is reachable by keyboard.) -->
<div class="cx-bench" bind:this={element} onwheel={onWheel} onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} onlostpointercapture={up}>
  <div class="cx-bench-content" class:is-small={scale < 0.5} inert={drawer !== null} style:width={`${contentWidth}px`} style:height={`${height}px`}
    style:transform={`translate(${offset.x}px, ${offset.y}px) scale(${scale})`}
    style:--cx-scale={scale} style:--cx-side={`${sideWidth}px`} style:--cx-gap={`${GAP}px`} style:--cx-device-w={`${width}px`}>
    {#if sidesInline && left}<div class="cx-bench-side is-left">{#if showLeft}{@render left()}{/if}</div>{/if}
    <div class="cx-bench-device">{@render device()}</div>
    {#if sidesInline && right}<div class="cx-bench-side is-right">{#if showRight}{@render right()}{/if}</div>{/if}
  </div>
  {#if !sidesInline && drawer}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (Escape and the close button also close the drawer.) -->
    <div class="cx-drawer-scrim" onclick={scrimTap}></div>
    <div class={`cx-drawer is-${drawer}`} role="dialog"
      style:width={tabEdge === null ? undefined : `min(420px, ${tabEdge - 6}px)`}
      style:right={tabEdge === null || drawer === 'left' ? undefined : `${(element?.clientWidth ?? 0) - tabEdge + 6}px`} aria-modal="true" aria-label={drawer === 'left' ? 'Instrument drawer' : 'Effects drawer'}>
      {@render (drawer === 'left' ? left : right)?.()}
    </div>
  {/if}
  {#if !sidesInline && zoom < MAX_ZOOM && !drawer}
    <button type="button" class="cx-fit cx-zoom-in label-11" class:has-fit={zoom > 1} inert={drawer !== null}
      onclick={() => zoomAt(zoom * 1.5, viewport.w / 2, viewport.h / 2)}>Zoom in</button>
  {/if}
  {#if zoom > 1 && !drawer}
    <button type="button" class="cx-fit label-11" inert={drawer !== null} onclick={() => { zoom = 1; pan = { x: 0, y: 0 }; }}>Fit</button>
  {/if}
</div>
