//! The chat commands of the open folder: the `.md` files in `.agents/commands`, as in
//! Cursor. The file name is the command, the content is the prompt. The skills are
//! offered with them: "/name" puts the instructions of the skill in the question.
use crate::skills;
use serde::Serialize;
use std::fs;
use std::path::Path;
use tauri::{AppHandle, Manager};

/// Largest command file read; a bigger one is left out.
const MAX_SIZE: u64 = 100 * 1024;
/// Most commands listed.
const MAX_COMMANDS: usize = 500;

#[derive(Serialize, Debug, PartialEq)]
pub struct Command {
    /// File name without ".md": what the user types after "/".
    name: String,
    content: String,
    /// Set for a skill: its description, shown in the menu.
    description: Option<String>,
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
                description: None,
            })
        })
        .collect();
    commands.sort_by_key(|c| c.name.to_lowercase());
    commands.truncate(MAX_COMMANDS);
    commands
}

/// Adds the skills after the commands: a command wins over a skill with its name.
fn with_skills(mut commands: Vec<Command>, found: Vec<skills::Skill>) -> Vec<Command> {
    for skill in found {
        if commands
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(&skill.name))
        {
            continue;
        }
        // The menu already groups the skills: only the global ones say where they are from.
        let scope = if skill.global { "Globale · " } else { "" };
        commands.push(Command {
            content: format!("Usa la skill «{}».\n\n{}", skill.name, skill.instructions()),
            description: Some(format!("{scope}{}", skill.description)),
            name: skill.name,
        });
    }
    commands
}

/// The commands and the skills offered after "/". Without a folder, the global skills.
#[tauri::command]
pub async fn list_commands(app: AppHandle, root: Option<String>) -> Result<Vec<Command>, String> {
    let home = app.path().home_dir().ok();
    tauri::async_runtime::spawn_blocking(move || {
        let commands = root.as_deref().map(list).unwrap_or_default();
        with_skills(commands, skills::discover(root.as_deref(), home.as_deref()))
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_only_markdown_files_of_the_commands_folder() {
        let root = std::env::temp_dir().join(format!("text-editor-command-list-{}", std::process::id()));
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

    #[test]
    fn offers_the_skills_after_the_commands() {
        let root = skills::tests::temp("commands-skills");
        skills::tests::write(&root, ".agents/commands/review.md", "Command");
        for name in ["review", "deploy"] {
            let text = format!("---\ndescription: D {name}\n---\nBody {name}");
            skills::tests::write(&root, &format!(".agents/skills/{name}/SKILL.md"), &text);
        }
        let path = root.to_string_lossy().into_owned();
        let all = with_skills(list(&path), skills::discover(Some(&path), None));
        let names: Vec<_> = all
            .iter()
            .map(|c| (c.name.as_str(), c.description.as_deref()))
            .collect();
        assert_eq!(names, [("review", None), ("deploy", Some("D deploy"))]);
        assert_eq!(all[1].content, "Usa la skill «deploy».\n\nBody deploy");
        fs::remove_dir_all(root).unwrap();
    }
}
