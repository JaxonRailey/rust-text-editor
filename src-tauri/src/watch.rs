//! Tells the interface when something changes in the open folder: a command in the terminal,
//! another program, Git. One message for many changes, and never more than one a second.
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use notify::event::{EventKind, ModifyKind};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};

/// The message waits for this pause after the last change...
const QUIET: Duration = Duration::from_millis(300);
/// ...but not longer than this, when the changes never stop.
const LONGEST: Duration = Duration::from_secs(2);
/// Least time between two messages.
const GAP: Duration = Duration::from_secs(1);
/// More paths than these say only that a lot has changed.
const MAX_PATHS: usize = 500;

#[derive(Default)]
pub struct WatchState(Mutex<Option<RecommendedWatcher>>);

/// Files that exist only during a save: those of `disk.rs`, and the old text that Windows
/// sets aside as "name~RF1a2b3c.TMP" while one file takes the place of another.
pub(crate) fn is_passing(name: &str) -> bool {
    name.ends_with(crate::disk::TEMP_END)
        || name.strip_suffix(".TMP").and_then(|n| n.rsplit_once("~RF")).is_some_and(|(_, code)| {
            !code.is_empty() && code.bytes().all(|b| b.is_ascii_hexdigit())
        })
}

/// Decides which changes matter: not those inside `node_modules` and the folders in
/// `.gitignore`, where a build writes thousands of files.
struct Filter {
    root: PathBuf,
    rules: HashMap<PathBuf, Gitignore>,
    /// Only folders: the files may be too many.
    ignored: HashMap<PathBuf, bool>,
}

impl Filter {
    fn new(root: &Path) -> Self {
        Filter { root: root.to_path_buf(), rules: HashMap::new(), ignored: HashMap::new() }
    }

    fn rules(&mut self, dir: &Path) -> &Gitignore {
        self.rules.entry(dir.to_path_buf()).or_insert_with(|| {
            let mut builder = GitignoreBuilder::new(dir);
            builder.add(dir.join(".gitignore"));
            builder.build().unwrap_or_else(|_| Gitignore::empty())
        })
    }

    /// Whether the project leaves out a file, or a folder with all it holds.
    fn is_ignored(&mut self, path: &Path, is_dir: bool) -> bool {
        if path == self.root || !path.starts_with(&self.root) {
            return false;
        }
        if let Some(known) = self.ignored.get(path) {
            return *known;
        }
        let parent = path.parent().unwrap_or(path).to_path_buf();
        let modules = is_dir && path.file_name().is_some_and(|n| n == "node_modules");
        let mut result = modules || self.is_ignored(&parent, true);
        // The nearest `.gitignore` that names the path wins.
        let mut above = Some(parent.as_path());
        while let (false, Some(place)) = (result, above) {
            let found = self.rules(place).matched(path, is_dir);
            result = found.is_ignore();
            if !found.is_none() || place == self.root {
                break;
            }
            above = place.parent();
        }
        if is_dir {
            self.ignored.insert(path.to_path_buf(), result);
        }
        result
    }

    /// The files of `.git` that say what the panels show. The others change all the time.
    fn git_matters(inside: &Path) -> bool {
        let mut parts = inside.components();
        let Some(Component::Normal(first)) = parts.next() else { return true };
        if inside.extension().is_some_and(|e| e == "lock") {
            return false;
        }
        let first = first.to_string_lossy();
        let state = first.ends_with("_HEAD") && first != "FETCH_HEAD" && first != "ORIG_HEAD";
        let whole = parts.next().is_none();
        first == "refs"
            || whole
                && (state
                    || ["HEAD", "index", "packed-refs", "rebase-merge", "rebase-apply"]
                        .contains(&first.as_ref()))
    }

