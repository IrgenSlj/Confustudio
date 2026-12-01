<script lang="ts">
  import type { BlocksWorkspace } from '../blocks/workspace';
  import { CONDITIONS, type ArrangementRow, type DocumentCommand, type SongDocument, type Step } from '../document';
  import { descriptor } from '../params';
  import type { Track } from './controls';

  let { workspace, song, track, pattern, index, open = $bindable(false), arrangementMode, onArrangementMode, onError }: {
    workspace: BlocksWorkspace;
    song: SongDocument;
    track: Track | undefined;
    pattern: number;
    index: number;
    open?: boolean;
    arrangementMode: boolean;
    onArrangementMode: (value: boolean) => void;
    onError: (error: unknown) => void;
  } = $props();

  let sceneA = $state(0);
  let sceneB = $state(1);
  let blend = $state(0);
  const current = $derived(track?.patterns[pattern]?.[index]);
  const voice = $derived(song.routing.voices.find((voice) => voice.instrument.id === track?.instrument));
  const stepLocks = $derived(voice ? descriptor(voice.instrument.module).params : []);

  function apply(command: DocumentCommand, coalesce = false) {
    try { void workspace.apply(command, { coalesce }).catch(onError); }
    catch (error) { onError(error); }
  }

  function editStep(patch: Partial<Step>) {
    if (track && current) apply({ type: 'setStep', track: track.id, pattern, step: index, value: { ...current, ...patch } }, true);
  }

  function rows(next: ArrangementRow[]) {
    apply({ type: 'setArrangement', rows: next });
  }

  function rowAt(at: number, patch: Partial<ArrangementRow>) {
    rows(song.arrangement.map((row, i) => i === at ? { ...row, ...patch } : row));
  }

  function morph() {
    void workspace.morph({ a: sceneA, b: sceneB, position: blend }).catch(onError);
  }
</script>

<details class="gb-advanced" bind:open>
  <summary>Advanced editing</summary>
  <div class="gb-advanced-body">
    <fieldset>
      <legend>Step {index + 1}{track ? ' · ' + track.name : ''}</legend>
      {#if current}
        <label>Chance <input type="range" min="0" max="1" step=".01" value={current.chance} oninput={(e) => editStep({ chance: e.currentTarget.valueAsNumber })} /></label>
        <label>Ratchet <input type="number" min="1" max="8" value={current.ratchet} onchange={(e) => editStep({ ratchet: e.currentTarget.valueAsNumber })} /></label>
        <label>Condition <select value={current.condition} onchange={(e) => editStep({ condition: Number(e.currentTarget.value) })}>
          {#each CONDITIONS as condition (condition.code)}<option value={condition.code}>{condition.label}</option>{/each}
        </select></label>
        <label>Timing <input type="range" min="-.5" max=".5" step=".01" value={current.micro} oninput={(e) => editStep({ micro: e.currentTarget.valueAsNumber })} /></label>
        <label>Add sound lock <select value="" disabled={Object.keys(current.locks).length >= 4} onchange={(e) => {
          const param = stepLocks.find((param) => param.id === e.currentTarget.value);
          if (param && voice) {
            editStep({ locks: { ...current.locks, [param.id]: workspace.parameters(voice.instrument.id).find((p) => p.id === param.id)?.value ?? param.default } });
            e.currentTarget.value = '';
          }
        }}>
          <option value="">Select a parameter</option>
          {#each stepLocks.filter((item) => current && !(item.id in current.locks)) as item (item.id)}<option value={item.id}>{item.name}</option>{/each}
        </select></label>
        {#each Object.entries(current.locks) as [id, value] (id)}
          {@const param = stepLocks.find((p) => p.id === id)}
          {#if param}
            <div class="gb-advanced-row">
              <label>{param.name} lock <input type="number" min={param.min} max={param.max} step="any" {value}
                onchange={(e) => editStep({ locks: { ...current.locks, [id]: e.currentTarget.valueAsNumber } })} /></label>
              <button type="button" aria-label={'Remove ' + param.name + ' lock'} onclick={() => editStep({ locks: Object.fromEntries(Object.entries(current.locks).filter(([key]) => key !== id)) })}>Remove</button>
            </div>
          {/if}
        {/each}
      {:else}
        <p>Enable the selected step to edit it.</p>
      {/if}
    </fieldset>
    <fieldset id="gb-arrangement">
      <legend>Arrangement</legend>
      <label><input type="checkbox" checked={arrangementMode} onchange={(e) => onArrangementMode(e.currentTarget.checked)} /> Play arrangement</label>
      {#each song.arrangement as row, at (at)}
        <div class="gb-advanced-row">
          <label>Pattern <input type="number" min="1" max="16" value={row.pattern + 1} onchange={(e) => rowAt(at, { pattern: e.currentTarget.valueAsNumber - 1 })} /></label>
          <label>Bars <input type="number" min="1" max="64" value={row.bars} onchange={(e) => rowAt(at, { bars: e.currentTarget.valueAsNumber })} /></label>
          <button type="button" onclick={() => rows(song.arrangement.filter((_, i) => i !== at))}>Remove</button>
        </div>
      {/each}
      <button type="button" onclick={() => rows([...song.arrangement, { pattern, bars: 4 }])}>Add arrangement row</button>
    </fieldset>
    <fieldset>
      <legend>Scenes</legend>
      {#each ['A', 'B'] as side (side)}
        <div class="gb-advanced-row">
          <label>Scene {side} <select value={side === 'A' ? sceneA : sceneB} onchange={(e) => {
            if (side === 'A') sceneA = Number(e.currentTarget.value);
            else sceneB = Number(e.currentTarget.value);
            morph();
          }}>
            {#each song.scenes as scene, i (i)}<option value={i}>{i + 1}{Object.keys(scene.params).length ? '' : ' (empty)'}</option>{/each}
          </select></label>
          <button type="button" onclick={() => void workspace.captureScene(side === 'A' ? sceneA : sceneB).catch(onError)}>Save {side}</button>
        </div>
      {/each}
      <label>Morph <input type="range" min="0" max="1" step=".001" value={blend} oninput={(e) => { blend = e.currentTarget.valueAsNumber; morph(); }} /></label>
      <button type="button" onclick={() => void workspace.morph(null).catch(onError)}>Release morph</button>
    </fieldset>
  </div>
</details>
