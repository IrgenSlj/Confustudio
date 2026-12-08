import { expect, test, vi } from 'vitest';
import { AudioRecoveryError, EngineHost } from './engine';
import type { FromWorklet, ToWorklet } from './messages';
import { Code, Encoder } from './protocol';

test('audition releases follow carried blocks and clear on replacement or stop', async () => {
  vi.useFakeTimers();
  const controls: number[][] = [];
  const port = {
    onmessage: (_event: { data: FromWorklet }) => {},
    postMessage(message: ToWorklet) {
      if (message.type === 'load') {
        queueMicrotask(() => port.onmessage({ data: { type: 'loaded', id: message.id } }));
      } else if (message.type === 'control') {
        const view = new DataView(message.records.buffer);
        for (let at = 0; at < view.byteLength;) {
          const code = view.getUint16(at, true);
          controls.push(code === Code.Note
            ? [code, view.getUint16(at + 4, true), view.getUint8(at + 6)]
            : [code]);
          at += 4 + view.getUint16(at + 2, true);
        }
        if (message.ticket !== undefined) {
          queueMicrotask(() => port.onmessage({ data: { type: 'controlsDrained', ticket: message.ticket! } }));
        }
      }
    },
    close() {},
  };
  const host = Reflect.construct(EngineHost, [
    { state: 'closed' }, { port, disconnect() {} },
  ]) as EngineHost;
  const load = (slot: number, patch: object) => host.applyDocumentUpdate({
    revision: 1, changed: true, canUndo: false, canRedo: false, wireBytes: 0,
    kind: 'patch', patch, slots: { 10: slot }, sequencers: [], records: new Uint8Array(),
  });
  try {
    await load(1, {});
    host.audition(10, 0.5, 0.8, 160);
    await load(4, { carry: [[1, 4]] });
    await vi.advanceTimersByTimeAsync(160);
    expect(controls.splice(0)).toEqual([[Code.Note, 1, 1], [Code.Note, 4, 0]]);

    host.audition(10, 0.5, 0.8, 160);
    await load(0, { carry: [] });
    await vi.advanceTimersByTimeAsync(160);
    expect(controls.splice(0)).toEqual([[Code.Note, 4, 1]]);

    host.audition(10, 0.5, 0.8, 160);
    host.stop();
    await vi.advanceTimersByTimeAsync(160);
    expect(controls).toEqual([[Code.Note, 0, 1], [Code.Note, 0, 0], [Code.Stop]]);
    controls.length = 0;
    const first = host.holdNote(10, 0.5, 0.75)!;
    const second = host.holdNote(10, 0.5, 0.5)!;
    host.audition(10, 0.5, 0.8, 160);
    first();
    await load(3, { carry: [[0, 3]] });
    await vi.advanceTimersByTimeAsync(160);
    expect(controls.splice(0)).toEqual([[Code.Note, 0, 1]]);
    second();
    await vi.advanceTimersByTimeAsync(0);
    expect(controls).toEqual([[Code.Note, 3, 0]]);

  } finally {
    await host.close();
    vi.useRealTimers();
  }
});

test('a stalled host requests recovery instead of evicting ordered controls', async () => {
  const postMessage = vi.fn();
  const disconnect = vi.fn();
  const port = { postMessage, close: vi.fn() };
  const host = Reflect.construct(EngineHost, [
    { state: 'closed' }, { port, disconnect },
  ]) as EngineHost;
  const onError = vi.fn();
  host.onError = onError;
  try {
    host.play();
    await Promise.resolve();
    for (let i = 0; i < 80; i++) {
      host.setParam(1, 0, i);
      await Promise.resolve();
    }
    expect(postMessage).toHaveBeenCalledTimes(8);
    expect(disconnect).toHaveBeenCalledOnce();
    expect(onError).toHaveBeenCalledExactlyOnceWith(expect.any(AudioRecoveryError));
  } finally {
    await host.close();
  }
});

test('a running host with no acknowledgements requests recovery', async () => {
  vi.useFakeTimers();
  const port = { postMessage: vi.fn(), close: vi.fn() };
  const host = Reflect.construct(EngineHost, [
    { state: 'running', close: vi.fn(async () => {}) }, { port, disconnect() {} },
  ]) as EngineHost;
  const onError = vi.fn();
  host.onError = onError;
  try {
    host.play();
    await vi.advanceTimersByTimeAsync(4_999);
    expect(onError).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(onError).toHaveBeenCalledExactlyOnceWith(expect.any(AudioRecoveryError));
  } finally {
    await host.close();
    vi.useRealTimers();
  }
});

