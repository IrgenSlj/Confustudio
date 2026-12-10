import {
  CHANNEL_METERS, CHANNEL_VALUES, DISPLAY_METRICS, MAX_SIGNAL_TAPS, MAX_SUBSCRIPTIONS, SCOPE_VALUES, SPECTRUM_BANDS,
  TAP_FLAGS, type BlockSignal, type Telemetry, type TelemetryPacket,
} from './messages';

// Fixed capacity, variable records. IDs and counts are u32 words. Audio
// data use the same positions as f32 words, so stable IDs keep all 32 bits.
export const TELEMETRY_HEADER = 11;
const READOUT_VALUES = 8;
const MODULATED_VALUES = 16;
export const TELEMETRY_BYTES = 4 * (
  TELEMETRY_HEADER +
  MAX_SIGNAL_TAPS * (2 + DISPLAY_METRICS + SCOPE_VALUES + SPECTRUM_BANDS * 2 + CHANNEL_METERS * CHANNEL_VALUES) +
  MAX_SUBSCRIPTIONS * (1 + 4 + 3 + READOUT_VALUES + MODULATED_VALUES)
);

export function unpackTelemetry(packet: TelemetryPacket): Telemetry {
  const words = new Uint32Array(packet.buffer);
  const values = new Float32Array(packet.buffer);
  const [signalCount, noteCount, headCount, soundCount, pending, deferredBlocks, droppedEvents,
    rejectedBatches, coalescedPreviews, droppedPreviews, shortFrames] = words;
  let at = TELEMETRY_HEADER;
  const signals: BlockSignal[] = [];
  for (let i = 0; i < signalCount!; i++) {
    const block = words[at++]!;
    const flags = words[at++]!;
    const signal: BlockSignal = {
      block, rms: values[at++]!, peak: values[at++]!, truePeak: values[at++]!,
      lufs: values[at++]!, reduction: values[at++]!, hold: values[at++]!, overs: values[at++]!,
      correlation: values[at++]!,
    };
    if (flags & TAP_FLAGS.scope) {
      signal.scope = values.slice(at, at + SCOPE_VALUES);
      at += SCOPE_VALUES;
    }
    if (flags & TAP_FLAGS.spectrum) {
      signal.spectrum = values.slice(at, at + SPECTRUM_BANDS);
      at += SPECTRUM_BANDS;
      signal.spectrumPeak = values.slice(at, at + SPECTRUM_BANDS);
      at += SPECTRUM_BANDS;
    }
    if (flags & TAP_FLAGS.channels) {
      signal.channels = values.slice(at, at + CHANNEL_METERS * CHANNEL_VALUES);
      at += CHANNEL_METERS * CHANNEL_VALUES;
    }
    signals.push(signal);
  }
  const noteOns = Array.from(words.subarray(at, at + noteCount!));
  at += noteCount!;
  const heads: Telemetry['heads'] = [];
  for (let i = 0; i < headCount!; i++) {
    heads.push({ block: words[at++]!, pattern: values[at++]!, step: values[at++]!, lap: values[at++]! });
  }
  const sounds: Telemetry['sounds'] = [];
  for (let i = 0; i < soundCount!; i++) {
    const block = words[at++]!;
    const readoutCount = words[at++]!;
    const modulatedCount = words[at++]!;
    const readout = Array.from(values.subarray(at, at + readoutCount));
    at += readoutCount;
    const modulated = Array.from(values.subarray(at, at + modulatedCount));
    at += modulatedCount;
    sounds.push({ block, values: readout, modulated });
  }
  return {
    renderTime: packet.renderTime, position: packet.position, playing: packet.playing,
    countingIn: packet.countingIn,
    signals, noteOns, heads, sounds,
    controlQueue: {
      pending: pending!, deferredBlocks: deferredBlocks!, droppedEvents: droppedEvents!,
      rejectedBatches: rejectedBatches!, coalescedPreviews: coalescedPreviews!, droppedPreviews: droppedPreviews!,
      shortFrames: shortFrames!,
    },
    skippedTelemetry: packet.skipped,
  };
}
