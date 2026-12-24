//! A strict zip container: bytes in, bytes out (E1, the outer layer of `.confu`).
//!
//! - Every entry is stored: no compression, data descriptors, extra fields,
//!   comments or zip64.
//! - Equal input gives equal bytes: the date is fixed at 1980-01-01.
//! - A first entry named `mimetype` has its data at offset 38, so a reader can
//!   sniff the format.
//! - The reader checks the whole archive before it returns. Entries lie back to
//!   back from offset 0, in the order of the central directory, so nothing can
//!   overlap or hide between them.
//! - Names are relative paths with `/` between the parts.
//!
//! [`Writer`] collects entries and [`Archive::read`] gives them back.

use alloc::{
    collections::{BTreeMap, BTreeSet},
    string::String,
    vec::Vec,
};
use core::fmt;

const LOCAL_SIGNATURE: u32 = 0x0403_4B50;
const CENTRAL_SIGNATURE: u32 = 0x0201_4B50;
const END_SIGNATURE: u32 = 0x0605_4B50;

/// Bytes of a local header before the name.
const LOCAL: usize = 30;
/// Bytes of a central directory header before the name.
const CENTRAL: usize = 46;
/// Bytes of the end record.
const END: usize = 22;

/// Zip version 2.0, on host 0.
const VERSION: u16 = 20;
/// Flag bit 11: the name is UTF-8.
const UTF8: u16 = 1 << 11;
/// The DOS date of 1980-01-01.
const DATE: u16 = 0x0021;

/// The most entries: a count of 0xFFFF means zip64.
const MAX_ENTRIES: usize = 0xFFFE;
/// The longest name in bytes.
const MAX_NAME: usize = 255;

/// Why an archive could not be written or read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// No end record where one must be.
    NotZip,
    /// An entry is compressed.
    Compressed,
    /// A zip feature this module leaves out.
    Unsupported,
    /// Records that disagree, or do not fill the archive exactly.
    Damaged,
    /// Data that does not match its CRC-32.
    Checksum,
    /// A name that is not a plain relative path.
    Name,
    /// Two entries with one name.
    Duplicate,
    /// More entries or bytes than a zip holds without zip64.
    TooLarge,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotZip => "this is not a zip archive, or its end is missing",
            Self::Compressed => "the archive is compressed",
            Self::Unsupported => "the archive uses a zip feature that is not accepted",
            Self::Damaged => "the archive is damaged: its records do not agree",
            Self::Checksum => "an entry does not match its checksum",
            Self::Name => "an entry name is not allowed",
            Self::Duplicate => "two entries have the same name",
            Self::TooLarge => "the archive is too large for a zip file",
        })
    }
}

impl core::error::Error for Error {}

const CRC_TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut byte = 0;
    while byte < 256 {
        let mut crc = byte as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = (crc >> 1) ^ if crc & 1 == 1 { 0xEDB8_8320 } else { 0 };
            bit += 1;
        }
        table[byte] = crc;
        byte += 1;
    }
    table
};

/// The CRC-32 a zip keeps of an entry's data.
pub fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |crc, &byte| {
        (crc >> 8) ^ CRC_TABLE[usize::from(crc as u8 ^ byte)]
    })
}

/// A size or offset as a 32-bit field; 0xFFFF_FFFF means zip64.
fn field(value: usize) -> Result<u32, Error> {
    u32::try_from(value)
        .ok()
        .filter(|&value| value != u32::MAX)
        .ok_or(Error::TooLarge)
}

fn check_name(name: &str) -> Result<(), Error> {
    let allowed = name.len() <= MAX_NAME
        && !name.contains(|c: char| c == '\\' || c == ':' || c.is_control())
        // An empty part also covers the empty name and a `/` at either end.
        && !name.split('/').any(|part| matches!(part, "" | "." | ".."));
    if allowed { Ok(()) } else { Err(Error::Name) }
}

fn put16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn le16(record: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([record[at], record[at + 1]])
}

fn le32(record: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([record[at], record[at + 1], record[at + 2], record[at + 3]])
}

/// Collects entries, then returns them as one archive.
#[derive(Clone, Debug, Default)]
pub struct Writer {
    body: Vec<u8>,
    /// Bytes of the archive already [taken](Self::take), before `body`.
    taken: usize,
    directory: Vec<u8>,
    names: BTreeSet<String>,
}

