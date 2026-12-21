//! Agent Skills (<https://agentskills.io>): folders with a `SKILL.md`, in
//! `.agents/skills` of the open folder and of the user's home. The model sees the names
//! and descriptions, and reads a skill when the request calls for it. Nothing in a skill
//! is ever run: its files are only read.
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use yaml_rust2::YamlLoader;

/// Largest `SKILL.md` or skill file read.
const MAX_SIZE: u64 = 100 * 1024;
const MAX_SKILLS: usize = 100;
/// Limit of the description in the specification.
const MAX_DESCRIPTION: usize = 1024;
/// Most files of a skill named to the model, and how deep they are looked for.
const MAX_FILES: usize = 50;
const MAX_DEPTH: usize = 4;

/// Name of the tool that reads a skill.
pub const TOOL: &str = "read_skill";

#[derive(Debug, Clone, PartialEq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    /// `SKILL.md` without its front matter.
    body: String,
    dir: PathBuf,
    /// From the home folder, not from the project.
    pub global: bool,
}

/// The skills of the project, then those of the home folder, sorted by name. A project
/// skill hides the global one with the same name.
pub fn discover(root: Option<&str>, home: Option<&Path>) -> Vec<Skill> {
    let mut skills = Vec::new();
    if let Some(root) = root {
        // A repository must not reach outside itself through a link.
        if let Ok(inside) = fs::canonicalize(root) {
            scan(Path::new(root), Some(&inside), false, &mut skills);
        }
    }
    if let Some(home) = home {
        scan(home, None, true, &mut skills);
    }
    skills.sort_by_key(|s| s.name.to_lowercase());
    skills
}

fn scan(base: &Path, inside: Option<&Path>, global: bool, skills: &mut Vec<Skill>) {
    let Ok(entries) = fs::read_dir(base.join(".agents").join("skills")) else {
        return;
    };
    let mut dirs: Vec<PathBuf> = entries.filter_map(|e| Some(e.ok()?.path())).collect();
    dirs.sort();
    for dir in dirs {
        if skills.len() >= MAX_SKILLS {
            return;
        }
        let file = dir.join("SKILL.md");
        if let Some(inside) = inside
            && !fs::canonicalize(&file).is_ok_and(|real| real.starts_with(inside))
        {
            continue;
        }
        let Some(folder) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(text) = read_text(&file).ok() else {
            continue;
        };
        let Some((name, description, body)) = parse(&text, folder) else {
            continue;
        };
        if !skills.iter().any(|s| s.name.eq_ignore_ascii_case(&name)) {
            skills.push(Skill {
                name,
                description,
                body,
                dir,
                global,
            });
        }
    }
}

fn read_text(path: &Path) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|_| "File non trovato.".to_string())?;
    if !meta.is_file() {
        return Err("Non è un file.".into());
    }
    if meta.len() > MAX_SIZE {
        return Err("File troppo grande.".into());
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|_| "Non è un file di testo.".into())
}

/// Name, description and body of a `SKILL.md`. None without front matter or description.
/// A name that cannot be typed after "/" gives way to the folder's.
fn parse(text: &str, folder: &str) -> Option<(String, String, String)> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let rest = text.strip_prefix("---\n")?;
    let (front, body) = match rest.split_once("\n---\n") {
        Some(parts) => parts,
        None => (rest.strip_suffix("\n---")?, ""),
    };
    let yaml = YamlLoader::load_from_str(front)
        .or_else(|_| YamlLoader::load_from_str(&quote_values(front)))
        .ok()?;
    let fields = yaml.first()?;
    let description = fields["description"].as_str()?.trim();
    if description.is_empty() {
        return None;
    }
    let typeable =
        |name: &&str| !name.is_empty() && !name.contains(|c: char| c.is_whitespace() || c == '/');
    let name = fields["name"]
        .as_str()
        .map(str::trim)
        .filter(typeable)
        .or(Some(folder).filter(typeable))?;
    Some((
        name.to_string(),
        description.chars().take(MAX_DESCRIPTION).collect(),
        body.trim().to_string(),
    ))
}

