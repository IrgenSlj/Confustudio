<script lang="ts">
  import font from './design/dot-font.json';

  let { message, pulse, party = false, phone, wide = false, reduced, idle = false, theme, disabled = false, onAudition, onUndo, onRedo }: {
    message: string;
    pulse: number;
    /** Every pulse flashes the whole grille, not only a ring. */
    party?: boolean;
    phone: boolean;
    /** The long grille across the top of the box. */
    wide?: boolean;
    reduced: boolean;
    idle?: boolean;
    theme: 'studio' | 'stage';
    disabled?: boolean;
    onAudition: () => void;
    /** Hidden gestures: a short swipe left undoes, a swipe right redoes. */
    onUndo?: () => void;
    onRedo?: () => void;
  } = $props();

  /** A press that slides sideways scrubs the edit history: each STEP px
   * left is one undo, right one redo, applied as the pointer moves. The
   * click that ends a scrub does not also audition. */
  let press: { id: number; x: number; y: number; steps: number } | null = null;
  let swiped = false;
  const STEP = 48;

  function pressDown(event: PointerEvent) {
    if (!event.isPrimary || disabled) return;
    press = { id: event.pointerId, x: event.clientX, y: event.clientY, steps: 0 };
    swiped = false;
  }

  function pressMove(event: PointerEvent) {
    if (!press || event.pointerId !== press.id) return;
    const dx = event.clientX - press.x;
    if (!swiped) {
      if (Math.abs(dx) < STEP || Math.abs(dx) < 1.5 * Math.abs(event.clientY - press.y)) return;
      swiped = true;
      try { (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId); } catch { /* pointer gone */ }
    }
    const steps = Math.trunc(dx / STEP);
    for (; press.steps > steps; press.steps--) onUndo?.();
    for (; press.steps < steps; press.steps++) onRedo?.();
  }

  function pressEnd(event: PointerEvent) {
    if (press?.id !== event.pointerId) return;
    if (event.type === 'pointerup') pressMove(event);
    press = null;
  }

  function tap() {
    if (swiped) { swiped = false; return; }
    onAudition();
  }

  let canvas = $state<HTMLCanvasElement>();
  let insert = $state<HTMLSpanElement>();
  let messageStart = 0;
  let pulseStart = -Infinity;
  let lastPulse = 0;
  let lastMessage = '';
  let idleCaption = $state('');
  /** Idle phrases, with tips for the grille's own gestures: a tap
   * auditions the track, a slide left undoes and right redoes. */
  const idleMessages = [
    "LET'S MAKE SOME MUSIC", 'TAP HERE TO AUDITION THE TRACK', 'TO MAKE MUSIC IS TO DARE', '<< SLIDE LEFT TO UNDO',
    'WRITE PLAY ERASE REWRITE', 'SLIDE RIGHT TO REDO >>', 'FOLLOW THE GROOVE', 'HOLD A PAD TO LOCK ITS STEP',
    "LET'S ROCK THIS PLACE", 'MAKE A LITTLE NOISE',
  ];
  const displayMessage = $derived(idleCaption || message);
  const columns = $derived(wide ? 78 : phone ? 24 : 47);

  $effect(() => {
    const currentMessage = message;
    const cols = columns;
    const still = reduced;
    idleCaption = '';
    if (!idle) return;
    let timer: ReturnType<typeof setTimeout>;
    let next = 0;
    let fragments: string[] = [];
    const scrollTime = (text: string) => (cols + text.length * 6) * 1000 / 24;
    function advance() {
      if (!fragments.length) {
        const phrase = idleMessages[next++ % idleMessages.length]!;
        if (still) {
          const max = Math.floor(cols / 6);
          for (const word of phrase.split(' ')) {
            const last = fragments.at(-1);
            if (last && last.length + word.length + 1 <= max) fragments[fragments.length - 1] = last + ' ' + word;
            else fragments.push(word);
          }
        } else fragments = [phrase];
      }
      const text = fragments.shift()!;
      idleCaption = text;
      timer = setTimeout(advance, still ? 2400 : scrollTime(text) + 360);
    }
    if (!currentMessage) advance();
    else timer = setTimeout(advance, still ? 3000 : scrollTime(currentMessage) + 500);
    return () => clearTimeout(timer);
  });
  const glyphs: Record<string, string> = font;

  $effect(() => {
    if (!insert || pulse === lastPulse) return;
    lastPulse = pulse;
    if (reduced) return;
    const animation = insert.animate(
      [{ transform: 'scale(1)' }, { transform: 'scale(1.014)' }, { transform: 'scale(1)' }],
      { duration: 150, easing: 'ease-out' },
    );
    return () => animation.cancel();
  });

  $effect(() => {
    if (!canvas) return;
    const context = canvas.getContext('2d');
    if (!context) return;
    const cols = columns;
    const rows = wide ? 11 : phone ? 7 : 9;
    const pitch = 7;
    const dpr = devicePixelRatio;
    const width = cols * pitch;
    const height = rows * pitch;
    context.setTransform(dpr, 0, 0, dpr, 0, 0);

    const data = [...displayMessage.toUpperCase()].map((char) => {
      const glyph = glyphs[char] ?? glyphs['?']!;
      return Array.from({ length: 7 }, (_, row) => Number.parseInt(glyph.slice(row * 2, row * 2 + 2), 16));
    });
    const textWidth = Math.max(0, data.length * 6 - 1);
    // The grille, its colours and the LED sprites depend only on the size,
    // the pixel ratio and the theme: built once per surface, not per message
    // (a knob turn changes the message every step).
    const key = `${cols}:${rows}:${dpr}:${theme}`;
    if (surface?.key !== key || surface.canvas !== canvas) {
      canvas.width = width * dpr;
      canvas.height = height * dpr;
      context.setTransform(dpr, 0, 0, dpr, 0, 0);
      const style = getComputedStyle(canvas);
      const colors = {
        hole: style.getPropertyValue('--cf-hole').trim(),
        lip: style.getPropertyValue('--cf-lip').trim(),
        rim: style.getPropertyValue('--cf-rim').trim(),
        led: theme === 'stage' ? '#ff321f' : '#ff2117',
        core: '#fff2df',
      };
      const grille = document.createElement('canvas');
      grille.width = canvas.width;
      grille.height = canvas.height;
      const background = grille.getContext('2d');
      if (!background) return;
      background.setTransform(dpr, 0, 0, dpr, 0, 0);
      for (let y = 0; y < rows; y++) {
        for (let x = 0; x < cols; x++) {
          const px = x * pitch + pitch / 2;
          const py = y * pitch + pitch / 2;
          for (const [color, offset, size] of [[colors.rim, 1, 2.7], [colors.lip, 0.5, 2.5], [colors.hole, -0.3, 1.9]] as const) {
            background.fillStyle = color;
            background.beginPath();
            background.arc(px, py + offset, size, 0, 2 * Math.PI);
            background.fill();
          }
        }
      }
      surface = { key, canvas, colors, grille, sprites: new Map() };
    }
    const { colors, grille, sprites } = surface;
    /** LED sprites by kind and sub-pixel phase, so a stamp lands on the
     * same device pixels the drawn LED did. */
    function led(on: boolean, px: number, py: number) {
      const fx = Math.round(((px * dpr) % 1) * 4) / 4;
      const fy = Math.round(((py * dpr) % 1) * 4) / 4;
      const id = `${on}:${fx}:${fy}`;
      let image = sprites.get(id);
      if (!image) {
        image = document.createElement('canvas');
        image.width = image.height = SPRITE * dpr;
        const c = image.getContext('2d')!;
        c.setTransform(dpr, 0, 0, dpr, fx, fy);
        const mid = SPRITE / 2;
        c.shadowColor = colors.led;
        c.shadowBlur = on ? 9 : 5;
        c.fillStyle = colors.led;
        c.beginPath();
        c.arc(mid, mid, 2.25, 0, 2 * Math.PI);
        c.fill();
        c.shadowBlur = 0;
        if (on) {
          c.fillStyle = colors.core;
          c.beginPath();
          c.arc(mid - 0.3, mid - 0.3, 0.9, 0, 2 * Math.PI);
          c.fill();
        }
        sprites.set(id, image);
      }
      return { image, x: Math.floor(px * dpr) / dpr - SPRITE / 2, y: Math.floor(py * dpr) / dpr - SPRITE / 2 };
    }

    const now = performance.now();
    if (displayMessage !== lastMessage) {
      messageStart = now;
      lastMessage = displayMessage;
    }
    const showPulse = pulse;
    const flashAll = party && !reduced;
    if (showPulse !== paintedPulse) {
      pulseStart = now;
      paintedPulse = showPulse;
    }

    let frame = 0;
    function paint(time: number) {
      const elapsed = (time - messageStart) / 1000;
      const origin = reduced ? Math.max(0, Math.floor((cols - textWidth) / 2)) : cols - Math.floor(elapsed * 24);
      const age = Math.max(0, (time - pulseStart) / 240);
      const radius = Math.hypot(width / 2, height / 2) * age;
      const diameter = Math.floor((rows - 7) / 2);
      context!.clearRect(0, 0, width, height);
      context!.drawImage(grille, 0, 0, width, height);
      for (let y = 0; y < rows; y++) {
        const glyphRow = y - diameter;
        for (let x = 0; x < cols; x++) {
          const px = x * pitch + pitch / 2;
          const py = y * pitch + pitch / 2;
          const column = x - origin;
          const bit = column % 6;
          const mask = column >= 0 && bit < 5 ? data[Math.floor(column / 6)]?.[glyphRow] ?? 0 : 0;
          const on = (mask & (1 << (4 - bit))) !== 0;
          const glow = !reduced && age < 1
            ? (1 - age) * Math.exp(-(((Math.hypot(px - width / 2, py - height / 2) - radius) / 16) ** 2))
            : 0;
          const lit = flashAll ? Math.max(glow, 0.85 * (1 - age) ** 2) : glow;
          if (on || lit > 0.08) {
            // A vivid LED (bloom, lens, hot core), stamped from a sprite drawn
            // once: a shadow blur per LED per frame was the cost.
            context!.globalAlpha = on ? 1 : lit;
            const sprite = led(on, px, py);
            context!.drawImage(sprite.image, sprite.x, sprite.y, SPRITE, SPRITE);
            context!.globalAlpha = 1;
          }
        }
      }
      if (!reduced && ((textWidth > 0 && origin + textWidth > 0) || age < 1)) frame = requestAnimationFrame(paint);
    }
    paint(now);
    return () => cancelAnimationFrame(frame);
  });

  let paintedPulse = 0;
  let surface: { key: string; canvas: HTMLCanvasElement; colors: { hole: string; lip: string; rim: string; led: string; core: string }; grille: HTMLCanvasElement; sprites: Map<string, HTMLCanvasElement> } | null = null;
  /** An LED sprite's size in CSS px: the lens and its widest bloom. */
  const SPRITE = 32;
</script>

<button type="button" class="cf-speaker gb-v5-speaker" aria-label="Audition selected track" title="Audition selected track" {disabled}
  onpointerdown={pressDown} onpointermove={pressMove} onpointerup={pressEnd} onpointercancel={pressEnd} onclick={tap}>
  <span class="cf-speaker-insert" bind:this={insert}>
    <canvas bind:this={canvas} aria-hidden="true" data-message={displayMessage} style:width={wide ? '546px' : phone ? '168px' : 'min(329px, 30vw)'} style:height={wide ? '77px' : phone ? '49px' : '63px'}></canvas>
  </span>
</button>
<span class="gb-sr-only" role="status">{message}</span>
