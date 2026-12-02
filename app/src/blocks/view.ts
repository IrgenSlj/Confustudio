import type { Block, SongDocument } from '../document';
import { blockDescriptor } from '../params';

function describeBlock(block: Block) {
  return { ...block, definition: blockDescriptor(block.module) };
}

/** Projects the actual groovebox routing into sequencer lanes, towers and floor. */
export function describeBlocks(song: SongDocument) {
  const { voices, mixer, returns, bus, master, limiter } = song.routing;
  return {
    voices: voices.map((voice) => ({
      channel: voice.channel,
      instrument: describeBlock(voice.instrument),
      effects: voice.effects.map(describeBlock),
      sequencers: song.tracks.filter((track) => track.instrument === voice.instrument.id)
        .map((track) => ({ track, block: describeBlock({ id: track.id, module: 'confu.seq' }) })),
    })),
    floor: {
      mixer: describeBlock({ id: mixer, module: 'confu.mixer' }),
      sends: [
        describeBlock({ id: returns[0], module: 'confu.delay' }),
        describeBlock({ id: returns[1], module: 'confu.reverb' }),
      ],
      bus: describeBlock({ id: bus, module: 'confu.master' }),
      inserts: master.map(describeBlock),
      limiter: describeBlock({ id: limiter, module: 'confu.limiter' }),
    },
  };
}
