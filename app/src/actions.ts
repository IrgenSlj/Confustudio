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

interface MidiInputSink {
  receive(port: string, data: Uint8Array, time: number): void;
  disconnect(port: string): void;
}

/** Owns the notes started by each input port and MIDI channel. */
export class MidiNotes implements MidiInputSink {
  private readonly held = new Map<string, Map<number, () => void>>();

  constructor(private readonly press: (note: number, velocity: number, time: number) => (() => void) | undefined) {}

  receive(port: string, data: Uint8Array, time: number): void {
    if (data.length !== 3) return;
    const status = data[0]!;
    const note = data[1]!;
    const velocity = data[2]!;
    if (note > 127 || velocity > 127) return;
    const command = status & 0xf0;
    const channel = status & 15;
    if (command === 0xb0 && (note === 120 || note === 123)) {
      this.release(port, channel);
      return;
    }
    const key = channel * 128 + note;
    let input = this.held.get(port);
    if (command === 0x80 || (command === 0x90 && velocity === 0)) {
      input?.get(key)?.();
      input?.delete(key);
      if (!input?.size) this.held.delete(port);
    } else if (command === 0x90 && !input?.has(key)) {
      const release = this.press(note, velocity / 127, time);
      if (!release) return;
      if (!input) this.held.set(port, input = new Map());
      input.set(key, release);
    }
  }

  disconnect(port: string): void {
    this.release(port);
  }

  clear(): void {
    for (const port of this.held.keys()) this.disconnect(port);
  }

  private release(port: string, channel?: number): void {
    const input = this.held.get(port);
    if (!input) return;
    for (const [key, release] of input) {
      if (channel === undefined || Math.floor(key / 128) === channel) {
        release();
        input.delete(key);
      }
    }
    if (!input.size) this.held.delete(port);
  }
}

/** Connect to current and future Web MIDI inputs from a user gesture. */
export async function connectMidi(
  sink: MidiInputSink,
  changed?: (connected: number, unavailable: number) => void,
): Promise<() => void> {
  if (typeof navigator.requestMIDIAccess !== 'function') throw new Error('MIDI input is unavailable in this browser.');
  const access = await navigator.requestMIDIAccess({ sysex: false });
  const listeners = new Map<string, {
    input: MIDIInput; listener: (event: MIDIMessageEvent) => void; failed: boolean;
  }>();

  function notify(): void {
    let connected = 0;
    let unavailable = 0;
    for (const { input, failed } of listeners.values()) {
      if (failed) unavailable++;
      else if (input.connection === 'open') connected++;
    }
    changed?.(connected, unavailable);
  }

  function detach(id: string): void {
    const item = listeners.get(id);
    if (!item) return;
    item.input.removeEventListener('midimessage', item.listener);
    listeners.delete(id);
    sink.disconnect(id);
    if (item.input.state === 'connected') void item.input.close().catch(() => {});
  }

  function refresh(): void {
    const seen = new Set<string>();
    access.inputs.forEach((input) => {
      if (input.state !== 'connected') return;
      seen.add(input.id);
      if (listeners.get(input.id)?.input === input) {
        if (input.connection === 'closed') sink.disconnect(input.id);
        return;
      }
      detach(input.id);
      const listener = (event: MIDIMessageEvent) => {
        if (event.data) sink.receive(input.id, event.data, event.timeStamp);
      };
      const entry = { input, listener, failed: false };
      listeners.set(input.id, entry);
      input.addEventListener('midimessage', listener);
      void input.open().then(() => {
        if (listeners.get(input.id) === entry) notify();
        else if (!listeners.has(input.id) && input.state === 'connected') void input.close().catch(() => {});
      }, () => {
        if (listeners.get(input.id) !== entry) return;
        entry.failed = true;
        notify();
      });
    });
    for (const id of listeners.keys()) if (!seen.has(id)) detach(id);
    notify();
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
