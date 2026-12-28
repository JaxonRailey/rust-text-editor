//! The log of unexpected errors, `errori.log` in the settings folder of the app.
//! It stays on this computer. Nobody writes files or keys in it on purpose, but the message
//! of an error may quote a few words of a text.
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const MAX_SIZE: u64 = 512 * 1024;
const MAX_TEXT: usize = 4000;

static FILE: OnceLock<PathBuf> = OnceLock::new();
static LOCK: Mutex<()> = Mutex::new(());

/// Writes down every panic from now on. The release build ends right after one, so this is
/// the only trace. `identifier` gives the folder, before there is an app to ask.
pub fn install(identifier: &str) {
    if let Some(dir) = std::env::var_os("APPDATA") {
        let _ = FILE.set(Path::new(&dir).join(identifier).join("errori.log"));
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let text = format!("thread {}: {info}", thread.name().unwrap_or("senza nome"));
        if let Some(file) = FILE.get() {
            append(file, "PANIC", &text);
        }
        before(info);
    }));
}

fn now() -> String {
    let mut t = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    // SAFETY: the function only fills the structure.
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    format!("{}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Adds an entry. A log that cannot be written must not cause another error.
fn append(file: &Path, kind: &str, text: &str) {
    let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if fs::metadata(file).is_ok_and(|m| m.len() > MAX_SIZE) {
        let _ = fs::rename(file, file.with_extension("vecchio.log"));
    }
    let text: String = text.chars().take(MAX_TEXT).collect();
    let version = env!("CARGO_PKG_VERSION");
    if let Ok(mut out) = OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(out, "[{}] {version} {kind}\n{}\n", now(), text.trim());
    }
}

/// An error of the interface that nothing else has caught.
#[tauri::command(async)]
pub fn log_error(message: String) {
    if let Some(file) = FILE.get() {
        append(file, "INTERFACCIA", &message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run only by the test below, in a process of its own.
    #[test]
    #[ignore = "panics on purpose"]
    fn child() {
        install("prova");
        panic!("rotto apposta");
    }

    #[test]
    fn a_panic_leaves_a_trace() {
        let dir = std::env::temp_dir().join(format!("text-editor-panic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let run = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["errors::tests::child", "--exact", "--ignored"])
            .env("APPDATA", &dir)
            .output()
            .unwrap();
        assert!(!run.status.success());
        let text = fs::read_to_string(dir.join("prova/errori.log")).unwrap();
        assert!(text.contains("rotto apposta") && text.contains("errors.rs:"), "{text}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn appends_and_starts_a_new_file_when_full() {
        let dir = std::env::temp_dir().join(format!("text-editor-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let file = dir.join("errori.log");
        append(&file, "PANIC", "uno");
        append(&file, "INTERFACCIA", &"x".repeat(MAX_TEXT * 2));
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("PANIC\nuno\n") && text.starts_with("[20"));
        assert!(text.len() < MAX_TEXT + 300);
        fs::write(&file, vec![b'x'; MAX_SIZE as usize + 1]).unwrap();
        append(&file, "PANIC", "due");
        assert!(fs::metadata(&file).unwrap().len() < 200);
        assert!(dir.join("errori.vecchio.log").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
