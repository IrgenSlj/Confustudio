<script lang="ts">
  import type { ControlModel } from './controls';
  let { control, phone, fader = false, hint = '', active = false, onChange, onActive }: {
    control: ControlModel; phone: boolean; fader?: boolean; hint?: string; active?: boolean;
    onChange: (value: number | null) => void; onActive: (held: boolean) => void;
  } = $props();

  const position = $derived(Math.round(control.normal * (phone ? 12 : 16)));
  const dots = $derived(Array.from({ length: phone ? 13 : 17 }, (_, i) => {
    const angle = (-225 + 270 * i / (phone ? 12 : 16)) * Math.PI / 180;
    return { x: 50 + 45 * Math.cos(angle), y: 50 + 45 * Math.sin(angle), i };
  }));
  function lit(i: number) {
    if (control.disabled) return false;
    if (control.stepped) return i === position;
    const center = phone ? 6 : 8;
    return control.bipolar ? i >= Math.min(center, position) && i <= Math.max(center, position) : i <= position;
  }

  let drag: { pointer: number; x: number; y: number; value: number } | null = null;
  let lastTap = 0;
  function down(event: PointerEvent) {
    if (event.button !== 0 || control.disabled) return;
    const target = event.currentTarget as HTMLElement;
    event.preventDefault();
    target.focus();
    if (event.timeStamp - lastTap < 300 && lastTap !== 0) {
      lastTap = 0;
      onChange(null);
      return;
    }
    lastTap = event.timeStamp;
    target.setPointerCapture(event.pointerId);
    drag = { pointer: event.pointerId, x: event.clientX, y: event.clientY, value: control.normal };
    onActive(true);
  }

  function move(event: PointerEvent) {
    if (!drag || drag.pointer !== event.pointerId) return;
    const delta = fader ? (drag.y - event.clientY) / (phone ? 150 : 170)
      : ((event.clientX - drag.x) * 0.35 + drag.y - event.clientY) / 200;
    if (Math.abs(delta) > 0) lastTap = 0;
    drag.value = Math.max(0, Math.min(1, drag.value + delta * (event.shiftKey ? 0.1 : 1)));
    onChange(drag.value);
    drag.x = event.clientX;
    drag.y = event.clientY;
  }

  function finish(event: PointerEvent) {
    if (drag?.pointer !== event.pointerId) return;
    drag = null;
    onActive(false);
  }

  function key(event: KeyboardEvent) {
    const step = control.increment;
    const deltas: Record<string, number> = { ArrowUp: step, ArrowRight: step, ArrowDown: -step, ArrowLeft: -step, PageUp: 0.1, PageDown: -0.1 };
    const delta = deltas[event.key];
    if (delta === undefined && !['Home', 'End', 'Delete'].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    if (!control.disabled) onChange(event.key === 'Delete' ? null : event.key === 'Home' ? 0 : event.key === 'End' ? 1 : Math.max(0, Math.min(1, control.normal + (delta ?? 0))));
  }
</script>

{#snippet surface(className: string)}
  <div class={className} role="slider" tabindex={control.disabled ? -1 : 0}
    aria-label={control.name} aria-orientation={fader ? 'vertical' : 'horizontal'}
    aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(control.normal * 100)}
    aria-valuetext={control.text} aria-disabled={control.disabled}
    onpointerdown={down} onpointermove={move} onpointerup={finish}
    onpointercancel={finish} onlostpointercapture={finish} onkeydown={key}>
    {#if fader}
      <span class="cf-fader-ticks" aria-hidden="true">{#each Array(9) as _, i (i)}<i class:is-major={i % 4 === 0}></i>{/each}</span>
      <span class="cf-fader-slot" aria-hidden="true"></span>
      <span class="cf-fader-ladder" aria-hidden="true">{#each Array(12) as _, i (i)}<i class:is-on={12 - i <= control.normal * 12} class:is-hot={i < 3}></i>{/each}</span>
      <span class="cf-fader-cap" aria-hidden="true" style:bottom={`calc((100% - 26px) * ${control.normal})`}></span>
    {:else}
      <svg class="cf-knob-ring" viewBox="0 0 100 100" aria-hidden="true">
        {#each dots as { x, y, i } (i)}<circle cx={x} cy={y} r={phone ? 3.6 : 3.1} />{/each}
      </svg>
      <svg class="cf-knob-ring is-lit" viewBox="0 0 100 100" aria-hidden="true">
        {#each dots as { x, y, i } (i)}{#if lit(i)}<circle cx={x} cy={y} r={phone ? 3.6 : 3.1} />{/if}{/each}
      </svg>
      <div class="cf-knob-cap" aria-hidden="true">
        <span class={control.stepped ? 'cf-knob-wing' : 'cf-knob-turn'}><span class="cf-knob-ptr"></span></span>
      </div>
    {/if}
    {#if hint}<kbd class="cf-keyhint value-11" aria-hidden="true">{hint}</kbd>{/if}
  </div>
{/snippet}

{#if fader}
  <div class="cf-fader" class:is-active={active} style:--cf-len={phone ? '176px' : '196px'} style:--cf-led={control.light}>
    {@render surface('cf-fader-body')}
    <div class="cf-legend-block"><span class="label-11 cf-label cf-legend">{control.label}</span></div>
  </div>
{:else}
  <div class={`cf-knob cf-knob--${phone ? 'sm' : 'md'} cf-cap--${control.tone} cf-show--never`}
    class:is-active={active} class:is-disabled={control.disabled} class:cf-knob--stepped={control.stepped}
    style:--cf-angle={`${-135 + 270 * control.normal}deg`} style:--cf-led={control.light} style:--cf-cap={control.cap}>
    {@render surface('cf-knob-body')}
    <div class="cf-legend-block"><span class="label-11 cf-label cf-legend">{control.label}</span></div>
  </div>
{/if}
