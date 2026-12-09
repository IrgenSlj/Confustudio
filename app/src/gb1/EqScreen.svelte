<script lang="ts">
  /** Fabulous EQ's screen: the exact response (drawn by Rust from the
   * params, 96 points), one node per band. Drag a node to move its frequency and gain,
   * scroll on it for Q, double-click to switch it off; tap an empty spot to
   * switch on the nearest free bell there. Arrow keys move the focused node
   * (Shift for big steps, Alt+arrows for Q). */
  const BANDS = 8;
  const KIND = ['cut', 'shelf', 'bell', 'bell', 'bell', 'bell', 'shelf', 'cut'] as const;
  const RANGE = 24;
  const W = 200;
  const H = 72;
  const PAD = 6;

  type Values = Record<string, number>;

  let { name, spectrum, values, curve, selected, onSelect, onSet, onHold }: {
    name: string;
    /** The EQ's output: 64 bands evenly in octaves from 20 Hz to 20 kHz,
     * shown from 0 to −72 dB (the screen telemetry analyser). */
    spectrum?: ArrayLike<number> | undefined;
    /** The block's params by id. */
    values: Values;
    /** Response in dB, evenly in octaves from 20 Hz to 20 kHz. */
    curve: number[];
    /** Band index 0–7. */
    selected: number;
    onSelect: (band: number) => void;
    /** New raw values by param id. */
    onSet: (values: Values) => void;
    onHold: (held: boolean) => void;
  } = $props();

  const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
  const xOf = (hz: number) => PAD + Math.log(hz / 20) / Math.log(1000) * (W - 2 * PAD);
  const hzOf = (x: number) => 20 * Math.pow(1000, clamp((x - PAD) / (W - 2 * PAD), 0, 1));
  const yOf = (db: number) => H / 2 - clamp(db, -RANGE, RANGE) / RANGE * (H / 2 - PAD);
  const dbOf = (y: number) => clamp((H / 2 - y) / (H / 2 - PAD) * RANGE, -RANGE, RANGE);
  const key = (band: number, field: string) => `b${band + 1}_${field}`;
  const on = (band: number) => (values[key(band, 'on')] ?? 0) >= 0.5;

  const path = $derived(curve.map((db, i) => `${i ? 'L' : 'M'}${(PAD + i / (curve.length - 1) * (W - 2 * PAD)).toFixed(1)} ${yOf(db).toFixed(1)}`).join(' '));
  /** Where each band's node sits: its frequency, and its gain (a cut sits on
   * the curve at its corner). */
  const nodes = $derived(Array.from({ length: BANDS }, (_, band) => {
    const freq = values[key(band, 'freq')] ?? 1000;
    const index = Math.round(Math.log(freq / 20) / Math.log(1000) * (curve.length - 1));
    const db = KIND[band] === 'cut' ? curve[clamp(index, 0, curve.length - 1)] ?? 0 : values[key(band, 'gain')] ?? 0;
    return { band, x: xOf(freq), y: yOf(db), on: on(band), freq, db };
  }));

  /** The analyser's bands as bars, one path. */
  const bars = $derived.by(() => {
    if (!spectrum?.length) return '';
    const bw = (W - 2 * PAD) / spectrum.length;
    let d = '';
    for (let band = 0; band < spectrum.length; band++) {
      const top = PAD + Math.min(1, Math.max(0, -spectrum[band]! / 72)) * (H - 2 * PAD);
      d += `M${(PAD + band * bw).toFixed(1)} ${(H - PAD).toFixed(1)}V${top.toFixed(1)}h${(bw * 0.85).toFixed(2)}V${H - PAD}Z`;
    }
    return d;
  });

  let svg: SVGSVGElement;
  let dragging = $state<number | null>(null);
  let moved = false;

  function point(event: PointerEvent | MouseEvent) {
    const box = svg.getBoundingClientRect();
    return { x: (event.clientX - box.left) / box.width * W, y: (event.clientY - box.top) / box.height * H };
  }

  function grab(band: number, event: PointerEvent) {
    event.stopPropagation();
    dragging = band;
    moved = false;
    onSelect(band);
    (event.currentTarget as Element).setPointerCapture(event.pointerId);
    onHold(true);
  }

  function move(event: PointerEvent) {
    if (dragging === null) return;
    moved = true;
    const p = point(event);
    const band = dragging;
    const next: Values = { [key(band, 'freq')]: Math.round(hzOf(p.x)) };
    if (KIND[band] !== 'cut') next[key(band, 'gain')] = Math.round(dbOf(p.y) * 10) / 10;
    if (!on(band)) next[key(band, 'on')] = 1;
    onSet(next);
  }

  function drop() {
    if (dragging === null) return;
    dragging = null;
    onHold(false);
  }

  /** Tap on empty screen: the nearest free bell switches on there. */
  function add(event: PointerEvent) {
    if (event.target !== svg && !(event.target as Element).classList.contains('cf-eq-hit')) return;
    const p = point(event);
    const hz = hzOf(p.x);
    const free = [2, 3, 4, 5].filter((band) => !on(band));
    if (!free.length) return;
    const band = free.reduce((best, b) => Math.abs(Math.log((values[key(b, 'freq')] ?? 1000) / hz)) < Math.abs(Math.log((values[key(best, 'freq')] ?? 1000) / hz)) ? b : best);
    onSelect(band);
    onSet({ [key(band, 'on')]: 1, [key(band, 'freq')]: Math.round(hz), [key(band, 'gain')]: Math.round(dbOf(p.y) * 10) / 10 });
  }

  function q(band: number, factor: number) {
    onSet({ [key(band, 'q')]: clamp((values[key(band, 'q')] ?? 1) * factor, 0.1, 18) });
  }

  function wheel(band: number, event: WheelEvent) {
    event.preventDefault();
    onSelect(band);
    q(band, event.deltaY < 0 ? 1.1 : 1 / 1.1);
  }

  function nudge(band: number, event: KeyboardEvent) {
    const big = event.shiftKey;
    const freq = values[key(band, 'freq')] ?? 1000;
    const gain = values[key(band, 'gain')] ?? 0;
    const k = event.key;
    if (event.altKey && (k === 'ArrowUp' || k === 'ArrowDown')) q(band, k === 'ArrowUp' ? 1.1 : 1 / 1.1);
    else if (k === 'ArrowLeft' || k === 'ArrowRight') onSet({ [key(band, 'freq')]: Math.round(clamp(freq * Math.pow(2, (k === 'ArrowRight' ? 1 : -1) * (big ? 1 : 1 / 12)), 20, 20000)) });
    else if ((k === 'ArrowUp' || k === 'ArrowDown') && KIND[band] !== 'cut') onSet({ [key(band, 'gain')]: clamp(Math.round((gain + (k === 'ArrowUp' ? 1 : -1) * (big ? 3 : 0.5)) * 10) / 10, -RANGE, RANGE) });
    else if (k === 'Enter' || k === ' ') onSet({ [key(band, 'on')]: on(band) ? 0 : 1 });
    else return;
    event.preventDefault();
  }

  const label = (band: number) => KIND[band] === 'cut' ? (band === 0 ? 'Low cut' : 'High cut') : KIND[band] === 'shelf' ? (band === 1 ? 'Low shelf' : 'High shelf') : `Bell ${band - 1}`;
  const hz = (f: number) => f >= 1000 ? `${(f / 1000).toFixed(f >= 10000 ? 1 : 2)} kHz` : `${Math.round(f)} Hz`;
