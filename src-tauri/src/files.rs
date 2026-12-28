//! File commands. They are `command(async)`: a plain command runs on the main thread, and a
//! slow or network disk would freeze the window.
use crate::encoding;
use serde::Serialize;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_FILE_SIZE: u64 = 5 * 1024 * 1024;

#[derive(Serialize)]
pub struct Entry {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) is_dir: bool,
}

#[derive(Serialize, Debug)]
pub struct FileContent {
    pub(crate) content: String,
    /// Modification time in milliseconds, used to detect external changes.
    pub(crate) mtime: u64,
    /// See `encoding.rs`: the file is saved the same way.
    pub(crate) encoding: &'static str,
}

fn mtime(path: &Path) -> Result<u64, String> {
    let time = fs::metadata(path)
        .and_then(|m| m.modified())
        .map_err(|e| e.to_string())?;
    Ok(time
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0))
}

/// Lists one directory level. Folders come first.
#[tauri::command(async)]
pub fn list_dir(path: String) -> Result<Vec<Entry>, String> {
    let mut entries: Vec<Entry> = fs::read_dir(&path)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .filter(|e| e.file_name() != ".git")
        .map(|e| Entry {
            name: e.file_name().to_string_lossy().into_owned(),
            path: e.path().to_string_lossy().into_owned(),
            is_dir: e.path().is_dir(),
        })
        .collect();
    entries.sort_by_key(|e| (!e.is_dir, e.name.to_lowercase()));
    Ok(entries)
}

#[tauri::command(async)]
pub fn read_file(path: String) -> Result<FileContent, String> {
    read_text(Path::new(&path), |path| fs::read(path))
}

fn read_text(
    path: &Path,
    read: impl FnOnce(&Path) -> std::io::Result<Vec<u8>>,
) -> Result<FileContent, String> {
    let size = fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_FILE_SIZE {
        return Err("File troppo grande (limite 5 MB).".into());
    }
    // Before the text: if another program writes in between, the date is the old one and the
    // change is noticed. Read after, the new date would hide it, and a save would undo it.
    let mtime = mtime(path)?;
    let bytes = read(path).map_err(|e| e.to_string())?;
    let (content, encoding) = encoding::decode(&bytes)?;
    Ok(FileContent {
        content,
        encoding,
        mtime,
    })
}

/// A file that says how to indent and format, found in the folder of a file or above it.
#[derive(Serialize)]
pub struct StyleFile {
    dir: String,
    name: String,
    text: String,
}

/// In each folder, the order Prettier looks for them.
const STYLE_FILES: [&str; 8] = [
    ".editorconfig",
    "package.json",
    ".prettierrc",
    ".prettierrc.json",
    ".prettierrc.yaml",
    ".prettierrc.yml",
    ".prettierrc.json5",
    ".prettierrc.toml",
];
const STYLE_SCRIPTS: [&str; 2] = [".prettierrc", "prettier.config"];
const SCRIPT_TYPES: [&str; 6] = ["js", "mjs", "cjs", "ts", "mts", "cts"];
const MAX_STYLE_SIZE: u64 = 256 * 1024;

/// The style files that count for `path`, the nearest first. Those that are programs come
/// without their text: the editor never runs them.
#[tauri::command(async)]
pub fn style_files(path: String) -> Vec<StyleFile> {
    let mut found = Vec::new();
    for dir in Path::new(&path).ancestors().skip(1).filter(|d| d.is_absolute()) {
        let mut add = |name: String, text: String| {
            found.push(StyleFile { dir: dir.to_string_lossy().into_owned(), name, text });
        };
        for name in STYLE_FILES {
            let file = dir.join(name);
            if !fs::metadata(&file).is_ok_and(|m| m.is_file() && m.len() <= MAX_STYLE_SIZE) {
                continue;
            }
            let Ok(text) = fs::read_to_string(&file) else { continue };
            // Most `package.json` say nothing about the style.
            if name != "package.json" || text.contains("\"prettier\"") {
                add(name.to_string(), text);
            }
        }
        for script in STYLE_SCRIPTS {
            for kind in SCRIPT_TYPES {
                let name = format!("{script}.{kind}");
                if dir.join(&name).is_file() {
                    add(name, String::new());
                }
            }
        }
    }
    found
}

