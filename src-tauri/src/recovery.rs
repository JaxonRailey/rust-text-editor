//! Unsaved text kept on disk, so that closing or crashing the editor loses nothing.
//! It is one file in the app's data folder, written in clear.
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct Draft {
    path: String,
    content: String,
    eol: String,
    /// The file's time when the text was based on it: a later change is noticed.
    mtime: u64,
    encoding: String,
    /// Changed by the assistant and not saved by the user yet: the automatic save waits.
    review: bool,
}

fn file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("drafts.json"))
}

/// A new file takes the place of the old one only when it is whole.
fn save(path: &Path, drafts: &[Draft]) -> Result<(), String> {
    if drafts.is_empty() {
        return match fs::remove_file(path) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_vec(drafts).map_err(|e| e.to_string())?;
    crate::disk::write(path, &json).map_err(|e| e.to_string())
}

/// A damaged file is set aside, not overwritten.
fn load(path: &Path) -> Result<Vec<Draft>, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    match serde_json::from_slice(&bytes) {
        Ok(drafts) => Ok(drafts),
        Err(e) => {
            let aside = path.with_extension("bad.json");
            fs::rename(path, &aside).map_err(|e| e.to_string())?;
            Err(format!("Bozze illeggibili, spostate in {}: {e}", aside.display()))
        }
    }
}

#[tauri::command]
pub async fn recovery_save(app: AppHandle, drafts: Vec<Draft>) -> Result<(), String> {
    save(&file(&app)?, &drafts)
}

#[tauri::command]
pub async fn recovery_load(app: AppHandle) -> Result<Vec<Draft>, String> {
    load(&file(&app)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_drafts_and_sets_a_damaged_file_aside() {
        let dir = std::env::temp_dir().join(format!("te-drafts-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("drafts.json");
        assert!(load(&path).unwrap().is_empty());
        let draft = |content: &str| Draft {
            path: "C:\\a.txt".into(),
            content: content.into(),
            eol: "\r\n".into(),
            mtime: 5,
            encoding: "windows-1252".into(),
            review: true,
        };
        save(&path, &[draft("uno")]).unwrap();
        save(&path, &[draft("due")]).unwrap();
        assert_eq!(load(&path).unwrap(), vec![draft("due")]);
        save(&path, &[]).unwrap();
        save(&path, &[]).unwrap();
        assert!(!path.exists());
        fs::write(&path, "{ rotto").unwrap();
        assert!(load(&path).is_err());
        assert!(dir.join("drafts.bad.json").exists() && !path.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
