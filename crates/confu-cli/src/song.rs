//! Songs as files on a disk (E1): any format read, `.confu` written.

use std::fs::{self, File, Metadata, OpenOptions, TryLockError};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};

use confu_assets::sha256;
use confu_legacy::file::{FileError, Kind, Packer};
use confu_song::{Project, ProjectError};

use crate::media::Media;

/// Reads the song at `path`, a `.confu` file or its JSON in any format, and
/// the recordings in it.
pub fn read(path: &Path) -> Result<(Project, Media), String> {
    let bytes = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    parse(path, &bytes)
}

/// The song in `bytes`, which `path` held.
pub fn parse(path: &Path, bytes: &[u8]) -> Result<(Project, Media), String> {
    parse_for(path, bytes, false)
}

fn parse_for(path: &Path, bytes: &[u8], write: bool) -> Result<(Project, Media), String> {
    let opened = confu_legacy::file::open(bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if write && opened.newer {
        return Err(format!(
            "{}: a newer version saved the file there",
            path.display()
        ));
    }
    let project = opened.project;
    let media = Media::of(bytes, &project);
    Ok((project, media))
}

/// Writes `project` to `path` as a `.confu` file, with the recordings of it
/// that `media` holds. Refused over a newer build's file, which this one
/// must not take back a format.
pub fn write(path: &Path, project: &Project, media: &Media) -> Result<(), String> {
    put(path, || encode(project, media, false))
}

fn encode(project: &Project, media: &Media, text: bool) -> Result<Vec<u8>, String> {
    if text {
        return Ok(project.to_json().into_bytes());
    }
    let mut file = Packer::new(Kind::Song, project).map_err(|e| e.to_string())?;
    for (key, packed) in media.played(project) {
        file.packed(&key, &packed).map_err(|e| e.to_string())?;
    }
    file.finish().map_err(|e| e.to_string())
}

/// Why a song saved as text takes no recording.
pub const NO_SOUND: &str =
    "a .json holds no recordings: `confu open SONG --out SONG.confu` makes a file that does";

/// Whether a song at `path` is saved as text, which holds no recordings.
pub fn is_text(path: &Path) -> bool {
    (path.extension()).is_some_and(|ending| ending.eq_ignore_ascii_case("json"))
}

fn put(path: &Path, bytes: impl FnOnce() -> Result<Vec<u8>, String>) -> Result<(), String> {
    let says = |why: String| format!("cannot write {}: {why}", path.display());
    if let Ok(there) = fs::read(path) {
        may_replace(&there).map_err(says)?;
    }
    let bytes = bytes().map_err(says)?;
    replace(path, &bytes, &mut |_| Ok(())).map_err(|e| says(e.to_string()))?;
    Ok(())
}

fn may_replace(bytes: &[u8]) -> Result<(), String> {
    let newer = || Err("a newer version saved the file there".into());
    match confu_legacy::file::open(bytes) {
        Ok(there) if there.newer => newer(),
        Err(FileError::Song(ProjectError::Newer(_) | ProjectError::UnknownVersion(_))) => newer(),
        Err(FileError::Kind(kind)) => Err(format!("the file there holds a {kind}")),
        _ => Ok(()),
    }
}

/// One writer for a canonical name, including across atomic replacements.
pub struct Writer {
    path: PathBuf,
    _lock: File,
    saved: Snapshot,
}

struct Snapshot {
    metadata: Metadata,
    digest: [u8; 32],
}

impl Snapshot {
    fn new(file: &File, bytes: &[u8]) -> io::Result<Self> {
        Ok(Self {
            metadata: file.metadata()?,
            digest: sha256::digest(bytes),
        })
    }

    fn matches(&self, current: &Self) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            if (self.metadata.dev(), self.metadata.ino())
                != (current.metadata.dev(), current.metadata.ino())
            {
                return false;
            }
        }
        self.metadata.modified().ok() == current.metadata.modified().ok()
            && self.metadata.created().ok() == current.metadata.created().ok()
            && self.digest == current.digest
    }
}

