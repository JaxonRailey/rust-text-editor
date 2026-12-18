//! Git operations through the `git` command installed on the system.
use serde::Serialize;
use std::path::Path;
use std::process::Command;

#[derive(Serialize, Debug, PartialEq)]
pub struct Change {
    /// Path relative to the repository root.
    pub(crate) path: String,
    /// Previous path, only for renames and copies.
    pub(crate) orig_path: Option<String>,
    /// Two-letter porcelain code, for example " M" or "??".
    pub(crate) code: String,
}

#[derive(Serialize)]
pub struct Status {
    pub(crate) root: String,
    pub(crate) branch: String,
    /// Tracked remote branch, for example "origin/main".
    upstream: Option<String>,
    /// Commits not yet pushed.
    pub(crate) ahead: u32,
    /// Commits not yet pulled, as of the last fetch.
    pub(crate) behind: u32,
    /// True when the repository has at least one remote.
    has_remote: bool,
    pub(crate) changes: Vec<Change>,
}

#[derive(Debug, Default, PartialEq)]
struct Branch {
    name: String,
    upstream: Option<String>,
    ahead: u32,
    behind: u32,
}

/// Reads the `## ...` header of `git status --branch`.
fn parse_branch(header: &str) -> Branch {
    let header = header.strip_prefix("No commits yet on ").unwrap_or(header);
    let (refs, counts) = match header.split_once(" [") {
        Some((refs, rest)) => (refs, rest.trim_end_matches(']')),
        None => (header, ""),
    };
    let (name, upstream) = match refs.split_once("...") {
        Some((name, up)) => (name, Some(up.to_string())),
        None => (refs, None),
    };
    let mut branch = Branch {
        name: name.to_string(),
        // A deleted remote branch cannot be pushed to or pulled from by name.
        upstream: if counts == "gone" { None } else { upstream },
        ..Branch::default()
    };
    for part in counts.split(", ") {
        if let Some(n) = part.strip_prefix("ahead ") {
            branch.ahead = n.parse().unwrap_or(0);
        } else if let Some(n) = part.strip_prefix("behind ") {
            branch.behind = n.parse().unwrap_or(0);
        }
    }
    branch
}

fn git(dir: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir)
        // Nobody can answer a terminal prompt: fail at once instead of waiting.
        // The Git Credential Manager window still works.
        .env("GIT_TERMINAL_PROMPT", "0")
        // An untrusted repository must not run programs through its own config.
        .args(["-c", "core.fsmonitor=false", "-c", "log.showSignature=false", "--literal-pathspecs"])
        .args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console window flashes in the release build.
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("Impossibile eseguire git: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = if err.trim().is_empty() {
            String::from_utf8_lossy(&out.stdout)
        } else {
            err
        };
        return Err(msg.trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn parse_status(raw: &str) -> (Branch, Vec<Change>) {
    let mut branch = Branch::default();
    let mut changes = Vec::new();
    let mut fields = raw.split('\0').filter(|f| !f.is_empty());
    while let Some(field) = fields.next() {
        if let Some(header) = field.strip_prefix("## ") {
            branch = parse_branch(header);
            continue;
        }
        let (Some(code), Some(path)) = (field.get(..2), field.get(3..)) else {
            continue;
        };
        let orig_path = if code.contains('R') || code.contains('C') {
            fields.next().map(str::to_string)
        } else {
            None
        };
        changes.push(Change {
            path: path.to_string(),
            orig_path,
            code: code.to_string(),
        });
    }
    (branch, changes)
}

/// Returns `None` when the folder is not inside a Git repository.
pub(crate) fn status(dir: &str) -> Result<Option<Status>, String> {
    let root = match git(dir, &["rev-parse", "--show-toplevel"]) {
        Ok(out) => out.trim().to_string(),
        Err(e) if e.contains("not a git repository") => return Ok(None),
        Err(e) => return Err(e),
    };
    let raw = git(
        &root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--branch",
            "--untracked-files=all",
        ],
    )?;
    let (branch, changes) = parse_status(&raw);
    let has_remote = !git(&root, &["remote"])?.trim().is_empty();
    Ok(Some(Status {
        root,
        branch: branch.name,
        upstream: branch.upstream,
        ahead: branch.ahead,
        behind: branch.behind,
        has_remote,
        changes,
    }))
}

