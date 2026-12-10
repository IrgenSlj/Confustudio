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
  let { tracks, hits, silenced, playing, party = false, beat, section, tip, calm, onWake }: {
    tracks: Track[];
    /** Track id → when its current hit light ends (performance time). */
    hits: ReadonlyMap<number, number>;
    silenced: ReadonlySet<number>;
    playing: boolean;
    /** Everyone hops on every beat (the master key's hold). */
    party?: boolean;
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

  const GAGS = ['chat', 'zap', 'leap', 'shove'] as const;
  type Gag = (typeof GAGS)[number];

  /** One member of a gag pair at `t` (0–1 through the slot): sets its
   * pose and returns its lift. `left` is the pair's left member. */
  function gagPose(gag: Gag, left: boolean, t: number, pose: Pose, c: number): number {
    const arc = (a: number, b: number) => (t > a && t < b ? Math.sin(((t - a) / (b - a)) * Math.PI) : 0);
    if (gag === 'chat') {
      // They turn to each other and take turns talking, then face front.
      pose.look = t < 0.85 ? (left ? 1 : -1) : 0;
      const talker = Math.floor(t * 8) % 2 === (left ? 0 : 1);
      pose.mouth = t < 0.85 && talker && (t * 24) % 1 < 0.6;
      pose.tilt = t < 0.85 ? (left ? 0.08 : -0.08) : 0;
      return 0;
    }
    if (gag === 'zap') {
      if (!left) { pose.look = t > 0.2 && t < 0.7 ? -1 : 0; pose.mouth = t > 0.25 && t < 0.6 ? 'o' : false; return 0; }
      // Struck: a jolt up, frizzled stretch, dizzy wobble, then a blink.
      pose.stretch = arc(0.16, 0.4);
      pose.mouth = t > 0.16 && t < 0.5 ? 'o' : false;
      pose.tilt = t > 0.4 && t < 0.8 ? Math.sin(t * 40) * 0.18 : 0;
      pose.blink = t > 0.8;
      return arc(0.16, 0.34) * 6 * c;
    }
    if (gag === 'leap') {
      // The left one leapfrogs high over its neighbour, who ducks.
      if (left) { pose.tilt = arc(0.15, 0.55) * 0.5; pose.look = 1; return arc(0.15, 0.55) * 11 * c; }
      pose.stretch = -arc(0.2, 0.5) * 0.6;
      pose.blink = t > 0.25 && t < 0.45;
      return 0;
    }
    // Shove: the right one bumps the left, who wobbles over and back.
    if (left) { pose.tilt = -arc(0.3, 0.75) * 0.45; pose.mouth = t > 0.3 && t < 0.6 ? 'o' : false; return arc(0.3, 0.45) * 2 * c; }
    pose.tilt = -arc(0.15, 0.35) * 0.3;
    pose.look = -1;
    pose.mouth = t > 0.4 && t < 0.7;
    return 0;
  }

  /** A zig-zag lightning strike down to `y`, `t` 0–1 through its flash. */
  function bolt(ctx: CanvasRenderingContext2D, x: number, y: number, t: number) {
    ctx.save();
    ctx.globalAlpha = t < 0.5 ? 1 : 2 - 2 * t;
    ctx.strokeStyle = '#fff3a0';
    ctx.shadowColor = '#ffd24a';
    ctx.shadowBlur = 12;
    ctx.lineWidth = 3;
    ctx.beginPath();
    ctx.moveTo(x + 8, 0);
    ctx.lineTo(x - 6, y * 0.4);
    ctx.lineTo(x + 6, y * 0.55);
    ctx.lineTo(x - 4, y);
    ctx.stroke();
    ctx.restore();
  }

  /** A small speech bubble with three dots, over a talking member. */
  function bubble(ctx: CanvasRenderingContext2D, x: number, y: number, left: boolean) {
    const bx = x + (left ? 10 : -34);
    ctx.fillStyle = BAND.sand;
    ctx.beginPath();
    ctx.roundRect(bx, y - 14, 24, 14, 5);
    ctx.fill();
    ctx.fillStyle = '#1c1714';
    for (let d = 0; d < 3; d++) ctx.fillRect(bx + 5 + d * 6, y - 8, 3, 3);
  }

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

    // Idle acts: every 3.2 s the next member does something; every third
    // slot two neighbours play a gag instead (a chat, a lightning strike, a
    // leapfrog, a push-over). Gags also break out, rarely, while playing.
    const slot = Math.floor(seconds / 3.2);
    const actor = slot % n;
    const act = ['blink', 'look', 'stretch', 'hop', 'yawn', 'wave', 'look'][Math.floor(slot / n) % 7];
    const progress = (seconds % 3.2) / 1.4;
    const gagSlot = !calm && n > 1 && slot % (playing ? 7 : 3) === 2;
    const gag = gagSlot ? GAGS[Math.floor(slot / 3) % GAGS.length]! : null;
    const pair = Math.floor(slot / 3) % (n - 1 || 1);
    const gagT = (seconds % 3.2) / 3.2;
    if (gag === 'zap' && gagT < 0.18) {
      bolt(ctx, x0 + pair * span, ground - 16 * c - 8, gagT / 0.18);
    }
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
      if (party && !calm && !muted) {
        // The whole band jumps on the beat, every other member leaning the other way.
        const jump = Math.max(0, 1 - (now - beatAt) / 300);
        const side = (i + beat) % 2 ? 1 : -1;
        lift += Math.sin(jump * Math.PI) * 9 * c;
        pose.tilt = side * 0.15 * jump;
        pose.look = side;
        if (jump > 0.4) pose.mouth = 'o';
        pose.blink = false;
      }
      if (gag && !party && (i === pair || i === pair + 1) && !muted) lift += gagPose(gag, i === pair, gagT, pose, c);
      pose.lift = lift;
      if (gag === 'chat' && (i === pair || i === pair + 1) && pose.mouth) bubble(ctx, cx, ground - 16 * c - lift - 14, i === pair);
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
  <canvas bind:this={canvas} aria-hidden="true"></canvas>
  <span id="gb-attract-tip" class="cx-attract-tip"><b>TIP</b> {tip}</span>
</button>