fn snapshot(path: &Path) -> io::Result<(Vec<u8>, Snapshot)> {
    if !path.symlink_metadata()?.is_file() {
        return Err(io::Error::other("expected a regular song file"));
    }
    let mut file = File::open(path)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let stamp = Snapshot::new(&file, &bytes)?;
    Ok((bytes, stamp))
}

impl Writer {
    /// Locks first, then reads the same file the lock protects.
    pub fn open(path: &Path) -> Result<(Self, Project, Media), String> {
        let error = |why| format!("cannot open {} for writing: {why}", path.display());
        let path = path.canonicalize().map_err(|e| error(e.to_string()))?;
        let lock = claim_canonical(&path)?;
        let (bytes, saved) = snapshot(&path).map_err(|e| error(e.to_string()))?;
        let (project, media) = parse_for(&path, &bytes, true)?;
        Ok((
            Self {
                path,
                _lock: lock,
                saved,
            },
            project,
            media,
        ))
    }

    pub fn is_text(&self) -> bool {
        is_text(&self.path)
    }

    pub fn save(&mut self, project: &Project, media: &Media) -> Result<(), String> {
        let bytes = encode(project, media, self.is_text())?;
        let wrote = replace(&self.path, &bytes, &mut |step| {
            if step == Step::Rename {
                let (_, current) = snapshot(&self.path).map_err(|e| {
                    io::Error::other(format!("cannot verify the song on disk: {e}"))
                })?;
                if !self.saved.matches(&current) {
                    return Err(io::Error::other("the song changed outside this session"));
                }
            }
            Ok(())
        })
        .and_then(|file| Snapshot::new(&file, &bytes));
        match wrote {
            Ok(saved) => {
                self.saved = saved;
                Ok(())
            }
            Err(error) => {
                let recovery = self.recover(&bytes).map_or_else(
                    |e| format!("cannot save a recovery copy: {e}"),
                    |path| format!("edited song saved as {}", path.display()),
                );
                Err(format!("{error}; {recovery}"))
            }
        }
    }

    fn recover(&self, bytes: &[u8]) -> io::Result<PathBuf> {
        let name = self.path.file_name().unwrap();
        let ending = if self.is_text() { "json" } else { "confu" };
        for n in 0..100 {
            let mut copy = name.to_os_string();
            copy.push(format!(".recovered-{}-{n}.{ending}", std::process::id()));
            let path = self.path.with_file_name(copy);
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    if let Err(e) = file
                        .set_permissions(self.saved.metadata.permissions())
                        .and_then(|()| file.write_all(bytes))
                        .and_then(|()| file.sync_all())
                    {
                        drop(file);
                        let _ = fs::remove_file(&path);
                        return Err(e);
                    }
                    if let Err(e) = sync_parent(&path) {
                        return Err(io::Error::other(format!(
                            "recovery copy at {} could not be synced: {e}",
                            path.display()
                        )));
                    }
                    return Ok(path);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "recovery names are in use",
        ))
    }
}

/// Claims the destination before a one-shot command reads its input.
pub fn claim(path: &Path) -> Result<(PathBuf, File), String> {
    let canonical = match path.canonicalize() {
        Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => {
            let name = path.file_name().ok_or("song path needs a file name")?;
            parent(path).canonicalize().map(|dir| dir.join(name))
        }
        result => result,
    }
    .map_err(|e| format!("cannot claim {}: {e}", path.display()))?;
    let lock = claim_canonical(&canonical)?;
    Ok((canonical, lock))
}

/// A persistent sidecar keeps the same lock identity across process exits.
fn claim_canonical(path: &Path) -> Result<File, String> {
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().ok_or("song path needs a file name")?);
    name.push(".writer.lock");
    let lock = path.with_file_name(name);
    let open = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(lock);
    let why = |reason| format!("cannot claim {}: {reason}", path.display());
    let file = open.map_err(|e| why(e.to_string()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(why(
            "another writer holds the song; close it or open read-only".into(),
        )),
        Err(TryLockError::Error(e)) => Err(why(e.to_string())),
    }
}

