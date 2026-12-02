<script lang="ts">
  import type { Step } from '../document';
  import { clamp, format, fromNormalized, toNormalized, type Param } from '../params';

  let { trackName, lane, length, parameters, values, selected, playhead, onSelect, onLock }: {
    trackName: string;
    lane: (Step | null)[];
    length: number;
    parameters: Param[];
    values: { id: string; value: number }[];
    selected: number;
    playhead: number;
    onSelect: (index: number) => void;
    onLock: (index: number, parameter: string, value: number | null) => void;
  } = $props();

  let target = $state('');
  let grid = $state<HTMLDivElement>();
  const parameter = $derived(parameters.find((param) => param.id === target) ?? parameters[0]);
  const index = $derived(Math.min(selected, length - 1));
  const step = $derived(lane[index]);
  const locked = $derived(parameter ? step?.locks[parameter.id] : undefined);
  const base = $derived(parameter ? values.find((value) => value.id === parameter.id)?.value ?? parameter.default : 0);

  function setLock(value: number) {
    if (!step || !parameter || !Number.isFinite(value)) return locked;
    const snapped = parameter.curve.type === 'stepped'
      ? fromNormalized(parameter, toNormalized(parameter, value))
      : clamp(parameter, value);
    onLock(index, parameter.id, snapped);
    return snapped;
  }

  function removeLock() {
    if (!step || !parameter) return;
    grid?.querySelector<HTMLElement>('[aria-pressed="true"]')?.focus({ preventScroll: true });
    onLock(index, parameter.id, null);
  }
</script>

<section class="cx-automation" aria-label="Automation">
  {#if parameter}
    <div class="cx-automation-controls">
      <label>Parameter
        <select value={parameter.id} onchange={(event) => { target = event.currentTarget.value; }}>
          {#each parameters as param (param.id)}<option value={param.id}>{param.name}</option>{/each}
        </select>
      </label>
      <span>Step locks · {trackName} · Step {index + 1}</span>
      {#if locked !== undefined}
        <label>Lock value
          <input type="number" step="any" min={parameter.min} max={parameter.max} value={locked} onchange={(event) => {
            const input = event.currentTarget;
            input.value = String(setLock(input.valueAsNumber) ?? locked);
          }} />
        </label>
        <button type="button" class="gb-text-key" onclick={removeLock}>Remove lock</button>
      {:else if step && Object.keys(step.locks).length < 4}
        <button type="button" class="gb-text-key" onclick={() => setLock(base)}>Add lock</button>
      {:else}
        <span>{step ? 'This step has four locks' : 'Enable this step in Seq to add a lock'}</span>
      {/if}
    </div>
    <div class="cx-automation-steps" role="group" aria-label="Automation steps" bind:this={grid}>
      {#each Array(length) as _, i (i)}
        {@const trig = lane[i]}
        {@const value = trig?.locks[parameter.id]}
        <button type="button" class="gb-text-key" class:is-locked={value !== undefined} class:is-now={playhead === i}
          aria-pressed={i === index}
          aria-label={`Step ${i + 1}, ${value !== undefined ? format(parameter, value) : trig ? 'no lock' : 'off'}`}
          onclick={() => onSelect(i)}>
          <span>{String(i + 1).padStart(2, '0')}</span>
          <strong>{value !== undefined ? format(parameter, value) : trig ? '·' : '–'}</strong>
        </button>
      {/each}
    </div>
  {/if}
</section>