</script>

<svg bind:this={svg} class="cf-eq" viewBox={`0 0 ${W} ${H}`} role="group" aria-label={`${name} curve`}
  onpointerdown={add} onpointermove={move} onpointerup={drop} onpointercancel={drop}>
  <rect class="cf-eq-hit" x="0" y="0" width={W} height={H} />
  {#each [100, 1000, 10000] as f (f)}<line class="cf-eq-grid" x1={xOf(f)} x2={xOf(f)} y1={PAD} y2={H - PAD} />{/each}
  <!-- One path for all the bars: a single attribute changes per frame. -->
  {#if bars}<path class="cf-eq-spectrum" d={bars} />{/if}
  <line class="cf-eq-zero" x1={PAD} x2={W - PAD} y1={yOf(0)} y2={yOf(0)} />
  <path class="cf-eq-fill" d={`${path} L${W - PAD} ${yOf(0)} L${PAD} ${yOf(0)} Z`} />
  <path class="cf-eq-line" d={path} />
  <!-- Only bands that are on show on the screen; the switches below add one. -->
  {#each nodes.filter((node) => node.on) as node (node.band)}
    <g class="cf-eq-node" class:is-on={node.on} class:is-selected={selected === node.band} class:is-held={dragging === node.band}
      role="slider" tabindex="0" aria-label={`${name} ${label(node.band)}`} aria-valuemin={20} aria-valuemax={20000} aria-valuenow={Math.round(node.freq)}
      aria-valuetext={`${label(node.band)} ${node.on ? 'on' : 'off'}, ${hz(node.freq)}${KIND[node.band] === 'cut' ? '' : `, ${node.db > 0 ? '+' : ''}${node.db.toFixed(1)} dB`}`}
      onpointerdown={(event) => grab(node.band, event)} onwheel={(event) => wheel(node.band, event)} onkeydown={(event) => nudge(node.band, event)}
      onfocus={() => onSelect(node.band)}
      ondblclick={() => { if (!moved) onSet({ [key(node.band, 'on')]: on(node.band) ? 0 : 1 }); }}>
      <circle cx={node.x} cy={node.on ? node.y : yOf(0)} r="5" />
      <text x={node.x} y={(node.on ? node.y : yOf(0)) + 2.5} text-anchor="middle">{node.band + 1}</text>
    </g>
  {/each}
</svg>

<div class="cf-eq-bands" role="group" aria-label="EQ band switches">
  {#each nodes as node (node.band)}
    <button type="button" aria-label={`Band ${node.band + 1} enabled`} aria-pressed={node.on}
      onclick={() => onSet({ [key(node.band, 'on')]: node.on ? 0 : 1 })}>{node.band + 1}</button>
  {/each}
</div>
