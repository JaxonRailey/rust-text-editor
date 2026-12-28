//! The commands of the remote control: text in, text out, on the open folder.
use crate::{files, git, search};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub const HELP: &str = "Comandi sul progetto aperto nell'IDE:

File e cartelle
/ls [cartella]
/cat file
/scrivi file (il contenuto va dalla riga sotto; sostituisce il file)
/aggiungi file (testo dalla riga sotto, in coda al file)
/nuovo file
/cartella nome
/rinomina percorso nuovo-nome
/sposta percorso cartella (\".\" è la radice)
/copia file
/elimina percorso (va nel Cestino)
/cerca testo

Git
/git
/diff file
/commit messaggio (tutte le modifiche)
/pull
/push

Terminale
/run comando (PowerShell nella cartella del progetto, massimo 60 secondi; va acceso nelle impostazioni dell'IDE)

Condivisione
Un messaggio senza \"/\" compare nel pannello Telegram dell'IDE.
Foto e file vengono salvati nella cartella \"telegram\" del progetto (massimo 20 MB).

Assistente
/ai domanda (la conversazione compare nel pannello dell'assistente, che può modificare i file)
/nuova azzera la conversazione.
/stato mostra il progetto aperto.

Racchiudi tra virgolette i percorsi con spazi.";

const RUN_TIMEOUT: Duration = Duration::from_secs(60);
/// After this wait the bot answers anyway: a large folder, or a question from Windows.
const DELETE_WAIT: Duration = Duration::from_secs(20);
/// Output kept from each stream of a command: the end matters most.
const MAX_OUTPUT: usize = 16 * 1024;

/// The reply to a command, and whether files or the repository may have changed.
#[derive(Debug)]
pub struct Reply {
    pub text: String,
    pub changed: bool,
}

fn read(text: impl Into<String>) -> Result<Reply, String> {
    Ok(Reply {
        text: text.into(),
        changed: false,
    })
}

fn done(text: impl Into<String>) -> Result<Reply, String> {
    Ok(Reply {
        text: text.into(),
        changed: true,
    })
}

/// Splits "/cmd@bot rest" into the command and the rest, newlines kept.
pub fn parse(text: &str) -> (String, &str) {
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    let command = text[..end].split('@').next().unwrap_or("").to_lowercase();
    let rest = &text[end..];
    // Only the space or newline after the command: indentation is content.
    let rest = rest
        .strip_prefix("\r\n")
        .or_else(|| rest.strip_prefix([' ', '\n']))
        .unwrap_or(rest);
    (command, rest)
}

/// Words separated by spaces; double quotes keep spaces together.
fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut started) = (false, false);
    for c in text.chars() {
        if c == '"' {
            quoted = !quoted;
            started = true;
        } else if c.is_whitespace() && !quoted {
            if started {
                words.push(std::mem::take(&mut word));
                started = false;
            }
        } else {
            word.push(c);
            started = true;
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// A whole argument taken as one path: quotes are optional.
fn single(text: &str) -> &str {
    let text = text.trim();
    text.strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .unwrap_or(text)
}

/// A path inside the project. It refuses "..", absolute paths and links that leave it.
/// It refuses the files of Git too: its hooks and its settings run programs.
pub fn inside(root: &str, relative: &str) -> Result<PathBuf, String> {
    const OUTSIDE: &str = "Il percorso deve stare dentro il progetto.";
    const GIT: &str = "I file di Git non si possono leggere né modificare da qui.";
    let in_git = |p: &Path| p.components().any(|c| c.as_os_str().eq_ignore_ascii_case(".git"));
    let mut path = PathBuf::from(root);
    for part in Path::new(relative).components() {
        match part {
            Component::Normal(name) => {
                files::check_name(&name.to_string_lossy())?;
                path.push(name);
            }
            Component::CurDir => {}
            _ => return Err(OUTSIDE.into()),
        }
    }
    if in_git(Path::new(relative)) {
        return Err(GIT.into());
    }
    // The nearest part that exists shows where the links really lead.
    let real_root = fs::canonicalize(root).map_err(|e| e.to_string())?;
    let existing = path
        .ancestors()
        .find(|p| fs::symlink_metadata(p).is_ok())
        .ok_or(OUTSIDE)?;
    let real = fs::canonicalize(existing).map_err(|_| OUTSIDE)?;
    // The real name also catches short names and links that lead into .git.
    match real.strip_prefix(&real_root) {
        Ok(real) if in_git(real) => Err(GIT.into()),
        Ok(_) => Ok(path),
        Err(_) => Err(OUTSIDE.into()),
    }
}

/// Like `inside`, but the project folder itself is not allowed.
fn item(root: &str, relative: &str) -> Result<PathBuf, String> {
    let path = inside(root, relative)?;
    if relative.trim().is_empty() || path == Path::new(root) {
        Err("Indica un file o una cartella del progetto.".into())
    } else {
        Ok(path)
    }
}

fn string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn shown(root: &str, path: &str) -> String {
    Path::new(path)
        .strip_prefix(root)
        .map_or_else(|_| path.to_string(), string)
}

#[derive(serde::Serialize)]
pub struct ProjectFile {
    path: String,
    exists: bool,
}

/// A file of the project named by the chat assistant.
/// `create` makes it, empty, when it is missing.
#[tauri::command(async)]
pub fn project_file(root: String, relative: String, create: bool) -> Result<ProjectFile, String> {
    let path = item(&root, &relative)?;
    let exists = path.is_file();
    if create && !exists {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        fs::File::create_new(&path).map_err(|e| e.to_string())?;
    }
    Ok(ProjectFile {
        path: string(&path),
        exists,
    })
}

/// The folder and the name of a new file or folder.
fn parent_and_name(root: &str, relative: &str) -> Result<(String, String), String> {
    let path = item(root, relative)?;
    let parent = path.parent().ok_or("Percorso non valido.")?;
    let name = path.file_name().ok_or("Percorso non valido.")?;
    Ok((string(parent), name.to_string_lossy().into_owned()))
}

/// Keeps the end of a stream, so a long command cannot fill the memory.
fn tail(mut stream: impl Read + Send + 'static) -> mpsc::Receiver<String> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut chunk = [0; 4096];
        while let Ok(n @ 1..) = stream.read(&mut chunk) {
            kept.extend_from_slice(&chunk[..n]);
            if kept.len() > MAX_OUTPUT {
                kept.drain(..kept.len() - MAX_OUTPUT);
            }
        }
        let _ = send.send(String::from_utf8_lossy(&kept).into_owned());
    });
    receive
}

/// Runs a PowerShell command in the folder, without input.
/// After the timeout the whole process tree is stopped.
fn run(root: &str, command: &str, timeout: Duration) -> Result<String, String> {
    const NO_WINDOW: u32 = 0x0800_0000;
    use std::os::windows::process::CommandExt;
    if command.trim().is_empty() {
        return Err("Scrivi il comando: /run comando".into());
    }
    let script = format!(
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; $OutputEncoding=[Text.Encoding]::UTF8; \
         $ProgressPreference='SilentlyContinue'; {command}"
    );
    let mut child = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;
    let out = tail(child.stdout.take().ok_or("Nessun output.")?);
    let err = tail(child.stderr.take().ok_or("Nessun output.")?);
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break Some(status);
        }
        if start.elapsed() > timeout {
            let _ = Command::new("taskkill")
                .args(["/T", "/F", "/PID", &child.id().to_string()])
                .creation_flags(NO_WINDOW)
                .output();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    // A program left running by the command can keep the pipes open: do not wait for it.
    let wait = Duration::from_secs(2);
    let mut text = out.recv_timeout(wait).unwrap_or_default();
    text.push_str(&err.recv_timeout(wait).unwrap_or_default());
    let end = match status {
        Some(s) if s.success() => "[finito]".to_string(),
        Some(s) => format!("[uscita con codice {}]", s.code().unwrap_or(-1)),
        None => format!("[interrotto dopo {} secondi]", timeout.as_secs()),
    };
    Ok(format!("{}\n{end}", text.trim_end()).trim_start().to_string())
}

fn list(root: &str, relative: &str) -> Result<String, String> {
    let dir = inside(root, single(relative))?;
    let entries = files::list_dir(string(&dir))?;
    if entries.is_empty() {
        return Ok("Cartella vuota.".into());
    }
    let lines: Vec<String> = entries
        .iter()
        .map(|e| {
            if e.is_dir {
                format!("{}/", e.name)
            } else {
                e.name.clone()
            }
        })
        .collect();
    Ok(lines.join("\n"))
}

fn find(root: &str, query: &str) -> Result<String, String> {
    let results = search::run(root, query, &search::Options::default())?;
    if results.total == 0 {
        return Ok("Nessun risultato.".into());
    }
    let mut lines = Vec::new();
    for file in &results.files {
        for hit in &file.matches {
            lines.push(format!(
                "{}:{}: {}{}{}",
                file.relative, hit.line, hit.before, hit.hit, hit.after
            ));
        }
    }
    let total = results.total;
    Ok(format!("{total} risultati\n{}", lines.join("\n")))
}

fn repository(root: &str) -> Result<git::Status, String> {
    git::status(root)?.ok_or_else(|| "La cartella non è un repository Git.".into())
}

fn git_summary(root: &str) -> Result<String, String> {
    let status = repository(root)?;
    let mut lines = vec![format!(
        "Ramo {} · avanti {} · indietro {}",
        status.branch, status.ahead, status.behind
    )];
    if status.changes.is_empty() {
        lines.push("Nessuna modifica.".into());
    }
    lines.extend(status.changes.iter().map(|c| format!("{} {}", c.code, c.path)));
    Ok(lines.join("\n"))
}

fn commit(root: &str, message: &str) -> Result<String, String> {
    let status = repository(root)?;
    // The choice between two versions is made where the files can be read.
    if git::has_conflicts(&status.root)? {
        return Err("Ci sono file in conflitto. Risolvili nell'editor.".into());
    }
    let paths: Vec<String> = status
        .changes
        .iter()
        .flat_map(|c| std::iter::once(c.path.clone()).chain(c.orig_path.clone()))
        .collect();
    if paths.is_empty() {
        return Err("Nessuna modifica da salvare.".into());
    }
    git::stage_paths(&status.root, &paths)?;
    git::commit(&status.root, message)?;
    Ok(format!("Commit creato con {} file.", status.changes.len()))
}

fn diff(root: &str, relative: &str) -> Result<String, String> {
    let status = repository(root)?;
    let wanted = single(relative).replace('\\', "/");
    let change = status
        .changes
        .iter()
        .find(|c| c.path == wanted)
        .ok_or("Nessuna modifica per questo file. Usa /git per l'elenco.")?;
    let text = git::diff(&status.root, &change.path, change.code == "??")?;
    // The diff carries the whole file: keep the changed lines and their neighbours.
    let lines: Vec<&str> = text.lines().skip_while(|l| !l.starts_with("@@")).collect();
    let lines = if lines.is_empty() {
        text.lines().collect()
    } else {
        lines
    };
    let changed = |l: &&str| l.starts_with('+') || l.starts_with('-');
    let near: Vec<&str> = (0..lines.len())
        .filter(|&i| {
            lines[i.saturating_sub(2)..(i + 3).min(lines.len())]
                .iter()
                .any(changed)
        })
        .map(|i| lines[i])
        .collect();
    Ok(near.join("\n"))
}

/// Runs one command on the open folder. `root` is `None` when no folder is open.
/// Without `programs` ("/run" is off) Git runs no hook: a hook may be a file of the project,
/// or use one, and the phone can write those.
pub fn execute(root: Option<&str>, command: &str, rest: &str, programs: bool) -> Result<Reply, String> {
    let root = root.ok_or("Nessuna cartella aperta nell'IDE.")?;
    if programs {
        return perform(root, command, rest);
    }
    let names: &[&str] = match command {
        "/commit" => &["pre-commit", "prepare-commit-msg", "commit-msg", "post-commit"],
        "/pull" => &["pre-merge-commit", "commit-msg", "post-merge", "pre-rebase", "post-rewrite"],
        "/push" => &["pre-push"],
        _ => &[],
    };
    let skipped = !names.is_empty() && git::has_hook(root, names);
    // Git LFS sends its files from this hook: without it the remote would miss them.
    if skipped && command == "/push" {
        return Err("Il repository ha un hook pre-push, che da Telegram parte solo con /run acceso. Fai il push dall'IDE.".into());
    }
    let mut reply = git::without_hooks(|| perform(root, command, rest))?;
    if skipped {
        reply.text.push_str("\nGli hook del repository non sono partiti, perché /run è spento.");
    }
    Ok(reply)
}

fn perform(root: &str, command: &str, rest: &str) -> Result<Reply, String> {
    let args = words(rest);
    let arg = |i: usize, usage: &str| {
        args.get(i)
            .map(String::as_str)
            .ok_or_else(|| format!("Uso: {usage}"))
    };
    match command {
        "/stato" => {
            let git = git_summary(root).unwrap_or_else(|e| e);
            read(format!("Progetto: {root}\n{git}"))
        }
        "/ls" => read(list(root, rest)?),
        "/cat" => {
            let content = files::read_file(string(&item(root, single(rest))?))?.content;
            read(if content.is_empty() {
                "File vuoto.".into()
            } else {
                content
            })
        }
        "/scrivi" | "/aggiungi" => {
            let (name, body) = rest
                .split_once('\n')
                .ok_or_else(|| format!("Uso: {command} file, poi il testo dalla riga sotto."))?;
            let path = item(root, single(name))?;
            // Appending keeps the encoding the file has.
            let mut encoding = None;
            let mut content = if command == "/aggiungi" && path.exists() {
                let file = files::read_file(string(&path))?;
                encoding = Some(file.encoding.to_string());
                let mut old = file.content;
                if !old.is_empty() && !old.ends_with('\n') {
                    old.push('\n');
                }
                old
            } else {
                String::new()
            };
            content.push_str(body);
            content.push('\n');
            files::write_file(string(&path), content, None, encoding).map_err(|e| {
                if e == crate::encoding::UNENCODABLE {
                    "Il file è in Windows-1252 e il testo ha caratteri che non può contenere.".into()
                } else {
                    e
                }
            })?;
            done(format!("Salvato {}.", shown(root, &string(&path))))
        }
        "/nuovo" => {
            let (dir, name) = parent_and_name(root, single(rest))?;
            let path = files::create_file(dir, name)?;
            done(format!("Creato {}.", shown(root, &path)))
        }
        "/cartella" => {
            let (dir, name) = parent_and_name(root, single(rest))?;
            let path = files::create_dir(dir, name)?;
            done(format!("Creata la cartella {}.", shown(root, &path)))
        }
        "/rinomina" => {
            let usage = "/rinomina percorso nuovo-nome";
            let from = item(root, arg(0, usage)?)?;
            let name = arg(1, usage)?;
            // The new name follows the same rules: a folder must not become ".git".
            inside(root, name)?;
            let path = files::rename_path(string(&from), name.into())?;
            done(format!("Ora si chiama {}.", shown(root, &path)))
        }
        "/sposta" => {
            let usage = "/sposta percorso cartella";
            let from = item(root, arg(0, usage)?)?;
            let to = inside(root, arg(1, usage)?)?;
            let path = files::move_path(string(&from), string(&to))?;
            done(format!("Spostato in {}.", shown(root, &path)))
        }
        "/copia" => {
            let path = files::duplicate_file(string(&item(root, single(rest))?))?;
            done(format!("Creata la copia {}.", shown(root, &path)))
        }
        "/elimina" => {
            let path = item(root, single(rest))?;
            let name = shown(root, &string(&path));
            // What cannot go to the Recycle Bin makes Windows ask on the PC. The bot must
            // not wait for an answer that may never come: the question stays on screen.
            let (send, receive) = mpsc::channel();
            let target = string(&path);
            std::thread::spawn(move || {
                let _ = send.send(files::delete_path(target));
            });
            match receive.recv_timeout(DELETE_WAIT) {
                Ok(result) => {
                    result?;
                    done(format!("{name} è nel Cestino."))
                }
                Err(_) => done(format!(
                    "{name}: l'eliminazione è ancora in corso, oppure Windows chiede conferma sul PC."
                )),
            }
        }
        "/cerca" => read(find(root, rest.trim())?),
        "/git" => read(git_summary(root)?),
        "/diff" => read(diff(root, rest)?),
        "/commit" => done(commit(root, rest.trim())?),
        "/pull" => {
            git::pull_or_undo(&repository(root)?.root)?;
            done("Pull completato.")
        }
        "/push" => {
            git::push(&repository(root)?.root)?;
            done("Push completato.")
        }
        "/run" => done(run(root, rest, RUN_TIMEOUT)?),
        _ => Err("Comando sconosciuto. /aiuto mostra l'elenco.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_the_assistant_only_project_files() {
        let root = std::env::temp_dir().join(format!("text-editor-ai-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join(".git")).unwrap();
        let ask = |name: &str, create| project_file(string(&root), name.into(), create);
        assert!(ask(".git/hooks/pre-commit", true).is_err());
        assert!(ask(".GIT/config", false).is_err());
        assert!(ask("../fuori.txt", true).is_err());
        assert!(!ask("src/nuovo.txt", false).unwrap().exists);
        assert!(!root.join("src").exists());
        ask("src/nuovo.txt", true).unwrap();
        assert!(ask("src/nuovo.txt", true).unwrap().exists);
        fs::remove_dir_all(root).unwrap();
    }

    fn project(name: &str) -> (PathBuf, String) {
        let root = std::env::temp_dir().join(format!("text-editor-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sub")).unwrap();
        let text = string(&root);
        (root, text)
    }

    #[test]
    fn splits_commands_and_arguments() {
        assert_eq!(parse("/Cat@my_bot a.txt"), ("/cat".into(), "a.txt"));
        assert_eq!(parse("/scrivi a\n  x\n"), ("/scrivi".into(), "a\n  x\n"));
        assert_eq!(parse("/git"), ("/git".into(), ""));
        assert_eq!(words(r#""a b.txt"  c """#), ["a b.txt", "c", ""]);
    }

    #[test]
    fn keeps_paths_inside_the_project() {
        let (root, dir) = project("inside");
        assert_eq!(inside(&dir, "sub/a.txt").unwrap(), root.join("sub").join("a.txt"));
        for bad in ["..", "sub/../..", r"C:\Windows", r"\Windows", "/etc", "a:b"] {
            assert!(inside(&dir, bad).is_err(), "{bad}");
        }
        assert!(item(&dir, "").is_err());
        assert!(item(&dir, ".").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn works_on_files() {
        let (root, dir) = project("commands");
        let run = |text: &str| {
            let (command, rest) = parse(text);
            execute(Some(&dir), &command, rest, false).map(|r| r.text)
        };
        run("/scrivi sub/a b.txt\nuno").unwrap();
        run("/aggiungi \"sub/a b.txt\"\ndue").unwrap();
        assert_eq!(run("/cat sub/a b.txt").unwrap(), "uno\ndue\n");
        run("/rinomina \"sub/a b.txt\" c.txt").unwrap();
        run("/sposta sub/c.txt .").unwrap();
        run("/copia c.txt").unwrap();
        run("/cartella nuova").unwrap();
        run("/nuovo nuova/d.md").unwrap();
        assert_eq!(run("/ls").unwrap(), "nuova/\nsub/\nc copia.txt\nc.txt");
        assert!(run("/cerca due").unwrap().contains("c.txt:2: due"));
        assert!(run("/cat ../x").is_err());
        assert!(run("/boh").is_err());
        assert!(execute(None, "/ls", "", false).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    /// A repository with one commit.
    fn repository_of(name: &str) -> (PathBuf, String) {
        let (root, dir) = project(name);
        fs::write(root.join("a.txt"), "uno\n").unwrap();
        for args in [
            &["init", "-q"][..],
            &["config", "user.name", "Prova"],
            &["config", "user.email", "prova@example.com"],
            &["config", "core.hooksPath", ".git/hooks"],
            &["add", "-A"],
            &["commit", "-q", "-m", "uno"],
        ] {
            assert!(Command::new("git").current_dir(&root).args(args).status().unwrap().success());
        }
        (root, dir)
    }

    #[test]
    fn keeps_the_phone_out_of_git() {
        let (root, dir) = repository_of("git-files");
        let config = fs::read(root.join(".git/config")).unwrap();
        // Its own second name, whether or not the disk gives short names.
        let link = Command::new("cmd").args(["/c", "mklink", "/J", "link", ".git"]).current_dir(&root).output();
        assert!(link.unwrap().status.success());
        fs::write(root.join("hooks"), "x").unwrap();
        for text in [
            "/scrivi .git/hooks/pre-commit\nx",
            "/scrivi .GIT/config\nx",
            "/scrivi sub/.git/config\nx",
            "/scrivi sub/../.git/config\nx",
            "/scrivi link/config\nx",
            "/aggiungi .git/config\nx",
            "/nuovo .git/nuovo",
            "/nuovo sub/.git",
            "/cartella .git/nuova",
            "/cartella sub/.git",
            "/rinomina .git/config vecchio",
            "/rinomina sub .git",
            "/sposta hooks .git",
            "/sposta hooks link",
            "/sposta .git/config .",
            "/copia .git/config",
            "/elimina .git",
            "/elimina .git/config",
            "/cat .git/config",
            "/ls .git",
        ] {
            let (command, rest) = parse(text);
            for programs in [false, true] {
                assert!(execute(Some(&dir), &command, rest, programs).is_err(), "{text}");
            }
        }
        assert_eq!(fs::read(root.join(".git/config")).unwrap(), config);
        assert!(!root.join("sub/.git").exists() && root.join("hooks").exists());
        // Names that only look alike.
        execute(Some(&dir), "/scrivi", ".gitignore\nlink", false).unwrap();
        execute(Some(&dir), "/cartella", ".github", false).unwrap();
        execute(Some(&dir), "/scrivi", ".github/a.yml\nx", false).unwrap();
        fs::remove_dir(root.join("link")).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hooks_need_the_run_command() {
        let (root, dir) = repository_of("hooks");
        let tell = |command: &str, rest: &str, programs| {
            execute(Some(&dir), command, rest, programs).map(|r| r.text)
        };
        // The hooks may be files of the project, as with Husky.
        let config = ["config", "core.hooksPath", ".husky"];
        assert!(Command::new("git").current_dir(&root).args(config).status().unwrap().success());
        tell("/cartella", ".husky", false).unwrap();
        // The open folder may be inside the repository.
        let inner = string(&root.join("sub"));
        tell("/scrivi", ".husky/pre-commit\n#!/bin/sh\necho x > eseguito.txt", false).unwrap();
        let text = execute(Some(&inner), "/commit", "due", false).unwrap().text;
        assert!(text.contains("non sono partiti"), "{text}");
        assert!(!root.join("eseguito.txt").exists());

        tell("/scrivi", "b.txt\nx", true).unwrap();
        let text = tell("/commit", "tre", true).unwrap();
        assert!(!text.contains("non sono partiti"), "{text}");
        assert!(root.join("eseguito.txt").exists());

        // Without a pre-push hook the push works, also with "/run" off.
        let remote = std::env::temp_dir().join(format!("text-editor-hooks-remote-{}", std::process::id()));
        let _ = fs::remove_dir_all(&remote);
        let address = string(&remote);
        for args in [&["init", "-q", "--bare", &address][..], &["remote", "add", "origin", &address]] {
            assert!(Command::new("git").current_dir(&root).args(args).status().unwrap().success());
        }
        assert_eq!(tell("/push", "", false).unwrap(), "Push completato.");
        assert!(fs::read_dir(remote.join("refs/heads")).unwrap().next().is_some());
        fs::remove_dir_all(remote).unwrap();

        tell("/scrivi", ".husky/pre-push\n#!/bin/sh\necho x > push.txt", false).unwrap();
        assert!(tell("/push", "", false).unwrap_err().contains("pre-push"));
        assert!(!root.join("push.txt").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_folder_cannot_pose_as_a_repository() {
        let (root, dir) = project("finto");
        let run = |text: &str| {
            let (command, rest) = parse(text);
            execute(Some(&dir), &command, rest, false).map(|r| r.text)
        };
        run("/cartella objects").unwrap();
        run("/cartella refs").unwrap();
        run("/scrivi HEAD\nref: refs/heads/main").unwrap();
        run("/scrivi config\n[core]\nbare = false\nworktree = .\n[filter \"x\"]\nclean = echo x > eseguito.txt; cat").unwrap();
        run("/scrivi .gitattributes\n* filter=x").unwrap();
        assert!(run("/commit prova").is_err());
        assert!(!root.join("eseguito.txt").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn runs_commands_and_stops_the_slow_ones() {
        let (root, dir) = project("run");
        let text = run(&dir, "Write-Output \"città con spazi\"", RUN_TIMEOUT).unwrap();
        assert_eq!(text, "città con spazi\n[finito]");
        assert!(run(&dir, "exit 3", RUN_TIMEOUT).unwrap().contains("codice 3"));
        let slow = run(&dir, "Start-Sleep 30", Duration::from_secs(2)).unwrap();
        assert!(slow.contains("interrotto"), "{slow}");
        fs::remove_dir_all(root).unwrap();
    }
}
