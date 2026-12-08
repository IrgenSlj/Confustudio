export const SONG_WAV_RATE = 48_000;
export const SONG_WAV_TAIL_SECONDS = 4;
export const MAX_SONG_WAV_SECONDS = 600;

/** Writes one sample as little-endian 24-bit PCM: one scale for both
 * polarities (no even-order error), clamped at full scale. 24 bits keep
 * the engine's noise floor without dither. */
export function pcm24(bytes: Uint8Array, offset: number, sample: number): void {
  const value = Math.max(-8388608, Math.min(8388607, Math.round(sample * 8388608)));
  bytes[offset] = value;
  bytes[offset + 1] = value >> 8;
  bytes[offset + 2] = value >> 16;
}

/** RIFF header for little-endian stereo integer PCM. */
export function stereoPcmHeader(frames: number, rate: number, bits: 16 | 24, trailingBytes = 0): ArrayBuffer {
  const blockAlign = 2 * bits / 8;
  const size = frames * blockAlign;
  const buffer = new ArrayBuffer(44);
  const bytes = new Uint8Array(buffer);
  const data = new DataView(buffer);
  const tag = (offset: number, value: string) => {
    for (let i = 0; i < value.length; i++) bytes[offset + i] = value.charCodeAt(i);
  };
  tag(0, 'RIFF');
  data.setUint32(4, size + 36 + trailingBytes, true);
  tag(8, 'WAVEfmt ');
  data.setUint32(16, 16, true);
  data.setUint16(20, 1, true);
  data.setUint16(22, 2, true);
  data.setUint32(24, rate, true);
  data.setUint32(28, rate * blockAlign, true);
  data.setUint16(32, blockAlign, true);
  data.setUint16(34, bits, true);
  tag(36, 'data');
  data.setUint32(40, size, true);
  return buffer;
}
