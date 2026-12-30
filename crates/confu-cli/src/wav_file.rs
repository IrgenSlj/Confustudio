//! WAV files as they are rendered.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use confu_media::wav::{Encoder, Encoding, Spec};

/// Bytes of sound past which a file keeps room for 64-bit sizes: a little
/// under the 4 GiB where it needs them.
const LONG: usize = 4_000_000_000;

/// A stereo WAV file being written.
pub(crate) struct WavFile {
    file: File,
    encoder: Encoder,
    interleaved: Vec<f32>,
    bytes: Vec<u8>,
    /// The loudest sample yet.
    pub(crate) peak: f32,
}

impl WavFile {
    /// Begins the file `path`, which must not exist, for `frames` of `bits` a
    /// sample: 32 are float. A stem says where on the song's timeline it starts: `place`.
    pub(crate) fn create(
        path: &Path,
        frames: usize,
        sample_rate: u32,
        bits: u16,
        place: Option<u64>,
    ) -> Result<Self, String> {
        let encoding = match bits {
            16 => Encoding::Pcm16,
            24 => Encoding::Pcm24,
            _ => Encoding::Float32,
        };
        let spec = Spec::new(sample_rate, 2, encoding);
        let mut encoder = Encoder::new(spec).map_err(|e| e.to_string())?;
        if frames.saturating_mul(2 * encoding.bytes()) > LONG {
            encoder = encoder.long();
        }
        if let Some(frame) = place {
            encoder = encoder.placed(frame);
        }
        // `create_new` never follows a link someone left at the name.
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(told)?;
        file.write_all(&vec![0; encoder.header_len()])
            .map_err(told)?;
        Ok(Self {
            file,
            encoder,
            interleaved: Vec::new(),
            bytes: Vec::new(),
            peak: 0.0,
        })
    }

    pub(crate) fn push(&mut self, left: &[f32], right: &[f32]) -> Result<(), String> {
        self.interleaved.clear();
        for (&l, &r) in left.iter().zip(right) {
            self.peak = self.peak.max(l.abs()).max(r.abs());
            self.interleaved.extend([l, r]);
        }
        self.bytes.clear();
        self.encoder.push(&self.interleaved, &mut self.bytes);
        self.file.write_all(&self.bytes).map_err(told)
    }

    /// Completes the file; its peak.
    pub(crate) fn finish(mut self) -> Result<f32, String> {
        let (header, trailer) = self.encoder.finish(&[], None).map_err(|e| e.to_string())?;
        self.file.write_all(&trailer).map_err(told)?;
        self.file.seek(SeekFrom::Start(0)).map_err(told)?;
        self.file.write_all(&header).map_err(told)?;
        self.file.sync_all().map_err(told)?;
        Ok(self.peak)
    }
}

/// A job owns only the directory it created beside the destination.
/// Dropping an unpublished export leaves the previous mix alone.
pub(crate) struct Output {
    stage: PathBuf,
    target: PathBuf,
    folder: Option<PathBuf>,
}

impl Output {
    pub(crate) fn new(target: PathBuf, stems: bool) -> Result<Self, String> {
        static EXPORTS: AtomicU32 = AtomicU32::new(0);
        let name = target.file_stem().unwrap_or_default().to_string_lossy();
        let folder = stems.then(|| target.with_file_name(format!("{name} stems")));
        if folder.as_ref().is_some_and(|p| p.exists()) {
            return Err(format!(
                "`{name} stems` is there already: move it, or name another path"
            ));
        }
        let nth = EXPORTS.fetch_add(1, Ordering::Relaxed);
        let stage = target.with_file_name(format!(".confu-{}-{nth}.part", std::process::id()));
        fs::create_dir(&stage).map_err(told)?;
        Ok(Self {
            stage,
            target,
            folder,
        })
    }

    pub(crate) fn mix(&self) -> PathBuf {
        self.stage.join("mix.wav")
    }

    pub(crate) fn stems(&self) -> Option<PathBuf> {
        self.folder.as_ref().map(|_| self.stage.join("stems"))
    }

    /// The mix rename commits the export. Until then the old mix stays in place.
    pub(crate) fn publish(self) -> Result<(), String> {
        if let Some(folder) = &self.folder {
            let stems = self.stage.join("stems");
            if folder.exists() {
                return Err("The stems folder appeared during export.".into());
            }
            fs::rename(&stems, folder).map_err(told)?;
            if let Err(e) = fs::rename(self.mix(), &self.target) {
                fs::rename(folder, stems)
                    .map_err(|why| format!("{e}. Could not roll back stems: {why}"))?;
                return Err(told(e));
            }
            Ok(())
        } else {
            fs::rename(self.mix(), &self.target).map_err(told)
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.stage);
    }
}

fn told(e: io::Error) -> String {
    e.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ordinary export is as the page writes it; one that may pass 4 GiB
    /// keeps room for its sizes.
    #[test]
    fn only_a_long_file_keeps_room_for_wide_sizes() {
        let path = std::env::temp_dir().join(format!("confu-long-{}.wav", std::process::id()));
        let header = |frames| {
            let file = WavFile::create(&path, frames, 96_000, 32, None).unwrap();
            fs::remove_file(&path).unwrap();
            file.encoder.header_len()
        };
        assert_eq!(header(96_000 * 7_200), header(96_000) + 36);
    }
}
