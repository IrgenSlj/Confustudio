export type ActionKind = 'trigger' | 'hold' | 'continuous';
export type ActionPhase = 'press' | 'release' | 'change';

export interface Action {
  id: string;
  label: string;
  kind: ActionKind;
  run(value: number): void;
}

/** One input vocabulary for pointer, keyboard, and MIDI. Holds may have several sources. */
export class ActionMap {
  private readonly actions = new Map<string, Action>();
  private readonly held = new Map<string, Set<string>>();

  constructor(actions: readonly Action[]) {
    for (const action of actions) {
      if (this.actions.has(action.id)) throw new Error(`duplicate action ${action.id}`);
      this.actions.set(action.id, action);
    }
  }

  get(id: string): Readonly<Action> | undefined {
    return this.actions.get(id);
  }

  list(): Pick<Action, 'id' | 'label' | 'kind'>[] {
    return Array.from(this.actions.values(), ({ id, label, kind }) => ({ id, label, kind }));
  }

  dispatch(id: string, source: string, phase: ActionPhase, value = 1): boolean {
    const action = this.actions.get(id);
    if (!action) return false;
    if (action.kind === 'continuous') {
      if (phase !== 'release' && Number.isFinite(value)) action.run(Math.max(0, Math.min(1, value)));
    } else if (action.kind === 'trigger') {
      if (phase === 'press') action.run(value);
    } else {
      this.hold(action, source, phase, value);
    }
    return true;
  }

  isHeld(id: string): boolean {
    return this.held.has(id);
  }

  releaseSources(predicate: (source: string) => boolean): void {
    for (const [id, sources] of this.held) {
      for (const source of sources) {
        if (predicate(source)) this.dispatch(id, source, 'release');
      }
    }
  }

  private hold(action: Action, source: string, phase: ActionPhase, value: number): void {
    let sources = this.held.get(action.id);
    if (phase === 'press') {
      if (!sources) {
        sources = new Set([source]);
        this.held.set(action.id, sources);
        action.run(value);
      } else {
        sources.add(source);
      }
    } else if (phase === 'release' && sources?.delete(source) && sources.size === 0) {
      this.held.delete(action.id);
      action.run(0);
    }
  }
}

export interface MidiControl {
  kind: 'note' | 'cc';
  channel: number;
  number: number;
}

export interface MidiBinding extends MidiControl {
  action: string;
}

/** Maps channel messages to actions. Bindings can be persisted by the host. */
export class MidiActions {
  private readonly bindings = new Map<string, MidiBinding>();
  private readonly down = new Set<string>();
  private learning: ((control: MidiControl) => void) | undefined;

  constructor(private readonly actions: ActionMap) {}

  mappings(): MidiBinding[] {
    return Array.from(this.bindings.values(), (binding) => ({ ...binding }));
  }

  bind(binding: MidiBinding): void {
    if (!this.actions.get(binding.action) || !validControl(binding)) throw new Error('invalid MIDI binding');
    const key = controlKey(binding);
    this.release(key);
    this.bindings.set(key, { ...binding });
  }

  unbind(control: MidiControl): void {
    const key = controlKey(control);
    this.release(key);
    this.bindings.delete(key);
  }

  learn(action: string, onLearn: (binding: MidiBinding) => void): () => void {
    if (!this.actions.get(action)) throw new Error(`unknown action ${action}`);
    const learn = (control: MidiControl) => {
      const binding = { ...control, action };
      this.bind(binding);
      onLearn(binding);
    };
    this.learning = learn;
    return () => { if (this.learning === learn) this.learning = undefined; };
  }

  receive(port: string, data: Uint8Array): void {
    if (data.length !== 3) return;
    const status = data[0]!;
    const number = data[1]!;
    const value = data[2]!;
    const command = status & 0xf0;
    if (number > 127 || value > 127 || ![0x80, 0x90, 0xb0].includes(command)) return;
    const control: MidiControl = { kind: command === 0xb0 ? 'cc' : 'note', channel: status & 0x0f, number };
    const key = controlKey(control);
    const source = sourceKey(port, key);
    const pressed = control.kind === 'note' ? command === 0x90 && value !== 0 : value >= 64;
    let first = false;
    if (pressed) {
      first = !this.down.has(source);
      this.down.add(source);
    } else {
      this.down.delete(source);
    }
    if (this.learning && (control.kind === 'cc' || first)) {
      const learn = this.learning;
      this.learning = undefined;
      learn(control);
      if (pressed) this.down.add(source);
      // A learn gesture does not run the newly bound action.
      return;
    }
    const binding = this.bindings.get(key);
    const action = binding && this.actions.get(binding.action);
    if (!action) return;
    if (action.kind === 'continuous') {
      if (control.kind === 'cc' || first) {
        this.actions.dispatch(action.id, source, 'change', value / 127);
      }
    } else if (first) {
      this.actions.dispatch(action.id, source, 'press', control.kind === 'note' ? value / 127 : 1);
    } else if (!pressed) {
      this.actions.dispatch(action.id, source, 'release');
    }

  }

  disconnect(port: string): void {
    this.release(undefined, port);
  }

  private release(key?: string, port?: string): void {
    const portPrefix = port === undefined ? 'midi:' : `midi:${JSON.stringify(port)}:`;
    const matches = (source: string) => source.startsWith(portPrefix) && (key === undefined || source.endsWith(`:${key}`));
    this.actions.releaseSources(matches);
    for (const source of this.down) if (matches(source)) this.down.delete(source);
  }
}

/** Connect to current and future Web MIDI inputs. Call in response to a user gesture. */
export async function connectMidi(actions: MidiActions): Promise<() => void> {
  if (typeof navigator.requestMIDIAccess !== 'function') throw new Error('MIDI input is unavailable in this browser');
  const access = await navigator.requestMIDIAccess({ sysex: false });
  const listeners = new Map<string, { input: MIDIInput; listener: (event: MIDIMessageEvent) => void }>();

  function detach(id: string): void {
    const item = listeners.get(id);
    if (!item) return;
    item.input.removeEventListener('midimessage', item.listener);
    listeners.delete(id);
    actions.disconnect(id);
    if (item.input.state === 'connected') void item.input.close().catch(() => {});
  }

  function refresh(): void {
    const seen = new Set<string>();
    access.inputs.forEach((input) => {
      if (input.state !== 'connected') return;
      seen.add(input.id);
      if (listeners.get(input.id)?.input === input) return;
      detach(input.id);
      const listener = (event: MIDIMessageEvent) => {
        if (event.data) actions.receive(input.id, event.data);
      };
      listeners.set(input.id, { input, listener });
      input.addEventListener('midimessage', listener);
    });
    for (const id of listeners.keys()) if (!seen.has(id)) detach(id);
  }

  refresh();
  access.addEventListener('statechange', refresh);
  return () => {
    access.removeEventListener('statechange', refresh);
    for (const id of listeners.keys()) detach(id);
  };
}

function validControl({ kind, channel, number }: MidiControl): boolean {
  return (kind === 'note' || kind === 'cc') && Number.isInteger(channel) && channel >= 0 && channel < 16
    && Number.isInteger(number) && number >= 0 && number < 128;
}

function controlKey({ kind, channel, number }: MidiControl): string {
  return `${kind}:${channel}:${number}`;
}

function sourceKey(port: string, key: string): string {
  return `midi:${JSON.stringify(port)}:${key}`;
}