/// Skills written for other programs often leave a ": " in an unquoted value, which is
/// not valid YAML: quotes each top level value that has one.
fn quote_values(front: &str) -> String {
    front
        .lines()
        .map(|line| match line.split_once(": ") {
            Some((key, value))
                if !key.starts_with(' ')
                    && value.contains(": ")
                    && !value.starts_with(['"', '\'', '|', '>']) =>
            {
                format!(
                    "{key}: \"{}\"",
                    value.replace('\\', "\\\\").replace('"', "\\\"")
                )
            }
            _ => line.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The files of the skill besides `SKILL.md`, with "/", sorted. Links are not followed.
fn files(dir: &Path) -> Vec<String> {
    fn walk(dir: &Path, prefix: &str, depth: usize, found: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            if found.len() >= MAX_FILES {
                return;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            let path = format!("{prefix}{name}");
            if kind.is_dir() && depth < MAX_DEPTH {
                walk(&entry.path(), &format!("{path}/"), depth + 1, found);
            } else if kind.is_file() && path != "SKILL.md" {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    walk(dir, "", 1, &mut found);
    found
}

impl Skill {
    /// What the model receives: the body and the list of the other files. No path of the
    /// disk goes with it.
    pub fn instructions(&self) -> String {
        let mut text = self.body.clone();
        let files = files(&self.dir);
        if !files.is_empty() {
            text.push_str(&format!(
                "\n\nAltri file della skill «{}», da leggere con lo strumento {TOOL} \
                 (si leggono, non si eseguono):\n{}",
                self.name,
                files.join("\n")
            ));
        }
        text
    }

    /// A file of the skill, never one outside its folder.
    fn file(&self, relative: &str) -> Result<String, String> {
        let dir = fs::canonicalize(&self.dir).map_err(|e| e.to_string())?;
        let path = fs::canonicalize(dir.join(relative)).map_err(|_| "File non trovato.")?;
        if !path.starts_with(&dir) {
            return Err("Il file è fuori dalla cartella della skill.".into());
        }
        read_text(&path)
    }
}

/// The part of the system message that lists the skills.
pub fn catalog(skills: &[Skill]) -> String {
    let list: Vec<String> = skills
        .iter()
        .map(|s| {
            let description = s
                .description
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            format!("- {}: {description}", s.name)
        })
        .collect();
    format!(
        "Hai delle skill: istruzioni per compiti specifici. Quando la richiesta corrisponde \
         alla descrizione di una skill, chiama lo strumento {TOOL} con il suo nome prima di \
         rispondere e segui le istruzioni.\n<available_skills>\n{}\n</available_skills>",
        list.join("\n")
    )
}

/// The `tools` of the request, in the OpenAI format.
pub fn tools(skills: &[Skill]) -> Value {
    let names: Vec<&str> = skills.iter().map(|s| s.name.as_str()).collect();
    json!([{
        "type": "function",
        "function": {
            "name": TOOL,
            "description": "Legge le istruzioni di una skill, o un suo file.",
            "parameters": {
                "type": "object",
                "properties": {
                    "name": {"type": "string", "enum": names},
                    "file": {
                        "type": "string",
                        "description": "Percorso di un file della skill. Ometti per le istruzioni."
                    }
                },
                "required": ["name"]
            }
        }
    }])
}

/// Runs a call of the model: the text of the answer, and what was read, for the user.
/// A mistake is told to the model, which can try again.
pub fn run(skills: &[Skill], tool: &str, arguments: &str) -> (String, Option<String>) {
    if tool != TOOL {
        return (format!("Errore: lo strumento {tool} non esiste."), None);
    }
    let arguments: Value = serde_json::from_str(arguments).unwrap_or_default();
    let name = arguments["name"].as_str().unwrap_or_default();
    let Some(skill) = skills.iter().find(|s| s.name.eq_ignore_ascii_case(name)) else {
        return (format!("Errore: la skill «{name}» non esiste."), None);
    };
    match arguments["file"]
        .as_str()
        .filter(|f| !f.is_empty() && *f != "SKILL.md")
    {
        None => (skill.instructions(), Some(skill.name.clone())),
        Some(file) => match skill.file(file) {
            Ok(text) => (text, Some(format!("{}/{file}", skill.name))),
            Err(e) => (format!("Errore: {e}"), None),
        },
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A new empty folder for one test.
    pub(crate) fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("text-editor-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    pub(crate) fn write(base: &Path, path: &str, text: &str) {
        let path = base.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn reads_the_front_matter_of_other_programs() {
        let folded = "\u{feff}---\r\nname: crystal\r\ndescription: >\r\n  Build apps\r\n  with it.\r\nextra: 1\r\n---\r\n\r\n# Body\r\n";
        let (name, description, body) = parse(folded, "crystal").unwrap();
        assert_eq!(
            (name.as_str(), description.as_str(), body.as_str()),
            ("crystal", "Build apps with it.", "# Body")
        );
        let quoted = "---\nname: \"a b\"\ndescription: \"Cerca\"\ntools: x\n---\n";
        assert_eq!(parse(quoted, "neo").unwrap().0, "neo");
        let colon = "---\nname: pdf\ndescription: Use when: the user says \"pdf\"\n---\nx";
        assert_eq!(
            parse(colon, "pdf").unwrap().1,
            "Use when: the user says \"pdf\""
        );
        assert!(parse("# no front matter", "x").is_none());
        assert!(parse("---\nname: x\n---\nbody", "x").is_none());
    }

    #[test]
    fn finds_project_and_global_skills_and_reads_only_their_files() {
        let base = temp("skills");
        let (root, home) = (base.join("project"), base.join("home"));
        let skill = |text: &str| format!("---\ndescription: {text}\n---\nBody {text}");
        write(&root, ".agents/skills/review/SKILL.md", &skill("project"));
        write(&root, ".agents/skills/review/references/a.md", "ref");
        write(&home, ".agents/skills/review/SKILL.md", &skill("global"));
        write(&home, ".agents/skills/deploy/SKILL.md", &skill("deploy"));
        write(&home, ".agents/skills/notes/README.md", "not a skill");
        write(&base, "secret.txt", "secret");

        let found = discover(Some(&root.to_string_lossy()), Some(&home));
        let names: Vec<_> = found.iter().map(|s| (s.name.as_str(), s.global)).collect();
        assert_eq!(names, [("deploy", true), ("review", false)]);
        assert_eq!(discover(None, Some(&home)).len(), 2);
        assert!(discover(None, None).is_empty());

        let (text, used) = run(&found, TOOL, r#"{"name":"review"}"#);
        assert!(
            text.starts_with("Body project") && text.contains("references/a.md"),
            "{text}"
        );
        assert!(!text.contains("text-editor-skills"), "no disk path: {text}");
        assert_eq!(used.as_deref(), Some("review"));
        let (text, used) = run(
            &found,
            TOOL,
            r#"{"name":"review","file":"references/a.md"}"#,
        );
        assert_eq!(
            (text.as_str(), used.as_deref()),
            ("ref", Some("review/references/a.md"))
        );
        for bad in [
            r#"{"name":"review","file":"../../../../secret.txt"}"#,
            r#"{"name":"review","file":"none.md"}"#,
            r#"{"name":"none"}"#,
            "not json",
        ] {
            let (text, used) = run(&found, TOOL, bad);
            assert!(
                text.starts_with("Errore") && used.is_none(),
                "{bad}: {text}"
            );
        }
        assert!(run(&found, "shell", "{}").0.starts_with("Errore"));
        assert!(catalog(&found).contains("- review: project"));
        assert_eq!(
            tools(&found)[0]["function"]["parameters"]["properties"]["name"]["enum"][1],
            "review"
        );
        fs::remove_dir_all(base).unwrap();
    }

    /// Reads the skills of this PC: `cargo test reads_the_installed_skills -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn reads_the_installed_skills() {
        let home = PathBuf::from(
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .unwrap(),
        );
        for folder in [".agents", ".claude", ".cursor"] {
            let Ok(entries) = fs::read_dir(home.join(folder).join("skills")) else {
                continue;
            };
            for entry in entries.filter_map(Result::ok) {
                let Ok(text) = fs::read_to_string(entry.path().join("SKILL.md")) else {
                    continue;
                };
                let folder = entry.file_name().to_string_lossy().into_owned();
                let parsed = parse(&text, &folder);
                println!(
                    "{folder}: {:?}",
                    parsed.as_ref().map(|(n, d, b)| (n, d.len(), b.len()))
                );
                assert!(parsed.is_some(), "{folder}");
            }
        }
    }
}