/// The steps of [`replace`], each named as it is about to happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Create,
    Write,
    Sync,
    Rename,
    SyncFolder,
}

/// Puts `bytes` in the file at `path`, which holds its old bytes or all of
/// the new ones at every moment, also after a power cut: they go to a file
/// beside it, onto the disk, and only then take its name. A link stays, and
/// the file it leads to is replaced; the file keeps the rights it had.
/// `before` runs ahead of each step, and an error from it stops there.
fn replace(
    path: &Path,
    bytes: &[u8],
    before: &mut dyn FnMut(Step) -> io::Result<()>,
) -> io::Result<File> {
    let (path, there) = match fs::canonicalize(path) {
        Ok(real) => (&*real.clone(), Some(fs::metadata(&real)?.permissions())),
        // A link that leads nowhere is not a new file's name.
        Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => (path, None),
        Err(e) => return Err(e),
    };
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let folder = parent(path);
    let mut beside = std::ffi::OsString::from(".");
    beside.push(name);
    beside.push(format!(".{}.part", std::process::id()));
    let beside = folder.join(beside);
    let mut write = || {
        before(Step::Create)?;
        // One left by a run that was cut off may be a link by now.
        match fs::remove_file(&beside) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&beside)?;
        // Before the first byte, so that nobody reads a private song on the way.
        if let Some(rights) = &there {
            file.set_permissions(rights.clone())?;
        }
        before(Step::Write)?;
        file.write_all(bytes)?;
        before(Step::Sync)?;
        file.sync_all()?;
        before(Step::Rename)?;
        fs::rename(&beside, path)?;
        before(Step::SyncFolder)?;
        sync_parent(path)?;
        Ok(file)
    };
    let wrote = write();
    if wrote.is_err() {
        // Gone already where the rename was done.
        let _ = fs::remove_file(&beside);
    }
    wrote
}

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

