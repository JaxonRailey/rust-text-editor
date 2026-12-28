//! Writes files so that a full disk or a crash never leaves one empty or half written.
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::SystemTime;

/// End of the name of the files being written: the watcher of the folder skips them.
pub const TEMP_END: &str = ".text-editor-tmp";

/// The last files written by the app itself, with their date.
static OWN: Mutex<Option<HashMap<String, SystemTime>>> = Mutex::new(None);

fn key(path: &Path) -> String {
    path.to_string_lossy().trim_start_matches(r"\\?\").replace('/', "\\").to_lowercase()
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn remember(path: &Path) {
    let Some(time) = modified(path) else { return };
    let mut own = OWN.lock().unwrap_or_else(|e| e.into_inner());
    let own = own.get_or_insert_default();
    if own.len() >= 500 {
        own.clear();
    }
    own.insert(key(path), time);
}

/// True when the file on disk is still the one the app wrote.
pub fn is_own(path: &Path) -> bool {
    let own = OWN.lock().unwrap_or_else(|e| e.into_inner());
    let known = own.as_ref().and_then(|own| own.get(&key(path)));
    known.is_some_and(|time| modified(path) == Some(*time))
}

/// Writes the whole file. The new text goes to a file next to it first, which then takes its
/// place in one step: until then the old text is untouched.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if fs::symlink_metadata(path).is_err() {
        write_new(path, bytes)?;
        remember(path);
        return Ok(());
    }
    // A link keeps pointing to its file: it is the file that changes.
    let target = fs::canonicalize(path)?;
    let info = fs::metadata(&target)?;
    if info.permissions().readonly() {
        return Err(io::Error::new(ErrorKind::PermissionDenied, "Il file è di sola lettura."));
    }
    let temp = temp_path(&target)?;
    match write_new(&temp, bytes) {
        Ok(()) => {}
        // The folder takes no new files: the only way is to write over the old text.
        Err(e) if e.kind() == ErrorKind::PermissionDenied => {
            fs::write(&target, bytes)?;
            remember(path);
            return Ok(());
        }
        Err(e) => return Err(e),
    }
    if replace(&target, &temp).is_err() {
        in_place(&target, &temp, bytes)?;
    }
    remember(path);
    Ok(())
}

fn temp_path(target: &Path) -> io::Result<PathBuf> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else {
        return Err(io::Error::new(ErrorKind::InvalidInput, "Percorso non valido."));
    };
    // A long name must stay within the 255 characters of Windows.
    let name: String = name.to_string_lossy().chars().take(100).collect();
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    Ok(dir.join(format!(".{name}.{}-{count}{TEMP_END}", std::process::id())))
}

/// Creates a file and waits for the disk. A file that could not be finished is removed.
fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let done = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if done.is_err() {
        let _ = fs::remove_file(path);
    }
    done
}

/// Puts `temp` in the place of `target`, which keeps its permissions and attributes.
fn replace(target: &Path, temp: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW};
    let wide = |path: &Path| path.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (target, temp) = (wide(target), wide(temp));
    // SAFETY: both paths end with a null and outlive the call; the other pointers may be null.
    let done = unsafe {
        ReplaceFileW(
            target.as_ptr(),
            temp.as_ptr(),
            std::ptr::null(),
            REPLACEFILE_IGNORE_MERGE_ERRORS,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if done == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// For a file that cannot be replaced, for example while another program holds it open.
/// `temp` has the whole new text: it goes away only when it is not needed any more.
fn in_place(target: &Path, temp: &Path, bytes: &[u8]) -> io::Result<()> {
    if !target.exists() {
        // The replacement stopped half way: the new file only needs its name.
        return fs::rename(temp, target);
    }
    let mut file: File = match OpenOptions::new().write(true).open(target) {
        Ok(file) => file,
        Err(e) => {
            // The old text is still there.
            let _ = fs::remove_file(temp);
            return Err(e);
        }
    };
    let done = file
        .write_all(bytes)
        .and_then(|()| file.set_len(bytes.len() as u64))
        .and_then(|()| file.sync_all());
    match done {
        Ok(()) => {
            let _ = fs::remove_file(temp);
            Ok(())
        }
        Err(e) => Err(io::Error::new(
            e.kind(),
            format!("{e} Il testo completo è in {}.", temp.display()),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("text-editor-disk-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn creates_and_replaces_without_leftovers() {
        let dir = folder("replace");
        let file = dir.join("è un file.txt");
        write(&file, b"uno").unwrap();
        assert!(is_own(&file));
        write(&file, b"due, piu' lungo").unwrap();
        write(&file, b"3").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"3");
        assert_eq!(names(&dir), ["è un file.txt"]);
        std::thread::sleep(std::time::Duration::from_millis(30));
        fs::write(&file, b"altro programma").unwrap();
        assert!(!is_own(&file));
        assert!(write(&dir.join("manca/x.txt"), b"x").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_a_read_only_file() {
        let dir = folder("readonly");
        let file = dir.join("a.txt");
        fs::write(&file, b"uno").unwrap();
        let mut rights = fs::metadata(&file).unwrap().permissions();
        rights.set_readonly(true);
        fs::set_permissions(&file, rights.clone()).unwrap();
        assert!(write(&file, b"due").is_err());
        assert_eq!(fs::read(&file).unwrap(), b"uno");
        assert_eq!(names(&dir), ["a.txt"]);
        #[allow(clippy::permissions_set_readonly_false)]
        rights.set_readonly(false);
        fs::set_permissions(&file, rights).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn writes_a_file_another_program_holds_open() {
        let dir = folder("held");
        let file = dir.join("a.txt");
        fs::write(&file, b"un testo lungo").unwrap();
        // Read and write are shared, deletion is not: the file cannot be replaced.
        let held = OpenOptions::new().read(true).share_mode(3).open(&file).unwrap();
        write(&file, b"due").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"due");
        drop(held);
        // Nothing is shared: the old text stays.
        let held = OpenOptions::new().read(true).share_mode(1).open(&file).unwrap();
        assert!(write(&file, b"tre").is_err());
        drop(held);
        assert_eq!(fs::read(&file).unwrap(), b"due");
        assert_eq!(names(&dir), ["a.txt"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn follows_a_link() {
        let dir = folder("link");
        let (file, link) = (dir.join("a.txt"), dir.join("link.txt"));
        fs::write(&file, b"uno").unwrap();
        // Windows may refuse links to a normal user.
        if std::os::windows::fs::symlink_file(&file, &link).is_ok() {
            write(&link, b"due").unwrap();
            assert_eq!(fs::read(&file).unwrap(), b"due");
            assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