const MAX_IMAGE_SIZE: u64 = 30 * 1024 * 1024;

/// The bytes of an image file, for the preview. Sent raw, not as a list of numbers.
#[tauri::command(async)]
pub fn read_image(path: String) -> Result<tauri::ipc::Response, String> {
    let path = Path::new(&path);
    let size = fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_IMAGE_SIZE {
        return Err("Immagine troppo grande (limite 30 MB).".into());
    }
    fs::read(path)
        .map(tauri::ipc::Response::new)
        .map_err(|e| e.to_string())
}

/// Modification times, to notice files changed by other programs. None when missing.
#[tauri::command(async)]
pub fn file_mtimes(paths: Vec<String>) -> Vec<Option<u64>> {
    paths.iter().map(|p| mtime(Path::new(p)).ok()).collect()
}

/// Writes the file and returns the new modification time.
/// Fails with "CHANGED" if the file changed on disk after `expected_mtime`, and with
/// "UNENCODABLE", writing nothing, if the encoding cannot hold the text.
#[tauri::command(async)]
pub fn write_file(
    path: String,
    content: String,
    expected_mtime: Option<u64>,
    encoding: Option<String>,
) -> Result<u64, String> {
    let path = Path::new(&path);
    if let Some(expected) = expected_mtime
        && path.exists()
        && mtime(path)? != expected
    {
        return Err("CHANGED".into());
    }
    let bytes = encoding::encode(&content, encoding.as_deref().unwrap_or(encoding::UTF8))?;
    crate::disk::write(path, &bytes).map_err(|e| e.to_string())?;
    mtime(path)
}

