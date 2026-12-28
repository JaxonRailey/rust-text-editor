//! The files of the open folder that the chat may send: first their names, then the
//! content of the ones the user names.
use crate::encoding;
use crate::search::walker;
use serde::Serialize;
use std::fs;
use std::path::Path;

/// Most text sent in one question.
const MAX_TOTAL: usize = 400 * 1024;
/// Most names listed, so a huge folder stays quick.
const MAX_NAMES: usize = 20_000;

#[derive(Serialize, Debug, PartialEq)]
pub struct ContextName {
    path: String,
    /// Path inside the folder, with "/".
    relative: String,
}

#[derive(Serialize)]
pub struct ContextFile {
    path: String,
    relative: String,
    content: String,
}

#[derive(Serialize)]
pub struct Context {
    files: Vec<ContextFile>,
    /// Named files left out: too large, binary or unreadable.
    skipped: Vec<String>,
}

/// Names that must not leave the computer, or are only noise for a model.
/// Dot files (.env, .npmrc) are all left out.
fn excluded(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with('.')
        || matches!(
            name.as_str(),
            "config.json" | "credentials.json" | "secrets.json" | "id_rsa" | "id_ed25519"
        )
        || matches!(
            name.as_str(),
            "package-lock.json" | "pnpm-lock.yaml" | "yarn.lock" | "cargo.lock" | "composer.lock"
        )
        || [".pem", ".key", ".pfx", ".p12"].iter().any(|e| name.ends_with(e))
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// The files the chat may send, without reading them. It follows `.gitignore` and
/// leaves out hidden folders, `node_modules` and secrets.
fn list(root: &str, limit: usize) -> Vec<ContextName> {
    let mut walker = walker(root);
    // Hidden folders (.backup, .ssh, .git) stay out as a whole.
    walker.filter_entry(|e| {
        e.depth() == 0
            || (e.file_name() != "node_modules" && !e.file_name().to_string_lossy().starts_with('.'))
    });
    walker
        .build()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .filter(|e| !excluded(&e.file_name().to_string_lossy()))
        .take(limit)
        .map(|e| ContextName {
            path: e.path().to_string_lossy().into_owned(),
            relative: relative(Path::new(root), e.path()),
        })
        .collect()
}

/// Reads the named files, in order, until the total limit.
fn read(root: &str, relatives: &[String], max_total: usize) -> Context {
    let mut context = Context {
        files: Vec::new(),
        skipped: Vec::new(),
    };
    let mut total = 0;
    for name in relatives {
        // The same rules as the list: a name typed elsewhere cannot reach a secret.
        let hidden = name.split(['/', '\\']).any(excluded);
        let path = crate::remote::inside(root, name).ok().filter(|_| !hidden);
        let content = path.as_deref().and_then(|p| {
            let room = max_total.saturating_sub(total);
            if fs::metadata(p).ok()?.len() as usize > room {
                return None;
            }
            let (text, _) = encoding::decode(&fs::read(p).ok()?).ok()?;
            // Other encodings may take more room as UTF-8.
            (text.len() <= room).then_some(text)
        });
        match (path, content) {
            (Some(path), Some(content)) => {
                total += content.len();
                context.files.push(ContextFile {
                    path: path.to_string_lossy().into_owned(),
                    relative: name.replace('\\', "/"),
                    content,
                });
            }
            _ => context.skipped.push(name.clone()),
        }
    }
    context
}

#[tauri::command]
pub async fn folder_files(root: String) -> Result<Vec<ContextName>, String> {
    tauri::async_runtime::spawn_blocking(move || list(&root, MAX_NAMES))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn read_context(root: String, relatives: Vec<String>) -> Result<Context, String> {
    tauri::async_runtime::spawn_blocking(move || read(&root, &relatives, MAX_TOTAL))
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_without_secrets_and_reads_only_what_fits() {
        let root = std::env::temp_dir().join(format!("text-editor-context-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for dir in ["src", "node_modules", ".backup"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        for (name, text) in [
            ("src/a.txt", "uno"),
            (".gitignore", "skip.txt\n"),
            ("skip.txt", "x"),
            (".env", "SECRET"),
            ("config.json", "SECRET"),
            ("server.pem", "SECRET"),
            ("node_modules/m.js", "x"),
            (".backup/old.txt", "x"),
            ("big.txt", "0123456789012345"),
            ("z.txt", "123456789"),
        ] {
            fs::write(root.join(name), text).unwrap();
        }
        fs::write(root.join("bin"), b"a\0").unwrap();
        let dir = root.to_string_lossy().into_owned();

        let names: Vec<_> = list(&dir, 100).into_iter().map(|n| n.relative).collect();
        assert_eq!(names, ["big.txt", "bin", "src/a.txt", "z.txt"]);
        assert_eq!(list(&dir, 1).len(), 1);

        let ask = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        // big.txt is over the total, bin is binary, the secrets are refused by name.
        let context = read(&dir, &ask(&["src/a.txt", "big.txt", "bin", "z.txt", ".env", "config.json", "../x"]), 12);
        let read: Vec<_> = context.files.iter().map(|f| f.relative.as_str()).collect();
        assert_eq!(read, ["src/a.txt", "z.txt"]);
        assert_eq!(context.skipped, ["big.txt", "bin", ".env", "config.json", "../x"]);

        // A file in Windows-1252 goes as the editor shows it.
        fs::write(root.join("ansi.txt"), b"perch\xE9").unwrap();
        let context = super::read(&dir, &ask(&["ansi.txt"]), 12);
        assert_eq!(context.files[0].content, "perch\u{e9}");
        fs::remove_dir_all(root).unwrap();
    }
}