// The new name is on the disk once its folder is. Only Unix can open
// a folder to say so.
fn sync_parent(path: &Path) -> io::Result<()> {
    if cfg!(unix) {
        File::open(parent(path))?.sync_all()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use confu_legacy::file;

    fn save(path: &Path, project: &Project, media: &Media) -> Result<(), String> {
        put(path, || encode(project, media, is_text(path)))
    }

    /// A folder of this test's own, empty.
    fn folder(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("confu-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn pattern_e1_a_save_stopped_at_any_step_leaves_a_whole_file() {
        let folder = folder("save");
        let path = folder.join("song.confu");
        let (old, new) = (Project::factory(), Project::trailer());
        for (stop, there) in [
            (Step::Create, &old),
            (Step::Write, &old),
            (Step::Sync, &old),
            (Step::Rename, &old),
            (Step::SyncFolder, &new),
        ] {
            write(&path, &old, &Media::default()).unwrap();
            let bytes = confu_legacy::file::pack(Kind::Song, &new).unwrap();
            let stopped = replace(&path, &bytes, &mut |step| {
                if step == stop {
                    return Err(io::ErrorKind::StorageFull.into());
                }
                Ok(())
            });
            assert!(stopped.is_err(), "{stop:?}");
            assert!(read(&path).unwrap().0 == *there, "{stop:?}");
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "{stop:?}");
        }
        write(&path, &new, &Media::default()).unwrap();
        assert!(read(&path).unwrap().0 == new);
        fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_save_keeps_the_files_rights_its_links_and_its_kind() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        let folder = folder("rights");
        let (real, link) = (folder.join("real.confu"), folder.join("link.confu"));
        write(&real, &Project::factory(), &Media::default()).unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        symlink(&real, &link).unwrap();
        // A link where the part goes leads a careless writer elsewhere.
        let (other, part) = (
            folder.join("other"),
            format!(".real.confu.{}.part", std::process::id()),
        );
        fs::write(&other, "mine").unwrap();
        symlink(&other, folder.join(part)).unwrap();

        save(&link, &Project::trailer(), &Media::default()).unwrap();
        assert!(link.is_symlink() && !real.is_symlink());
        assert!(read(&real).unwrap().0 == Project::trailer());
        assert!(
            fs::read(&real).unwrap().starts_with(b"PK"),
            "still a .confu file"
        );
        assert_eq!(
            fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(fs::read(&other).unwrap(), b"mine");

        let text = folder.join("song.JSON");
        save(&text, &Project::factory(), &Media::default()).unwrap();
        assert!(fs::read(&text).unwrap().starts_with(b"{"));
        symlink(folder.join("nowhere"), folder.join("dangling.confu")).unwrap();
        assert!(
            save(
                &folder.join("dangling.confu"),
                &Project::factory(),
                &Media::default()
            )
            .is_err()
        );
        fs::remove_dir_all(folder).unwrap();
    }

    /// Saving a song over its file, or into another, keeps the recordings
    /// the song still plays.
    #[test]
    fn pattern_e1_a_save_keeps_the_recordings() {
        let folder = folder("sounds");
        let (path, other) = (folder.join("song.confu"), folder.join("other.confu"));
        let mut pcm = b"CFP1".to_vec();
        for word in [48_000_u32, 1, 1, 0.5_f32.to_bits()] {
            pcm.extend(word.to_le_bytes());
        }
        let mut project = Project::factory();
        let block = project.tracks().last().unwrap().target;
        let module = confu_modules::sampler::DESCRIPTOR.id;
        let edit = confu_song::TopologyEdit::ReplaceInstrument { block, module };
        confu_song::Command::Topology(edit)
            .apply(&mut project)
            .unwrap();
        let recording = confu_song::SampleRef {
            hash: confu_assets::sha256::hex(&pcm),
            name: "take".into(),
            bytes: pcm.len(),
        };
        let load = project.load(block, recording).unwrap();
        load.apply(&mut project).unwrap();
        let mut file = Packer::new(Kind::Song, &project).unwrap();
        file.sound(&pcm).unwrap();
        fs::write(&path, file.finish().unwrap()).unwrap();

        let (project, media) = read(&path).unwrap();
        save(&path, &project, &media).unwrap();
        write(&other, &project, &media).unwrap();
        for path in [&path, &other] {
            let bytes = fs::read(path).unwrap();
            let sounds = file::sounds(&bytes, &project);
            assert_eq!(sounds[0].open(&bytes).as_ref(), Some(&pcm));
        }
        save(&path, &Project::factory(), &media).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(file::sounds(&bytes, &project).is_empty(), "not played now");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn pattern_e1_a_newer_file_is_read_and_never_written_over() {
        let folder = folder("newer");
        let path = folder.join("song.confu");
        let now = format!(r#""version":{}"#, confu_song::VERSION);
        let newer = (Project::factory().to_json()).replace(&now, r#""version":99"#);
        fs::write(&path, &newer).unwrap();
        assert!(read(&path).unwrap().0 == Project::factory());
        let why = write(&path, &Project::trailer(), &Media::default()).unwrap_err();
        assert!(
            why.ends_with("a newer version saved the file there"),
            "{why}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), newer);

        // One that this build cannot open at all is somebody's work just the same.
        let needs = format!(r#""minReader":{}"#, confu_song::MIN_READER);
        let out_of_reach = newer.replace(&needs, r#""minReader":99"#);
        assert_ne!(out_of_reach, newer);
        fs::write(&path, &out_of_reach).unwrap();
        assert!(read(&path).is_err());
        let why = write(&path, &Project::trailer(), &Media::default()).unwrap_err();
        assert!(
            why.ends_with("a newer version saved the file there"),
            "{why}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), out_of_reach);
        fs::remove_dir_all(folder).unwrap();
    }
}
