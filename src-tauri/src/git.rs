//! Git operations through the `git` command installed on the system.
use serde::Serialize;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

#[derive(Serialize, Debug, PartialEq)]
pub struct Change {
    /// Path relative to the repository root.
    pub(crate) path: String,
    /// Previous path, only for renames and copies.
    pub(crate) orig_path: Option<String>,
    /// Two-letter porcelain code, for example " M" or "??".
    pub(crate) code: String,
}

/// The page of the remote repository.
#[derive(Serialize, Debug, PartialEq)]
pub struct Web {
    /// Owner and name, for example "octocat/hello".
    label: String,
    url: String,
}

/// Turns a remote address into its web page. The address comes from the
/// repository's config: only a plain HTTPS URL is built, without credentials.
/// Local folders and other transports have no page.
fn web_page(remote: &str) -> Option<Web> {
    let remote = remote.trim();
    let (host, path) = if let Some((scheme, rest)) = remote.split_once("://") {
        if !["https", "http", "ssh", "git"].contains(&scheme) {
            return None;
        }
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit('@').next()?;
        // The port of SSH is not the one of the web server.
        let host = if scheme.starts_with("http") {
            host
        } else {
            host.split(':').next()?
        };
        (host, path)
    } else {
        // The short SSH form: git@host:owner/repo.
        let (authority, path) = remote.split_once(':')?;
        (authority.split_once('@')?.1, path)
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let plain = |text: &str, extra: &str| {
        !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
    };
    if !plain(host, ".-:") || !plain(path, "._-~/") || !path.contains('/') {
        return None;
    }
    Some(Web {
        label: path.to_string(),
        url: format!("https://{host}/{path}"),
    })
}

/// The page of the remote the branch tracks, else of `origin`, else of the first one.
fn remote_page(root: &str, upstream: Option<&str>, remotes: &str) -> Option<Web> {
    let names: Vec<&str> = remotes.lines().map(str::trim).filter(|r| !r.is_empty()).collect();
    let name = names
        .iter()
        .find(|n| upstream.and_then(|u| u.strip_prefix(**n)).is_some_and(|rest| rest.starts_with('/')))
        .or_else(|| names.iter().find(|n| **n == "origin"))
        .or_else(|| names.first())?;
    web_page(&git(root, &["remote", "get-url", name]).ok()?)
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
    /// False in a repository with no commit yet: there is nothing to push.
    has_commits: bool,
    web: Option<Web>,
    /// What Git has left half way, often for a conflict.
    pub(crate) operation: Option<Operation>,
    pub(crate) changes: Vec<Change>,
}

/// A Git command that waits for the user, to be finished or cancelled.
#[derive(Serialize, Debug, PartialEq, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
pub enum Operation {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

impl Operation {
    fn command(self) -> &'static str {
        match self {
            Operation::Merge => "merge",
            Operation::Rebase => "rebase",
            Operation::CherryPick => "cherry-pick",
            Operation::Revert => "revert",
        }
    }

    /// Reads it from the files Git keeps in its folder.
    fn of(git_dir: &Path) -> Option<Self> {
        let has = |name: &str| git_dir.join(name).exists();
        // A rebase has the other files too, while it stops on a commit.
        if has("rebase-merge") || has("rebase-apply") {
            Some(Operation::Rebase)
        } else if has("MERGE_HEAD") {
            Some(Operation::Merge)
        } else if has("CHERRY_PICK_HEAD") {
            Some(Operation::CherryPick)
        } else if has("REVERT_HEAD") {
            Some(Operation::Revert)
        } else {
            None
        }
    }
}

fn operation(root: &str) -> Result<Option<Operation>, String> {
    Ok(Operation::of(Path::new(git(root, &["rev-parse", "--absolute-git-dir"])?.trim())))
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

const CANCELLED: &str = "Operazione interrotta.";

/// CREATE_NO_WINDOW: no console window flashes in the release build.
const NO_WINDOW: u32 = 0x0800_0000;

/// An operation the user can stop: all the commands it runs, one after the other.
struct Job {
    dir: String,
    cancelled: AtomicBool,
}

static JOBS: Mutex<Vec<Arc<Job>>> = Mutex::new(Vec::new());

thread_local! {
    /// The operation this thread is running, if it can be stopped.
    static JOB: RefCell<Option<Arc<Job>>> = const { RefCell::new(None) };
    /// Whether the commands of this thread run without the hooks of the repository.
    static NO_HOOKS: Cell<bool> = const { Cell::new(false) };
}

/// Runs some work whose Git commands start no hook.
pub(crate) fn without_hooks<T>(work: impl FnOnce() -> T) -> T {
    NO_HOOKS.set(true);
    let result = work();
    NO_HOOKS.set(false);
    result
}

/// Whether the repository of a folder has one of these hooks.
pub(crate) fn has_hook(dir: &str, names: &[&str]) -> bool {
    // Hooks start from the root of the repository, and so does a relative `core.hooksPath`.
    let Ok(top) = git(dir, &["rev-parse", "--show-toplevel"]) else { return false };
    let top = top.trim();
    names.iter().any(|name| {
        git(top, &["rev-parse", "--git-path", &format!("hooks/{name}")])
            .is_ok_and(|path| Path::new(top).join(path.trim()).is_file())
    })
}

/// Runs an operation that `cancel` can stop, with the same `dir`.
fn cancellable<T>(dir: &str, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let job = Arc::new(Job { dir: dir.to_string(), cancelled: AtomicBool::new(false) });
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).push(job.clone());
    JOB.set(Some(job.clone()));
    let result = work();
    JOB.set(None);
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).retain(|j| !Arc::ptr_eq(j, &job));
    result
}

/// Stops the operations running in a folder.
fn cancel(dir: &str) {
    for job in JOBS.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|j| j.dir == dir) {
        job.cancelled.store(true, Ordering::Relaxed);
    }
}

fn cancelled() -> bool {
    JOB.with_borrow(|job| job.as_ref().is_some_and(|j| j.cancelled.load(Ordering::Relaxed)))
}

/// The longest a command may take. One that only reads is quick; the others can wait for the
/// network, for a hook or for the user to sign in. A clone has no limit: it can be stopped.
fn limit(args: &[&str]) -> Option<Duration> {
    let minutes = match args.first().copied().unwrap_or_default() {
        "clone" => return None,
        "branch" | "cat-file" | "check-ref-format" | "config" | "diff" | "diff-tree" | "for-each-ref"
        | "log" | "ls-files" | "ls-tree" | "merge-base" | "rev-list" | "remote" | "rev-parse" | "show" | "status" => 2,
        _ => 30,
    };
    Some(Duration::from_secs(minutes * 60))
}

/// A Windows job: it holds a program and all those it starts. The shell of the hooks breaks
/// the chain of parents that `taskkill` follows, but nothing leaves the job.
/// Closing it stops nothing: what Git leaves working on purpose goes on.
#[cfg(windows)]
struct Family(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Family {
    fn of(child: &Child) -> Option<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
        // SAFETY: both pointers may be null; `child` keeps its handle open during the call.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return None;
            }
            let family = Self(job);
            (AssignProcessToJobObject(job, child.as_raw_handle()) != 0).then_some(family)
        }
    }

    fn stop(&self) {
        // SAFETY: the handle is open until `drop`.
        unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0, 1) };
    }
}