/// A name typed by the user must be one valid Windows file name, not a path.
pub(crate) fn check_name(name: &str) -> Result<(), String> {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'));
    if name.trim().is_empty() || name == "." || name == ".." {
        Err("Scrivi un nome.".into())
    } else if name.chars().any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c)) {
        Err(r#"Il nome non può contenere \ / : * ? " < > |"#.into())
    } else if name.ends_with(['.', ' ']) {
        Err("Il nome non può finire con un punto o uno spazio.".into())
    } else if reserved {
        Err(format!("\"{name}\" è un nome riservato di Windows."))
    } else {
        Ok(())
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn exists_error(name: &str) -> String {
    format!("\"{name}\" esiste già.")
}

fn require_exists(path: &Path) -> Result<(), String> {
    if path.exists() {
        Ok(())
    } else {
        Err("Il file o la cartella non esiste più.".into())
    }
}

fn require_file(path: &Path) -> Result<(), String> {
    if path.is_file() {
        Ok(())
    } else {
        Err("Il file non esiste più.".into())
    }
}

/// Creates an empty file in `dir` and returns its path. Never overwrites.
#[tauri::command(async)]
pub fn create_file(dir: String, name: String) -> Result<String, String> {
    check_name(&name)?;
    let path = Path::new(&dir).join(&name);
    match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(_) => Ok(text(&path)),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Err(exists_error(&name)),
        Err(e) => Err(e.to_string()),
    }
}

/// Creates a folder in `dir` and returns its path.
#[tauri::command(async)]
pub fn create_dir(dir: String, name: String) -> Result<String, String> {
    check_name(&name)?;
    let path = Path::new(&dir).join(&name);
    match fs::create_dir(&path) {
        Ok(()) => Ok(text(&path)),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Err(exists_error(&name)),
        Err(e) => Err(e.to_string()),
    }
}

/// Moves a file or folder into `dir` and returns the new path. Never overwrites.
#[tauri::command(async)]
pub fn move_path(path: String, dir: String) -> Result<String, String> {
    let from = Path::new(&path);
    require_exists(from)?;
    let target = Path::new(&dir);
    if !target.is_dir() {
        return Err("La cartella di destinazione non esiste più.".into());
    }
    // NTFS ignores case. `Path::starts_with` compares whole components.
    let lower = |p: &Path| std::path::PathBuf::from(p.to_string_lossy().to_lowercase());
    if from.parent().is_some_and(|p| lower(p) == lower(target)) {
        return Err("È già in questa cartella.".into());
    }
    if lower(target).starts_with(lower(from)) {
        return Err("Non si può spostare una cartella dentro se stessa.".into());
    }
    let name = from.file_name().ok_or("Percorso non valido.")?;
    let to = target.join(name);
    // `fs::rename` would silently replace an existing file.
    if to.exists() {
        return Err(exists_error(&name.to_string_lossy()));
    }
    fs::rename(from, &to).map_err(|e| e.to_string())?;
    Ok(text(&to))
}

/// Renames a file or folder and returns the new path. Never overwrites.
#[tauri::command(async)]
pub fn rename_path(path: String, name: String) -> Result<String, String> {
    check_name(&name)?;
    let from = Path::new(&path);
    require_exists(from)?;
    let to = from.with_file_name(&name);
    // NTFS ignores case: "a.txt" -> "A.txt" finds itself and must be allowed.
    let case_only = from
        .file_name()
        .is_some_and(|old| old.to_string_lossy().to_lowercase() == name.to_lowercase());
    // `fs::rename` would silently replace an existing file.
    if !case_only && to.exists() {
        return Err(exists_error(&name));
    }
    fs::rename(from, &to).map_err(|e| e.to_string())?;
    Ok(text(&to))
}

/// Copies a file next to itself as "name copia.ext" and returns the new path.
#[tauri::command(async)]
pub fn duplicate_file(path: String) -> Result<String, String> {
    let from = Path::new(&path);
    require_file(from)?;
    let part = |s: Option<&std::ffi::OsStr>| s.map(|s| s.to_string_lossy().into_owned());
    let stem = part(from.file_stem()).ok_or("Nome di file non valido.")?;
    let extension = part(from.extension()).map_or(String::new(), |e| format!(".{e}"));
    let mut number = 1;
    let to = loop {
        let suffix = if number == 1 {
            " copia".to_string()
        } else {
            format!(" copia {number}")
        };
        let to = from.with_file_name(format!("{stem}{suffix}{extension}"));
        if !to.exists() {
            break to;
        }
        number += 1;
    };
    fs::copy(from, &to).map_err(|e| e.to_string())?;
    Ok(text(&to))
}

/// Opens Windows Explorer with the file or folder selected.
#[tauri::command(async)]
pub fn reveal_path(path: String) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    let path = Path::new(&path);
    require_exists(path)?;
    if !path.is_absolute() {
        return Err("Percorso non valido.".into());
    }
    // Explorer wants backslashes and the whole `/select,"..."` as one argument.
    let target = path.to_string_lossy().replace('/', "\\");
    // Explorer exits with 1 even when it works, so only the start counts.
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{target}\""))
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Moves a file or folder to the Recycle Bin. Windows asks first if it can only delete it for good.
#[tauri::command(async)]
pub fn delete_path(path: String) -> Result<(), String> {
    recycle(&[PathBuf::from(path)])
}