pub(crate) fn diff(root: &str, path: &str, untracked: bool) -> Result<String, String> {
    if untracked {
        let bytes = std::fs::read(Path::new(root).join(path)).map_err(|e| e.to_string())?;
        if bytes.contains(&0) {
            return Ok("File binario nuovo.".into());
        }
        let text = String::from_utf8_lossy(&bytes);
        return Ok(text.lines().map(|l| format!("+{l}\n")).collect());
    }
    // Full context: the side-by-side view shows both files whole.
    let base = [
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--unified=1000000",
    ];
    let has_head = git(root, &["rev-parse", "--verify", "-q", "HEAD"]).is_ok();
    let target = if has_head { "HEAD" } else { "--cached" };
    git(root, &[&base[..], &[target, "--", path]].concat())
}

/// The text of a file at HEAD; `None` when HEAD has no such file (new file, no commit yet).
pub(crate) fn head_file(root: &str, path: &str) -> Result<Option<String>, String> {
    let spec = format!("HEAD:{path}");
    if git(root, &["cat-file", "-e", &spec]).is_err() {
        return Ok(None);
    }
    let text = git(root, &["show", &spec])?;
    if text.contains('\0') {
        return Err("File binario: nessun confronto.".into());
    }
    Ok(Some(text))
}

pub(crate) fn commit(root: &str, paths: &[String], message: &str) -> Result<(), String> {
    if message.trim().is_empty() {
        return Err("Scrivi un messaggio di commit.".into());
    }
    if paths.is_empty() {
        return Err("Seleziona almeno un file.".into());
    }
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    // A rename's old path no longer exists on disk or in the index, so `add` must skip it.
    let addable: Vec<&str> = paths
        .iter()
        .copied()
        .filter(|p| {
            Path::new(root).join(p).exists()
                || git(root, &["ls-files", "--error-unmatch", "--", p]).is_ok()
        })
        .collect();
    if !addable.is_empty() {
        git(root, &[&["add", "-A", "--"][..], &addable].concat())?;
    }
    // Naming the paths leaves other staged files out of this commit.
    git(
        root,
        &[&["commit", "-m", message, "--"][..], &paths].concat(),
    )?;
    Ok(())
}

fn init(dir: &str) -> Result<(), String> {
    git(dir, &["init", "-q"])?;
    Ok(())
}