impl Writer {
    /// A writer with no entries.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an entry after those already added. An error adds nothing.
    pub fn add(&mut self, name: &str, data: &[u8]) -> Result<(), Error> {
        check_name(name)?;
        if self.names.contains(name) {
            return Err(Error::Duplicate);
        }
        if self.names.len() >= MAX_ENTRIES {
            return Err(Error::TooLarge);
        }
        let offset = field(self.taken + self.body.len())?;
        let size = field(data.len())?;
        // The end of this entry is where the next one or the directory starts.
        let end = (self.taken + self.body.len())
            .checked_add(LOCAL + name.len())
            .and_then(|end| end.checked_add(data.len()))
            .ok_or(Error::TooLarge)?;
        field(end)?;
        field(self.directory.len() + CENTRAL + name.len())?;

        // The fields that the local and central headers share.
        let mut shared = Vec::with_capacity(LOCAL - 4);
        put16(&mut shared, VERSION);
        put16(&mut shared, if name.is_ascii() { 0 } else { UTF8 });
        put16(&mut shared, 0); // method: stored
        put16(&mut shared, 0); // time
        put16(&mut shared, DATE);
        put32(&mut shared, crc32(data));
        put32(&mut shared, size); // compressed
        put32(&mut shared, size);
        put16(&mut shared, name.len() as u16);
        put16(&mut shared, 0); // extra length

        put32(&mut self.body, LOCAL_SIGNATURE);
        self.body.extend_from_slice(&shared);
        self.body.extend_from_slice(name.as_bytes());
        self.body.extend_from_slice(data);

        put32(&mut self.directory, CENTRAL_SIGNATURE);
        put16(&mut self.directory, VERSION); // made by
        self.directory.extend_from_slice(&shared);
        put16(&mut self.directory, 0); // comment length
        put16(&mut self.directory, 0); // disk
        put16(&mut self.directory, 0); // internal attributes
        put32(&mut self.directory, 0); // external attributes
        put32(&mut self.directory, offset);
        self.directory.extend_from_slice(name.as_bytes());

        self.names.insert(name.into());
        Ok(())
    }

    /// The archive's next bytes, for a caller that writes it in parts:
    /// everything since the last call. [`finish`](Self::finish) gives the rest.
    pub fn take(&mut self) -> Vec<u8> {
        self.taken += self.body.len();
        core::mem::take(&mut self.body)
    }

    /// The archive, or what of it was not yet [taken](Self::take).
    pub fn finish(self) -> Result<Vec<u8>, Error> {
        let count = u16::try_from(self.names.len()).map_err(|_| Error::TooLarge)?;
        let offset = field(self.taken + self.body.len())?;
        let size = field(self.directory.len())?;
        let mut out = self.body;
        out.extend_from_slice(&self.directory);
        put32(&mut out, END_SIGNATURE);
        put16(&mut out, 0); // this disk
        put16(&mut out, 0); // the directory's disk
        put16(&mut out, count); // on this disk
        put16(&mut out, count);
        put32(&mut out, size);
        put32(&mut out, offset);
        put16(&mut out, 0); // comment length
        Ok(out)
    }
}

/// One file of an archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    /// Relative path.
    pub name: &'a str,
    /// Contents.
    pub data: &'a [u8],
}

/// A checked archive, borrowing from the bytes it was read from.
#[derive(Clone, Debug)]
pub struct Archive<'a> {
    entries: Vec<Entry<'a>>,
    names: BTreeMap<&'a str, &'a [u8]>,
}

/// Whether any central header names a compression method. Asked first, so that
/// another program's archive is called compressed whatever else it added.
fn compressed(mut directory: &[u8]) -> bool {
    while let Some((header, tail)) = directory.split_first_chunk::<CENTRAL>() {
        if le32(header, 0) != CENTRAL_SIGNATURE {
            break;
        }
        if le16(header, 10) != 0 {
            return true;
        }
        // Name, extra field and comment: three 16-bit lengths cannot overflow.
        let skip: usize = [28, 30, 32]
            .map(|at| usize::from(le16(header, at)))
            .iter()
            .sum();
        directory = tail.get(skip..).unwrap_or_default();
    }
    false
}