/// Moves files and folders to the Recycle Bin, all in one operation.
pub(crate) fn recycle(paths: &[PathBuf]) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, FOF_WANTNUKEWARNING,
        SHFILEOPSTRUCTW, SHFileOperationW,
    };

    if paths.is_empty() {
        return Ok(());
    }
    for path in paths {
        require_exists(path)?;
        // A relative path would be deleted for good instead of recycled.
        if !path.is_absolute() {
            return Err("Percorso non valido.".into());
        }
    }
    // The API takes a list of paths: each ends with a null, and one more ends the list.
    // Git writes paths with "/", which the API does not take.
    let slash = u16::from(b'/');
    let from: Vec<u16> = paths
        .iter()
        .flat_map(|p| p.as_os_str().encode_wide().chain([0]))
        .map(|c| if c == slash { u16::from(b'\\') } else { c })
        .chain([0])
        .collect();
    // SAFETY: a zeroed SHFILEOPSTRUCTW is valid, and `from` outlives the call.
    let (code, aborted) = unsafe {
        let mut operation: SHFILEOPSTRUCTW = std::mem::zeroed();
        operation.wFunc = FO_DELETE;
        operation.pFrom = from.as_ptr();
        operation.fFlags =
            (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_WANTNUKEWARNING) as u16;
        let code = SHFileOperationW(&mut operation);
        (code, operation.fAnyOperationsAborted != 0)
    };
    if code != 0 || aborted || paths.iter().any(|p| p.exists()) {
        return Err("Eliminazione non riuscita.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> String {
        let dir = std::env::temp_dir().join(format!("text-editor-{}-{name}", std::process::id()));
        dir.to_string_lossy().into_owned()
    }

    #[test]
    fn write_read_and_detect_external_change() {
        let path = temp("file.txt");
        let first = write_file(path.clone(), "uno\r\ndue\r\n".into(), None, None).unwrap();
        assert_eq!(read_file(path.clone()).unwrap().content, "uno\r\ndue\r\n");
        let err = write_file(path.clone(), "tre".into(), Some(first + 1), None).unwrap_err();
        assert_eq!(err, "CHANGED");
        assert!(write_file(path.clone(), "tre".into(), Some(first), None).is_ok());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_change_made_while_reading_is_noticed() {
        let path = temp("race.txt");
        fs::write(&path, "vecchio").unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        // Another program writes right after the text has been read.
        let file = read_text(Path::new(&path), |path| {
            let bytes = fs::read(path);
            fs::write(path, "di un altro programma")?;
            bytes
        })
        .unwrap();
        assert_eq!(file.content, "vecchio");
        assert_ne!(file_mtimes(vec![path.clone()]), [Some(file.mtime)]);
        let saved = write_file(path.clone(), "mio".into(), Some(file.mtime), None);
        assert_eq!(saved.unwrap_err(), "CHANGED");
        assert_eq!(fs::read_to_string(&path).unwrap(), "di un altro programma");
        fs::remove_file(path).unwrap();
    }

    fn folder(name: &str) -> String {
        let dir = temp(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn creates_and_renames_without_overwriting() {
        let dir = folder("rename");
        let a = create_file(dir.clone(), "a.txt".into()).unwrap();
        fs::write(&a, "uno").unwrap();
        assert!(create_file(dir.clone(), "a.txt".into()).is_err());
        assert_eq!(fs::read_to_string(&a).unwrap(), "uno");
        let b = create_file(dir.clone(), "b.txt".into()).unwrap();
        assert!(rename_path(a.clone(), "b.txt".into()).is_err());
        assert_eq!(fs::read_to_string(&a).unwrap(), "uno");
        // Only the case changes.
        let upper = rename_path(b, "B.txt".into()).unwrap();
        assert!(upper.ends_with("B.txt"));
        let names: Vec<_> = list_dir(dir.clone()).unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["a.txt", "B.txt"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn creates_renames_and_moves_folders() {
        let dir = folder("folders");
        let a = create_dir(dir.clone(), "a".into()).unwrap();
        assert!(create_dir(dir.clone(), "a".into()).is_err());
        let inner = create_dir(a.clone(), "inner".into()).unwrap();
        let file = create_file(dir.clone(), "f.txt".into()).unwrap();
        let moved = move_path(file, a.clone()).unwrap();
        assert!(Path::new(&moved).is_file());
        // Into itself, into a child, and where it already is.
        assert!(move_path(a.clone(), a.clone()).is_err());
        assert!(move_path(a.clone(), inner.to_uppercase()).is_err());
        assert!(move_path(a.clone(), dir.clone()).is_err());
        // Never onto an existing name.
        let other = create_file(dir.clone(), "f.txt".into()).unwrap();
        assert!(move_path(other, a.clone()).is_err());
        let renamed = rename_path(a, "b".into()).unwrap();
        assert!(Path::new(&renamed).join("f.txt").is_file());
        // A name that only shares a prefix is not "inside".
        let longer = create_dir(dir.clone(), "bb".into()).unwrap();
        assert!(move_path(renamed, longer).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn duplicates_with_a_free_name() {
        let dir = folder("duplicate");
        for (name, first, second) in [
            ("a.txt", "a copia.txt", "a copia 2.txt"),
            (".env", ".env copia", ".env copia 2"),
        ] {
            let path = create_file(dir.clone(), name.into()).unwrap();
            fs::write(&path, "x").unwrap();
            for expected in [first, second] {
                let copy = duplicate_file(path.clone()).unwrap();
                assert!(copy.ends_with(expected), "{copy}");
                assert_eq!(fs::read_to_string(copy).unwrap(), "x");
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_bad_names() {
        let bad = ["", " ", ".", "..", "a/b", "..\\a", "a:b", "a?", "a.", "a ", "con", "Com1.txt"];
        for name in bad {
            assert!(check_name(name).is_err(), "{name:?}");
        }
        for name in [".gitignore", "a b.txt", "console.log", "com10"] {
            assert!(check_name(name).is_ok(), "{name:?}");
        }
    }

    #[test]
    #[ignore = "leaves a file in the Recycle Bin"]
    fn deletes_to_the_recycle_bin() {
        let dir = folder("delete");
        let path = create_file(dir.clone(), "text-editor-test.txt".into()).unwrap();
        delete_path(path.clone()).unwrap();
        assert!(!Path::new(&path).exists());
        assert!(delete_path(path).is_err());
        delete_path(dir.clone()).unwrap();
        assert!(!Path::new(&dir).exists());
    }

    #[test]
    #[ignore = "leaves two files in the Recycle Bin"]
    fn recycles_several_files_with_git_paths() {
        let dir = folder("recycle");
        // Git writes the root and the names with "/".
        let paths: Vec<PathBuf> = ["uno.txt", "sotto/due è.txt"]
            .iter()
            .map(|name| Path::new(&dir.replace('\\', "/")).join(name))
            .collect();
        fs::create_dir_all(Path::new(&dir).join("sotto")).unwrap();
        for path in &paths {
            fs::write(path, "x").unwrap();
        }
        recycle(&paths).unwrap();
        assert!(paths.iter().all(|p| !p.exists()));
        assert!(Path::new(&dir).join("sotto").is_dir());
        assert!(recycle(&[PathBuf::from("relativo.txt")]).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_the_style_files_from_the_nearest() {
        let dir = PathBuf::from(folder("style"));
        let sub = dir.join("src");
        fs::create_dir_all(&sub).unwrap();
        fs::write(dir.join(".editorconfig"), "root = true").unwrap();
        fs::write(dir.join("package.json"), "{}").unwrap();
        fs::write(sub.join(".prettierrc"), "{}").unwrap();
        fs::write(sub.join("prettier.config.js"), "danger()").unwrap();
        let found = style_files(sub.join("new.ts").to_string_lossy().into_owned());
        // The folders above the test are those of this computer.
        let mine: Vec<_> =
            found.iter().filter(|f| Path::new(&f.dir).starts_with(&dir)).collect();
        let names: Vec<&str> = mine.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, [".prettierrc", "prettier.config.js", ".editorconfig"]);
        assert_eq!(mine[1].text, "");
        assert_eq!(mine[2].text, "root = true");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_binary_files() {
        let path = temp("bin");
        fs::write(&path, [1u8, 0, 2]).unwrap();
        assert!(read_file(path.clone()).is_err());
        fs::remove_file(path).unwrap();
    }
}