pub(crate) fn push(root: &str) -> Result<(), String> {
    let has_upstream = git(root, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"]).is_ok();
    if has_upstream {
        git(root, &["push"])?;
        return Ok(());
    }
    let remotes = git(root, &["remote"])?;
    let remotes: Vec<&str> = remotes.lines().map(str::trim).filter(|r| !r.is_empty()).collect();
    let remote = match remotes.as_slice() {
        [] => return Err("Nessun remote configurato. Aggiungilo con `git remote add origin <url>`.".into()),
        [only] => *only,
        _ if remotes.contains(&"origin") => "origin",
        _ => return Err("Più remote e nessun ramo remoto collegato: esegui il primo push dal terminale.".into()),
    };
    // First push of this branch: create it on the remote and track it.
    git(root, &["push", "-u", remote, "HEAD"])?;
    Ok(())
}

pub(crate) fn pull(root: &str) -> Result<(), String> {
    // A merge commit takes the default message instead of opening an editor.
    git(root, &["pull", "--no-edit"])?;
    Ok(())
}

/// Most commits shown in the graph.
const LOG_LIMIT: &str = "400";

#[derive(Serialize, Debug)]
pub struct Commit {
    hash: String,
    parents: Vec<String>,
    author: String,
    /// Seconds since 1970.
    time: i64,
    /// Full ref names, for example "HEAD -> refs/heads/main" or "tag: refs/tags/v1".
    refs: Vec<String>,
    subject: String,
}

#[derive(Serialize, Debug)]
pub struct BranchRef {
    /// Short name: "main", or "origin/main" for a remote one.
    name: String,
    remote: bool,
    current: bool,
}

fn has_head(root: &str) -> bool {
    git(root, &["rev-parse", "--verify", "-q", "HEAD"]).is_ok()
}

/// Commits of all local, remote and tag refs, children before parents.
fn log(root: &str) -> Result<Vec<Commit>, String> {
    let head = has_head(root);
    // With nothing to show, `git log` would fail on the missing HEAD.
    if !head && git(root, &["for-each-ref", "--count=1"])?.is_empty() {
        return Ok(Vec::new());
    }
    let mut args = vec![
        "log",
        "-z",
        "--date-order",
        "--decorate=full",
        "-n",
        LOG_LIMIT,
        "--pretty=format:%H%x00%P%x00%an%x00%at%x00%D%x00%s",
        "--branches",
        "--remotes",
        "--tags",
    ];
    if head {
        args.push("HEAD");
    }
    args.push("--");
    let raw = git(root, &args)?;
    let fields: Vec<&str> = raw.split('\0').collect();
    Ok(fields
        .chunks_exact(6)
        .map(|f| Commit {
            hash: f[0].to_string(),
            parents: f[1].split_whitespace().map(str::to_string).collect(),
            author: f[2].to_string(),
            time: f[3].parse().unwrap_or(0),
            refs: f[4].split(", ").filter(|r| !r.is_empty()).map(str::to_string).collect(),
            subject: f[5].to_string(),
        })
        .collect())
}

fn branches(root: &str) -> Result<Vec<BranchRef>, String> {
    let raw = git(
        root,
        &["for-each-ref", "--format=%(HEAD)%00%(refname)", "refs/heads", "refs/remotes"],
    )?;
    Ok(raw
        .lines()
        .filter_map(|line| {
            let (head, full) = line.split_once('\0')?;
            let (name, remote) = match full.strip_prefix("refs/heads/") {
                Some(name) => (name, false),
                None => (full.strip_prefix("refs/remotes/")?, true),
            };
            // "origin/HEAD" only points to another branch of the list.
            if remote && name.ends_with("/HEAD") {
                return None;
            }
            Some(BranchRef {
                name: name.to_string(),
                remote,
                current: head == "*",
            })
        })
        .collect())
}

fn check_branch_name(root: &str, name: &str) -> Result<(), String> {
    if name.starts_with('-') || git(root, &["check-ref-format", &format!("refs/heads/{name}")]).is_err() {
        return Err("Nome del branch non valido.".into());
    }
    Ok(())
}

/// Moves to a branch. Git refuses when uncommitted changes would be lost.
fn switch(root: &str, name: &str, remote: bool) -> Result<(), String> {
    check_branch_name(root, name)?;
    if !remote {
        git(root, &["switch", "--no-guess", name])?;
        return Ok(());
    }
    // "origin/dev" becomes the local "dev", created once and then reused.
    let local = name.split_once('/').map_or(name, |(_, rest)| rest);
    let exists = git(root, &["rev-parse", "--verify", "-q", &format!("refs/heads/{local}")]).is_ok();
    if exists {
        git(root, &["switch", "--no-guess", local])?;
    } else {
        git(root, &["switch", "--track", name])?;
    }
    Ok(())
}

/// Creates a branch, from `start` (a commit hash) or from HEAD, and moves to it.
fn create_branch(root: &str, name: &str, start: Option<&str>) -> Result<(), String> {
    check_branch_name(root, name)?;
    let mut args = vec!["switch", "-c", name];
    if let Some(start) = start {
        if start.is_empty() || !start.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("Commit non valido.".into());
        }
        args.push(start);
    }
    git(root, &args)?;
    Ok(())
}

/// The folder `git clone` would create: the last part of the URL, without ".git".
fn clone_name(url: &str) -> Result<String, String> {
    let url = url.trim().trim_end_matches(['/', '\\']);
    let url = url.strip_suffix("/.git").or_else(|| url.strip_suffix("\\.git")).unwrap_or(url);
    let last = url.rsplit(['/', '\\', ':']).next().unwrap_or("");
    let name = last.strip_suffix(".git").unwrap_or(last);
    crate::files::check_name(name)
        .map_err(|_| "Indirizzo del repository non valido.".to_string())?;
    Ok(name.to_string())
}

