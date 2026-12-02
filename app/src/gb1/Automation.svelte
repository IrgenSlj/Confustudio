<script lang="ts">
  import { AUTOMATION_LIMITS, type Automation, type Breakpoint, type Lfo } from '../document';
  import { format, fromNormalized, toNormalized, type Param } from '../params';

  /** The automation window: up to four drawn lanes and two LFOs per track,
   * on the track instrument's params. Lanes set the value over the track's
   * loop (marine); LFOs add a drawn cycle (red-orange). Rust evaluates both
   * against the transport (`confu_engine::modulation`); this view edits a
   * draft and commits it whole on release, so a drag is one undo step. */
  let { trackName, automation, length, parameters, values, playhead, onCommit }: {
    trackName: string;
    automation: Automation;
    length: number;
    parameters: Param[];
    values: { id: string; value: number }[];
    playhead: number;
    onCommit: (next: Automation) => void;
  } = $props();

  type Focus = { kind: 'lane' | 'lfo'; index: number };
  const W = 640;
  const H = 220;
  const PAD = 14;
  const RATES = [[1, '1/16'], [2, '1/8'], [4, '1/4'], [8, '1/2'], [16, '1 bar'], [32, '2 bars'], [64, '4 bars']] as const;
  const SHAPES: Record<string, Breakpoint[]> = {
    Sine: [[0, 0, -0.6], [0.25, 1, 0.6], [0.5, 0, -0.6], [0.75, -1, 0.6]],
    Triangle: [[0, -1, 0], [0.5, 1, 0]],
    Saw: [[0, 1, 0], [0.999, -1, 0]],
    Square: [[0, 1, 0], [0.499, 1, 0], [0.5, -1, 0], [0.999, -1, 0]],
    Steps: [[0, 0.6, 0], [0.249, 0.6, 0], [0.25, -0.4, 0], [0.499, -0.4, 0], [0.5, 1, 0], [0.749, 1, 0], [0.75, -0.9, 0], [0.999, -0.9, 0]],
  };

  let draft = $state<Automation>({ lanes: [], lfos: [] });
  let focus = $state<Focus>({ kind: 'lane', index: 0 });
  let drag = $state<{ pointer: number; point: number; tension: boolean; y: number; start: number; changed: boolean } | null>(null);
  let hover = $state<number | null>(null);
  /** The last tap on a point, for double-tap removal (mouse and touch). */
  let lastTap = { point: -1, at: 0 };
  let svg = $state<SVGSVGElement>();

  // Follow the document unless a drag is in flight.
  $effect(() => {
    const next = automation;
    if (!drag) draft = structuredClone($state.snapshot(next) as Automation);
  });
  $effect(() => {
    const list = focus.kind === 'lane' ? draft.lanes : draft.lfos;
    if (focus.index >= list.length && (list.length || focus.kind === 'lfo')) focus = { kind: list.length ? focus.kind : 'lane', index: Math.max(0, list.length - 1) };
  });

  const lane = $derived(focus.kind === 'lane' ? draft.lanes[focus.index] : undefined);
  const lfo = $derived(focus.kind === 'lfo' ? draft.lfos[focus.index] : undefined);
  const points = $derived<Breakpoint[]>(lane?.points ?? lfo?.shape ?? []);
  const param = $derived(parameters.find((p) => p.id === (lane?.param ?? lfo?.param)));
  const span = $derived(focus.kind === 'lane' ? Math.max(1, length) : 1);
  const bipolar = $derived(focus.kind === 'lfo');
  const used = $derived(new Set(draft.lanes.map((entry) => entry.param)));
  /** Params worth automating: continuous ones first. */
  const choices = $derived([...parameters].sort((a, b) => Number(a.curve.type === 'stepped') - Number(b.curve.type === 'stepped')));

  const xOf = (at: number) => PAD + (at / span) * (W - 2 * PAD);
  const yOf = (value: number) => bipolar ? PAD + ((1 - value) / 2) * (H - 2 * PAD) : PAD + (1 - value) * (H - 2 * PAD);
  const atOf = (x: number) => Math.max(0, Math.min(span, ((x - PAD) / (W - 2 * PAD)) * span));
  const valueOf = (y: number) => {
    const n = 1 - (y - PAD) / (H - 2 * PAD);
    return bipolar ? Math.max(-1, Math.min(1, n * 2 - 1)) : Math.max(0, Math.min(1, n));
  };

  /** Schlick's bias, as the engine bends a segment. */
  function bend(u: number, tension: number) {
    if (tension === 0) return u;
    const b = Math.max(0.02, Math.min(0.98, 0.5 - 0.48 * tension));
    return u / ((1 / b - 2) * (1 - u) + 1);
  }

  /** The curve as the engine plays it: lanes hold before the first point and
   * after the last; LFO shapes wrap. */
  const path = $derived.by(() => {
    if (!points.length) return '';
    const sample = (x: number) => {
      const next = points.findIndex(([at]) => at > x);
      if (!bipolar) {
        if (next === 0) return points[0]![1];
        if (next < 0) return points.at(-1)![1];
        const [a, v, t] = points[next - 1]!;
        const [b, w] = points[next]!;
        return v + (w - v) * bend((x - a) / (b - a), t);
      }
      const from = next <= 0 ? points.at(-1)! : points[next - 1]!;
      const to = next < 0 ? points[0]! : points[next]!;
      const start = next === 0 ? from[0] - 1 : from[0];
      const end = next < 0 ? to[0] + 1 : to[0];
      const u = end > start ? (x - start) / (end - start) : 0;
      return from[1] + (to[1] - from[1]) * bend(u, from[2]);
    };
    const steps = 160;
    return Array.from({ length: steps + 1 }, (_, i) => {
      const x = (i / steps) * span;
      return `${i ? 'L' : 'M'}${xOf(x).toFixed(1)} ${yOf(sample(Math.min(x, span - 1e-6))).toFixed(1)}`;
    }).join(' ');
  });

  function update(next: Breakpoint[]) {
    if (lane) draft.lanes[focus.index] = { ...lane, points: next };
    else if (lfo) draft.lfos[focus.index] = { ...lfo, shape: next };
  }

  function commit() {
    onCommit($state.snapshot(draft) as Automation);
  }

  function local(event: PointerEvent) {
    const box = svg!.getBoundingClientRect();
    return { x: ((event.clientX - box.left) / box.width) * W, y: ((event.clientY - box.top) / box.height) * H };
  }

  /** Lane points snap to quarter steps; shape points to 1/64 of a cycle. */
  const snap = (at: number) => bipolar ? Math.round(at * 64) / 64 : Math.round(at * 4) / 4;

  function press(event: PointerEvent) {
    if (event.button !== 0 || !svg || !points.length) return;
    const { x, y } = local(event);
    const near = points.findIndex(([at, value]) => Math.hypot(xOf(at) - x, yOf(value) - y) < 14);
    svg.setPointerCapture(event.pointerId);
    if (near >= 0) {
      if (lastTap.point === near && event.timeStamp - lastTap.at < 320) {
        lastTap = { point: -1, at: 0 };
        svg.releasePointerCapture(event.pointerId);
        removePoint(near);
        return;
      }
      lastTap = { point: near, at: event.timeStamp };
      drag = { pointer: event.pointerId, point: near, tension: false, y, start: points[near]![2], changed: false };
      return;
    }
    // A press on a segment's midpoint handle bends it.
    const segment = points.findIndex((p, i) => {
      const q = points[i + 1];
      return q && Math.hypot((xOf(p[0]) + xOf(q[0])) / 2 - x, yOf((p[1] + q[1]) / 2) - y) < 12;
    });
    if (segment >= 0) {
      drag = { pointer: event.pointerId, point: segment, tension: true, y, start: points[segment]![2], changed: false };
      return;
    }
    if (points.length >= AUTOMATION_LIMITS.points) return;
    const at = Math.min(snap(atOf(x)), bipolar ? 0.999 : span - 0.25);
    if (points.some(([other]) => other === at)) return;
    const next = [...points, [at, valueOf(y), 0] as Breakpoint].sort((a, b) => a[0] - b[0]);
    update(next);
    drag = { pointer: event.pointerId, point: next.findIndex(([other]) => other === at), tension: false, y, start: 0, changed: true };
  }

  function move(event: PointerEvent) {
    if (!drag || drag.pointer !== event.pointerId) return;
    const { x, y } = local(event);
    const next = points.map((p) => [...p] as Breakpoint);
    const point = next[drag.point]!;
    drag.changed = true;
    if (drag.tension) {
      point[2] = Math.max(-1, Math.min(1, drag.start + (y - drag.y) / 80 * (next[drag.point + 1]![1] >= point[1] ? 1 : -1)));
    } else {
      const lo = drag.point > 0 ? next[drag.point - 1]![0] + (bipolar ? 1 / 64 : 0.25) : 0;
      const hi = drag.point < next.length - 1 ? next[drag.point + 1]![0] - (bipolar ? 1 / 64 : 0.25) : (bipolar ? 0.999 : span - 0.25);
      point[0] = Math.max(lo, Math.min(hi, snap(atOf(x))));
      point[1] = valueOf(y);
      hover = drag.point;
    }
    update(next);
  }

  function release(event: PointerEvent) {
    if (!drag || drag.pointer !== event.pointerId) return;
    const changed = drag.changed;
    drag = null;
    hover = null;
    // A plain tap on a point changes nothing: no undo step for it.
    if (changed) commit();
  }

  function removePoint(index: number) {
    if (points.length <= 1) return;
    update(points.filter((_, i) => i !== index));
    commit();
  }

  function addLane(id: string) {
    if (!id || draft.lanes.length >= AUTOMATION_LIMITS.lanes || used.has(id)) return;
    const p = parameters.find((entry) => entry.id === id);
    const base = p ? toNormalized(p, values.find((v) => v.id === id)?.value ?? p.default) : 0.5;
    draft.lanes.push({ param: id, points: [[0, base, 0], [Math.max(0.25, length / 2), Math.min(1, base + 0.3), 0]] });
    focus = { kind: 'lane', index: draft.lanes.length - 1 };
    commit();
  }

  function addLfo() {
    if (draft.lfos.length >= AUTOMATION_LIMITS.lfos) return;
    const target = draft.lanes[0]?.param ?? choices[0]?.id;
    if (!target) return;
    draft.lfos.push({ param: target, rate: 16, depth: 0.25, phase: 0, retrigger: 'free', shape: SHAPES.Sine!.map((p) => [...p] as Breakpoint) });
    focus = { kind: 'lfo', index: draft.lfos.length - 1 };
    commit();
  }

  function removeFocused() {
    if (lane) draft.lanes.splice(focus.index, 1);
    else if (lfo) draft.lfos.splice(focus.index, 1);
    focus = { kind: 'lane', index: 0 };
    commit();
  }

  function setLfo(patch: Partial<Lfo>) {
    if (!lfo) return;
    draft.lfos[focus.index] = { ...lfo, ...patch };
    commit();
  }

  const short = (id: string) => parameters.find((p) => p.id === id)?.name ?? id;
  const readout = $derived.by(() => {
    const index = hover ?? (drag && !drag.tension ? drag.point : null);
    const point = index === null ? undefined : points[index];
    if (!point || !param) return '';
    if (lfo) return `${point[1] >= 0 ? '+' : ''}${Math.round(point[1] * lfo.depth * 100)}%`;
    return `${format(param, fromNormalized(param, point[1]))} · step ${Math.floor(point[0]) + 1}${point[0] % 1 ? `.${Math.round((point[0] % 1) * 4)}` : ''}`;
  });
