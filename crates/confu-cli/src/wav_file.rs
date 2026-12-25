//! WAV files as they are rendered.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::Path;

use confu_media::wav::{Encoder, Encoding, Spec};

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
    /// Begins the file `path`, which must not exist, of `bits` a sample: 32
    /// are float.
    pub(crate) fn create(path: &Path, sample_rate: u32, bits: u16) -> Result<Self, String> {
        let encoding = match bits {
            16 => Encoding::Pcm16,
            24 => Encoding::Pcm24,
            _ => Encoding::Float32,
        };
        let encoder =
            Encoder::new(Spec::new(sample_rate, 2, encoding)).map_err(|e| e.to_string())?;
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

/// Removes what a job that broke off left at `path`, a file or a folder.
pub(crate) fn discard(path: &Path) {
    let _ = match path.is_dir() {
        true => fs::remove_dir_all(path),
        false => fs::remove_file(path),
    };
}

fn told(e: io::Error) -> String {
    e.to_string()
}