/// Clones `url` into a new folder inside `parent` and returns its path.
fn clone(url: &str, parent: &str) -> Result<String, String> {
    let url = url.trim();
    let name = clone_name(url)?;
    // `--` keeps a URL that starts with "-" from being read as an option.
    git(parent, &["clone", "-q", "--", url, &name])?;
    Ok(Path::new(parent).join(name).to_string_lossy().into_owned())
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn git_log(root: String) -> Result<Vec<Commit>, String> {
    blocking(move || log(&root)).await
}

#[tauri::command]
pub async fn git_branches(root: String) -> Result<Vec<BranchRef>, String> {
    blocking(move || branches(&root)).await
}

#[tauri::command]
pub async fn git_switch(root: String, name: String, remote: bool) -> Result<(), String> {
    blocking(move || switch(&root, &name, remote)).await
}

#[tauri::command]
pub async fn git_create_branch(root: String, name: String, start: Option<String>) -> Result<(), String> {
    blocking(move || create_branch(&root, &name, start.as_deref())).await
}

#[tauri::command]
pub async fn git_status(dir: String) -> Result<Option<Status>, String> {
    blocking(move || status(&dir)).await
}

#[tauri::command]
pub async fn git_head_file(root: String, path: String) -> Result<Option<String>, String> {
    blocking(move || head_file(&root, &path)).await
}

#[tauri::command]
pub async fn git_commit(root: String, paths: Vec<String>, message: String) -> Result<(), String> {
    blocking(move || commit(&root, &paths, &message)).await
}

#[tauri::command]
pub async fn git_init(dir: String) -> Result<(), String> {
    blocking(move || init(&dir)).await
}

#[tauri::command]
pub async fn git_clone(url: String, parent: String) -> Result<String, String> {
    blocking(move || clone(&url, &parent)).await
}

#[tauri::command]
pub async fn git_push(root: String) -> Result<(), String> {
    blocking(move || push(&root)).await
}

#[tauri::command]
pub async fn git_pull(root: String) -> Result<(), String> {
    blocking(move || pull(&root)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_branch_changes_and_renames() {
        let raw = "## main...origin/main [ahead 1]\0 M a b.txt\0R  new.rs\0old.rs\0?? x\0";
        let (branch, changes) = parse_status(raw);
        assert_eq!(branch.name, "main");
        assert_eq!(branch.upstream.as_deref(), Some("origin/main"));
        assert_eq!(branch.ahead, 1);
        assert_eq!(changes.len(), 3);
        assert_eq!(changes[0].path, "a b.txt");
        assert_eq!(changes[1].orig_path.as_deref(), Some("old.rs"));
        assert_eq!(changes[2].code, "??");
    }

    #[test]
    fn parses_branch_headers() {
        let b = parse_branch("main...origin/main [ahead 2, behind 3]");
        assert_eq!((b.ahead, b.behind), (2, 3));
        let b = parse_branch("dev...origin/dev [behind 1]");
        assert_eq!((b.name.as_str(), b.ahead, b.behind), ("dev", 0, 1));
        let b = parse_branch("main...origin/main [gone]");
        assert_eq!(b.upstream, None);
        let b = parse_branch("No commits yet on master");
        assert_eq!(b, Branch { name: "master".into(), ..Branch::default() });
        let b = parse_branch("HEAD (no branch)");
        assert_eq!((b.name.as_str(), b.upstream), ("HEAD (no branch)", None));
        let b = parse_branch("main...origin/main");
        assert_eq!((b.upstream.as_deref(), b.ahead, b.behind), (Some("origin/main"), 0, 0));
    }

    fn configure(root: &str) {
        git(root, &["config", "user.name", "Test"]).unwrap();
        git(root, &["config", "user.email", "test@example.test"]).unwrap();
        git(root, &["config", "commit.gpgsign", "false"]).unwrap();
    }

    #[test]
    fn init_push_and_pull_with_a_local_remote() {
        let base = std::env::temp_dir().join(format!("text-editor-remote-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (bare, one, two) = (base.join("bare.git"), base.join("one"), base.join("two"));
        for d in [&bare, &one] {
            std::fs::create_dir_all(d).unwrap();
        }
        let s = |p: &Path| p.to_string_lossy().into_owned();
        git(&s(&bare), &["init", "-q", "--bare"]).unwrap();

        // `init` turns a plain folder into a repository.
        assert!(status(&s(&one)).unwrap().is_none());
        init(&s(&one)).unwrap();
        configure(&s(&one));
        let st = status(&s(&one)).unwrap().unwrap();
        assert!(!st.has_remote);
        std::fs::write(one.join("a.txt"), "uno\n").unwrap();
        commit(&s(&one), &["a.txt".into()], "primo").unwrap();
        assert!(push(&s(&one)).unwrap_err().contains("Nessun remote"));

        // First push creates the remote branch and tracks it.
        git(&s(&one), &["remote", "add", "origin", &s(&bare)]).unwrap();
        push(&s(&one)).unwrap();
        let st = status(&s(&one)).unwrap().unwrap();
        assert!(st.has_remote);
        assert!(st.upstream.is_some());
        assert_eq!(st.ahead, 0);

        // A second clone pushes a change; the first one pulls it.
        git(&s(&base), &["clone", "-q", &s(&bare), "two"]).unwrap();
        configure(&s(&two));
        std::fs::write(two.join("b.txt"), "due\n").unwrap();
        commit(&s(&two), &["b.txt".into()], "secondo").unwrap();
        assert_eq!(status(&s(&two)).unwrap().unwrap().ahead, 1);
        push(&s(&two)).unwrap();
        pull(&s(&one)).unwrap();
        // core.autocrlf may turn the line ending into CRLF on checkout.
        assert_eq!(std::fs::read_to_string(one.join("b.txt")).unwrap().trim_end(), "due");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn logs_creates_and_switches_branches() {
        let base = std::env::temp_dir().join(format!("text-editor-branch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("repo");
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.to_string_lossy().into_owned();
        init(&root).unwrap();
        configure(&root);
        assert!(log(&root).unwrap().is_empty());
        std::fs::write(dir.join("a.txt"), "uno\n").unwrap();
        commit(&root, &["a.txt".into()], "primo").unwrap();
        let main = status(&root).unwrap().unwrap().branch;
        let first = log(&root).unwrap()[0].hash.clone();

        create_branch(&root, "lavoro", None).unwrap();
        std::fs::write(dir.join("a.txt"), "due\n").unwrap();
        commit(&root, &["a.txt".into()], "secondo").unwrap();
        switch(&root, &main, false).unwrap();
        std::fs::write(dir.join("b.txt"), "b\n").unwrap();
        commit(&root, &["b.txt".into()], "terzo").unwrap();
        git(&root, &["merge", "--no-edit", "-q", "lavoro"]).unwrap();

        let commits = log(&root).unwrap();
        assert_eq!(commits.len(), 4);
        assert_eq!(commits[0].parents.len(), 2);
        assert!(commits[0].refs.iter().any(|r| r == &format!("HEAD -> refs/heads/{main}")));
        assert!(commits[3].parents.is_empty());
        let list = branches(&root).unwrap();
        assert!(list.iter().any(|b| b.name == main && b.current && !b.remote));
        assert!(list.iter().any(|b| b.name == "lavoro" && !b.current));

        // A change that the other branch would overwrite blocks the switch.
        create_branch(&root, "vecchio", Some(&first)).unwrap();
        std::fs::write(dir.join("a.txt"), "locale\n").unwrap();
        assert!(switch(&root, &main, false).is_err());
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "locale\n");

        for bad in ["-x", "--force", "a b", "a..b", ""] {
            assert!(create_branch(&root, bad, None).is_err(), "{bad:?}");
            assert!(switch(&root, bad, false).is_err(), "{bad:?}");
        }
        assert!(create_branch(&root, "altro", Some("--force")).is_err());

        // A remote branch becomes a local one that tracks it; the second time it is reused.
        git(&root, &["checkout", "-q", "--", "a.txt"]).unwrap();
        git(&s_path(&base), &["clone", "-q", &root, "copia"]).unwrap();
        let copy = s_path(&base.join("copia"));
        assert!(branches(&copy).unwrap().iter().any(|b| b.name == "origin/lavoro" && b.remote));
        switch(&copy, "origin/lavoro", true).unwrap();
        assert_eq!(status(&copy).unwrap().unwrap().branch, "lavoro");
        // The clone starts on "vecchio": the other branches exist only on the remote.
        switch(&copy, &format!("origin/{main}"), true).unwrap();
        switch(&copy, "origin/lavoro", true).unwrap();
        assert_eq!(status(&copy).unwrap().unwrap().branch, "lavoro");

        let _ = std::fs::remove_dir_all(&base);
    }

    fn s_path(p: &Path) -> String {
        p.to_string_lossy().into_owned()
    }

    #[test]
    fn names_the_cloned_folder() {
        for (url, name) in [
            ("https://example.test/user/repo.git", "repo"),
            ("https://example.test/user/repo/", "repo"),
            ("git@example.test:user/repo.git", "repo"),
            ("git@example.test:repo", "repo"),
            (r"C:\code\repo", "repo"),
            (r"C:\code\repo\.git", "repo"),
        ] {
            assert_eq!(clone_name(url).unwrap(), name, "{url}");
        }
        for url in ["", "https://example.test/..", "/", "x/a?b"] {
            assert!(clone_name(url).is_err(), "{url:?}");
        }
    }

    #[test]
    fn clones_a_local_repository() {
        let base = std::env::temp_dir().join(format!("text-editor-clone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (source, parent) = (base.join("source"), base.join("dest"));
        for d in [&source, &parent] {
            std::fs::create_dir_all(d).unwrap();
        }
        let s = |p: &Path| p.to_string_lossy().into_owned();
        init(&s(&source)).unwrap();
        configure(&s(&source));
        std::fs::write(source.join("a.txt"), "uno").unwrap();
        commit(&s(&source), &["a.txt".into()], "primo").unwrap();

        let cloned = clone(&s(&source), &s(&parent)).unwrap();
        assert!(Path::new(&cloned).join("a.txt").is_file());
        // The folder now exists: git refuses to write into it.
        assert!(clone(&s(&source), &s(&parent)).is_err());
        // Read as an address, not as an option.
        assert!(clone("--upload-pack=calc", &s(&parent)).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn status_diff_and_commit_on_a_real_repository() {
        let dir = std::env::temp_dir().join(format!("text-editor-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.to_string_lossy().into_owned();
        assert!(status(&root).unwrap().is_none());

        git(&root, &["init", "-q"]).unwrap();
        git(&root, &["config", "user.name", "Test"]).unwrap();
        git(&root, &["config", "user.email", "test@example.test"]).unwrap();
        git(&root, &["config", "commit.gpgsign", "false"]).unwrap();
        std::fs::write(dir.join("a.txt"), "ciao\n").unwrap();
        std::fs::write(dir.join("b.txt"), "altro\n").unwrap();

        assert_eq!(status(&root).unwrap().unwrap().changes.len(), 2);
        assert_eq!(diff(&root, "a.txt", true).unwrap(), "+ciao\n");

        commit(&root, &["a.txt".into()], "primo").unwrap();
        let left = status(&root).unwrap().unwrap().changes;
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].path, "b.txt");

        std::fs::write(dir.join("a.txt"), "nuovo\n").unwrap();
        assert!(diff(&root, "a.txt", false).unwrap().contains("+nuovo"));
        assert_eq!(head_file(&root, "a.txt").unwrap().as_deref(), Some("ciao\n"));
        assert_eq!(head_file(&root, "b.txt").unwrap(), None);

        git(&root, &["mv", "a.txt", "c.txt"]).unwrap();
        commit(&root, &["c.txt".into(), "a.txt".into()], "rinomina").unwrap();
        assert_eq!(status(&root).unwrap().unwrap().changes.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
