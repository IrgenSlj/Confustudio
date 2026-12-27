//! A repeatable first GB-1, PL-1 and MX-1 audition through the engine.

use std::{fs, io::Read, path::Path};

use confu_assets::{MAX_WAV_BYTES, Sample, sha256};
use confu_engine::{Engine, Patch};
use confu_media::wav::{self, Encoding, Spec};
use confu_modules::{MODULES, deck};
use confu_render::bind_samples;
use confu_song::{Cue, Project, SampleRef, blend::compile_blend};

use crate::{media::Media, song};

const RATE: u32 = 48_000;
const BLOCK: usize = 128;

/// Renders a repeatable blend from the usual project and PCM entry points.
pub fn run(args: &[String]) -> Result<(), String> {
    let (wav, destination, song) = match args {
        [wav, destination] => (wav, destination, None),
        [wav, destination, song] => (wav, destination, Some(song)),
        _ => return Err("Usage: confu audition-blend TAKE.wav OUT-DIR [SONG]".to_owned()),
    };
    let (project, media) = if let Some(song) = song {
        song::read(Path::new(song))?
    } else {
        (Project::factory(), Media::default())
    };
    let mut bytes = Vec::new();
    fs::File::open(wav)
        .and_then(|file| {
            file.take((MAX_WAV_BYTES + 1) as u64)
                .read_to_end(&mut bytes)
        })
        .map_err(|why| format!("Read {wav}: {why}"))?;
    let canonical = confu_media::recording::import(&bytes)?;
    let take = SampleRef {
        hash: sha256::hex(&canonical),
        name: Path::new(wav)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Take")
            .to_owned(),
        bytes: canonical.len(),
    };
    let sample = Sample::from_canonical(&canonical)?;
    let blend = compile_blend(&project, Cue::first(&project), &take)?;
    let patch = Patch::from_json(&blend.patch.to_json(), &MODULES)?;
    let mut engine = Engine::with_patch(&MODULES, RATE as f32, BLOCK, &patch);
    if !engine.install_sample(sha256::digest(&canonical), sample) {
        return Err("The deck could not bind the take.".to_owned());
    }
    bind_samples(&mut engine, media.samples(&project)?)?;
    let deck = blend.deck as usize;
    let mixer = blend.mixer as usize;
    let strip = blend.slots.strips[1].ok_or("The deck has no mixer strip.")? as usize;
    let bar = (f64::from(RATE) * 240.0 / patch.tempo).round() as usize;
    if !engine.set_param_by_id(deck, "play", 1.0) || !engine.set_param_by_id(strip, "trim", -6.0) {
        return Err("The blend graph did not accept its starting controls.".to_owned());
    }
    engine.play();
    let mut audio = [
        Vec::with_capacity(bar * 4),
        Vec::with_capacity(bar * 4),
        Vec::with_capacity(bar * 4),
    ];
    let mut signals = [[0.0; BLOCK]; 6];
    for section in 0..2 {
        if section == 1 && !engine.write_data(deck, deck::SEEK, &[0.0]) {
            return Err("The deck did not accept its cue point.".to_owned());
        }
        let mut done = 0;
        while done < bar {
            let count = (bar - done).min(BLOCK);
            if section == 1
                && !engine.set_param_by_id(mixer, "ch2_fader", (done + count) as f32 / bar as f32)
            {
                return Err("The mixer did not accept the fader position.".to_owned());
            }
            let [l, r, cl, cr, rl, rr] = &mut signals;
            engine.process_buses(
                [&mut l[..count], &mut r[..count]],
                [&mut cl[..count], &mut cr[..count]],
                [&mut rl[..count], &mut rr[..count]],
            );
            for i in 0..count {
                audio[0].extend_from_slice(&[rl[i], rr[i]]);
                audio[1].extend_from_slice(&[cl[i], cr[i]]);
                audio[2].extend_from_slice(&[(cl[i] + cr[i]) * 0.5, (l[i] + r[i]) * 0.5]);
            }
            done += count;
        }
    }

    let spec = Spec::new(RATE, 2, Encoding::Float32);
    let destination = Path::new(destination);
    fs::create_dir(destination)
        .map_err(|why| format!("Create {}: {why}", destination.display()))?;
    for (name, pcm) in ["program.wav", "cue.wav", "split.wav"]
        .into_iter()
        .zip(audio)
    {
        let path = destination.join(name);
        let wav = wav::write(spec, &pcm, &[]).map_err(|why| why.to_string())?;
        fs::write(&path, wav).map_err(|why| format!("Write {}: {why}", path.display()))?;
    }
    Ok(())
}
