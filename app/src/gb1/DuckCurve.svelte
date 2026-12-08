<script lang="ts">
  import { duckGain, duckPhase, duckShape, shapeAtMidpoint, type DuckParams } from './duck';

  /** RonaldDuck's screen: the ducking curve over one period, drawn from the
   * pedal's params, with three handles to reshape it and a dot riding the
   * curve while the song plays. */
  let { params, tempo, tick, playing, gain, name, onDrag, onHold }: {
    params: DuckParams;
    tempo: number;
    tick: number;
    playing: boolean;
    /** The live gain from the engine (Notes source: the beat says nothing
     * about where the curve is, so the screen shows the level instead). */
    gain?: number | undefined;
    name: string;
    /** A handle moved: new param values (raw units). */
    onDrag: (values: Partial<DuckParams>) => void;
    onHold: (held: boolean) => void;
  } = $props();

  const W = 200;
  // A low window (U21), so the pedal keeps the shared pedal height.
  const H = 64;
  const PAD = 6;
  const x = (phase: number) => PAD + phase * (W - 2 * PAD);
  const y = (gain: number) => PAD + (1 - gain) * (H - 2 * PAD);
  const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

  const shape = $derived(duckShape(params, tempo));
  const path = $derived([...Array.from({ length: 81 }, (_, i) => i / 80), shape.attack, shape.hold, shape.release].sort((a, b) => a - b)
    .map((phase, i) => `${i ? 'L' : 'M'}${x(phase).toFixed(1)} ${y(duckGain(shape, phase)).toFixed(1)}`).join(' '));
  const mid = $derived((shape.hold + shape.release) / 2);
  const phase = $derived(duckPhase(tick, params.rate));
  const notes = $derived(params.source >= 0.5);
  const dot = $derived(playing && !notes ? { x: x(phase), y: y(duckGain(shape, phase)) } : null);

  let svg: SVGSVGElement;
  let dragging = $state<'floor' | 'release' | 'shape' | null>(null);

  function point(event: PointerEvent) {
    const box = svg.getBoundingClientRect();
    return {
      phase: clamp(((event.clientX - box.left) / box.width * W - PAD) / (W - 2 * PAD), 0, 1),
      gain: clamp(1 - ((event.clientY - box.top) / box.height * H - PAD) / (H - 2 * PAD), 0, 1),
    };
  }

  function grab(handle: 'floor' | 'release' | 'shape', event: PointerEvent) {
    dragging = handle;
    (event.currentTarget as Element).setPointerCapture(event.pointerId);
    onHold(true);
  }

  function move(event: PointerEvent) {
    if (!dragging) return;
    const p = point(event);
    if (dragging === 'floor') {
      // The bottom of the duck: down for depth, right for a longer hold.
      onDrag({ depth: params.mix > 0 ? clamp((1 - p.gain) / params.mix, 0, 1) : params.depth, hold: clamp(p.phase - shape.attack, 0, 0.5) });
    } else if (dragging === 'release') {
      onDrag({ release: clamp(p.phase - shape.hold, 0.05, 1) });
    } else {
      // Middle of the release: sideways stretches the release so the handle
      // stays under the finger; above the straight line snaps back, below swells.
      onDrag({ release: clamp(2 * (p.phase - shape.hold), 0.05, 1), shape: shapeAtMidpoint(p.gain, shape.floor, params.shape) });
    }
  }

  function drop() {
    if (!dragging) return;
    dragging = null;
    onHold(false);
  }

  function nudge(handle: 'floor' | 'release' | 'shape', event: KeyboardEvent) {
    const step = event.shiftKey ? 0.1 : 0.02;
    const d = event.key === 'ArrowUp' || event.key === 'ArrowRight' ? step : event.key === 'ArrowDown' || event.key === 'ArrowLeft' ? -step : 0;
    if (!d) return;
    event.preventDefault();
    const vertical = event.key === 'ArrowUp' || event.key === 'ArrowDown';
    if (handle === 'floor') onDrag(vertical ? { depth: clamp(params.depth - d, 0, 1) } : { hold: clamp(params.hold + d, 0, 0.5) });
    else if (handle === 'release') onDrag({ release: clamp(params.release + d, 0.05, 1) });
    else onDrag(vertical ? { shape: clamp(params.shape + d * 2, -1, 1) } : { release: clamp(params.release + d, 0.05, 1) });
  }
</script>

<div class="cf-duck-box">
<svg bind:this={svg} class="cf-duck" preserveAspectRatio="none" viewBox={`0 0 ${W} ${H}`} role="group" aria-label={`${name} curve`}
  onpointermove={move} onpointerup={drop} onpointercancel={drop}>
  <line class="cf-duck-unity" x1={PAD} x2={W - PAD} y1={y(1)} y2={y(1)} />
  <path class="cf-duck-fill" d={`${path} L${x(1)} ${y(0)} L${x(0)} ${y(0)} Z`} />
  <path class="cf-duck-line" d={path} />
  {#if notes && playing && gain !== undefined}<line class="cf-duck-level" x1={PAD} x2={W - PAD} y1={y(gain)} y2={y(gain)} />{/if}
  <circle class="cf-duck-hit" cx={x(shape.hold)} cy={y(shape.floor)} r="16" aria-hidden="true" onpointerdown={(event) => grab('floor', event)} />
  <circle class="cf-duck-handle" class:is-held={dragging === 'floor'} cx={x(shape.hold)} cy={y(shape.floor)} r="6" tabindex="0" role="slider"
    aria-label={`${name} depth and hold`} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(params.depth * 100)} aria-valuetext={`Depth ${Math.round(params.depth * 100)}%, hold ${Math.round(params.hold * 100)}%`}
    onpointerdown={(event) => grab('floor', event)} onkeydown={(event) => nudge('floor', event)} />
  <circle class="cf-duck-hit" cx={x(mid)} cy={y(duckGain(shape, mid))} r="16" aria-hidden="true" onpointerdown={(event) => grab('shape', event)} />
  <circle class="cf-duck-handle" class:is-held={dragging === 'shape'} cx={x(mid)} cy={y(duckGain(shape, mid))} r="6" tabindex="0" role="slider"
    aria-label={`${name} curve`} aria-valuemin={-100} aria-valuemax={100} aria-valuenow={Math.round(params.shape * 100)}
    onpointerdown={(event) => grab('shape', event)} onkeydown={(event) => nudge('shape', event)} />
  <circle class="cf-duck-hit" cx={x(shape.release)} cy={y(1)} r="16" aria-hidden="true" onpointerdown={(event) => grab('release', event)} />
  <circle class="cf-duck-handle" class:is-held={dragging === 'release'} cx={x(shape.release)} cy={y(1)} r="6" tabindex="0" role="slider"
    aria-label={`${name} release`} aria-valuemin={5} aria-valuemax={100} aria-valuenow={Math.round(params.release * 100)} aria-valuetext={`Release ${Math.round(params.release * 100)}% of the beat`}
    onpointerdown={(event) => grab('release', event)} onkeydown={(event) => nudge('release', event)} />
</svg>
<!-- The riding dot moves every frame: a composited transform, so it never
     lays out or repaints the screen. -->
{#if dot}<span class="cf-duck-dot" aria-hidden="true" style:transform={`translate(${(dot.x / W * 100).toFixed(2)}%, ${(dot.y / H * 100).toFixed(2)}%)`}></span>{/if}
</div>