    fn matters(&mut self, kind: &EventKind, path: &Path) -> bool {
        // The folder may be inside a repository: its `.git` is above.
        let inside = path.strip_prefix(&self.root).unwrap_or(path);
        if is_passing(&inside.to_string_lossy()) {
            return false;
        }
        let parts: Vec<Component> = inside.components().collect();
        if let Some(at) = parts.iter().position(|c| c.as_os_str() == ".git") {
            return Self::git_matters(&parts[at + 1..].iter().collect::<PathBuf>());
        }
        if inside.file_name().is_some_and(|n| n == ".gitignore") {
            self.rules.clear();
            self.ignored.clear();
        }
        // A folder is "modified" when its content changes, and the content has its own event.
        let content = matches!(kind, EventKind::Modify(k) if !matches!(k, ModifyKind::Name(_)));
        if content {
            // An ignored file, such as a log, may change all the time, and only its name shows.
            return !path.is_dir() && !self.is_ignored(path, false);
        }
        path.parent().is_none_or(|parent| !self.is_ignored(parent, true))
    }
}

/// What has changed since the last message.
#[derive(Default)]
struct Changed {
    paths: HashSet<PathBuf>,
    /// Too many changes, or some were lost.
    all: bool,
}

impl Changed {
    /// Returns whether the event matters.
    fn add(&mut self, filter: &mut Filter, event: notify::Result<Event>) -> bool {
        let Ok(event) = event else {
            self.all = true;
            return true;
        };
        // Windows drops the changes when there are too many: anything may be different.
        if event.need_rescan() {
            self.all = true;
            return true;
        }
        if event.kind.is_access() {
            return false;
        }
        let mut any = false;
        for path in event.paths {
            if filter.matters(&event.kind, &path) {
                any = true;
                if self.paths.len() < MAX_PATHS {
                    self.paths.insert(path);
                } else {
                    self.all = true;
                }
            }
        }
        any
    }

    /// False when every change is a file the app has just saved: the interface knows already.
    fn is_news(&self) -> bool {
        self.all || self.paths.iter().any(|p| !crate::disk::is_own(p))
    }
}

