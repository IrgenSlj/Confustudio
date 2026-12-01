<script lang="ts">
  import font from './design/dot-font.json';

  let { message, pulse, phone, wide = false, reduced, theme, disabled = false, onAudition }: {
    message: string;
    pulse: number;
    phone: boolean;
    /** The long grille across the top of the box. */
    wide?: boolean;
    reduced: boolean;
    theme: 'studio' | 'stage';
    disabled?: boolean;
    onAudition: () => void;
  } = $props();

  let canvas = $state<HTMLCanvasElement>();
  let insert = $state<HTMLSpanElement>();
  let messageStart = 0;
  let pulseStart = -Infinity;
  let lastPulse = 0;
  let lastMessage = '';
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
    const cols = wide ? 78 : phone ? 24 : 47;
    const rows = wide ? 11 : phone ? 7 : 9;
    const pitch = 7;
    const dpr = devicePixelRatio;
    const width = cols * pitch;
    const height = rows * pitch;
    canvas.width = width * dpr;
    canvas.height = height * dpr;
    context.setTransform(dpr, 0, 0, dpr, 0, 0);

    const data = [...message.toUpperCase()].map((char) => {
      const glyph = glyphs[char] ?? glyphs['?']!;
      return Array.from({ length: 7 }, (_, row) => Number.parseInt(glyph.slice(row * 2, row * 2 + 2), 16));
    });
    const textWidth = Math.max(0, data.length * 6 - 1);
    const style = getComputedStyle(canvas);
    const colors = {
      hole: style.getPropertyValue('--cf-hole').trim(),
      lip: style.getPropertyValue('--cf-lip').trim(),
      rim: style.getPropertyValue('--cf-rim').trim(),
      led: theme === 'stage' ? '#ff7a52' : '#ff3a14',
      core: theme === 'stage' ? '#ffe2c8' : '#ffd0b0',
    };
    const now = performance.now();
    if (message !== lastMessage) {
      messageStart = now;
      lastMessage = message;
    }
    const showPulse = pulse;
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
      for (let y = 0; y < rows; y++) {
        const glyphRow = y - diameter;
        for (let x = 0; x < cols; x++) {
          const px = x * pitch + pitch / 2;
          const py = y * pitch + pitch / 2;
          const column = x - origin;
          const bit = column % 6;
          const mask = column >= 0 && bit < 5 ? data[Math.floor(column / 6)]?.[glyphRow] ?? 0 : 0;
          const on = (mask & (1 << (4 - bit))) !== 0;
          const distance = Math.hypot(px - width / 2, py - height / 2);
          const glow = !reduced && age < 1 ? (1 - age) * Math.exp(-(((distance - radius) / 16) ** 2)) : 0;
          for (const [color, offset, size] of [[colors.rim, 1, 2.7], [colors.lip, 0.5, 2.5], [colors.hole, -0.3, 1.9]] as const) {
            context!.fillStyle = color;
            context!.beginPath();
            context!.arc(px, py + offset, size, 0, 2 * Math.PI);
            context!.fill();
          }
          if (on || glow > 0.08) {
            // A vivid LED: a bloom, the lens, then a hot core.
            context!.globalAlpha = on ? 1 : glow;
            context!.shadowColor = colors.led;
            context!.shadowBlur = on ? 7 : 4;
            context!.fillStyle = colors.led;
            context!.beginPath();
            context!.arc(px, py, 2.25, 0, 2 * Math.PI);
            context!.fill();
            context!.shadowBlur = 0;
            if (on) {
              context!.fillStyle = colors.core;
              context!.beginPath();
              context!.arc(px - 0.3, py - 0.3, 0.9, 0, 2 * Math.PI);
              context!.fill();
            }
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
</script>

<button type="button" class="cf-speaker gb-v5-speaker" aria-label="Audition selected track" title="Audition selected track" {disabled} onclick={onAudition}>
  <span class="cf-speaker-insert" bind:this={insert}>
    <canvas bind:this={canvas} aria-hidden="true" style:width={wide ? '546px' : phone ? '168px' : 'min(329px, 30vw)'} style:height={wide ? '77px' : phone ? '49px' : '63px'}></canvas>
  </span>
</button>
<span class="gb-sr-only" role="status">{message}</span>
