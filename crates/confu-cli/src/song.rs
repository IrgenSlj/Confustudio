//! Songs as files on a disk (E1): any format read, `.confu` written.

use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::Path;

use confu_legacy::file::Kind;
use confu_song::Project;

/// Reads the song at `path`: a `.confu` file, or its JSON in any format.
pub fn read(path: &Path) -> Result<Project, String> {
    let bytes = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    parse(path, &bytes)
}

/// The song in `bytes`, which `path` held.
pub fn parse(path: &Path, bytes: &[u8]) -> Result<Project, String> {
    let opened = confu_legacy::file::open(bytes);
    Ok(opened
        .map_err(|e| format!("{}: {e}", path.display()))?
        .project)
}

/// Writes `project` to `path` as a `.confu` file. Refused over a newer
/// build's file, which this one must not take back a format.
pub fn write(path: &Path, project: &Project) -> Result<(), String> {
    let says = |why: String| format!("cannot write {}: {why}", path.display());
    if let Ok(there) = fs::read(path)
        && confu_legacy::file::open(&there).is_ok_and(|there| there.newer)
    {
        return Err(says("a newer version saved the file there".to_owned()));
    }
    let bytes = confu_legacy::file::pack(Kind::Song, project).map_err(|e| says(e.to_string()))?;
    replace(path, &bytes, &mut |_| Ok(())).map_err(|e| says(e.to_string()))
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
/// beside it, onto the disk, and only then take its name. `before` runs
/// ahead of each step, and an error from it stops there.
fn replace(
    path: &Path,
    bytes: &[u8],
    before: &mut dyn FnMut(Step) -> io::Result<()>,
) -> io::Result<()> {
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let folder = match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    let mut beside = std::ffi::OsString::from(".");
    beside.push(name);
    beside.push(format!(".{}.part", std::process::id()));
    let beside = folder.join(beside);
    let mut write = || {
        before(Step::Create)?;
        let mut file = File::create(&beside)?;
        before(Step::Write)?;
        file.write_all(bytes)?;
        before(Step::Sync)?;
        file.sync_all()?;
        before(Step::Rename)?;
        fs::rename(&beside, path)?;
        before(Step::SyncFolder)?;
        // The new name is on the disk once its folder is. Only Unix can
        // open a folder to say so.
        if cfg!(unix) {
            File::open(folder)?.sync_all()?;
        }
        Ok(())
    };
    let wrote = write();
    if wrote.is_err() {
        // Gone already where the rename was done.
        let _ = fs::remove_file(&beside);
    }
    wrote
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let (old, new) = (Project::factory(), Project::full_track());
        for (stop, there) in [
            (Step::Create, &old),
            (Step::Write, &old),
            (Step::Sync, &old),
            (Step::Rename, &old),
            (Step::SyncFolder, &new),
        ] {
            write(&path, &old).unwrap();
            let bytes = confu_legacy::file::pack(Kind::Song, &new).unwrap();
            let stopped = replace(&path, &bytes, &mut |step| {
                if step == stop {
                    return Err(io::ErrorKind::StorageFull.into());
                }
                Ok(())
            });
            assert!(stopped.is_err(), "{stop:?}");
            assert!(read(&path).unwrap() == *there, "{stop:?}");
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "{stop:?}");
        }
        write(&path, &new).unwrap();
        assert!(read(&path).unwrap() == new);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn pattern_e1_a_newer_file_is_read_and_never_written_over() {
        let folder = folder("newer");
        let path = folder.join("song.confu");
        let now = format!(r#""version":{}"#, confu_song::VERSION);
        let newer = (Project::factory().to_json()).replace(&now, r#""version":99"#);
        fs::write(&path, &newer).unwrap();
        assert!(read(&path).unwrap() == Project::factory());
        let why = write(&path, &Project::full_track()).unwrap_err();
        assert!(
            why.ends_with("a newer version saved the file there"),
            "{why}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), newer);
        fs::remove_dir_all(folder).unwrap();
    }
}
