<script lang="ts">
  import { commands, comboOf, defaults, fixedKeys, isReserved, label, rebind } from './keys';
  import { keyStore } from './keys-store.svelte';

  let dialog: HTMLDialogElement;
  /** The command waiting for its new key. */
  let listening = $state<string | null>(null);
  let note = $state('');

  const groups = [...new Set(commands.map((command) => command.group))];
  const base = defaults();
  const changed = $derived(commands.some((command) => (keyStore.bindings[command.id] ?? []).join() !== (base[command.id] ?? []).join()));

  export function show() {
    listening = null;
    note = '';
    dialog.showModal();
  }

  function capture(event: KeyboardEvent) {
    if (!listening) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === 'Escape') { listening = null; note = 'Unchanged'; return; }
    const combo = comboOf(event);
    if (!combo) return;
    const command = commands.find((item) => item.id === listening)!;
    if (isReserved(combo)) { note = `${label(combo)} plays notes or holds an effect. Add Shift, Alt or ${label('Mod')}.`; return; }
    const { bindings, taken } = rebind(keyStore.bindings, command.id, combo);
    const stored = keyStore.set(bindings);
    const from = taken ? commands.find((item) => item.id === taken)?.label : undefined;
    note = `${command.label}: ${label(combo)}${from ? `, taken from ${from}` : ''}${stored ? '' : '. This browser will forget it.'}`;
    listening = null;
  }

  function clear(id: string) {
    keyStore.set({ ...keyStore.bindings, [id]: [] });
    note = `${commands.find((item) => item.id === id)?.label}: no key`;
  }
</script>

<dialog class="cx-settings cx-keys" bind:this={dialog} aria-labelledby="gb-keys-title" onkeydowncapture={capture}
  onclose={() => { listening = null; }}>
  <header>
    <h2 id="gb-keys-title">Keyboard</h2>
    <form method="dialog"><button class="gb-text-key" aria-label="Close keyboard shortcuts">Close</button></form>
  </header>
  <p class="cx-keys-note" role="status">{listening ? `Press the new key for ${commands.find((item) => item.id === listening)?.label}. Esc keeps the old one.` : note}</p>
  <div class="cx-keys-list">
    {#each groups as group (group)}
      <section aria-label={group}>
        <h3>{group}</h3>
        {#each commands.filter((command) => command.group === group) as command (command.id)}
          {@const keys = keyStore.bindings[command.id] ?? []}
          <div class="cx-keys-row" class:is-changed={keys.join() !== (base[command.id] ?? []).join()}>
            <span>{command.label}</span>
            <button type="button" class="cx-keys-caps" aria-pressed={listening === command.id}
              aria-label={`${command.label}: ${keys.length ? keys.map(label).join(' or ') : 'no key'}. Change`}
              title={`Default: ${(base[command.id] ?? []).map(label).join(' or ') || 'none'}`}
              onclick={() => { listening = listening === command.id ? null : command.id; note = ''; }}>
              {#if listening === command.id}<i>Press a key</i>
              {:else if keys.length}{#each keys as key (key)}<kbd>{label(key)}</kbd>{/each}
              {:else}<i>None</i>{/if}
            </button>
            <button type="button" class="cx-keys-clear" aria-label={`Remove the key for ${command.label}`} disabled={!keys.length} onclick={() => clear(command.id)}>×</button>
          </div>
        {/each}
      </section>
    {/each}
    <section aria-label="Fixed keys">
      <h3>Fixed</h3>
      {#each fixedKeys as fixed (fixed.keys)}
        <div class="cx-keys-row is-fixed"><span>{fixed.label}</span><kbd>{fixed.keys}</kbd></div>
      {/each}
    </section>
  </div>
  <button type="button" class="gb-text-key" disabled={!changed} onclick={() => { keyStore.reset(); listening = null; note = 'Default keys restored'; }}>Reset keys</button>
</dialog>

<style>
  .cx-keys { width: min(520px, calc(100vw - 24px)); }
  .cx-keys[open] { display: grid; grid-template-rows: auto auto minmax(0, 1fr) auto; gap: 10px; }
  .cx-keys header { margin-bottom: 0; }
  .cx-keys-note { min-height: 1.3em; margin: 0; font-size: 13px; opacity: .8; }
  .cx-keys-list { overflow-y: auto; overscroll-behavior: contain; min-height: 0; }
  h3 { margin: 12px 0 4px; font-size: 12px; letter-spacing: .08em; text-transform: uppercase; opacity: .65; }
  .cx-keys-row { display: grid; grid-template-columns: 1fr auto 32px; align-items: center; gap: 8px; min-height: 40px; font-size: 14px; }
  .cx-keys-row.is-fixed { grid-template-columns: 1fr auto; opacity: .75; }
  .cx-keys-row.is-changed > span::after { content: " •"; color: var(--focus); }
  .cx-keys-caps { display: flex; gap: 4px; justify-content: flex-end; min-width: 96px; min-height: 36px; padding: 2px 6px; border: 1px solid transparent; border-radius: 6px; background: none; color: inherit; font: inherit; cursor: pointer; }
  .cx-keys-caps:hover, .cx-keys-caps[aria-pressed='true'] { border-color: currentColor; }
  .cx-keys-caps:focus-visible, .cx-keys-clear:focus-visible { outline: var(--stroke-bold) solid var(--focus); outline-offset: 2px; }
  .cx-keys-caps i { font-style: normal; opacity: .6; }
  kbd { padding: 2px 6px; border-radius: 4px; background: var(--raised); box-shadow: inset 0 -1px 0 #0003; font: 12px/1.4 var(--font-label); white-space: nowrap; }
  .cx-keys-clear { width: 32px; height: 32px; border: 0; border-radius: 6px; background: none; color: inherit; font-size: 18px; cursor: pointer; opacity: .6; }
  .cx-keys-clear:hover:not(:disabled) { opacity: 1; background: var(--raised); }
  .cx-keys-clear:disabled { opacity: .2; cursor: default; }
</style>