impl<'a> Archive<'a> {
    /// Checks the whole of `bytes`, then returns its entries.
    pub fn read(bytes: &'a [u8]) -> Result<Self, Error> {
        let (front, end) = bytes.split_last_chunk::<END>().ok_or(Error::NotZip)?;
        if le32(end, 0) != END_SIGNATURE {
            return Err(Error::NotZip);
        }
        let count = le16(end, 10);
        let (size, offset) = (le32(end, 12), le32(end, 16));
        // Disk numbers, the comment length and the zip64 markers.
        if le16(end, 4) != 0
            || le16(end, 6) != 0
            || le16(end, 20) != 0
            || count == u16::MAX
            || size == u32::MAX
            || offset == u32::MAX
        {
            return Err(Error::Unsupported);
        }
        let offset = usize::try_from(offset).map_err(|_| Error::Damaged)?;
        let (body, mut directory) = front.split_at_checked(offset).ok_or(Error::Damaged)?;
        if le16(end, 8) != count || u32::try_from(directory.len()) != Ok(size) {
            return Err(Error::Damaged);
        }
        if compressed(directory) {
            return Err(Error::Compressed);
        }

        let mut entries = Vec::new();
        let mut names = BTreeMap::new();
        // Local headers and data not yet accounted for.
        let mut unread = body;
        while !directory.is_empty() {
            let (header, tail) = directory
                .split_first_chunk::<CENTRAL>()
                .ok_or(Error::Damaged)?;
            if le32(header, 0) != CENTRAL_SIGNATURE {
                return Err(Error::Damaged);
            }
            let flags = le16(header, 8);
            let (crc, size, at) = (le32(header, 16), le32(header, 24), le32(header, 42));
            // Flags, extra field, comment, disk and the zip64 markers.
            if flags & !UTF8 != 0
                || le16(header, 30) != 0
                || le16(header, 32) != 0
                || le16(header, 34) != 0
                || size == u32::MAX
                || at == u32::MAX
            {
                return Err(Error::Unsupported);
            }
            let (name, tail) = tail
                .split_at_checked(usize::from(le16(header, 28)))
                .ok_or(Error::Damaged)?;
            directory = tail;

            // This entry starts exactly where the one before it ended.
            if usize::try_from(at) != Ok(body.len() - unread.len()) {
                return Err(Error::Damaged);
            }
            let (local, tail) = unread.split_first_chunk::<LOCAL>().ok_or(Error::Damaged)?;
            // Version, flags, method, time, date, CRC, sizes and lengths lie
            // in the same order in both headers.
            if le32(local, 0) != LOCAL_SIGNATURE
                || local[4..] != header[6..32]
                || le32(header, 20) != size
            {
                return Err(Error::Damaged);
            }
            let (local_name, tail) = tail.split_at_checked(name.len()).ok_or(Error::Damaged)?;
            if local_name != name {
                return Err(Error::Damaged);
            }
            let length = usize::try_from(size).map_err(|_| Error::Damaged)?;
            let (data, tail) = tail.split_at_checked(length).ok_or(Error::Damaged)?;
            unread = tail;
            if crc32(data) != crc {
                return Err(Error::Checksum);
            }

            let name = core::str::from_utf8(name).map_err(|_| Error::Name)?;
            check_name(name)?;
            if name.is_ascii() == (flags == UTF8) {
                return Err(Error::Name);
            }
            if names.insert(name, data).is_some() {
                return Err(Error::Duplicate);
            }
            entries.push(Entry { name, data });
        }
        if !unread.is_empty() || entries.len() != usize::from(count) {
            return Err(Error::Damaged);
        }
        Ok(Self { entries, names })
    }

    /// The entries in archive order.
    pub fn entries(&self) -> &[Entry<'a>] {
        &self.entries
    }

    /// The data of the entry called `name`.
    pub fn get(&self, name: &str) -> Option<&'a [u8]> {
        self.names.get(name).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{format, vec};
    use proptest::prelude::*;

    fn write(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = Writer::new();
        for (name, data) in entries {
            writer.add(name, data).unwrap();
        }
        writer.finish().unwrap()
    }

