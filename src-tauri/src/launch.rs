//! Files and folders the editor is asked to open from outside: "Open with" in
//! Explorer, the command line, or a second start while it is already running.
use std::path::Path;
use std::sync::Mutex;
use tauri::State;

#[derive(Default)]
pub struct LaunchState(Mutex<Vec<String>>);

/// The arguments that name something existing, made absolute. Options are skipped.
fn existing(args: impl IntoIterator<Item = String>, cwd: &Path) -> Vec<String> {
    args.into_iter()
        .filter(|arg| !arg.starts_with('-'))
        .map(|arg| cwd.join(arg))
        .filter(|path| path.exists())
        .map(|path| {
            std::path::absolute(&path)
                .unwrap_or(path)
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

impl LaunchState {
    /// `args` without the program's name; relative ones start from `cwd`.
    pub fn push(&self, args: impl IntoIterator<Item = String>, cwd: &Path) {
        if let Ok(mut queue) = self.0.lock() {
            queue.extend(existing(args, cwd));
        }
    }
}

/// Hands over the paths waiting to be opened, once.
#[tauri::command]
pub fn take_launch_paths(state: State<'_, LaunchState>) -> Vec<String> {
    state.0.lock().map(|mut queue| std::mem::take(&mut *queue)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_what_exists() {
        let dir = std::env::temp_dir().join(format!("te-launch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a b.txt"), "x").unwrap();
        let args = ["--flag", "a b.txt", "missing.txt"].map(String::from);
        let found = existing(args, &dir);
        assert_eq!(found, vec![dir.join("a b.txt").to_string_lossy().into_owned()]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