fn listen(root: &Path, events: &Receiver<notify::Result<Event>>, tell: impl Fn()) {
    let mut filter = Filter::new(root);
    while let Ok(first) = events.recv() {
        let mut changed = Changed::default();
        if !changed.add(&mut filter, first) {
            continue;
        }
        let end = Instant::now() + LONGEST;
        let mut quiet = Instant::now() + QUIET;
        loop {
            let wait = quiet.min(end).saturating_duration_since(Instant::now());
            match events.recv_timeout(wait) {
                Ok(event) => {
                    if changed.add(&mut filter, event) {
                        quiet = Instant::now() + QUIET;
                    }
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if Instant::now() >= quiet.min(end) {
                break;
            }
        }
        if changed.is_news() {
            tell();
            std::thread::sleep(GAP);
        }
    }
}

/// Watches until the returned value is dropped.
fn start(root: &Path, tell: impl Fn() + Send + 'static) -> notify::Result<RecommendedWatcher> {
    let (send, events) = channel();
    let mut watcher = notify::recommended_watcher(move |event| {
        let _ = send.send(event);
    })?;
    watcher.watch(root, RecursiveMode::Recursive)?;
    if !root.join(".git").exists()
        && let Some(git) = root.ancestors().map(|d| d.join(".git")).find(|d| d.is_dir())
    {
        // Without it a commit in the terminal is seen only when the window comes back in front.
        let _ = watcher.watch(&git, RecursiveMode::Recursive);
    }
    let root = root.to_path_buf();
    std::thread::spawn(move || listen(&root, &events, tell));
    Ok(watcher)
}

/// Watches the open folder in place of the one before; `None` stops. An error means only that
/// the folder is read again when the window comes back in front, as for some network disks.
#[tauri::command(async)]
pub fn watch_folder(
    app: AppHandle,
    state: State<'_, WatchState>,
    root: Option<String>,
) -> Result<(), String> {
    let mut current = state.0.lock().unwrap_or_else(|e| e.into_inner());
    *current = None;
    let Some(root) = root else { return Ok(()) };
    let path = PathBuf::from(&root);
    let tell = move || {
        let _ = app.emit("folder-changed", &root);
    };
    *current = Some(start(&path, tell).map_err(|e| e.to_string())?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("text-editor-watch-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn chooses_the_changes_that_matter() {
        let dir = folder("filter");
        fs::create_dir_all(dir.join("app/target")).unwrap();
        fs::write(dir.join(".gitignore"), "/build\n*.log\n").unwrap();
        fs::write(dir.join("app/.gitignore"), "/target\n").unwrap();
        let mut filter = Filter::new(&dir);
        let made = EventKind::Create(notify::event::CreateKind::Any);
        for path in ["build", "a.log", "node_modules"] {
            assert!(filter.matters(&made, &dir.join(path)), "{path}");
        }
        let any = EventKind::Modify(ModifyKind::Any);
        let mut matters = |path: &str| filter.matters(&any, &dir.join(path));
        for path in ["a.txt", "app/x/a.rs", "target/a", ".git"] {
            assert!(matters(path), "{path}");
        }
        for path in ["build/a", "build/x/a", "app/target/a", "node_modules/a", "x/node_modules/a/b", "app", "a.log", "app/x/b.log"] {
            assert!(!matters(path), "{path}");
        }
        for path in [".git/index", ".git/HEAD", ".git/refs/heads/x", ".git/MERGE_HEAD", "sub/.git/index"] {
            assert!(matters(path), "{path}");
        }
        for path in [".git/index.lock", ".git/objects/aa/b", ".git/logs/HEAD", ".git/FETCH_HEAD", ".git/refs/heads/x.lock"] {
            assert!(!matters(path), "{path}");
        }
        assert!(!matters(&format!(".a.txt.1-1{}", crate::disk::TEMP_END)));
        assert!(!matters("a.txt~RF1a2B3c.TMP") && matters("a.TMP"));
        // A lost event has no path, and still counts.
        let lost = Event::new(EventKind::Other).set_flag(notify::event::Flag::Rescan);
        let mut changed = Changed::default();
        assert!(changed.add(&mut filter, Ok(lost)) && changed.is_news());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn follows_the_repository_above() {
        let dir = folder("above");
        fs::create_dir_all(dir.join(".git/refs")).unwrap();
        fs::create_dir_all(dir.join("sotto")).unwrap();
        let count = Arc::new(AtomicU32::new(0));
        let told = count.clone();
        let _watcher = start(&dir.join("sotto"), move || {
            told.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        fs::write(dir.join(".git/COMMIT_EDITMSG"), "x").unwrap();
        fs::write(dir.join("fuori.txt"), "x").unwrap();
        std::thread::sleep(Duration::from_millis(1600));
        assert_eq!(count.load(Ordering::SeqCst), 0);
        fs::write(dir.join(".git/HEAD"), "x").unwrap();
        std::thread::sleep(Duration::from_millis(1600));
        assert_eq!(count.load(Ordering::SeqCst), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tells_once_for_many_changes_and_not_for_its_own() {
        // Long names, as Windows gives them in the events.
        let dir = folder("events");
        let count = Arc::new(AtomicU32::new(0));
        let told = count.clone();
        let watcher = start(&dir, move || {
            told.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        let wait = || std::thread::sleep(Duration::from_millis(1600));
        for i in 0..200 {
            fs::write(dir.join(format!("{i}.txt")), "x").unwrap();
        }
        wait();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        crate::disk::write(&dir.join("1.txt"), b"salvato dall'editor").unwrap();
        wait();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        fs::remove_file(dir.join("2.txt")).unwrap();
        wait();
        assert_eq!(count.load(Ordering::SeqCst), 2);
        drop(watcher);
        fs::write(dir.join("dopo.txt"), "x").unwrap();
        wait();
        assert_eq!(count.load(Ordering::SeqCst), 2);
        let _ = fs::remove_dir_all(&dir);
    }
}
