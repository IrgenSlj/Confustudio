<script lang="ts">
  import { onMount } from 'svelte';
  import { BAND, drawMember, hitEnergy, idleBlink, memberOf, type Pose } from './band';
  import { light, toneOf, type Track } from './controls';

  /** The screensaver: the Band. Playing, each member hops on its own hits,
   * opens its mouth while the note sounds, nods on the beat and glances along
   * the bar; muted members rest. Stopped, one member at a time blinks, looks,
   * stretches, hops, yawns or waves. A section change slides in a banner.
   * Calm (reduced motion) keeps everyone still and lights a bar per hit.
   * Tapping a member wakes the screen on that member's track. */
  let { tracks, hits, silenced, playing, bar, beat, section, tip, calm, onWake }: {
    tracks: Track[];
    /** Track id → when its current hit light ends (performance time). */
    hits: ReadonlyMap<number, number>;
    silenced: ReadonlySet<number>;
    playing: boolean;
    bar: number;
    beat: number;
    /** The playing section's name, for the banner. */
    section: string;
    tip: string;
    calm: boolean;
    /** `track` when a member was tapped; `at` is the tap in the display's
     * box (for the wake ripple). */
    onWake: (track?: number, at?: { x: number; y: number }) => void;
  } = $props();
  function stageFor(width: number, height: number) {
    const n = Math.max(1, tracks.length);
    const span = Math.min(118, (width - 60) / n);
    const c = Math.max(2.5, Math.min(5, span / 17));
    const ground = height * 0.66;
    const x0 = width / 2 - (span * (n - 1)) / 2;
    return { n, span, c, ground, x0, top: ground - 16 * c - 20 };
  }

  function tap(event: MouseEvent) {
    // The device may be scaled: map screen pixels back to CSS pixels.
    const target = event.currentTarget as HTMLElement;
    const box = target.getBoundingClientRect();
    const zoom = box.width / (target.offsetWidth || box.width);
    const at = { x: (event.clientX - box.left) / zoom, y: (event.clientY - box.top) / zoom };
    // Keyboard activation (detail 0) just wakes.
    if (event.detail === 0 || !canvas) { onWake(); return; }
    const area = canvas.getBoundingClientRect();
    const stage = stageFor(canvas.clientWidth, canvas.clientHeight);
    const x = (event.clientX - area.left) / zoom, y = (event.clientY - area.top) / zoom;
    const index = Math.round((x - stage.x0) / (stage.span || 1));
    const member = tracks[index];
    const near = member && Math.abs(x - (stage.x0 + index * stage.span)) <= stage.span / 2
      && y >= stage.top && y <= stage.ground + 48;
    onWake(near ? member.id : undefined, at);
  }

  /** How long a hit light lasts in the host (see `draw` in Instrument). */
  const HIT_LIGHT_MS = 115;
  let canvas = $state<HTMLCanvasElement>();
  const lastHit = new Map<number, number>();
  let beatAt = 0;
  let banner: { text: string; at: number } | null = null;
  let previousSection = '';
  const started = performance.now();

  $effect(() => {
    for (const [id, until] of hits) lastHit.set(id, until - HIT_LIGHT_MS);
  });
  $effect(() => {
    void beat;
    beatAt = performance.now();
  });
  $effect(() => {
    if (playing && previousSection && section && section !== previousSection) {
      banner = { text: `${previousSection} → ${section}`, at: performance.now() };
    }
    previousSection = section;
  });

  onMount(() => {
    let frame = 0;
    const render = (now: number) => {
      frame = requestAnimationFrame(render);
      if (canvas) paint(canvas, now);
    };
    frame = requestAnimationFrame(render);
    return () => cancelAnimationFrame(frame);
  });

  function paint(target: HTMLCanvasElement, now: number) {
    const dpr = devicePixelRatio || 1;
    const width = target.clientWidth;
    const height = target.clientHeight;
    if (!width || !height) return;
    if (target.width !== Math.round(width * dpr) || target.height !== Math.round(height * dpr)) {
      target.width = Math.round(width * dpr);
      target.height = Math.round(height * dpr);
    }
    const ctx = target.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);
    const seconds = (now - started) / 1000;
    const { n, span, c, ground, x0 } = stageFor(width, height);

    // Four beat lights, beat one larger, with an ember ring as it lands.
    for (let i = 0; i < 4; i++) {
      const on = playing && beat === i + 1;
      const radius = i === 0 ? 7 : 5;
      const x = width / 2 - 54 + i * 36;
      ctx.beginPath();
      ctx.arc(x, 26, radius, 0, Math.PI * 2);
      ctx.fillStyle = on ? BAND.warm : `${BAND.warm}1f`;
      ctx.fill();
      const ring = (now - beatAt) / 300;
      if (on && !calm && ring < 1) {
        ctx.beginPath();
        ctx.arc(x, 26, radius + 10 * ring, 0, Math.PI * 2);
        ctx.strokeStyle = `${BAND.ember}${Math.round(0.5 * (1 - ring) * 255).toString(16).padStart(2, '0')}`;
        ctx.lineWidth = 2;
        ctx.stroke();
      }
    }
    // The stage edge.
    ctx.fillStyle = `${BAND.ember}59`;
    for (let x = 20; x < width - 20; x += 8) ctx.fillRect(x, ground + 4, 4, 2);

    // Idle acts: every 3.2 s the next member does something.
    const slot = Math.floor(seconds / 3.2);
    const actor = slot % n;
    const act = ['blink', 'look', 'stretch', 'hop', 'yawn', 'wave', 'look'][Math.floor(slot / n) % 7];
    const progress = (seconds % 3.2) / 1.4;
    const nod = (now - beatAt) / 140;
    tracks.forEach((track, i) => {
      const member = memberOf(track);
      const muted = silenced.has(track.id);
      const pose: Pose = { muted };
      const cx = x0 + i * span;
      let lift = 0;
      if (playing) {
        const hit = lastHit.get(track.id);
        const age = hit === undefined ? Infinity : (now - hit) / 1000;
        const k = muted ? 0 : hitEnergy(age);
        pose.k = k;
        pose.mouth = !muted && age < 0.22;
        if (!calm && !muted) {
          lift += k * 16;
          if (nod < 1) lift -= 2 * (1 - nod);
        }
        if (calm) {
          pose.still = true;
          ctx.fillStyle = light(toneOf(track));
          ctx.globalAlpha = muted ? 0.1 : 0.15 + 0.85 * k;
          ctx.fillRect(cx - 12, ground + 14, 24, 5);
          ctx.globalAlpha = 1;
        }
        pose.look = muted ? 0 : [-1, -0.4, 0.4, 1][beat - 1] ?? 0;
      } else {
        pose.still = calm;
        pose.blink = idleBlink(i, seconds);
        if (i === actor && progress < 1) {
          if (act === 'blink') pose.blink = progress > 0.4 && progress < 0.6;
          if (act === 'look') pose.look = progress < 0.5 ? -1 : 1;
          if (act === 'stretch' && !calm) pose.stretch = Math.sin(progress * Math.PI);
          if (act === 'hop' && !calm) lift += Math.sin(progress * Math.PI) * 14;
          if (act === 'yawn') pose.mouth = 'o';
          if (act === 'wave' && !calm) { pose.look = 1; pose.mouth = true; }
        } else pose.look = (i - (n - 1) / 2) / -(n - 1 || 1);
      }
      pose.lift = lift;
      drawMember(ctx, member, cx, ground, c, light(toneOf(track)), pose, calm);
      ctx.font = '700 11px ui-monospace, monospace';
      ctx.textAlign = 'center';
      ctx.fillStyle = muted ? `${BAND.dim}99` : BAND.sand;
      ctx.fillText(track.name.toUpperCase().slice(0, 6), cx, ground + 30);
      if (muted) {
        ctx.fillStyle = `${BAND.dim}b3`;
        ctx.fillText('RESTING', cx, ground + 44);
      }
    });

    // Section banner slides in, holds, fades.
    if (banner && playing) {
      const age = now - banner.at;
      if (age > 3200) banner = null;
      else {
        const slide = calm ? 1 : Math.min(1, age / 500);
        const eased = 1 - (1 - slide) ** 3;
        ctx.font = '700 18px ui-monospace, monospace';
        const w = ctx.measureText(banner.text).width + 40;
        const x = width / 2 - w / 2 + (1 - eased) * width * 0.6;
        ctx.globalAlpha = age > 2800 ? 1 - (age - 2800) / 400 : 1;
        ctx.fillStyle = '#1c1714';
        ctx.fillRect(x, 44, w, 32);
        ctx.strokeStyle = BAND.ember;
        ctx.lineWidth = 2;
        ctx.strokeRect(x, 44, w, 32);
        ctx.fillStyle = BAND.warm;
        ctx.textAlign = 'center';
        ctx.fillText(banner.text, x + w / 2, 66);
        ctx.globalAlpha = 1;
      }
    }
  }
</script>

<button type="button" class="cx-attract cx-band" class:is-playing={playing} onclick={tap} aria-label="Wake screen" aria-describedby="gb-attract-tip"
  data-beat={playing ? beat : 0} data-hits={playing ? hits.size : 0}>
  <span class="cx-band-head" aria-hidden="true">
    <span>{playing ? `▶ ${section || 'PLAYING'}` : `■ ${section || 'STOPPED'}`}</span>
    <span>{bar}.{beat}</span>
  </span>
  <canvas bind:this={canvas} aria-hidden="true"></canvas>
  <span id="gb-attract-tip" class="cx-attract-tip"><b>TIP</b> {tip}</span>
  <span class="cx-attract-wake">{playing ? 'Tap anywhere to wake. The music keeps playing.' : 'Tap anywhere to wake.'}</span>
</button>
