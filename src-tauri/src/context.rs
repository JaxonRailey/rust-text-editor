//! The files of the open folder, read to give the chat its context.
use crate::search::walker;
use serde::Serialize;
use std::fs;

const MAX_FILE_SIZE: u64 = 100 * 1024;
const MAX_TOTAL: usize = 400 * 1024;

#[derive(Serialize)]
pub struct ContextFile {
    path: String,
    /// Path inside the folder, with "/".
    relative: String,
    content: String,
}

#[derive(Serialize)]
pub struct Context {
    files: Vec<ContextFile>,
    /// Text files left out because of their size.
    skipped: usize,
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

/// Name and content of every file of the folder the chat may see.
pub(crate) fn files(root: &str) -> Vec<(String, String)> {
    collect(root, MAX_FILE_SIZE, MAX_TOTAL)
        .files
        .into_iter()
        .map(|f| (f.relative, f.content))
        .collect()
}

fn collect(root: &str, max_file: u64, max_total: usize) -> Context {
    let mut context = Context {
        files: Vec::new(),
        skipped: 0,
    };
    let mut total = 0;
    let mut walker = walker(root);
    // Hidden folders (.backup, .ssh, .git) stay out as a whole.
    walker.filter_entry(|e| {
        e.depth() == 0
            || (e.file_name() != "node_modules" && !e.file_name().to_string_lossy().starts_with('.'))
    });
    for entry in walker.build().filter_map(Result::ok) {
        if !entry.file_type().is_some_and(|t| t.is_file())
            || excluded(&entry.file_name().to_string_lossy())
        {
            continue;
        }
        if entry.metadata().is_ok_and(|m| m.len() > max_file) {
            context.skipped += 1;
            continue;
        }
        let Ok(bytes) = fs::read(entry.path()) else {
            continue;
        };
        if bytes.contains(&0) {
            continue;
        }
        let Ok(content) = String::from_utf8(bytes) else {
            continue;
        };
        if total + content.len() > max_total {
            context.skipped += 1;
            continue;
        }
        total += content.len();
        let path = entry.path();
        context.files.push(ContextFile {
            relative: path
                .strip_prefix(root)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/"),
            path: path.to_string_lossy().into_owned(),
            content,
        });
    }
    context
}

#[tauri::command]
pub async fn folder_context(root: String) -> Result<Context, String> {
    tauri::async_runtime::spawn_blocking(move || collect(&root, MAX_FILE_SIZE, MAX_TOTAL))
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_out_secrets_ignored_and_oversized_files() {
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
        let context = collect(&root.to_string_lossy(), 10, 10);
        let names: Vec<_> = context.files.iter().map(|f| f.relative.as_str()).collect();
        assert_eq!(names, ["src/a.txt"]);
        // big.txt is over the file cap, z.txt over the total.
        assert_eq!(context.skipped, 2);
        fs::remove_dir_all(root).unwrap();
    }
}
