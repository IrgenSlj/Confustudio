// Decode prepared audio on demand using the same PCM importer as the CLI.

const MAX_WAV_BYTES = 16 * 1024 * 1024;

/** The sample key followed by canonical PCM. This private instance and
 * its input/output buffers can go as soon as the PCM has been copied. */
export async function decodeTake(file) {
  if (file.size > MAX_WAV_BYTES) throw new Error('WAV exceeds the 16 MiB import limit.');
  const response = await fetch('confu_take.wasm');
  if (!response.ok) throw new Error('The take importer is unavailable.');
  const { instance } = await (WebAssembly.instantiateStreaming
    ? WebAssembly.instantiateStreaming(response, {})
    : WebAssembly.instantiate(await response.arrayBuffer(), {}));
  const x = instance.exports;
  const wav = new Uint8Array(await file.arrayBuffer());
  const input = x.take_input(wav.length);
  if (!input) throw new Error('WAV exceeds the 16 MiB import limit.');
  new Uint8Array(x.memory.buffer, input, wav.length).set(wav);
  const count = x.take_decode();
  const output = new Uint8Array(x.memory.buffer, x.take_output(), Math.abs(count));
  if (count < 0) throw new Error(new TextDecoder().decode(output));
  return output.slice();
}
