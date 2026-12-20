//! The chat commands of the open folder: the `.md` files in `.agents/commands`, as in
//! Cursor. The file name is the command, the content is the prompt.
use serde::Serialize;
use std::fs;
use std::path::Path;

/// Largest command file read; a bigger one is left out.
const MAX_SIZE: u64 = 100 * 1024;
/// Most commands listed.
const MAX_COMMANDS: usize = 500;

#[derive(Serialize, Debug, PartialEq)]
pub struct Command {
    /// File name without ".md": what the user types after "/".
    name: String,
    content: String,
}

/// The commands in `<root>/.agents/commands`, sorted by name. A missing folder means
/// none. Subfolders, other extensions, empty and non-text files are left out.
fn list(root: &str) -> Vec<Command> {
    let dir = Path::new(root).join(".agents").join("commands");
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut commands: Vec<Command> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            let name = name.strip_suffix(".md").or_else(|| name.strip_suffix(".MD"))?;
            // A name must be typeable after "/" without spaces.
            if name.is_empty() || name.contains(char::is_whitespace) {
                return None;
            }
            // `metadata` follows links, so a link to a folder is refused here.
            let meta = fs::metadata(&path).ok()?;
            if !meta.is_file() || meta.len() > MAX_SIZE {
                return None;
            }
            let content = String::from_utf8(fs::read(&path).ok()?).ok()?;
            let content = content.trim_start_matches('\u{feff}').trim().to_string();
            (!content.is_empty()).then(|| Command {
                name: name.to_string(),
                content,
            })
        })
        .collect();
    commands.sort_by_key(|c| c.name.to_lowercase());
    commands.truncate(MAX_COMMANDS);
    commands
}

#[tauri::command]
pub async fn list_commands(root: String) -> Result<Vec<Command>, String> {
    tauri::async_runtime::spawn_blocking(move || list(&root))
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_only_markdown_files_of_the_commands_folder() {
        let root = std::env::temp_dir().join(format!("text-editor-commands-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join(".agents").join("commands");
        fs::create_dir_all(dir.join("sub.md")).unwrap();
        fs::write(dir.join("review.md"), "\u{feff}# Review\n\nCheck it.\n").unwrap();
        fs::write(dir.join("Atest.md"), "Run tests").unwrap();
        fs::write(dir.join("empty.md"), "  \n").unwrap();
        fs::write(dir.join("notes.txt"), "x").unwrap();
        fs::write(dir.join("with space.md"), "x").unwrap();
        fs::write(dir.join("bin.md"), b"a\xff").unwrap();
        fs::write(root.join("outside.md"), "x").unwrap();
        let found = list(&root.to_string_lossy());
        let names: Vec<_> = found.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Atest", "review"]);
        assert_eq!(found[1].content, "# Review\n\nCheck it.");
        assert!(list(&root.join("none").to_string_lossy()).is_empty());
        fs::remove_dir_all(root).unwrap();
    }
}