</script>

<section class="cx-automation" aria-label="Automation">
  <div class="cx-auto-tabs" role="tablist" aria-label={`${trackName} automation`}>
    {#each draft.lanes as entry, index (entry.param)}
      <button type="button" role="tab" class="cx-auto-tab is-lane" aria-selected={focus.kind === 'lane' && focus.index === index}
        onclick={() => { focus = { kind: 'lane', index }; }}>{short(entry.param)}</button>
    {/each}
    {#each draft.lfos as entry, index (index)}
      <button type="button" role="tab" class="cx-auto-tab is-lfo" aria-selected={focus.kind === 'lfo' && focus.index === index}
        onclick={() => { focus = { kind: 'lfo', index }; }}>LFO {index + 1} · {short(entry.param)}</button>
    {/each}
    {#if draft.lanes.length < AUTOMATION_LIMITS.lanes}
      <label class="cx-auto-add"><span>+ Lane</span>
        <select aria-label="Add an automation lane" value="" onchange={(event) => { addLane(event.currentTarget.value); event.currentTarget.value = ''; }}>
          <option value="" disabled>Parameter</option>
          {#each choices as p (p.id)}<option value={p.id} disabled={used.has(p.id)}>{p.name}</option>{/each}
        </select>
      </label>
    {/if}
    {#if draft.lfos.length < AUTOMATION_LIMITS.lfos}
      <button type="button" class="cx-auto-add" onclick={addLfo}>+ LFO</button>
    {/if}
  </div>

  {#if points.length}
    <div class="cx-auto-stage" class:is-lfo={bipolar}>
      <svg bind:this={svg} viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" role="application" data-gesture
        aria-label={`${lane ? 'Lane' : 'LFO shape'}: ${param?.name ?? ''}. Tap to add a point, drag to move, double-tap to remove, drag a diamond to bend.`}
        onpointerdown={press} onpointermove={move} onpointerup={release} onpointercancel={release}>
        {#each Array.from({ length: bipolar ? 5 : span + 1 }, (_, i) => i) as i (i)}
          {@const x = bipolar ? PAD + (i / 4) * (W - 2 * PAD) : xOf(i)}
          <line class="cx-auto-grid" class:is-beat={bipolar ? true : i % 4 === 0} x1={x} x2={x} y1={PAD} y2={H - PAD} />
        {/each}
        <line class="cx-auto-grid is-beat" x1={PAD} x2={W - PAD} y1={yOf(bipolar ? 0 : 0.5)} y2={yOf(bipolar ? 0 : 0.5)} />
        {#if lane && playhead >= 0 && playhead < length}
          <rect class="cx-auto-head" x={xOf(playhead)} y={PAD} width={xOf(1) - xOf(0)} height={H - 2 * PAD} />
        {/if}
        <path class="cx-auto-curve" d={path} />
        {#each points.slice(0, -1) as p, i (`t${i}`)}
          {@const q = points[i + 1]!}
          <rect class="cx-auto-bend" x={(xOf(p[0]) + xOf(q[0])) / 2 - 4} y={yOf((p[1] + q[1]) / 2) - 4} width="8" height="8"
            transform={`rotate(45 ${(xOf(p[0]) + xOf(q[0])) / 2} ${yOf((p[1] + q[1]) / 2)})`} />
        {/each}
        {#each points as [at, value], i (`p${i}`)}
          <circle class="cx-auto-point" class:is-active={hover === i || drag?.point === i} cx={xOf(at)} cy={yOf(value)} r="6"
            aria-hidden="true" />
        {/each}
      </svg>
      <span class="cx-auto-readout" aria-live="polite">{readout}</span>
    </div>
    <div class="cx-auto-tools">
      {#if lfo}
        <label>Rate
          <select value={lfo.rate} onchange={(event) => setLfo({ rate: Number(event.currentTarget.value) })}>
            {#each RATES as [steps, label] (steps)}<option value={steps}>{label}</option>{/each}
          </select></label>
        <label>Depth <input type="range" min="-100" max="100" value={Math.round(lfo.depth * 100)}
          onchange={(event) => setLfo({ depth: event.currentTarget.valueAsNumber / 100 })} /><output>{Math.round(lfo.depth * 100)}%</output></label>
        <label>Phase <input type="range" min="0" max="99" value={Math.round(lfo.phase * 100)}
          onchange={(event) => setLfo({ phase: event.currentTarget.valueAsNumber / 100 })} /></label>
        <span class="cx-auto-seg" role="group" aria-label="Retrigger">
          {#each ['free', 'bar', 'note'] as mode (mode)}
            <button type="button" aria-pressed={lfo.retrigger === mode} onclick={() => setLfo({ retrigger: mode as Lfo['retrigger'] })}>{mode}</button>
          {/each}
        </span>
        <label>Target
          <select value={lfo.param} onchange={(event) => setLfo({ param: event.currentTarget.value })}>
            {#each choices as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
          </select></label>
        <span class="cx-auto-seg" role="group" aria-label="Shape presets">
          {#each Object.keys(SHAPES) as name (name)}
            <button type="button" onclick={() => setLfo({ shape: SHAPES[name]!.map((p) => [...p] as Breakpoint) })}>{name}</button>
          {/each}
        </span>
      {:else if lane && param}
        <span class="cx-auto-note">{param.name} over {length} steps · step locks still win on their steps</span>
      {/if}
      <button type="button" class="gb-text-key" onclick={removeFocused}>Remove</button>
    </div>
  {:else}
    <div class="cx-auto-empty">
      <p>Draw how a sound moves over the loop. Add a lane for a parameter, or an LFO for a repeating wobble.</p>
      <p class="cx-auto-note">Step locks stay on the pads: hold a step to lock its sound.</p>
    </div>
  {/if}
</section>