#[cfg(windows)]
impl Drop for Family {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and closed only here.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

/// Stops a program and those it started: a hook, `ssh`, the window that asks to sign in.
fn stop(child: &mut Child, #[cfg(windows)] family: Option<&Family>) {
    // First by parent, for what may have started before the program entered the job.
    let mut kill = Command::new("taskkill");
    kill.args(["/T", "/F", "/PID", &child.id().to_string()]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        kill.creation_flags(NO_WINDOW);
    }
    let _ = kill.output();
    #[cfg(windows)]
    if let Some(family) = family {
        family.stop();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Runs a program to its end, unless the user stops it or it takes longer than `limit`.
/// `failed` turns an error of the start into a text.
fn collect(
    mut cmd: Command,
    input: Option<&[u8]>,
    limit: Option<Duration>,
    failed: impl Fn(std::io::Error) -> String,
) -> Result<Output, String> {
    // The commands left of a stopped operation do not start.
    if cancelled() {
        return Err(CANCELLED.into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(NO_WINDOW);
    }
    let mut child = cmd
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(&failed)?;
    #[cfg(windows)]
    let family = Family::of(&child);
    let halt = |child: &mut Child| {
        stop(
            child,
            #[cfg(windows)]
            family.as_ref(),
        );
    };
    // Threads of their own for the pipes: a full one would block the program.
    if let (Some(mut stdin), Some(input)) = (child.stdin.take(), input) {
        let input = input.to_vec();
        std::thread::spawn(move || stdin.write_all(&input));
    }
    let (sender, texts) = mpsc::channel();
    let pipes: [(bool, Option<Box<dyn Read + Send>>); 2] = [
        (false, child.stdout.take().map(|p| Box::new(p) as _)),
        (true, child.stderr.take().map(|p| Box::new(p) as _)),
    ];
    for (is_error, pipe) in pipes {
        let sender = sender.clone();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let read = pipe.map_or(Ok(0), |mut p| p.read_to_end(&mut bytes));
            let _ = sender.send((is_error, read.map(|_| bytes)));
        });
    }
    let start = Instant::now();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut open = 2;
    while open > 0 {
        match texts.recv_timeout(Duration::from_millis(100)) {
            Ok((is_error, bytes)) => {
                open -= 1;
                let bytes = bytes.map_err(&failed)?;
                if is_error { stderr = bytes } else { stdout = bytes }
            }
            Err(_) if cancelled() => {
                halt(&mut child);
                return Err(CANCELLED.into());
            }
            Err(_) => {
                if let Some(limit) = limit.filter(|limit| start.elapsed() > *limit) {
                    halt(&mut child);
                    let minutes = limit.as_secs() / 60;
                    return Err(format!("Git non ha finito in {minutes} minuti: operazione interrotta."));
                }
            }
        }
    }
    let status = child.wait().map_err(&failed)?;
    Ok(Output { status, stdout, stderr })
}

/// Whether the user has chosen how Git starts `ssh`, or a window that asks for its passwords.
fn own_ssh(dir: &str) -> bool {
    ["GIT_SSH_COMMAND", "GIT_SSH", "SSH_ASKPASS"].iter().any(|name| std::env::var_os(name).is_some())
        || git(dir, &["config", "--get", "core.sshCommand"]).is_ok()
}

/// Runs a command that uses the network. `ssh` has no window here to ask whether to trust a
/// server, or for the password of a key: it must fail at once instead of waiting.
fn online(dir: &str, args: &[&str]) -> Result<(), String> {
    let quiet = [("GIT_SSH_COMMAND", "ssh -oBatchMode=yes")];
    let env: &[(&str, &str)] = if own_ssh(dir) { &[] } else { &quiet };
    git_with(dir, args, env, None).map(drop).map_err(explain_ssh)
}

fn explain_ssh(error: String) -> String {
    if error.contains("Host key verification failed") || error.contains("Permission denied (publickey") {
        format!("SSH non è riuscito a collegarsi. Prova una volta lo stesso comando nel terminale: lì può chiederti di accettare il server o la password della chiave.\n\n{error}")
    } else {
        error
    }
}

fn git(dir: &str, args: &[&str]) -> Result<String, String> {
    git_with(dir, args, &[], None).map(|out| String::from_utf8_lossy(&out).into_owned())
}

/// Runs git with extra environment variables and text for its standard input.
/// Returns the raw output: a patch must keep its line endings.
fn git_with(
    dir: &str,
    args: &[&str],
    env: &[(&str, &str)],
    input: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir)
        // Nobody can answer a terminal prompt: fail at once instead of waiting.
        // The Git Credential Manager window still works.
        .env("GIT_TERMINAL_PROMPT", "0")
        // Reading the status must not write in `.git`: the watcher of the folder would see a
        // change, and ask for the status again without end.
        .env("GIT_OPTIONAL_LOCKS", "0")
        // An untrusted repository must not run programs through its own config.
        .args(["-c", "core.fsmonitor=false", "-c", "log.showSignature=false", "--literal-pathspecs"])
        // Plain files called HEAD, config, objects and refs must not pass for a repository.
        .args(["-c", "safe.bareRepository=explicit"]);
    if NO_HOOKS.get() {
        cmd.args(["-c", "core.hooksPath=/dev/null"]);
    }
    cmd.args(args);
    for (name, value) in env {
        cmd.env(name, value);
    }
    let out = collect(cmd, input, limit(args), |e| format!("Impossibile eseguire git: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let msg = if err.trim().is_empty() {
            String::from_utf8_lossy(&out.stdout)
        } else {
            err
        };
        return Err(msg.trim().to_string());
    }
    Ok(out.stdout)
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
    // The error below is read here: it must be in English, whatever the language of Git.
    let english = [("LANGUAGE", "en")];
    let place = git_with(dir, &["rev-parse", "--show-toplevel", "--absolute-git-dir"], &english, None);
    let (root, git_dir) = match place {
        Ok(out) => {
            let out = String::from_utf8_lossy(&out);
            let (root, git_dir) = out.trim().split_once('\n').ok_or("Risposta di git non valida.")?;
            (root.trim().to_string(), git_dir.trim().to_string())
        }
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
    let remotes = git(&root, &["remote"])?;
    let has_remote = !remotes.trim().is_empty();
    let web = remote_page(&root, branch.upstream.as_deref(), &remotes);
    Ok(Some(Status {
        root,
        branch: branch.name,
        upstream: branch.upstream,
        ahead: branch.ahead,
        behind: branch.behind,
        has_remote,
        has_commits: !raw.starts_with("## No commits yet"),
        web,
        operation: Operation::of(Path::new(&git_dir)),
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

/// A stored file, read with the same encodings as the editor.
fn blob_text(root: &str, spec: &str) -> Result<Option<String>, String> {
    let bytes = git_with(root, &["show", spec], &[], None)?;
    let (text, _) = crate::encoding::decode(&bytes).map_err(|_| "File binario: nessun confronto.")?;
    Ok(Some(text))
}

/// The text of a file at HEAD; `None` when HEAD has no such file (new file, no commit yet).
pub(crate) fn head_file(root: &str, path: &str) -> Result<Option<String>, String> {
    file_at(root, "HEAD", path)
}

/// The text of a file in a commit; `None` when the commit has no such file.
fn file_at(root: &str, commit: &str, path: &str) -> Result<Option<String>, String> {
    let spec = format!("{commit}:{path}");
    if git(root, &["cat-file", "-e", &spec]).is_err() {
        return Ok(None);
    }
    blob_text(root, &spec)
}

/// The two-letter status code of a path, `None` when it has no change.
fn path_code(root: &str, path: &str) -> Result<Option<String>, String> {
    let raw = git(
        root,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all", "--", path],
    )?;
    Ok(raw.split('\0').next().and_then(|f| f.get(..2)).map(str::to_string))
}

/// The text of a file in the index; `None` when the index has no such file.
pub(crate) fn index_file(root: &str, path: &str) -> Result<Option<String>, String> {
    let spec = format!(":{path}");
    if git(root, &["cat-file", "-e", &spec]).is_err() {
        return Ok(None);
    }
    blob_text(root, &spec)
}

/// Runs git on a list of files. The list goes through the standard input: on the command
/// line a few hundred long paths pass the limit of Windows.
fn git_paths(root: &str, args: &[&str], paths: &[&str]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let args = [args, &["--pathspec-from-file=-", "--pathspec-file-nul"]].concat();
    git_with(root, &args, &[], Some(paths.join("\0").as_bytes()))?;
    Ok(())
}

/// The files in the index.
fn tracked(root: &str) -> Result<HashSet<String>, String> {
    let raw = git(root, &["ls-files", "-z"])?;
    Ok(raw.split('\0').filter(|p| !p.is_empty()).map(str::to_string).collect())
}

/// The files with a merge conflict.
fn conflicted(root: &str) -> Result<HashSet<String>, String> {
    // Each entry is "mode hash stage<TAB>path".
    let raw = git(root, &["ls-files", "--unmerged", "-z"])?;
    Ok(raw.split('\0').filter_map(|e| e.split_once('\t')).map(|(_, p)| p.to_string()).collect())
}

/// Whether the text still has the lines Git writes around a conflict.
fn has_marks(file: &Path) -> bool {
    let bytes = std::fs::read(file).unwrap_or_default();
    let line = |mark: &[u8]| bytes.split(|b| *b == b'\n').any(|l| l.starts_with(mark));
    line(b"<<<<<<< ") && line(b">>>>>>> ")
}

/// Puts whole files in the index: their lines, a deletion or a new file.
pub(crate) fn has_conflicts(root: &str) -> Result<bool, String> {
    Ok(!conflicted(root)?.is_empty())
}

/// A file in conflict goes in only without the marks of Git: a commit would keep them.
pub(crate) fn stage_paths(root: &str, paths: &[String]) -> Result<(), String> {
    let conflicted = conflicted(root)?;
    let marked = |p: &&String| conflicted.contains(*p) && has_marks(&Path::new(root).join(p));
    if let Some(name) = paths.iter().find(marked) {
        return Err(format!(
            "{name} ha ancora i segni del conflitto (<<<<<<<). Aprilo e scegli cosa tenere."
        ));
    }
    let (mut addable, missing): (Vec<&str>, Vec<&str>) =
        paths.iter().map(String::as_str).partition(|p| Path::new(root).join(p).exists());
    // A rename's old path no longer exists on disk or in the index, so `add` must skip it.
    if !missing.is_empty() {
        let tracked = tracked(root)?;
        addable.extend(missing.into_iter().filter(|p| tracked.contains(*p)));
    }
    git_paths(root, &["add", "-A"], &addable)
}

/// Takes files out of the index; their changes stay in the working copy.
pub(crate) fn unstage_paths(root: &str, paths: &[String]) -> Result<(), String> {
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    if has_head(root) {
        git_paths(root, &["reset", "-q", "HEAD"], &paths)
    } else {
        git_paths(root, &["rm", "-r", "-q", "--cached", "--ignore-unmatch"], &paths)
    }
}

/// Commits what is in the index.
pub(crate) fn commit(root: &str, message: &str) -> Result<(), String> {
    if message.trim().is_empty() {
        return Err("Scrivi un messaggio di commit.".into());
    }
    // `--quiet` fails when the index differs from HEAD.
    if git(root, &["diff", "--cached", "--quiet"]).is_ok() {
        return Err("Metti in stage almeno un file.".into());
    }
    git(root, &["commit", "-m", message])?;
    Ok(())
}

/// A hunk of `git diff -U0`: the old lines, then the new ones.
struct Hunk {
    old_start: usize,
    old_lines: Vec<Vec<u8>>,
    new_start: usize,
    new_lines: Vec<Vec<u8>>,
    /// The old and new text of the last line has no final newline.
    old_no_eol: bool,
    new_no_eol: bool,
}

/// Splits a zero-context diff into its header and hunks.
fn parse_hunks(diff: &[u8]) -> (Vec<u8>, Vec<Hunk>) {
    let mut header = Vec::new();
    let mut hunks: Vec<Hunk> = Vec::new();
    for line in diff.split_inclusive(|&b| b == b'\n') {
        if let Some(rest) = line.strip_prefix(b"@@ -") {
            let text = String::from_utf8_lossy(rest);
            let field = |part: &str| -> (usize, usize) {
                let part = part.trim_start_matches(['-', '+']);
                match part.split_once(',') {
                    Some((a, b)) => (a.parse().unwrap_or(0), b.parse().unwrap_or(0)),
                    None => (part.parse().unwrap_or(0), 1),
                }
            };
            let mut parts = text.split_whitespace();
            let (old_start, _) = field(parts.next().unwrap_or("0"));
            let (new_start, _) = field(parts.next().unwrap_or("0"));
            hunks.push(Hunk {
                old_start,
                old_lines: Vec::new(),
                new_start,
                new_lines: Vec::new(),
                old_no_eol: false,
                new_no_eol: false,
            });
        } else if let Some(hunk) = hunks.last_mut() {
            match line.first() {
                Some(b'-') => hunk.old_lines.push(line[1..].to_vec()),
                Some(b'+') => hunk.new_lines.push(line[1..].to_vec()),
                Some(b'\\') => {
                    // "\ No newline at end of file" belongs to the line before it.
                    if hunk.new_lines.is_empty() {
                        hunk.old_no_eol = true;
                    } else {
                        hunk.new_no_eol = true;
                    }
                }
                _ => {}
            }
        } else {
            header.extend_from_slice(line);
        }
    }
    (header, hunks)
}

/// Builds the patch that stages the chosen lines. `ranges` are 1-based line numbers of the
/// working copy, both ends included. A hunk goes in when a range touches one of its new
/// lines: its removed lines all go in, and so do the chosen new lines, not the others.
/// A hunk that only removes lines goes in when a range holds the lines on both sides of it.
fn build_patch(header: &[u8], hunks: &[Hunk], ranges: &[(usize, usize)]) -> Option<Vec<u8>> {
    let chosen = |line: usize| ranges.iter().any(|&(from, to)| from <= line && line <= to);
    let mut body = Vec::new();
    let mut shift: isize = 0;
    for hunk in hunks {
        let count = hunk.new_lines.len();
        // Index of the new lines taken, as positions inside the hunk.
        let taken: Vec<usize> = if count == 0 {
            let before = hunk.new_start;
            if ranges.iter().any(|&(from, to)| (from <= before || before == 0) && to > before) {
                Vec::new()
            } else {
                continue;
            }
        } else {
            let found: Vec<usize> = (0..count).filter(|i| chosen(hunk.new_start + i)).collect();
            if found.is_empty() {
                continue;
            }
            found
        };
        let old_count = hunk.old_lines.len();
        let new_count = taken.len();
        if old_count == 0 && new_count == 0 {
            continue;
        }
        // Where the hunk lands: lines before a pure insertion, the first line otherwise.
        let new_begin = if old_count == 0 {
            hunk.old_start as isize + shift + 1
        } else if new_count == 0 {
            hunk.old_start as isize + shift - 1
        } else {
            hunk.old_start as isize + shift
        };
        let old_part = if old_count == 0 {
            format!("{},0", hunk.old_start)
        } else {
            format!("{},{}", hunk.old_start, old_count)
        };
        let new_part = if new_count == 0 {
            format!("{},0", new_begin.max(0))
        } else {
            format!("{},{}", new_begin.max(1), new_count)
        };
        body.extend_from_slice(format!("@@ -{old_part} +{new_part} @@\n").as_bytes());
        for (i, line) in hunk.old_lines.iter().enumerate() {
            body.push(b'-');
            body.extend_from_slice(line);
            if i + 1 == old_count && hunk.old_no_eol {
                body.extend_from_slice(b"\\ No newline at end of file\n");
            }
        }
        for (n, &i) in taken.iter().enumerate() {
            body.push(b'+');
            body.extend_from_slice(&hunk.new_lines[i]);
            // The missing newline belongs to the last line of the file only.
            if i + 1 == count && n + 1 == new_count && hunk.new_no_eol {
                body.extend_from_slice(b"\\ No newline at end of file\n");
            }
        }
        shift += new_count as isize - old_count as isize;
    }
    if body.is_empty() {
        return None;
    }
    let mut patch = header.to_vec();
    patch.extend(body);
    Some(patch)
}

/// Stages some lines of the working copy of a file. `ranges` are 1-based line numbers.
/// Returns the new status code of the file.
pub(crate) fn stage_lines(
    root: &str,
    path: &str,
    ranges: &[(usize, usize)],
) -> Result<Option<String>, String> {
    if ranges.is_empty() {
        return Err("Seleziona almeno una riga.".into());
    }
    // Git compares UTF-16 as binary: nothing must enter the index on the way to fail.
    let bytes = std::fs::read(Path::new(root).join(path)).unwrap_or_default();
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return Err("File UTF-16: si può mettere in stage solo per intero.".into());
    }
    let tracked = git(root, &["ls-files", "--error-unmatch", "--", path]).is_ok();
    if !tracked {
        // The file enters the index empty, so its lines can be staged one by one.
        git(root, &["add", "-N", "--", path])?;
    }
    let diff = git_with(
        root,
        &["diff", "--no-ext-diff", "--no-textconv", "--no-color", "-U0", "--", path],
        &[],
        None,
    )?;
    if diff.contains(&0) {
        return Err("File binario: si può mettere in stage solo per intero.".into());
    }
    let (header, hunks) = parse_hunks(&diff);
    let Some(patch) = build_patch(&header, &hunks, ranges) else {
        return Err("La selezione non contiene modifiche.".into());
    };
    git_with(
        root,
        &["apply", "--cached", "--unidiff-zero", "--whitespace=nowarn", "-"],
        &[],
        Some(&patch),
    )?;
    path_code(root, path)
}

/// Builds the patch that, applied backwards, puts back the old text of the chosen lines.
/// The new side of the patch is the working copy, the old side the file after the revert.
fn build_revert_patch(header: &[u8], hunks: &[Hunk], ranges: &[(usize, usize)]) -> Option<Vec<u8>> {
    let chosen = |line: usize| ranges.iter().any(|&(from, to)| from <= line && line <= to);
    let mut body = Vec::new();
    let mut shift: isize = 0;
    for hunk in hunks {
        let count = hunk.new_lines.len();
        let old_count = hunk.old_lines.len();
        let (first, taken) = if count == 0 {
            // Only removed lines: chosen with the lines on both sides of the gap.
            let before = hunk.new_start;
            if ranges.iter().any(|&(from, to)| (from <= before || before == 0) && to > before) {
                (before + 1, 0..0)
            } else {
                continue;
            }
        } else {
            let picked: Vec<usize> = (0..count).filter(|i| chosen(hunk.new_start + i)).collect();
            let (Some(&low), Some(&high)) = (picked.first(), picked.last()) else {
                continue;
            };
            (hunk.new_start + low, low..high + 1)
        };
        let new_count = taken.len();
        let result_first = (first as isize + shift).max(1) as usize;
        let minus = if old_count > 0 {
            format!("{result_first},{old_count}")
        } else {
            format!("{},0", result_first - 1)
        };
        let plus = if new_count > 0 {
            format!("{first},{new_count}")
        } else {
            format!("{},0", first - 1)
        };
        body.extend_from_slice(format!("@@ -{minus} +{plus} @@\n").as_bytes());
        for (i, line) in hunk.old_lines.iter().enumerate() {
            body.push(b'-');
            body.extend_from_slice(line);
            if i + 1 == old_count && hunk.old_no_eol {
                body.extend_from_slice(b"\\ No newline at end of file\n");
            }
        }
        for i in taken.clone() {
            body.push(b'+');
            body.extend_from_slice(&hunk.new_lines[i]);
            if i + 1 == count && hunk.new_no_eol {
                body.extend_from_slice(b"\\ No newline at end of file\n");
            }
        }
        shift += old_count as isize - new_count as isize;
    }
    if body.is_empty() {
        return None;
    }
    let mut patch = header.to_vec();
    patch.extend(body);
    Some(patch)
}

/// Throws away the changes of some lines of the working copy that are not in the index yet.
/// `ranges` are 1-based line numbers, ends included.
pub(crate) fn revert_lines(root: &str, path: &str, ranges: &[(usize, usize)]) -> Result<(), String> {
    if ranges.is_empty() {
        return Err("Seleziona almeno una riga.".into());
    }
    if git(root, &["ls-files", "--error-unmatch", "--", path]).is_err() {
        return Err("File non tracciato: ripristina il file intero.".into());
    }
    let diff = git_with(
        root,
        &["diff", "--no-ext-diff", "--no-textconv", "--no-color", "-U0", "--", path],
        &[],
        None,
    )?;
    if diff.contains(&0) {
        return Err("File binario: si può ripristinare solo per intero.".into());
    }
    let (header, hunks) = parse_hunks(&diff);
    let Some(patch) = build_revert_patch(&header, &hunks, ranges) else {
        return Err("La selezione non contiene modifiche da ripristinare (quelle in stage restano).".into());
    };
    git_with(
        root,
        &["apply", "-R", "--unidiff-zero", "--whitespace=nowarn", "-"],
        &[],
        Some(&patch),
    )?;
    Ok(())
}

/// Takes some lines out of the index: the changes of the index against HEAD that fall in
/// `ranges` (1-based line numbers of the index) go back to the text of HEAD.
pub(crate) fn unstage_lines(root: &str, path: &str, ranges: &[(usize, usize)]) -> Result<(), String> {
    if ranges.is_empty() {
        return Err("Seleziona almeno una riga.".into());
    }
    let diff = git_with(
        root,
        &["diff", "--cached", "--no-ext-diff", "--no-textconv", "--no-color", "-U0", "--", path],
        &[],
        None,
    )?;
    if diff.contains(&0) {
        return Err("File binario: si può togliere dallo stage solo per intero.".into());
    }
    let (header, hunks) = parse_hunks(&diff);
    let Some(patch) = build_revert_patch(&header, &hunks, ranges) else {
        return Err("La selezione non contiene modifiche in stage.".into());
    };
    git_with(
        root,
        &["apply", "--cached", "-R", "--unidiff-zero", "--whitespace=nowarn", "-"],
        &[],
        Some(&patch),
    )?;
    Ok(())
}

/// Throws away the changes in the working copy of some files: a tracked file goes back to what
/// the index has (what is in the stage stays), a new file goes to `remove`.
/// Everything is checked first: with a file in conflict nothing changes.
pub(crate) fn discard_paths(
    root: &str,
    paths: &[String],
    remove: impl Fn(&[PathBuf]) -> Result<(), String>,
) -> Result<(), String> {
    for name in paths {
        let relative = Path::new(name);
        if name.is_empty()
            || relative.is_absolute()
            || relative.components().any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err("Percorso non valido.".into());
        }
    }
    let conflicted = conflicted(root)?;
    if let Some(name) = paths.iter().find(|p| conflicted.contains(*p)) {
        return Err(format!("{name} è in conflitto: risolvilo prima di scartare le modifiche."));
    }
    let tracked = tracked(root)?;
    let (old, new): (Vec<&str>, Vec<&str>) =
        paths.iter().map(String::as_str).partition(|p| tracked.contains(*p));
    git_paths(root, &["restore", "--worktree"], &old)?;
    let new: Vec<PathBuf> =
        new.iter().map(|p| Path::new(root).join(p)).filter(|p| p.is_file()).collect();
    if new.is_empty() { Ok(()) } else { remove(&new) }
}

fn init(dir: &str) -> Result<(), String> {
    git(dir, &["init", "-q"])?;
    Ok(())
}

pub(crate) fn push(root: &str) -> Result<(), String> {
    let has_upstream = git(root, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"]).is_ok();
    if has_upstream {
        return online(root, &["push"]);
    }
    let remotes = git(root, &["remote"])?;
    let remotes: Vec<&str> = remotes.lines().map(str::trim).filter(|r| !r.is_empty()).collect();
    let remote = match remotes.as_slice() {
        [] => return Err("Nessun remote configurato. Aggiungilo con `git remote add origin <url>`.".into()),
        [only] => *only,
        _ if remotes.contains(&"origin") => "origin",
        _ => return Err("Più remote e nessun branch remoto collegato: esegui il primo push dal terminale.".into()),
    };
    // First push of this branch: create it on the remote and track it.
    online(root, &["push", "-u", remote, "HEAD"])
}

/// A name GitHub accepts. It cannot start with "-", which `gh` would read as an option.
fn valid_repo_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('-')
        && name != "."
        && name != ".."
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// Runs the GitHub CLI in a folder, with no prompt and no console window.
fn gh(dir: &str, args: &[&str]) -> Result<(), String> {
    let mut cmd = Command::new("gh");
    cmd.current_dir(dir)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(args);
    let out = collect(cmd, None, limit(args), |e| match e.kind() {
        std::io::ErrorKind::NotFound => {
            "Serve GitHub CLI: installala da https://cli.github.com, poi riavvia l'editor.".to_string()
        }
        _ => format!("Impossibile eseguire gh: {e}"),
    })?;
    if out.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
}

/// Creates a repository on GitHub from a local one without remotes, adds it as
/// `origin` and pushes the current branch.
fn publish(root: &str, name: &str, private: bool) -> Result<(), String> {
    if !valid_repo_name(name) {
        return Err("Nome non valido: usa lettere, numeri, punto, trattino e trattino basso.".into());
    }
    if git(root, &["rev-parse", "--verify", "-q", "HEAD"]).is_err() {
        return Err("Fai il primo commit prima di pubblicare.".into());
    }
    if !git(root, &["remote"])?.trim().is_empty() {
        return Err("Il repository ha già un remote: usa Push.".into());
    }
    gh(root, &["auth", "status", "--hostname", "github.com"]).map_err(|e| {
        if e.starts_with("Serve GitHub CLI") {
            e
        } else {
            format!("Accedi a GitHub: esegui `gh auth login` nel terminale, poi riprova.\n\n{e}")
        }
    })?;
    let visibility = if private { "--private" } else { "--public" };
    gh(
        root,
        &["repo", "create", name, visibility, "--source", ".", "--remote", "origin", "--push"],
    )
    .map_err(|e| {
        if e == CANCELLED {
            format!("{e} Il repository potrebbe essere già su GitHub: controlla prima di riprovare.")
        } else {
            e
        }
    })
}

pub(crate) fn pull(root: &str) -> Result<(), String> {
    // A merge commit takes the default message instead of opening an editor.
    let mut args = vec!["pull", "--no-edit"];
    // Without a choice in the settings Git refuses to join two branches that both moved on.
    let branch = git(root, &["branch", "--show-current"])?;
    let own = format!("branch.{}.rebase", branch.trim());
    if !["pull.rebase", "pull.ff", &own].iter().any(|k| git(root, &["config", "--get", k]).is_ok()) {
        args.push("--no-rebase");
    }
    online(root, &args).map_err(|e| with_conflicts(root, e))
}

/// The pull asked from the phone: there nobody can solve a conflict, so it leaves none.
pub(crate) fn pull_or_undo(root: &str) -> Result<(), String> {
    // What was half way before belongs to who is at the computer.
    if operation(root)?.is_some() || has_conflicts(root)? {
        return Err("C'è già un'operazione Git da concludere. Concludila nell'editor.".into());
    }
    let Err(error) = pull(root) else { return Ok(()) };
    if operation(root)?.is_none() {
        return Err(error);
    }
    abort(root)?;
    Err("Le due versioni cambiano le stesse righe: ho annullato il pull. Fallo dall'editor.".into())
}

/// Says what to do after a command stopped by a conflict, instead of the words of Git.
fn with_conflicts(root: &str, error: String) -> String {
    match conflicted(root).map(|c| c.len()) {
        Ok(1) => "C'è un file in conflitto. Risolvilo, poi concludi.".into(),
        Ok(n) if n > 1 => format!("Ci sono {n} file in conflitto. Risolvili, poi concludi."),
        _ => error,
    }
}

/// Keeps one whole version of some files in conflict, and marks them as resolved.
/// `theirs` is the version that arrives. A version that deleted the file deletes it.
pub(crate) fn resolve(root: &str, paths: &[String], theirs: bool) -> Result<(), String> {
    let (flag, wanted) = if theirs { ("--theirs", "3") } else { ("--ours", "2") };
    let raw = git(root, &["ls-files", "--unmerged", "-z"])?;
    // Each entry is "mode hash stage<TAB>path".
    let stages: Vec<(&str, &str)> = raw
        .split('\0')
        .filter_map(|e| e.split_once('\t'))
        .filter_map(|(info, path)| Some((path, info.rsplit(' ').next()?)))
        .collect();
    let known: HashSet<&str> = stages.iter().map(|(path, _)| *path).collect();
    if let Some(name) = paths.iter().find(|p| !known.contains(p.as_str())) {
        return Err(format!("{name} non è più in conflitto."));
    }
    let present: HashSet<&str> =
        stages.iter().filter(|(_, stage)| *stage == wanted).map(|(path, _)| *path).collect();
    let (keep, drop): (Vec<&str>, Vec<&str>) =
        paths.iter().map(String::as_str).partition(|p| present.contains(p));
    git_paths(root, &["checkout", "-q", flag], &keep)?;
    git_paths(root, &["add", "-A"], &keep)?;
    git_paths(root, &["rm", "-q", "-f"], &drop)
}

/// Finishes what a conflict had stopped. An empty message leaves the one of Git.
pub(crate) fn finish(root: &str, message: &str) -> Result<(), String> {
    let Some(operation) = operation(root)? else {
        return Err("Non c'è nessuna operazione da concludere.".into());
    };
    if !conflicted(root)?.is_empty() {
        return Err("Ci sono ancora file in conflitto.".into());
    }
    let message = message.trim();
    let args: Vec<&str> = match operation {
        Operation::Merge if message.is_empty() => vec!["commit", "--no-edit", "--cleanup=strip"],
        Operation::Merge => vec!["commit", "-m", message],
        Operation::Rebase => vec!["rebase", "--continue"],
        // Git refuses a commit that changes nothing, as when every file keeps the current version.
        other if git(root, &["diff", "--cached", "--quiet"]).is_ok() => {
            vec![other.command(), "--skip"]
        }
        other => vec![other.command(), "--continue"],
    };
    // Git asks for the message in an editor: this one accepts it as it is.
    git_with(root, &args, &[("GIT_EDITOR", "true")], None)
        .map(drop)
        .map_err(|e| with_conflicts(root, e))
}

/// Goes back to before the merge, the rebase, the cherry-pick or the revert.
pub(crate) fn abort(root: &str) -> Result<(), String> {
    let Some(operation) = operation(root)? else {
        return Err("Non c'è nessuna operazione da annullare.".into());
    };
    git(root, &[operation.command(), "--abort"]).map(drop)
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
        .as_chunks::<6>()
        .0
        .iter()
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

/// A commit named by its hash: anything else could be read as an option or another revision.
fn check_hash(hash: &str) -> Result<(), String> {
    if hash.is_empty() || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Commit non valido.".into());
    }
    Ok(())
}

/// The files a commit changed against `parent`, or all its files without one.
/// The code has the letter of the change first, as for a staged file.
fn commit_changes(root: &str, hash: &str, parent: Option<&str>) -> Result<Vec<Change>, String> {
    check_hash(hash)?;
    let mut args = vec!["diff-tree", "-r", "-z", "-M", "--name-status", "--no-commit-id"];
    match parent {
        Some(parent) => {
            check_hash(parent)?;
            args.extend([parent, hash]);
        }
        None => args.extend(["--root", hash]),
    }
    args.push("--");
    let raw = git(root, &args)?;
    let mut fields = raw.split('\0').filter(|f| !f.is_empty());
    let mut changes = Vec::new();
    while let Some(letter) = fields.next().and_then(|f| f.chars().next()) {
        // Unlike in `git status`, the old path of a rename comes before the new one.
        let orig_path = if matches!(letter, 'R' | 'C') { fields.next().map(str::to_string) } else { None };
        let Some(path) = fields.next() else { break };
        changes.push(Change { path: path.to_string(), orig_path, code: format!("{letter} ") });
    }
    Ok(changes)
}

/// The lines added and removed in a file; none when it is binary.
type Lines = (Option<u32>, Option<u32>);

/// The lines each file of a commit gained and lost, by path. Apart from the list of the
/// files, because Git has to read them all: a large commit can take a minute.
fn commit_lines(root: &str, hash: &str, parent: Option<&str>) -> Result<HashMap<String, Lines>, String> {
    check_hash(hash)?;
    let mut args = vec!["diff-tree", "-r", "-z", "-M", "--numstat", "--no-commit-id"];
    match parent {
        Some(parent) => {
            check_hash(parent)?;
            args.extend([parent, hash]);
        }
        None => args.extend(["--root", hash]),
    }
    args.push("--");
    let raw = git(root, &args)?;
    let mut fields = raw.split('\0').filter(|f| !f.is_empty());
    let mut lines = HashMap::new();
    while let Some(field) = fields.next() {
        let mut parts = field.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next()) else { break };
        // A rename leaves the path empty: the old and the new one follow.
        let path = if path.is_empty() { fields.nth(1) } else { Some(path) };
        let Some(path) = path else { break };
        // A binary file has "-" in place of the numbers.
        lines.insert(path.to_string(), (added.parse().ok(), removed.parse().ok()));
    }
    Ok(lines)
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
        check_hash(start)?;
        args.push(start);
    }
    git(root, &args)?;
    Ok(())
}

/// Most of the commands below start only from here: one of them on top of another left half way
/// would mix the two, or lose what the first had to finish.
fn nothing_half_way(root: &str) -> Result<(), String> {
    if operation(root)?.is_some() || has_conflicts(root)? {
        return Err("C'è un'operazione Git da concludere, o un conflitto da risolvere: prima finisci quella.".into());
    }
    Ok(())
}

/// Whether the index has the same files as the last commit.
fn nothing_staged(root: &str) -> bool {
    git(root, &["diff", "--cached", "--quiet"]).is_ok()
}

/// Whether the current branch already has a commit.
fn in_head(root: &str, commit: &str) -> bool {
    git(root, &["merge-base", "--is-ancestor", commit, "HEAD"]).is_ok()
}

/// Runs a command whose errors are read here: they must be in English.
fn git_english(root: &str, args: &[&str]) -> Result<(), String> {
    git_with(root, args, &[("LANGUAGE", "en")], None).map(drop).map_err(|error| {
        if error.contains("would be overwritten") {
            format!("Hai modifiche locali negli stessi file: fai un commit o uno stash, poi riprova.\n\n{error}")
        } else {
            error
        }
    })
}

/// Reads the news of every remote, without touching the files or the branches.
fn fetch(root: &str) -> Result<(), String> {
    if git(root, &["remote"])?.trim().is_empty() {
        return Err("Nessun remote configurato: prima aggiungine uno.".into());
    }
    online(root, &["fetch", "--all"])
}

#[derive(Serialize, Debug)]
pub struct LastCommit {
    hash: String,
    subject: String,
}

/// The last commit, if it can be undone: only a commit that nobody else has seen.
fn undoable(root: &str) -> Result<LastCommit, String> {
    nothing_half_way(root)?;
    if !has_head(root) {
        return Err("Non c'è ancora nessun commit.".into());
    }
    let raw = git(root, &["log", "-1", "--format=%H%x00%P%x00%s"])?;
    let fields: Vec<&str> = raw.trim_end().split('\0').collect();
    let [hash, parents, subject] = fields[..] else {
        return Err("Risposta di git non valida.".into());
    };
    match parents.split_whitespace().count() {
        0 => return Err("È il primo commit del repository: il reset non è possibile.".into()),
        1 => {}
        _ => return Err("L'ultimo commit è un merge. Dal grafo puoi farne il revert.".into()),
    }
    // Not the count of `git status`: a branch without an upstream has none.
    if !git(root, &["for-each-ref", "--count=1", "--contains", hash, "refs/remotes"])?.is_empty() {
        return Err("L'ultimo commit è già sul remote. Dal grafo puoi farne il revert.".into());
    }
    Ok(LastCommit { hash: hash.to_string(), subject: subject.to_string() })
}

/// Takes the last commit back: its changes return to the index. Returns its message.
/// `hash` is the commit the user has agreed to undo.
fn undo_commit(root: &str, hash: &str) -> Result<String, String> {
    if undoable(root)?.hash != hash {
        return Err("Nel frattempo l'ultimo commit è cambiato: riprova.".into());
    }
    let message = git(root, &["log", "-1", "--format=%B"])?;
    git(root, &["reset", "--soft", "HEAD~1"])?;
    Ok(message.trim().to_string())
}

/// Changes put aside with `git stash`.
#[derive(Serialize, Debug)]
pub struct Stash {
    hash: String,
    /// Seconds since 1970.
    time: i64,
    /// The branch they were on.
    branch: String,
    /// Empty when the user gave none.
    message: String,
}

fn stashes(root: &str) -> Result<Vec<Stash>, String> {
    let raw = git(root, &["stash", "list", "-z", "--format=%H%x00%ct%x00%gs"])?;
    let fields: Vec<&str> = raw.split('\0').collect();
    Ok(fields
        .as_chunks::<3>()
        .0
        .iter()
        .map(|[hash, time, text]| {
            // "On main: words", or "WIP on main: 1234567 last commit" without a message.
            let (own, rest) = match text.strip_prefix("WIP on ") {
                Some(rest) => (false, rest),
                None => (true, text.strip_prefix("On ").unwrap_or(text)),
            };
            let (branch, message) = rest.split_once(": ").unwrap_or(("", rest));
            Stash {
                hash: hash.to_string(),
                time: time.parse().unwrap_or(0),
                branch: branch.to_string(),
                message: if own { message.to_string() } else { String::new() },
            }
        })
        .collect())
}

/// The name Git wants for a stash. It counts from the newest, so it is asked again each time.
fn stash_name(root: &str, hash: &str) -> Result<String, String> {
    let index = stashes(root)?.iter().position(|s| s.hash == hash);
    index.map(|i| format!("stash@{{{i}}}")).ok_or_else(|| "Questo stash non esiste più.".into())
}

/// Puts aside all the changes, new files included, and goes back to the last commit.
fn stash(root: &str, message: &str) -> Result<(), String> {
    nothing_half_way(root)?;
    if !has_head(root) {
        return Err("Serve almeno un commit prima di fare uno stash.".into());
    }
    if git(root, &["status", "--porcelain=v1", "--untracked-files=all"])?.is_empty() {
        return Err("Non ci sono modifiche per lo stash.".into());
    }
    // To clear the working copy Git uses a pattern of its own (":/"): read as a plain name, it
    // would leave the new files where they are.
    let mut args = vec!["--no-literal-pathspecs", "stash", "push", "-q", "--include-untracked"];
    let message = message.trim();
    if !message.is_empty() {
        args.extend(["-m", message]);
    }
    git(root, &args).map(drop)
}

/// Brings back what was put aside, with what was in the index, and takes it off the list.
fn stash_pop(root: &str, hash: &str) -> Result<(), String> {
    nothing_half_way(root)?;
    if !nothing_staged(root) {
        return Err("Hai modifiche in stage: fai un commit o toglile dallo stage, poi riprova.".into());
    }
    let name = stash_name(root, hash)?;
    // The new files are in a third parent. Git would stop on one that exists, half way.
    let untracked = format!("{hash}^3");
    if git(root, &["rev-parse", "--verify", "-q", &untracked]).is_ok() {
        let files = git(root, &["ls-tree", "-r", "-z", "--name-only", &untracked])?;
        let taken = |p: &&str| !p.is_empty() && Path::new(root).join(p).symlink_metadata().is_ok();
        if let Some(file) = files.split('\0').find(taken) {
            return Err(format!("{file} esiste già: rinominalo o spostalo, poi riprova."));
        }
    }
    let now = || git(root, &["status", "--porcelain=v1", "-z", "--untracked-files=all"]);
    let before = now()?;
    let mut result = git_english(root, &["stash", "pop", "-q", "--index", &name]);
    // What was in the index may not fit any more: the files alone still can.
    if result.is_err() && now()? == before {
        result = git_english(root, &["stash", "pop", "-q", &name]);
    }
    result.map_err(|error| {
        if has_conflicts(root).unwrap_or(false) {
            "Ci sono file in conflitto da risolvere. Lo stash resta nell'elenco: fanne il drop quando hai finito.".into()
        } else {
            error
        }
    })
}

fn stash_drop(root: &str, hash: &str) -> Result<(), String> {
    let name = stash_name(root, hash)?;
    git(root, &["stash", "drop", "-q", &name]).map(drop)
}

/// Joins a branch, local or remote, into the current one.
fn merge(root: &str, name: &str, remote: bool) -> Result<(), String> {
    check_branch_name(root, name)?;
    nothing_half_way(root)?;
    // The full name cannot be taken for a tag, but Git would write it in the message.
    let (full, kind) = if remote {
        (format!("refs/remotes/{name}"), "remote-tracking branch")
    } else {
        (format!("refs/heads/{name}"), "branch")
    };
    if in_head(root, &full) {
        return Err(format!("Il merge di {name} è già stato fatto: non c'è niente da aggiungere."));
    }
    let message = format!("Merge {kind} '{name}'");
    git_english(root, &["merge", "--no-edit", "-m", &message, &full]).map_err(|e| with_conflicts(root, e))
}

/// Makes a commit from another one: its opposite with `Revert`, a copy with `CherryPick`.
fn replay(root: &str, how: Operation, hash: &str) -> Result<(), String> {
    check_hash(hash)?;
    nothing_half_way(root)?;
    if !nothing_staged(root) {
        return Err("Hai modifiche in stage: fai un commit o uno stash, poi riprova.".into());
    }
    let revert = how == Operation::Revert;
    match (revert, in_head(root, hash)) {
        (true, false) => return Err("Il commit non fa parte del branch attuale.".into()),
        (false, true) => return Err("Il commit è già nel branch attuale.".into()),
        _ => {}
    }
    let mut args = vec![how.command()];
    if revert {
        args.push("--no-edit");
    }
    // Of a merge, what it brought into its branch: the same files the graph lists.
    if git(root, &["rev-list", "--parents", "-n", "1", hash])?.split_whitespace().count() > 2 {
        args.extend(["-m", "1"]);
    }
    args.push(hash);
    git_english(root, &args).map_err(|error| {
        let half_way = matches!(operation(root), Ok(Some(now)) if now == how);
        // Nothing to commit: a cherry-pick waits for an answer, a revert has already ended.
        let empty = half_way && nothing_staged(root) && !has_conflicts(root).unwrap_or(true);
        if (empty && git(root, &[how.command(), "--skip"]).is_ok()) || (!half_way && error.contains("nothing to commit")) {
            return "Non cambia niente: il branch attuale ha già questo risultato.".into();
        }
        with_conflicts(root, error)
    })
}

/// Adds a remote and reads it. One that does not answer is not kept: the address may be wrong,
/// and here there would be no way to correct it.
fn add_remote(root: &str, name: &str, url: &str) -> Result<(), String> {
    let (name, url) = (name.trim(), url.trim());
    let valid = git(root, &["check-ref-format", &format!("refs/remotes/{name}/x")]).is_ok();
    if name.is_empty() || name.starts_with('-') || name.contains('/') || !valid {
        return Err("Nome del remote non valido.".into());
    }
    if url.is_empty() || url.starts_with('-') {
        return Err("Scrivi l'indirizzo del repository.".into());
    }
    if git(root, &["remote"])?.lines().any(|r| r.trim().eq_ignore_ascii_case(name)) {
        return Err(format!("Il remote {name} esiste già."));
    }
    git(root, &["remote", "add", "--", name, url])?;
    // Only the reading can be stopped: the removal after it must still run.
    cancellable(root, || online(root, &["fetch", name])).map_err(|error| {
        let _ = git(root, &["remote", "remove", name]);
        if error == CANCELLED { error } else { format!("Il remote non risponde, quindi non è stato aggiunto.\n\n{error}") }
    })
}

/// Renames a local branch. Returns the remote branch that keeps the old name, if there is one.
fn rename_branch(root: &str, old: &str, new: &str) -> Result<Option<String>, String> {
    check_branch_name(root, old)?;
    check_branch_name(root, new)?;
    if old == new {
        return Ok(None);
    }
    // On Windows two names that differ only in the case are the same file.
    let taken = |b: &BranchRef| !b.remote && b.name != old && b.name.eq_ignore_ascii_case(new);
    if branches(root)?.iter().any(taken) {
        return Err("Esiste già un branch con questo nome.".into());
    }
    let config = |key: &str| {
        let value = git(root, &["config", "--get", &format!("branch.{old}.{key}")]);
        value.map(|v| v.trim().to_string()).unwrap_or_default()
    };
    let (remote, merge) = (config("remote"), config("merge"));
    let force = if old.eq_ignore_ascii_case(new) { "-M" } else { "-m" };
    git(root, &["branch", force, old, new])?;
    if merge != format!("refs/heads/{old}") {
        return Ok(None);
    }
    // Git refuses to push to a branch with another name: the next push creates the new one.
    for key in ["remote", "merge"] {
        let _ = git(root, &["config", "--unset-all", &format!("branch.{new}.{key}")]);
    }
    Ok(Some(format!("{remote}/{old}")))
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

/// Removes a folder. Windows keeps the files of a stopped program busy for a moment.
fn remove_soon(dir: &Path) {
    for _ in 0..20 {
        if std::fs::remove_dir_all(dir).is_ok() || !dir.exists() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Clones `url` into a new folder inside `parent` and returns its path.
fn clone(url: &str, parent: &str) -> Result<String, String> {
    let url = url.trim();
    let name = clone_name(url)?;
    // `--` keeps a URL that starts with "-" from being read as an option.
    let target = Path::new(parent).join(&name);
    let existed = target.exists();
    online(parent, &["clone", "-q", "--", url, &name]).inspect_err(|e| {
        // Git removes what a failed clone leaves, but not when it is stopped.
        if e == CANCELLED && !existed {
            remove_soon(&target);
        }
    })?;
    Ok(target.to_string_lossy().into_owned())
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

/// `parent` is the commit to compare with; the first commit of a history has none.
#[tauri::command]
pub async fn git_commit_changes(
    root: String,
    hash: String,
    parent: Option<String>,
) -> Result<Vec<Change>, String> {
    blocking(move || commit_changes(&root, &hash, parent.as_deref())).await
}

#[tauri::command]
pub async fn git_commit_lines(
    root: String,
    hash: String,
    parent: Option<String>,
) -> Result<HashMap<String, Lines>, String> {
    blocking(move || commit_lines(&root, &hash, parent.as_deref())).await
}

#[tauri::command]
pub async fn git_commit_file(root: String, hash: String, path: String) -> Result<Option<String>, String> {
    blocking(move || {
        check_hash(&hash)?;
        file_at(&root, &hash, &path)
    })
    .await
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
pub async fn git_index_file(root: String, path: String) -> Result<Option<String>, String> {
    blocking(move || index_file(&root, &path)).await
}

#[tauri::command]
pub async fn git_commit(root: String, message: String) -> Result<(), String> {
    blocking(move || cancellable(&root, || commit(&root, &message))).await
}

#[tauri::command]
pub async fn git_resolve(root: String, paths: Vec<String>, theirs: bool) -> Result<(), String> {
    blocking(move || resolve(&root, &paths, theirs)).await
}

#[tauri::command]
pub async fn git_continue(root: String, message: String) -> Result<(), String> {
    blocking(move || cancellable(&root, || finish(&root, &message))).await
}

#[tauri::command]
pub async fn git_abort(root: String) -> Result<(), String> {
    blocking(move || abort(&root)).await
}

#[tauri::command]
pub async fn git_stage(root: String, paths: Vec<String>) -> Result<(), String> {
    blocking(move || stage_paths(&root, &paths)).await
}

#[tauri::command]
pub async fn git_unstage_paths(root: String, paths: Vec<String>) -> Result<(), String> {
    blocking(move || unstage_paths(&root, &paths)).await
}

#[tauri::command]
pub async fn git_unstage_lines(
    root: String,
    path: String,
    ranges: Vec<(usize, usize)>,
) -> Result<(), String> {
    blocking(move || unstage_lines(&root, &path, &ranges)).await
}

#[tauri::command]
pub async fn git_revert_lines(
    root: String,
    path: String,
    ranges: Vec<(usize, usize)>,
) -> Result<(), String> {
    blocking(move || revert_lines(&root, &path, &ranges)).await
}

#[tauri::command]
pub async fn git_discard(root: String, paths: Vec<String>) -> Result<(), String> {
    blocking(move || discard_paths(&root, &paths, crate::files::recycle)).await
}

#[tauri::command]
pub async fn git_stage_lines(
    root: String,
    path: String,
    ranges: Vec<(usize, usize)>,
) -> Result<Option<String>, String> {
    blocking(move || stage_lines(&root, &path, &ranges)).await
}

#[tauri::command]
pub async fn git_init(dir: String) -> Result<(), String> {
    blocking(move || init(&dir)).await
}

#[tauri::command]
pub async fn git_clone(url: String, parent: String) -> Result<String, String> {
    blocking(move || cancellable(&parent, || clone(&url, &parent))).await
}

#[tauri::command]
pub async fn git_push(root: String) -> Result<(), String> {
    blocking(move || cancellable(&root, || push(&root))).await
}

#[tauri::command]
pub async fn git_publish(root: String, name: String, private: bool) -> Result<(), String> {
    blocking(move || cancellable(&root, || publish(&root, &name, private))).await
}

#[tauri::command]
pub async fn git_fetch(root: String) -> Result<(), String> {
    blocking(move || cancellable(&root, || fetch(&root))).await
}

/// The commit `git_undo_commit` would undo, or why it cannot.
#[tauri::command]
pub async fn git_undoable(root: String) -> Result<LastCommit, String> {
    blocking(move || undoable(&root)).await
}

#[tauri::command]
pub async fn git_undo_commit(root: String, hash: String) -> Result<String, String> {
    blocking(move || undo_commit(&root, &hash)).await
}

#[tauri::command]
pub async fn git_stashes(root: String) -> Result<Vec<Stash>, String> {
    blocking(move || stashes(&root)).await
}

#[tauri::command]
pub async fn git_stash(root: String, message: String) -> Result<(), String> {
    blocking(move || stash(&root, &message)).await
}

#[tauri::command]
pub async fn git_stash_pop(root: String, hash: String) -> Result<(), String> {
    blocking(move || stash_pop(&root, &hash)).await
}

#[tauri::command]
pub async fn git_stash_drop(root: String, hash: String) -> Result<(), String> {
    blocking(move || stash_drop(&root, &hash)).await
}

#[tauri::command]
pub async fn git_merge(root: String, name: String, remote: bool) -> Result<(), String> {
    blocking(move || cancellable(&root, || merge(&root, &name, remote))).await
}

#[tauri::command]
pub async fn git_revert(root: String, hash: String) -> Result<(), String> {
    blocking(move || cancellable(&root, || replay(&root, Operation::Revert, &hash))).await
}

#[tauri::command]
pub async fn git_cherry_pick(root: String, hash: String) -> Result<(), String> {
    blocking(move || cancellable(&root, || replay(&root, Operation::CherryPick, &hash))).await
}

#[tauri::command]
pub async fn git_add_remote(root: String, name: String, url: String) -> Result<(), String> {
    blocking(move || add_remote(&root, &name, &url)).await
}

#[tauri::command]
pub async fn git_rename_branch(root: String, old: String, new: String) -> Result<Option<String>, String> {
    blocking(move || rename_branch(&root, &old, &new)).await
}

/// Opens the page of the remote repository. The address is read here again,
/// so the frontend cannot ask to open any URL.
#[tauri::command]
pub async fn git_open_web(root: String) -> Result<(), String> {
    blocking(move || {
        let web = status(&root)?.and_then(|s| s.web);
        let web = web.ok_or("Il remote non ha una pagina web.")?;
        crate::live::open_browser(&web.url)
    })
    .await
}

#[tauri::command]
pub async fn git_pull(root: String) -> Result<(), String> {
    blocking(move || cancellable(&root, || pull(&root))).await
}

/// Stops the commit, the pull, the push, the publication or the clone running in a folder.
#[tauri::command]
pub fn git_cancel(dir: String) {
    cancel(&dir);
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
    fn publish_refuses_bad_names_and_empty_repositories() {
        assert!(valid_repo_name("my-app_1.0"));
        for bad in ["", "-x", "..", "a b", "a/b", "città"] {
            assert!(!valid_repo_name(bad), "{bad}");
        }
        // Both checks stop before `gh` runs: nothing is created on GitHub.
        let (dir, root) = repo("publish");
        assert!(publish(&root, "--public", true).unwrap_err().contains("Nome non valido"));
        assert!(publish(&root, "prova", true).unwrap_err().contains("primo commit"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_the_web_page_of_a_remote() {
        for remote in [
            "https://github.com/me/app.git",
            "https://user:token@github.com/me/app",
            "git@github.com:me/app.git",
            "ssh://git@github.com:22/me/app.git\n",
        ] {
            let web = web_page(remote).unwrap();
            assert_eq!((web.label.as_str(), web.url.as_str()), ("me/app", "https://github.com/me/app"), "{remote}");
        }
        for remote in [
            "C:\\repos\\app.git",
            "../app.git",
            "file:///c/app.git",
            "ext::sh -c calc",
            "https://github.com/me/app?x=1",
            "https://github.com/solo",
        ] {
            assert_eq!(web_page(remote), None, "{remote}");
        }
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
        assert!(!st.has_commits);
        std::fs::write(one.join("a.txt"), "uno\n").unwrap();
        commit_files(&s(&one), &["a.txt".into()], "primo");
        assert!(push(&s(&one)).unwrap_err().contains("Nessun remote"));

        // First push creates the remote branch and tracks it.
        git(&s(&one), &["remote", "add", "origin", &s(&bare)]).unwrap();
        push(&s(&one)).unwrap();
        let st = status(&s(&one)).unwrap().unwrap();
        assert!(st.has_remote);
        assert!(st.has_commits);
        assert!(st.upstream.is_some());
        assert_eq!(st.ahead, 0);

        // A second clone pushes a change; the first one pulls it.
        git(&s(&base), &["clone", "-q", &s(&bare), "two"]).unwrap();
        configure(&s(&two));
        std::fs::write(two.join("b.txt"), "due\n").unwrap();
        commit_files(&s(&two), &["b.txt".into()], "secondo");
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
        commit_files(&root, &["a.txt".into()], "primo");
        let main = status(&root).unwrap().unwrap().branch;
        let first = log(&root).unwrap()[0].hash.clone();

        create_branch(&root, "lavoro", None).unwrap();
        std::fs::write(dir.join("a.txt"), "due\n").unwrap();
        commit_files(&root, &["a.txt".into()], "secondo");
        switch(&root, &main, false).unwrap();
        std::fs::write(dir.join("b.txt"), "b\n").unwrap();
        commit_files(&root, &["b.txt".into()], "terzo");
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
        commit_files(&s(&source), &["a.txt".into()], "primo");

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

        commit_files(&root, &["a.txt".into()], "primo");
        let left = status(&root).unwrap().unwrap().changes;
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].path, "b.txt");

        std::fs::write(dir.join("a.txt"), "nuovo\n").unwrap();
        assert!(diff(&root, "a.txt", false).unwrap().contains("+nuovo"));
        assert_eq!(head_file(&root, "a.txt").unwrap().as_deref(), Some("ciao\n"));
        assert_eq!(head_file(&root, "b.txt").unwrap(), None);
        // UTF-16 is refused before anything enters the index.
        std::fs::write(dir.join("w.txt"), b"\xFF\xFEa\0").unwrap();
        assert!(stage_lines(&root, "w.txt", &[(1, 1)]).is_err());
        assert!(git(&root, &["ls-files", "--error-unmatch", "--", "w.txt"]).is_err());
        std::fs::remove_file(dir.join("w.txt")).unwrap();

        git(&root, &["mv", "a.txt", "c.txt"]).unwrap();
        commit_files(&root, &["c.txt".into(), "a.txt".into()], "rinomina");
        assert_eq!(status(&root).unwrap().unwrap().changes.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn commit_files(root: &str, paths: &[String], message: &str) {
        stage_paths(root, paths).unwrap();
        commit(root, message).unwrap();
    }

    fn repo(name: &str) -> (std::path::PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("text-editor-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.to_string_lossy().into_owned();
        git(&root, &["init", "-q"]).unwrap();
        git(&root, &["config", "user.name", "Test"]).unwrap();
        git(&root, &["config", "user.email", "test@example.test"]).unwrap();
        git(&root, &["config", "commit.gpgsign", "false"]).unwrap();
        // The test files are written with "\n": no conversion on this machine's settings.
        git(&root, &["config", "core.autocrlf", "false"]).unwrap();
        (dir, root)
    }

    #[test]
    fn lists_what_a_commit_changed() {
        let (dir, root) = repo("contents");
        let long = "uno\ndue\ntre\nquattro\ncinque\n";
        std::fs::create_dir_all(dir.join("più file")).unwrap();
        std::fs::write(dir.join("più file/è.txt"), long).unwrap();
        std::fs::write(dir.join("a.txt"), "a\n").unwrap();
        std::fs::write(dir.join("via.txt"), "via\n").unwrap();
        git(&root, &["add", "-A"]).unwrap();
        commit(&root, "primo").unwrap();
        std::fs::rename(dir.join("più file/è.txt"), dir.join("nuovo nome.txt")).unwrap();
        std::fs::write(dir.join("a.txt"), "b\n").unwrap();
        std::fs::remove_file(dir.join("via.txt")).unwrap();
        git(&root, &["add", "-A"]).unwrap();
        commit(&root, "secondo").unwrap();

        let of = |hash: &str, parent: Option<&str>| -> Vec<(String, String, Option<String>)> {
            let list = commit_changes(&root, hash, parent).unwrap();
            list.into_iter().map(|c| (c.code, c.path, c.orig_path)).collect()
        };
        let row = |code: &str, path: &str, old: Option<&str>| {
            (code.to_string(), path.to_string(), old.map(str::to_string))
        };
        let commits = log(&root).unwrap();
        let (second, first) = (commits[0].hash.as_str(), commits[1].hash.as_str());
        assert_eq!(
            of(first, None),
            [row("A ", "a.txt", None), row("A ", "più file/è.txt", None), row("A ", "via.txt", None)]
        );
        assert_eq!(
            of(second, Some(first)),
            [
                row("M ", "a.txt", None),
                row("R ", "nuovo nome.txt", Some("più file/è.txt")),
                row("D ", "via.txt", None),
            ]
        );
        assert_eq!(file_at(&root, first, "più file/è.txt").unwrap().as_deref(), Some(long));
        assert_eq!(file_at(&root, second, "a.txt").unwrap().as_deref(), Some("b\n"));
        assert_eq!(file_at(&root, second, "via.txt").unwrap(), None);

        // The lines of each file; a binary one has none.
        let lines = |hash: &str, parent: Option<&str>, path: &str| commit_lines(&root, hash, parent).unwrap()[path];
        assert_eq!(commit_lines(&root, first, None).unwrap().len(), 3);
        assert_eq!(lines(second, Some(first), "a.txt"), (Some(1), Some(1)));
        assert_eq!(lines(second, Some(first), "nuovo nome.txt"), (Some(0), Some(0)));
        assert_eq!(lines(second, Some(first), "via.txt"), (Some(0), Some(1)));
        std::fs::write(dir.join("dati.bin"), [0u8, 1, 2, 0]).unwrap();
        commit_files(&root, &["dati.bin".into()], "binario");
        assert_eq!(lines(&head(&root), Some(second), "dati.bin"), (None, None));

        // A merge shows what it brought into the branch; an empty commit shows nothing.
        let main = status(&root).unwrap().unwrap().branch;
        create_branch(&root, "lavoro", None).unwrap();
        std::fs::write(dir.join("ramo.txt"), "r\n").unwrap();
        commit_files(&root, &["ramo.txt".into()], "ramo");
        switch(&root, &main, false).unwrap();
        std::fs::write(dir.join("main.txt"), "m\n").unwrap();
        commit_files(&root, &["main.txt".into()], "main");
        git(&root, &["merge", "--no-edit", "-q", "lavoro"]).unwrap();
        let merge = &log(&root).unwrap()[0];
        assert_eq!(merge.parents.len(), 2);
        assert_eq!(of(&merge.hash, Some(&merge.parents[0])), [row("A ", "ramo.txt", None)]);
        git(&root, &["commit", "-q", "--allow-empty", "-m", "vuoto"]).unwrap();
        let empty = &log(&root).unwrap()[0];
        assert!(of(&empty.hash, Some(&empty.parents[0])).is_empty());

        for bad in ["", "--output=x", "HEAD", "main"] {
            assert!(commit_changes(&root, bad, None).is_err(), "{bad:?}");
            assert!(commit_changes(&root, first, Some(bad)).is_err(), "{bad:?}");
            assert!(commit_lines(&root, bad, None).is_err(), "{bad:?}");
            assert!(commit_lines(&root, first, Some(bad)).is_err(), "{bad:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn write(dir: &Path, name: &str, text: &str) {
        std::fs::write(dir.join(name), text).unwrap();
    }

    /// A commit with the text of one file; returns its hash.
    fn put(dir: &Path, root: &str, name: &str, text: &str) -> String {
        write(dir, name, text);
        commit_files(root, &[name.into()], &format!("{name}: {}", text.trim()));
        git(root, &["rev-parse", "HEAD"]).unwrap().trim().to_string()
    }

    fn head(root: &str) -> String {
        git(root, &["rev-parse", "HEAD"]).unwrap().trim().to_string()
    }

    /// The codes and the paths of the changes, in order.
    fn codes(root: &str) -> Vec<String> {
        let mut all: Vec<String> =
            status(root).unwrap().unwrap().changes.into_iter().map(|c| format!("{} {}", c.code, c.path)).collect();
        all.sort();
        all
    }

    #[test]
    fn undoes_only_a_commit_nobody_has_seen() {
        let (dir, root) = repo("undo");
        let (server, bare) = repo("undo-server");
        git(&bare, &["config", "receive.denyCurrentBranch", "ignore"]).unwrap();
        assert!(undoable(&root).is_err());
        put(&dir, &root, "a.txt", "1\n");
        assert!(undoable(&root).unwrap_err().contains("primo commit"));
        let first = head(&root);
        write(&dir, "a.txt", "2\n");
        commit_files(&root, &["a.txt".into()], "titolo\n\ncorpo è");
        write(&dir, "b.txt", "resta\n");
        let last = undoable(&root).unwrap();
        assert_eq!(last.subject, "titolo");
        assert!(undo_commit(&root, &first).is_err());
        assert_eq!(undo_commit(&root, &last.hash).unwrap(), "titolo\n\ncorpo è");
        assert_eq!(head(&root), first);
        assert_eq!(codes(&root), ["?? b.txt", "M  a.txt"]);

        // On the remote, also without an upstream.
        commit(&root, "di nuovo").unwrap();
        git(&root, &["remote", "add", "origin", &bare]).unwrap();
        git(&root, &["push", "-q", "origin", "HEAD:refs/heads/x"]).unwrap();
        assert!(status(&root).unwrap().unwrap().upstream.is_none());
        assert!(undoable(&root).unwrap_err().contains("già sul remote"));

        // A merge would come back without its second parent.
        create_branch(&root, "lato", None).unwrap();
        put(&dir, &root, "lato.txt", "l\n");
        switch(&root, "-", false).unwrap_err();
        git(&root, &["switch", "-q", "-"]).unwrap();
        put(&dir, &root, "qui.txt", "q\n");
        merge(&root, "lato", false).unwrap();
        assert!(undoable(&root).unwrap_err().contains("è un merge"));
        for dir in [dir, server] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn puts_changes_aside_and_takes_them_back() {
        let (dir, root) = repo("stash-list");
        write(&dir, "a.txt", "1\n");
        assert!(stash(&root, "").unwrap_err().contains("almeno un commit"));
        put(&dir, &root, "a.txt", "1\n");
        put(&dir, &root, "b.txt", "1\n");
        assert!(stash(&root, "").unwrap_err().contains("Non ci sono modifiche"));
        std::fs::create_dir(dir.join("più")).unwrap();
        let change = || {
            write(&dir, "a.txt", "2\n");
            stage_paths(&root, &["a.txt".into()]).unwrap();
            write(&dir, "b.txt", "2\n");
            std::fs::create_dir_all(dir.join("più")).unwrap();
            write(&dir, "più/nuovo.txt", "n\n");
        };
        change();
        let before = codes(&root);
        assert_eq!(before, [" M b.txt", "?? più/nuovo.txt", "M  a.txt"]);
        stash(&root, "prova: è").unwrap();
        assert!(codes(&root).is_empty() && !dir.join("più/nuovo.txt").exists());
        write(&dir, "a.txt", "altro\n");
        stash(&root, "").unwrap();
        let list = stashes(&root).unwrap();
        let main = status(&root).unwrap().unwrap().branch;
        assert_eq!([list[0].message.as_str(), &list[1].message], ["", "prova: è"]);
        assert!(list.iter().all(|s| s.branch == main && s.time > 0));

        // The hash finds the same changes after others were put aside or removed.
        let (newer, older) = (list[0].hash.clone(), list[1].hash.clone());
        stash_drop(&root, &newer).unwrap();
        assert!(stash_drop(&root, &newer).is_err() && stash_pop(&root, &newer).is_err());

        // A new file with the same name stops it before it touches anything.
        std::fs::create_dir_all(dir.join("più")).unwrap();
        write(&dir, "più/nuovo.txt", "mio\n");
        assert!(stash_pop(&root, &older).unwrap_err().contains("esiste già"));
        assert_eq!(codes(&root), ["?? più/nuovo.txt"]);
        assert_eq!(std::fs::read_to_string(dir.join("più/nuovo.txt")).unwrap(), "mio\n");
        std::fs::remove_file(dir.join("più/nuovo.txt")).unwrap();
        stash_pop(&root, &older).unwrap();
        assert_eq!(codes(&root), before);
        assert!(stashes(&root).unwrap().is_empty());

        // With something in the index it does not start.
        stash(&root, "").unwrap();
        write(&dir, "c.txt", "c\n");
        stage_paths(&root, &["c.txt".into()]).unwrap();
        let hash = stashes(&root).unwrap()[0].hash.clone();
        assert!(stash_pop(&root, &hash).unwrap_err().contains("in stage"));
        commit(&root, "c").unwrap();
        // A conflict keeps what was put aside, and nothing else starts until it is solved.
        put(&dir, &root, "a.txt", "3\n");
        assert!(stash_pop(&root, &hash).unwrap_err().contains("resta nell'elenco"));
        assert_eq!(stashes(&root).unwrap().len(), 1);
        assert!(stash(&root, "").is_err() && undoable(&root).is_err());
        assert!(std::fs::read_to_string(dir.join("a.txt")).unwrap().contains("<<<<<<<"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn takes_back_the_files_when_the_index_does_not_fit() {
        let (dir, root) = repo("stash-index");
        let lines = |a: &str, z: &str| format!("{a}\n2\n3\n4\n5\n6\n7\n8\n{z}\n");
        put(&dir, &root, "a.txt", &lines("1", "9"));
        // The index has a line that the working copy no longer has.
        write(&dir, "a.txt", &lines("stage", "9"));
        stage_paths(&root, &["a.txt".into()]).unwrap();
        write(&dir, "a.txt", &lines("1", "fine"));
        stash(&root, "").unwrap();
        put(&dir, &root, "a.txt", &lines("altro", "9"));
        let hash = stashes(&root).unwrap()[0].hash.clone();
        stash_pop(&root, &hash).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), lines("altro", "fine"));
        assert!(stashes(&root).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn merges_a_branch() {
        let (dir, root) = diverged("merge-conflict");
        let before = head(&root);
        assert!(merge(&root, "altro", false).unwrap_err().contains("3 file in conflitto"));
        assert_eq!(status(&root).unwrap().unwrap().operation, Some(Operation::Merge));
        assert!(merge(&root, "altro", false).unwrap_err().contains("da concludere"));
        assert!(stash(&root, "").is_err());
        abort(&root).unwrap();
        assert_eq!(head(&root), before);
        let _ = std::fs::remove_dir_all(&dir);

        let (dir, root) = repo("merge");
        put(&dir, &root, "a.txt", "1\n");
        git(&root, &["branch", "-M", "main"]).unwrap();
        create_branch(&root, "lato", None).unwrap();
        let side = put(&dir, &root, "b.txt", "b\n");
        switch(&root, "main", false).unwrap();
        // A tag with the same name must not take the place of the branch.
        git(&root, &["tag", "lato", "main"]).unwrap();
        // A local change on a file of the branch: Git refuses, and the text says what to do.
        write(&dir, "b.txt", "mio\n");
        assert!(merge(&root, "lato", false).unwrap_err().contains("modifiche locali"));
        std::fs::remove_file(dir.join("b.txt")).unwrap();
        merge(&root, "lato", false).unwrap();
        assert_eq!(head(&root), side);
        assert!(merge(&root, "lato", false).unwrap_err().contains("già stato fatto"));

        // Both moved on: a commit with two parents. The same for a remote branch.
        git(&root, &["switch", "-q", "--no-guess", "lato"]).unwrap();
        let side = put(&dir, &root, "b.txt", "b2\n");
        git(&root, &["update-ref", "refs/remotes/origin/loro", &side]).unwrap();
        switch(&root, "main", false).unwrap();
        put(&dir, &root, "a.txt", "2\n");
        let start = head(&root);
        for (name, remote, text) in
            [("lato", false, "Merge branch 'lato'"), ("origin/loro", true, "Merge remote-tracking branch 'origin/loro'")]
        {
            merge(&root, name, remote).unwrap();
            let last = &log(&root).unwrap()[0];
            assert_eq!((last.parents.len(), last.subject.as_str()), (2, text));
            git(&root, &["reset", "-q", "--hard", &start]).unwrap();
        }
        assert!(merge(&root, "--abort", false).is_err() && merge(&root, "manca", false).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reverts_and_copies_commits() {
        use Operation::{CherryPick, Revert};
        let (dir, root) = repo("replay");
        put(&dir, &root, "a.txt", "1\n");
        git(&root, &["branch", "-M", "main"]).unwrap();
        let second = put(&dir, &root, "a.txt", "2\n");
        create_branch(&root, "lato", None).unwrap();
        let side = put(&dir, &root, "b.txt", "b\n");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
        switch(&root, "main", false).unwrap();
        assert!(replay(&root, Revert, &side).unwrap_err().contains("non fa parte"));
        assert!(replay(&root, CherryPick, &second).unwrap_err().contains("già nel branch"));
        assert!(replay(&root, Revert, "HEAD").is_err());

        replay(&root, CherryPick, &side).unwrap();
        assert_eq!(read("b.txt").as_deref(), Some("b\n"));
        // Again: there is nothing left to add, and nothing stays half way.
        let now = head(&root);
        assert!(replay(&root, CherryPick, &side).unwrap_err().contains("Non cambia niente"));
        assert!(head(&root) == now && operation(&root).unwrap().is_none());
        replay(&root, Revert, &second).unwrap();
        assert_eq!(read("a.txt").as_deref(), Some("1\n"));
        git(&root, &["commit", "-q", "--allow-empty", "-m", "vuoto"]).unwrap();
        let empty = head(&root);
        assert!(replay(&root, Revert, &empty).unwrap_err().contains("Non cambia niente"));
        assert!(head(&root) == empty && codes(&root).is_empty());

        // With something in the index neither starts.
        write(&dir, "c.txt", "c\n");
        stage_paths(&root, &["c.txt".into()]).unwrap();
        assert!(replay(&root, Revert, &now).unwrap_err().contains("in stage"));
        commit(&root, "c").unwrap();

        // A merge: what it brought in, taken away or copied.
        create_branch(&root, "ramo", None).unwrap();
        put(&dir, &root, "d.txt", "d\n");
        switch(&root, "main", false).unwrap();
        let fork = put(&dir, &root, "e.txt", "e\n");
        merge(&root, "ramo", false).unwrap();
        let joined = head(&root);
        replay(&root, Revert, &joined).unwrap();
        assert!(read("d.txt").is_none() && read("e.txt").is_some());
        create_branch(&root, "copia", Some(&fork)).unwrap();
        replay(&root, CherryPick, &joined).unwrap();
        assert!(read("d.txt").is_some());
        assert_eq!(log(&root).unwrap().iter().find(|c| c.hash == head(&root)).unwrap().parents.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);

        // A conflict waits for the user, and can be cancelled.
        let (dir, root) = diverged("replay-conflict");
        let other = git(&root, &["rev-parse", "altro"]).unwrap();
        assert!(replay(&root, CherryPick, other.trim()).unwrap_err().contains("in conflitto"));
        assert_eq!(operation(&root).unwrap(), Some(CherryPick));
        // The one half way is not touched by another.
        assert!(replay(&root, CherryPick, other.trim()).unwrap_err().contains("da concludere"));
        assert_eq!(operation(&root).unwrap(), Some(CherryPick));
        abort(&root).unwrap();
        assert!(codes(&root).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn adds_a_remote_reads_it_and_renames_a_branch() {
        let (first, one) = repo("remote-one");
        let (server, bare) = repo("remote-server");
        git(&bare, &["config", "receive.denyCurrentBranch", "ignore"]).unwrap();
        put(&first, &one, "a.txt", "1\n");
        git(&one, &["branch", "-M", "main"]).unwrap();
        assert!(fetch(&one).unwrap_err().contains("Nessun remote"));
        for bad in ["", "-x", "a b", "a/b", "a..b"] {
            assert!(add_remote(&one, bad, &bare).is_err(), "{bad:?}");
        }
        assert!(add_remote(&one, "origin", " ").is_err() && add_remote(&one, "origin", "--upload-pack=x").is_err());
        // One that does not answer leaves nothing.
        let missing = first.join("manca").to_string_lossy().into_owned();
        assert!(add_remote(&one, "origin", &missing).unwrap_err().contains("non è stato aggiunto"));
        assert!(!status(&one).unwrap().unwrap().has_remote);
        add_remote(&one, "origin", &bare).unwrap();
        assert!(add_remote(&one, "Origin", &bare).unwrap_err().contains("esiste già"));
        push(&one).unwrap();

        // Somebody else pushes: the count changes only after the fetch.
        let (second, two) = repo("remote-two");
        add_remote(&two, "origin", &bare).unwrap();
        switch(&two, "origin/main", true).unwrap();
        put(&second, &two, "a.txt", "2\n");
        push(&two).unwrap();
        assert_eq!(status(&one).unwrap().unwrap().behind, 0);
        fetch(&one).unwrap();
        assert_eq!(status(&one).unwrap().unwrap().behind, 1);
        pull(&one).unwrap();

        // After a new name the push must still work: it creates the branch on the remote.
        git(&one, &["branch", "altro"]).unwrap();
        assert!(rename_branch(&one, "main", "altro").unwrap_err().contains("Esiste già"));
        assert!(rename_branch(&one, "main", "Altro").is_err() && rename_branch(&one, "main", "-f").is_err());
        assert_eq!(rename_branch(&one, "main", "nuovo").unwrap().as_deref(), Some("origin/main"));
        let now = status(&one).unwrap().unwrap();
        assert_eq!((now.branch.as_str(), now.upstream), ("nuovo", None));
        put(&first, &one, "a.txt", "3\n");
        push(&one).unwrap();
        assert_eq!(status(&one).unwrap().unwrap().upstream.as_deref(), Some("origin/nuovo"));
        // Only the case changes.
        rename_branch(&one, "altro", "ALTRO").unwrap();
        let names: Vec<String> = branches(&one).unwrap().into_iter().filter(|b| !b.remote).map(|b| b.name).collect();
        assert_eq!(names, ["ALTRO", "nuovo"]);
        rename_branch(&one, "nuovo", "Nuovo").unwrap();
        assert_eq!(status(&one).unwrap().unwrap().branch, "Nuovo");
        for dir in [first, server, second] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_stopped_remote_is_not_kept() {
        let (dir, root) = repo("stop-remote");
        // A server that accepts the connection and never answers.
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/a.git", server.local_addr().unwrap());
        std::thread::scope(|scope| {
            let running = scope.spawn(|| add_remote(&root, "origin", &url).unwrap_err());
            std::thread::sleep(Duration::from_millis(1500));
            cancel(&root);
            assert_eq!(running.join().unwrap(), CANCELLED);
        });
        assert!(git(&root, &["remote"]).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stages_some_lines_and_commits_the_index() {
        let (dir, root) = repo("stage");
        std::fs::write(dir.join("a.txt"), "1\n2\n3\n4\n5\n").unwrap();
        std::fs::write(dir.join("other.txt"), "x\n").unwrap();
        commit_files(&root, &["a.txt".into(), "other.txt".into()], "base");

        std::fs::write(dir.join("a.txt"), "1\nB\n3\nD\n5\n").unwrap();
        assert!(stage_lines(&root, "a.txt", &[(1, 1)]).is_err());
        assert_eq!(stage_lines(&root, "a.txt", &[(2, 2)]).unwrap().as_deref(), Some("MM"));
        let staged = git(&root, &["diff", "--cached", "--no-color", "-U0"]).unwrap();
        assert!(staged.contains("+B") && !staged.contains("+D"), "{staged}");
        let rest = git(&root, &["diff", "--no-color", "-U0"]).unwrap();
        assert!(rest.contains("+D") && !rest.contains("+B"), "{rest}");

        // Nothing staged, nothing to commit.
        std::fs::write(dir.join("other.txt"), "y\n").unwrap();
        commit(&root, "parziale").unwrap();
        assert_eq!(head_file(&root, "a.txt").unwrap().as_deref(), Some("1\nB\n3\n4\n5\n"));
        assert_eq!(head_file(&root, "other.txt").unwrap().as_deref(), Some("x\n"));
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "1\nB\n3\nD\n5\n");
        assert!(commit(&root, "vuoto").is_err());

        // Whole files: stage, then take out again.
        stage_paths(&root, &["a.txt".into(), "other.txt".into()]).unwrap();
        assert_eq!(path_code(&root, "other.txt").unwrap().as_deref(), Some("M "));
        unstage_paths(&root, &["a.txt".into(), "other.txt".into()]).unwrap();
        assert_eq!(path_code(&root, "a.txt").unwrap().as_deref(), Some(" M"));
        assert_eq!(path_code(&root, "other.txt").unwrap().as_deref(), Some(" M"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stages_a_removed_line_a_new_file_and_a_missing_newline() {
        let (dir, root) = repo("stage2");
        std::fs::write(dir.join("a.txt"), "a\nb\nc\nd\n").unwrap();
        std::fs::write(dir.join("t.txt"), "a\nb").unwrap();
        commit_files(&root, &["a.txt".into(), "t.txt".into()], "base");

        // A removed line is chosen by the lines on both sides of it.
        std::fs::write(dir.join("a.txt"), "a\nc\nd\n").unwrap();
        assert!(stage_lines(&root, "a.txt", &[(1, 1)]).is_err());
        assert_eq!(stage_lines(&root, "a.txt", &[(1, 2)]).unwrap().as_deref(), Some("M "));
        assert_eq!(git(&root, &["show", ":a.txt"]).unwrap(), "a\nc\nd\n");

        // Only some lines of a new file.
        std::fs::write(dir.join("n.txt"), "x\ny\nz\n").unwrap();
        assert_eq!(stage_lines(&root, "n.txt", &[(2, 2)]).unwrap().as_deref(), Some("AM"));
        assert_eq!(git(&root, &["show", ":n.txt"]).unwrap(), "y\n");
        commit(&root, "nuovo").unwrap();
        assert_eq!(head_file(&root, "n.txt").unwrap().as_deref(), Some("y\n"));

        // The last line has no newline, before and after.
        std::fs::write(dir.join("t.txt"), "a\nB").unwrap();
        stage_lines(&root, "t.txt", &[(2, 2)]).unwrap();
        assert_eq!(git(&root, &["show", ":t.txt"]).unwrap(), "a\nB");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn takes_some_lines_out_of_the_index() {
        let (dir, root) = repo("unstage");
        std::fs::write(dir.join("a.txt"), "1\n2\n3\n4\n5\n").unwrap();
        commit_files(&root, &["a.txt".into()], "base");
        std::fs::write(dir.join("a.txt"), "1\nB\n3\nD\n5\n").unwrap();
        stage_paths(&root, &["a.txt".into()]).unwrap();
        assert!(unstage_lines(&root, "a.txt", &[(1, 1)]).is_err());
        unstage_lines(&root, "a.txt", &[(2, 2)]).unwrap();
        assert_eq!(git(&root, &["show", ":a.txt"]).unwrap(), "1\n2\n3\nD\n5\n");
        // The working copy is untouched, and the line is back among the unstaged ones.
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "1\nB\n3\nD\n5\n");
        assert_eq!(path_code(&root, "a.txt").unwrap().as_deref(), Some("MM"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn discards_the_working_copy_and_keeps_the_stage() {
        let (dir, root) = repo("discard");
        std::fs::write(dir.join("a.txt"), "1\n2\n").unwrap();
        std::fs::write(dir.join("b.txt"), "b\n").unwrap();
        commit_files(&root, &["a.txt".into(), "b.txt".into()], "base");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();

        // Staged "ONE", then changed again in the working copy: only the second change goes.
        std::fs::write(dir.join("a.txt"), "ONE\n2\n").unwrap();
        stage_paths(&root, &["a.txt".into()]).unwrap();
        std::fs::write(dir.join("a.txt"), "ONE\nTWO\n").unwrap();
        // A deleted file comes back; a new file is removed.
        std::fs::remove_file(dir.join("b.txt")).unwrap();
        std::fs::write(dir.join("n.txt"), "n\n").unwrap();
        discard_paths(&root, &["a.txt".into(), "b.txt".into(), "n.txt".into()], delete).unwrap();
        assert_eq!(read("a.txt"), "ONE\n2\n");
        assert_eq!(read("b.txt"), "b\n");
        assert!(!dir.join("n.txt").exists());
        let status = status(&root).unwrap().unwrap();
        assert_eq!(status.changes.len(), 1);
        assert_eq!(status.changes[0].code, "M ");
        assert!(discard_paths(&root, &["../x".into()], delete).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Stands for the Recycle Bin.
    fn delete(paths: &[PathBuf]) -> Result<(), String> {
        paths.iter().try_for_each(|p| std::fs::remove_file(p).map_err(|e| e.to_string()))
    }

    #[test]
    fn a_conflict_stops_the_discard_before_any_change() {
        let (dir, root) = repo("discard-conflict");
        let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        write("a.txt", "a\n");
        write("c.txt", "0\n");
        commit_files(&root, &["a.txt".into(), "c.txt".into()], "base");
        let main = status(&root).unwrap().unwrap().branch;
        create_branch(&root, "altro", None).unwrap();
        write("c.txt", "1\n");
        commit_files(&root, &["c.txt".into()], "uno");
        switch(&root, &main, false).unwrap();
        write("c.txt", "2\n");
        commit_files(&root, &["c.txt".into()], "due");
        assert!(git(&root, &["merge", "altro"]).is_err());

        write("a.txt", "cambiato\n");
        write("n.txt", "nuovo\n");
        let all = ["a.txt".into(), "n.txt".into(), "c.txt".into()];
        let err = discard_paths(&root, &all, delete).unwrap_err();
        assert!(err.contains("c.txt è in conflitto"), "{err}");
        assert_eq!(read("a.txt"), "cambiato\n");
        assert!(dir.join("n.txt").exists());
        // Without the file in conflict the others go.
        discard_paths(&root, &all[..2], delete).unwrap();
        assert_eq!(read("a.txt"), "a\n");
        assert!(!dir.join("n.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A repository whose branch "altro" changes, deletes and adds the same files as "main".
    fn diverged(name: &str) -> (PathBuf, String) {
        let (dir, root) = repo(name);
        let put = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
        let all: Vec<String> =
            ["c.txt", "loro via.txt", "mio via.txt"].iter().map(|s| s.to_string()).collect();
        for name in &all {
            put(name, "0\n");
        }
        commit_files(&root, &all, "base");
        git(&root, &["branch", "-M", "main"]).unwrap();
        create_branch(&root, "altro", None).unwrap();
        put("c.txt", "loro\n");
        put("mio via.txt", "loro\n");
        std::fs::remove_file(dir.join("loro via.txt")).unwrap();
        commit_files(&root, &all, "loro");
        switch(&root, "main", false).unwrap();
        put("c.txt", "mio\n");
        put("loro via.txt", "mio\n");
        std::fs::remove_file(dir.join("mio via.txt")).unwrap();
        commit_files(&root, &all, "mio");
        (dir, root)
    }

    #[test]
    fn resolves_conflicts_with_either_version() {
        let all = ["c.txt".to_string(), "loro via.txt".into(), "mio via.txt".into()];
        for theirs in [false, true] {
            let (dir, root) = diverged(if theirs { "theirs" } else { "ours" });
            let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
            assert!(git(&root, &["merge", "altro"]).is_err());
            let now = status(&root).unwrap().unwrap();
            assert_eq!(now.operation, Some(Operation::Merge));
            assert_eq!(now.changes.len(), 3);
            // The marks of Git never reach the index, and the merge waits for every file.
            assert!(stage_paths(&root, &all[..1]).unwrap_err().contains("segni del conflitto"));
            assert!(finish(&root, "").is_err());
            resolve(&root, &all, theirs).unwrap();
            assert!(resolve(&root, &all, theirs).is_err());
            let (c, kept) = if theirs { ("loro\n", 2) } else { ("mio\n", 1) };
            assert_eq!(read("c.txt").unwrap(), c);
            assert_eq!(read(&all[kept]).unwrap(), c);
            assert!(read(&all[3 - kept]).is_none());
            // With "ours" nothing differs from HEAD, and the merge still needs its commit.
            finish(&root, if theirs { "" } else { "unito" }).unwrap();
            let now = status(&root).unwrap().unwrap();
            assert!(now.operation.is_none() && now.changes.is_empty());
            let last = &log(&root).unwrap()[0];
            assert_eq!(last.parents.len(), 2);
            let body = git(&root, &["log", "-1", "--format=%B"]).unwrap();
            assert!(!body.contains('#'), "{body}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn resolving_a_file_leaves_the_others_alone() {
        let (dir, root) = diverged("alone");
        std::fs::write(dir.join("altro mio.txt"), "1").unwrap();
        commit_files(&root, &["altro mio.txt".into()], "altro mio");
        std::fs::write(dir.join("altro mio.txt"), "2").unwrap();
        assert!(git(&root, &["merge", "altro"]).is_err());
        std::fs::write(dir.join("nuovo.txt"), "x").unwrap();
        // This side deleted the file: nothing is left to add.
        resolve(&root, &["mio via.txt".into()], false).unwrap();
        let code = |name: &str| {
            let now = status(&root).unwrap().unwrap();
            now.changes.into_iter().find(|c| c.path == name).map(|c| c.code)
        };
        assert_eq!(code("mio via.txt"), None);
        assert_eq!(code("altro mio.txt").unwrap(), " M");
        assert_eq!(code("nuovo.txt").unwrap(), "??");
        assert_eq!(code("c.txt").unwrap(), "UU");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finishes_a_cherry_pick_and_a_revert() {
        for (command, wanted) in [("cherry-pick", Operation::CherryPick), ("revert", Operation::Revert)] {
            for theirs in [false, true] {
                let (dir, root) = diverged(&format!("{command}-{theirs}"));
                // Neither commit is the last one: both stop on the same files.
                let from = if command == "revert" { "main~1" } else { "altro" };
                if command == "revert" {
                    std::fs::write(dir.join("c.txt"), "dopo\n").unwrap();
                    commit_files(&root, &["c.txt".into()], "dopo");
                }
                assert!(git(&root, &[command, from]).is_err());
                assert_eq!(status(&root).unwrap().unwrap().operation, Some(wanted));
                let left: Vec<String> = conflicted(&root).unwrap().into_iter().collect();
                resolve(&root, &left, theirs).unwrap();
                finish(&root, "").unwrap();
                let now = status(&root).unwrap().unwrap();
                assert!(now.operation.is_none() && now.changes.is_empty(), "{command} {theirs}");
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }

    #[test]
    fn finishes_and_aborts_a_rebase() {
        let (dir, root) = diverged("rebase");
        let before = git(&root, &["rev-parse", "HEAD"]).unwrap();
        assert!(finish(&root, "").is_err() && abort(&root).is_err());
        assert!(git(&root, &["rebase", "altro"]).is_err());
        assert_eq!(status(&root).unwrap().unwrap().operation, Some(Operation::Rebase));
        abort(&root).unwrap();
        assert_eq!(git(&root, &["rev-parse", "HEAD"]).unwrap(), before);
        assert!(status(&root).unwrap().unwrap().operation.is_none());

        assert!(git(&root, &["rebase", "altro"]).is_err());
        let all = ["c.txt".into(), "loro via.txt".into(), "mio via.txt".into()];
        // In a rebase the commit that arrives is the one of this branch.
        resolve(&root, &all, true).unwrap();
        finish(&root, "").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("c.txt")).unwrap(), "mio\n");
        let now = status(&root).unwrap().unwrap();
        assert!(now.operation.is_none() && now.changes.is_empty() && now.branch == "main");
        let _ = std::fs::remove_dir_all(&dir);

        // With the other side nothing is left of the commit, and Git drops it.
        let (dir, root) = diverged("rebase-current");
        assert!(git(&root, &["rebase", "altro"]).is_err());
        resolve(&root, &all, false).unwrap();
        finish(&root, "").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("c.txt")).unwrap(), "loro\n");
        let now = status(&root).unwrap().unwrap();
        assert!(now.operation.is_none() && now.changes.is_empty() && now.branch == "main");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pulls_when_both_branches_moved_on() {
        let (first, one) = repo("pull-one");
        let (server, bare) = repo("pull-server");
        let (second, two) = repo("pull-two");
        git(&bare, &["config", "receive.denyCurrentBranch", "ignore"]).unwrap();
        let commit_text = |dir: &Path, root: &str, name: &str, text: &str| {
            std::fs::write(dir.join(name), text).unwrap();
            commit_files(root, &[name.into()], text);
        };
        commit_text(&first, &one, "a.txt", "base");
        git(&one, &["branch", "-M", "main"]).unwrap();
        for root in [&one, &two] {
            git(root, &["remote", "add", "origin", &bare]).unwrap();
            // The settings of this computer must not decide the test.
            git(root, &["config", "pull.rebase", "false"]).unwrap();
            git(root, &["config", "--unset", "pull.rebase"]).unwrap();
        }
        git(&one, &["push", "-q", "-u", "origin", "main"]).unwrap();
        git(&two, &["fetch", "-q"]).unwrap();
        git(&two, &["checkout", "-q", "-b", "main", "--track", "origin/main"]).unwrap();
        commit_text(&first, &one, "a.txt", "uno");
        git(&one, &["push", "-q"]).unwrap();
        commit_text(&second, &two, "b.txt", "due");
        pull(&two).unwrap();
        assert_eq!(std::fs::read_to_string(second.join("a.txt")).unwrap(), "uno");
        // The same line on both sides: the message says what to do.
        commit_text(&first, &one, "a.txt", "tre");
        git(&one, &["push", "-q"]).unwrap();
        commit_text(&second, &two, "a.txt", "quattro");
        assert!(pull(&two).unwrap_err().starts_with("C'è un file in conflitto."));
        assert!(pull_or_undo(&two).unwrap_err().contains("già un'operazione"));
        assert_eq!(operation(&two).unwrap(), Some(Operation::Merge));
        abort(&two).unwrap();
        assert_eq!(std::fs::read_to_string(second.join("a.txt")).unwrap(), "quattro");
        // From the phone the files stay as they were, also those not committed.
        std::fs::write(second.join("b.txt"), "in corso").unwrap();
        assert!(pull_or_undo(&two).unwrap_err().contains("annullato"));
        assert!(operation(&two).unwrap().is_none());
        assert_eq!(std::fs::read_to_string(second.join("a.txt")).unwrap(), "quattro");
        assert_eq!(std::fs::read_to_string(second.join("b.txt")).unwrap(), "in corso");
        for dir in [first, server, second] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// Runs `work` in `dir` and stops it after a while. Returns its error and how long it took.
    fn stopped(dir: &str, work: impl FnOnce() -> Result<(), String> + Send) -> (String, Duration) {
        std::thread::scope(|scope| {
            let running = scope.spawn(|| {
                let start = Instant::now();
                (cancellable(dir, work).unwrap_err(), start.elapsed())
            });
            std::thread::sleep(Duration::from_millis(1500));
            cancel("un'altra cartella");
            assert!(!running.is_finished());
            cancel(dir);
            running.join().unwrap()
        })
    }

    #[test]
    fn stops_a_commit_whose_hook_never_ends() {
        let (dir, root) = repo("stop");
        std::fs::write(dir.join("a.txt"), "1\n").unwrap();
        stage_paths(&root, &["a.txt".into()]).unwrap();
        let hook = dir.join(".git/hooks/pre-commit");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        std::fs::write(&hook, "#!/bin/sh\nwhile true; do date +%s%N > vivo; sleep 0.2; done\n").unwrap();
        let (error, time) = stopped(&root, || commit(&root, "fermo"));
        assert_eq!(error, CANCELLED);
        // The hook is really gone: it writes no more.
        let last = std::fs::read(dir.join("vivo")).unwrap();
        std::thread::sleep(Duration::from_millis(1000));
        assert_eq!(std::fs::read(dir.join("vivo")).unwrap(), last);
        assert!(time < Duration::from_secs(20), "{time:?}");
        // The repository is not left locked, and the next operation is not stopped.
        assert!(!has_head(&root));
        std::fs::remove_file(&hook).unwrap();
        cancellable(&root, || commit(&root, "buono")).unwrap();
        assert!(has_head(&root));
        assert!(JOBS.lock().unwrap().iter().all(|j| j.dir != root));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stopped_clone_leaves_nothing() {
        let (dir, root) = repo("stop-clone");
        // A server that accepts the connection and never answers.
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/a/lento.git", server.local_addr().unwrap());
        let (error, _) = stopped(&root, || clone(&url, &root).map(drop));
        assert_eq!(error, CANCELLED);
        assert!(!dir.join("lento").exists());
        // What was there before stays.
        std::fs::create_dir(dir.join("lento")).unwrap();
        let (error, _) = stopped(&root, || clone(&url, &root).map(drop));
        assert_eq!(error, CANCELLED);
        assert!(dir.join("lento").is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_command_ends_at_its_limit() {
        let mut slow = Command::new("ping");
        slow.args(["-n", "60", "127.0.0.1"]);
        let start = Instant::now();
        let error = collect(slow, None, Some(Duration::from_millis(300)), |e| e.to_string()).unwrap_err();
        assert!(error.contains("operazione interrotta"), "{error}");
        assert!(start.elapsed() < Duration::from_secs(20));
        assert!(limit(&["status"]) < limit(&["push"]));
        assert_eq!(limit(&["clone"]), None);
    }

    #[test]
    fn a_folder_without_git_is_not_an_error() {
        let dir = std::env::temp_dir().join(format!("text-editor-nogit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(status(&dir.to_string_lossy()).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reading_the_status_writes_nothing() {
        let (dir, root) = repo("quiet");
        std::fs::write(dir.join("a.txt"), "1\n").unwrap();
        commit_files(&root, &["a.txt".into()], "base");
        // The same text with a new date: Git would write the date in the index.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        std::fs::write(dir.join("a.txt"), "1\n").unwrap();
        let date = || std::fs::metadata(dir.join(".git/index")).unwrap().modified().unwrap();
        let before = date();
        assert!(status(&root).unwrap().unwrap().changes.is_empty());
        assert_eq!(date(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn moves_more_files_than_a_command_line_can_hold() {
        let (dir, root) = repo("many");
        let folder = "una-cartella-con-un-nome-lungo/e-una-seconda-dentro";
        std::fs::create_dir_all(dir.join(folder)).unwrap();
        let paths: Vec<String> =
            (0..500).map(|i| format!("{folder}/file di prova però [{i}].txt")).collect();
        assert!(paths.join(" ").len() > 32_767);
        for path in &paths {
            std::fs::write(dir.join(path), "x\n").unwrap();
        }
        let codes = |code: &str| {
            let changes = status(&root).unwrap().unwrap().changes;
            changes.iter().filter(|c| c.code == code).count()
        };
        stage_paths(&root, &paths).unwrap();
        assert_eq!(codes("A "), 500);
        // Before and after the first commit the index is emptied in two ways.
        unstage_paths(&root, &paths).unwrap();
        assert_eq!(codes("??"), 500);
        commit_files(&root, &paths, "tanti");
        for path in &paths {
            std::fs::write(dir.join(path), "y\n").unwrap();
        }
        stage_paths(&root, &paths).unwrap();
        assert_eq!(codes("M "), 500);
        unstage_paths(&root, &paths).unwrap();
        assert_eq!(codes(" M"), 500);
        discard_paths(&root, &paths, delete).unwrap();
        assert!(status(&root).unwrap().unwrap().changes.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reverts_some_lines() {
        let (dir, root) = repo("revert");
        std::fs::write(dir.join("a.txt"), "1\n2\n3\n4\n5\n6\n7\n").unwrap();
        commit_files(&root, &["a.txt".into()], "base");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();

        // Changed, removed and added lines in three places; the middle one goes back.
        std::fs::write(dir.join("a.txt"), "1\nTWO\n3\n5\n6\nsix-b\n7\nend\n").unwrap();
        assert!(revert_lines(&root, "a.txt", &[(1, 1)]).is_err());
        revert_lines(&root, "a.txt", &[(3, 4)]).unwrap();
        assert_eq!(read("a.txt"), "1\nTWO\n3\n4\n5\n6\nsix-b\n7\nend\n");
        // The added lines at the end and in the middle.
        revert_lines(&root, "a.txt", &[(7, 7), (9, 9)]).unwrap();
        assert_eq!(read("a.txt"), "1\nTWO\n3\n4\n5\n6\n7\n");
        revert_lines(&root, "a.txt", &[(2, 2)]).unwrap();
        assert_eq!(read("a.txt"), "1\n2\n3\n4\n5\n6\n7\n");

        // Lines already in the index stay.
        std::fs::write(dir.join("a.txt"), "ONE\n2\n3\n4\n5\n6\nSEVEN\n").unwrap();
        stage_lines(&root, "a.txt", &[(1, 1)]).unwrap();
        revert_lines(&root, "a.txt", &[(1, 7)]).unwrap();
        assert_eq!(read("a.txt"), "ONE\n2\n3\n4\n5\n6\n7\n");

        // A new file cannot be reverted by lines.
        std::fs::write(dir.join("n.txt"), "n\n").unwrap();
        assert!(revert_lines(&root, "n.txt", &[(1, 1)]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