    fn contents<'a>(archive: &Archive<'a>) -> Vec<(&'a str, &'a [u8])> {
        archive.entries().iter().map(|e| (e.name, e.data)).collect()
    }

    const THREE: [(&str, &[u8]); 3] = [
        ("mimetype", b"application/x-test"),
        ("song.json", b"{\"tempo\":120}"),
        ("media/\u{e9}", &[0, 1, 2, 3, 254, 255]),
    ];

    /// Where the local and central headers of entry `index` start.
    fn headers(archive: &[u8], index: usize) -> (usize, usize) {
        let mut central = le32(archive, archive.len() - END + 16) as usize;
        for _ in 0..index {
            central += CENTRAL + usize::from(le16(archive, central + 28));
        }
        (le32(archive, central + 42) as usize, central)
    }

    /// Writes `value` at `at` bytes into the local header of entry `index`, and
    /// into the same field of its central header.
    fn set_both(archive: &mut [u8], index: usize, at: usize, value: &[u8]) {
        let (local, central) = headers(archive, index);
        for start in [local + at, central + at + 2] {
            archive[start..start + value.len()].copy_from_slice(value);
        }
    }

    /// Gives entry `index` another name of the same length, in both headers.
    fn rename(archive: &mut [u8], index: usize, name: &str) {
        let (local, central) = headers(archive, index);
        assert_eq!(usize::from(le16(archive, local + 26)), name.len());
        for start in [local + LOCAL, central + CENTRAL] {
            archive[start..start + name.len()].copy_from_slice(name.as_bytes());
        }
    }

    fn refusal(archive: &[u8]) -> Error {
        Archive::read(archive).unwrap_err()
    }

    #[test]
    fn crc_known_answers() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn fields_stop_below_the_zip64_marker() {
        assert_eq!(field(0), Ok(0));
        assert_eq!(field(0xFFFF_FFFE), Ok(0xFFFF_FFFE));
        assert_eq!(field(u32::MAX as usize), Err(Error::TooLarge));
        assert_eq!(field(usize::MAX), Err(Error::TooLarge));
    }

    fn entries() -> impl Strategy<Value = Vec<(String, Vec<u8>)>> {
        let name = "[a-z\u{e9}\u{20ac}][a-zA-Z0-9 ._\u{fc}-]{0,10}(/[a-z0-9\u{df}]{1,6}){0,2}";
        let data = prop::collection::vec(any::<u8>(), 0..=300);
        prop::collection::vec((name, data), 0..=8).prop_map(|mut entries| {
            let mut seen = BTreeSet::new();
            entries.retain(|(name, _)| seen.insert(name.clone()));
            entries
        })
    }

    proptest! {
        #[test]
        fn entries_round_trip_in_order(entries in entries()) {
            let entries: Vec<(&str, &[u8])> = entries
                .iter()
                .map(|(name, data)| (name.as_str(), data.as_slice()))
                .collect();
            let bytes = write(&entries);
            prop_assert_eq!(&bytes, &write(&entries));
            let archive = Archive::read(&bytes).unwrap();
            prop_assert_eq!(contents(&archive), entries.clone());
            for (name, data) in entries {
                prop_assert_eq!(archive.get(name), Some(data));
            }
            prop_assert_eq!(archive.get("absent/"), None);
        }
    }

    #[test]
    fn an_archive_taken_in_parts_is_the_same() {
        let files: [(&str, &[u8]); 3] = [("mimetype", b"song"), ("a", b""), ("b/c", b"123")];
        let (mut writer, mut parts) = (Writer::new(), Vec::new());
        for (name, data) in files {
            writer.add(name, data).unwrap();
            parts.extend(writer.take());
        }
        parts.extend(writer.finish().unwrap());
        assert_eq!(parts, write(&files));
    }

    #[test]
    fn mimetype_first_is_stored_at_offset_38() {
        let bytes = write(&THREE);
        assert_eq!(le16(&bytes, 8), 0, "method");
        assert_eq!(&bytes[30..38], b"mimetype");
        assert!(bytes[38..].starts_with(THREE[0].1));
        let archive = Archive::read(&bytes).unwrap();
        assert_eq!(archive.entries()[0].data.as_ptr(), bytes[38..].as_ptr());
    }

    #[test]
    fn every_truncation_is_an_error() {
        let bytes = write(&THREE);
        for len in 0..bytes.len() {
            assert!(Archive::read(&bytes[..len]).is_err(), "length {len}");
        }
    }

    #[test]
    fn every_changed_byte_is_an_error_or_harmless() {
        let bytes = write(&THREE);
        for at in 0..bytes.len() {
            let old = bytes[at];
            for new in [old ^ 0x01, old ^ 0x80, old ^ 0xFF, 0] {
                let mut changed = bytes.clone();
                changed[at] = new;
                if let Ok(archive) = Archive::read(&changed) {
                    assert_eq!(contents(&archive), THREE, "byte {at}: {old} to {new}");
                }
            }
        }
    }

    #[test]
    fn bytes_around_the_archive_are_an_error() {
        let bytes = write(&THREE);
        for extra in [&[0][..], &[0; 22], b"extra bytes", &bytes] {
            let after = [&bytes[..], extra].concat();
            let before = [extra, &bytes[..]].concat();
            // A whole archive in front is the case a lenient reader accepts.
            assert!(Archive::read(&after).is_err(), "after: {extra:?}");
            assert!(Archive::read(&before).is_err(), "before: {extra:?}");
        }
    }

    #[test]
    fn a_compressed_entry_is_named_so() {
        let mut bytes = write(&THREE);
        set_both(&mut bytes, 1, 8, &8u16.to_le_bytes()); // deflate
        set_both(&mut bytes, 1, 22, &100u32.to_le_bytes()); // size when inflated
        assert_eq!(refusal(&bytes), Error::Compressed);
        // Whatever an earlier entry carries besides.
        set_both(&mut bytes, 0, 6, &8u16.to_le_bytes());
        assert_eq!(refusal(&bytes), Error::Compressed);
    }

    #[test]
    fn a_data_descriptor_or_encryption_flag_is_refused() {
        for flag in [1u16 << 3, 1] {
            let mut bytes = write(&[("a", b"one")]);
            set_both(&mut bytes, 0, 6, &flag.to_le_bytes());
            assert_eq!(refusal(&bytes), Error::Unsupported, "flag {flag}");
        }
    }

    #[test]
    fn a_duplicate_name_is_refused() {
        let mut bytes = write(&[("a", b"one"), ("b", b"two")]);
        rename(&mut bytes, 1, "a");
        assert_eq!(refusal(&bytes), Error::Duplicate);
    }

    const BAD_NAMES: [&str; 14] = [
        "../x", "/x", "a//b", "a/./b", "a\\b", "c:x", "a/", ".", "..", "a/..", "a\0b", "a\nb",
        "a\u{7f}", "a\u{85}",
    ];

    #[test]
    fn a_bad_name_is_refused_when_read() {
        for name in BAD_NAMES {
            let plain = "n".repeat(name.len());
            let mut bytes = write(&[(&plain, b"one")]);
            if !name.is_ascii() {
                set_both(&mut bytes, 0, 6, &UTF8.to_le_bytes());
            }
            rename(&mut bytes, 0, name);
            assert_eq!(refusal(&bytes), Error::Name, "{name:?}");
        }
    }

    #[test]
    fn the_utf8_flag_must_match_the_name() {
        let mut ascii = write(&[("a", b"one")]);
        set_both(&mut ascii, 0, 6, &UTF8.to_le_bytes());
        assert_eq!(refusal(&ascii), Error::Name);
        let mut wide = write(&[("\u{e9}", b"one")]);
        set_both(&mut wide, 0, 6, &0u16.to_le_bytes());
        assert_eq!(refusal(&wide), Error::Name);
        let mut broken = write(&[("\u{e9}", b"one")]);
        rename(&mut broken, 0, "ab");
        assert_eq!(refusal(&broken), Error::Name);
    }

    #[test]
    fn two_entries_cannot_share_a_local_header() {
        let mut bytes = write(&[("a", b"one"), ("b", b"one")]);
        let (_, central) = headers(&bytes, 1);
        bytes[central + 42..central + 46].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(refusal(&bytes), Error::Damaged);
    }

    #[test]
    fn the_writer_refuses_bad_and_duplicate_names() {
        let mut writer = Writer::new();
        writer.add("a", b"one").unwrap();
        let long = "n".repeat(MAX_NAME + 1);
        for name in BAD_NAMES.into_iter().chain(["", &long]) {
            assert_eq!(writer.add(name, b""), Err(Error::Name), "{name:?}");
        }
        assert_eq!(writer.add("a", b"two"), Err(Error::Duplicate));
        writer.add(&long[1..], b"").unwrap();
        let bytes = writer.finish().unwrap();
        let archive = Archive::read(&bytes).unwrap();
        assert_eq!(
            contents(&archive),
            vec![("a", &b"one"[..]), (&long[1..], &b""[..])]
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_system_unzip_accepts_an_archive() {
        use std::{fs, io, process};

        let path = std::env::temp_dir().join(format!("confu-zip-{}.zip", process::id()));
        fs::write(&path, write(&THREE)).unwrap();
        let output = process::Command::new("unzip").arg("-t").arg(&path).output();
        fs::remove_file(&path).unwrap();
        match output {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            output => {
                let output = output.unwrap();
                let said = String::from_utf8_lossy(&output.stdout);
                assert!(output.status.success(), "{said}");
            }
        }
    }
}