test('a rejected graph cannot leak controls addressed to its uncommitted slots', async () => {
  const port = {
    onmessage: (_event: { data: FromWorklet }) => {},
    postMessage: vi.fn(),
    close: vi.fn(),
  };
  const host = Reflect.construct(EngineHost, [
    { state: 'closed' }, { port, disconnect: vi.fn() },
  ]) as EngineHost;
  const onError = vi.fn();
  host.onError = onError;
  try {
    const loading = host.applyDocumentUpdate({
      revision: 1, changed: true, canUndo: true, canRedo: false, wireBytes: 16,
      kind: 'patch', patch: { carry: [] }, slots: { 10: 2 }, sequencers: [], records: new Uint8Array(),
    });
    const rejected = expect(loading).rejects.toThrow('Graph rejected');
    host.setParam(2, 0, 0.5);
    await Promise.resolve();
    expect(port.postMessage).toHaveBeenCalledOnce();
    port.onmessage({ data: { type: 'error', id: 1, message: 'Graph rejected' } });
    await rejected;
    expect(port.postMessage).toHaveBeenCalledOnce();
    expect(onError).toHaveBeenCalledExactlyOnceWith(expect.any(AudioRecoveryError));
  } finally {
    await host.close();
  }
});

test('limits in-flight controls and waits for old slots before sending a live load', async () => {
  const sent: ToWorklet[] = [];
  const port = {
    onmessage: (_event: { data: FromWorklet }) => {},
    postMessage: (message: ToWorklet) => sent.push(message),
    close() {},
  };
  const host = Reflect.construct(EngineHost, [
    { state: 'closed' }, { port, disconnect() {} },
  ]) as EngineHost;
  const receive = (data: FromWorklet) => port.onmessage({ data });
  const load = (slot: number, patch: object) => host.applyDocumentUpdate({
    revision: 1, changed: true, canUndo: false, canRedo: false, wireBytes: 0,
    kind: 'patch', patch, slots: { 10: slot }, sequencers: [], records: new Uint8Array(),
  });
  const controls = () => sent.filter((message) => message.type === 'control');
  try {
    const initial = load(1, {});
    expect(sent[0]).toMatchObject({ type: 'load', id: 1 });
    receive({ type: 'loaded', id: 1 });
    await initial;

    for (let i = 0; i < 12; i++) {
      host.setParam(1, 0, i);
      await Promise.resolve();
    }
    expect(controls()).toHaveLength(8);
    const delivered = vi.fn();
    const documentEdit = host.applyDocumentUpdate({
      revision: 2, changed: true, canUndo: true, canRedo: false, wireBytes: 16,
      kind: 'records', records: new Encoder().setParam(1, 0, 0.5).take(),
    }).then(delivered);
    const loading = load(4, { carry: [[1, 4]] });
    host.audition(10, 0, 0.8);
    await Promise.resolve();
    expect(delivered).not.toHaveBeenCalled();
    expect(sent.filter((message) => message.type === 'load')).toHaveLength(1);
    receive({ type: 'controlsDrained', ticket: controls().at(-1)!.ticket! });
    await documentEdit;
    expect(delivered).toHaveBeenCalledOnce();
    expect(controls()).toHaveLength(13);
    expect(sent.filter((message) => message.type === 'load')).toHaveLength(1);
    receive({ type: 'controlsDrained', ticket: controls().at(-1)!.ticket! });
    expect(sent.at(-1)).toMatchObject({ type: 'load', id: 2 });
    expect(controls()).toHaveLength(13);
    receive({ type: 'loaded', id: 2 });
    await loading;
    const audition = new DataView(controls().at(-1)!.records.buffer);
    expect(audition.getUint16(0, true)).toBe(Code.Note);
    expect(audition.getUint16(4, true)).toBe(4);
  } finally {
    await host.close();
  }
});

test('reported underruns pause spectrum and track scopes, which return after a clean spell', async () => {
  vi.useFakeTimers();
  const postMessage = vi.fn();
  const context = { state: 'running', currentTime: 0, playbackStats: { underrunEvents: 0 }, close: vi.fn(async () => {}) };
  const host = Reflect.construct(EngineHost, [
    context, { port: { postMessage, close: vi.fn() }, disconnect() {} },
  ]) as EngineHost;
  const onWarning = vi.fn();
  host.onWarning = onWarning;
  (host as unknown as { slots: Record<string, number> }).slots = { track: 3, main: 4 };
  const lastTaps = () => postMessage.mock.calls.map(([m]) => m).filter((m) => m.type === 'signals').at(-1)?.taps;
  try {
    host.monitor([
      { block: 'track', scope: true, spectrum: true },
      { block: 'main', scope: true, master: true },
    ]);
    expect(lastTaps()).toMatchObject([{ scope: true, spectrum: true }, { scope: true }]);

    context.currentTime = 1;
    context.playbackStats.underrunEvents = 2;
    await vi.advanceTimersByTimeAsync(1000);
    expect(host.sheddingAnalysis).toBe(true);
    expect(host.underrunEvents).toBe(2);
    expect(onWarning).toHaveBeenCalledOnce();
    expect(lastTaps()).toMatchObject([{ scope: false, spectrum: false }, { scope: true, master: true }]);

    context.currentTime = 15;
    await vi.advanceTimersByTimeAsync(1000);
    expect(host.sheddingAnalysis).toBe(true);
    context.currentTime = 16.5;
    await vi.advanceTimersByTimeAsync(1000);
    expect(host.sheddingAnalysis).toBe(false);
    expect(lastTaps()).toMatchObject([{ scope: true, spectrum: true }, { scope: true }]);
  } finally {
    await host.close();
    vi.useRealTimers();
  }
});
