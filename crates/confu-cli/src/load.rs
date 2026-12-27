//! `confu load`: recordings from files put on a track of a saved song, as an
//! agent does with `import` and `load`.

use std::fs;
use std::path::Path;

use confu_assets::Sample;
use confu_control::Cut;
use confu_json::Value;
use confu_song::{Command, Place, Project};

use crate::{jobs, song};

/// Where the recordings go.
enum Put {
    Keys,
    From(u32),
    Cut(Cut),
    At(Vec<u32>),
}

pub fn run(args: &[String]) -> Result<(), String> {
    let (mut files, mut out, mut put) = (Vec::new(), None, None);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{arg} needs a value"));
        let asked = match arg.as_str() {
            "--out" => {
                out = Some(value()?);
                continue;
            }
            "--pad" => Put::From(crate::parse(value()?, arg)?),
            "--hits" => Put::Cut(Cut::Hits(crate::parse(value()?, arg)?)),
            "--equal" => Put::Cut(Cut::Equal(crate::parse(value()?, arg)?)),
            "--at" => {
                let frames = value()?.split(',').map(|at| crate::parse(at, arg));
                Put::At(frames.collect::<Result<_, _>>()?)
            }
            flag if flag.starts_with("--") => return Err(format!("unknown flag `{flag}`")),
            _ => {
                files.push(arg);
                continue;
            }
        };
        if put.replace(asked).is_some() {
            return Err("one of --pad, --hits, --equal and --at".into());
        }
    }
    let [from, track, takes @ ..] = &files[..] else {
        return Err("usage: confu load SONG TRACK TAKE.wav...".into());
    };
    let put = match (takes.len(), put) {
        (0, _) => return Err("name a WAV to load".into()),
        (1, put) => put.unwrap_or(Put::Keys),
        (_, None) => Put::From(0),
        (_, Some(Put::From(pad))) => Put::From(pad),
        _ => return Err("one recording is cut at a time".into()),
    };
    let from = Path::new(from);
    let to = out.map_or(from, Path::new);
    if song::is_text(to) {
        return Err(format!("{}: {}", to.display(), song::NO_SOUND));
    }
    let (to, _writer) = song::claim(to)?;
    if song::is_text(&to) {
        return Err(format!("{}: {}", to.display(), song::NO_SOUND));
    }
    let (mut project, media) = song::read(from)?;
    let track = find(&project, track)?;
    for (i, take) in takes.iter().enumerate() {
        let path = Path::new(take);
        let long = fs::metadata(path).map_err(|e| format!("{take}: {e}"))?;
        if long.len() > confu_assets::MAX_WAV_BYTES as u64 {
            return Err(jobs::too_long(take));
        }
        let wav = fs::read(path).map_err(|e| format!("{take}: {e}"))?;
        let pcm = confu_media::recording::import(&wav).map_err(|why| format!("{take}: {why}"))?;
        let recording = jobs::recording(&pcm, path);
        let starts;
        let place = match &put {
            Put::Keys => Place::Keys,
            Put::From(pad) => Place::Pad(pad.saturating_add(i as u32)),
            Put::At(frames) => Place::Cuts(frames),
            Put::Cut(cut) => {
                starts = jobs::starts(&Sample::from_canonical(&pcm)?, *cut)?;
                Place::Cuts(&starts)
            }
        };
        let command: Command = project.sampled(track, recording, place)?;
        command.apply(&mut project).map_err(|why| why.to_string())?;
        media.keep(&pcm)?;
    }
    song::write(&to, &project, &media)?;
    let field = |(name, value): (&str, Value)| (name.to_string(), value);
    let loaded = confu_control::loaded(&project, track);
    println!("{}", Value::Object(loaded.into_iter().map(field).collect()));
    Ok(())
}

/// The track called `asked`, or of that number.
fn find(project: &Project, asked: &str) -> Result<u32, String> {
    let same = |t: &&confu_song::Track| t.name.eq_ignore_ascii_case(asked);
    let tracks = project.tracks();
    let numbered = |t: &&confu_song::Track| asked.parse() == Ok(t.seq);
    let mut named = tracks.iter().filter(same);
    match (named.next(), named.next(), tracks.iter().find(numbered)) {
        (Some(track), None, _) | (None, _, Some(track)) => Ok(track.seq),
        (Some(_), Some(_), _) => Err(format!("several tracks are called {asked}: give a number")),
        _ => {
            let all: Vec<_> = (tracks.iter().map(|t| format!("{} {}", t.seq, t.name))).collect();
            Err(format!("no track {asked}: there are {}", all.join(", ")))
        }
    }
}
