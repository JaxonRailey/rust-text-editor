use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

/// Keeps a console window from flashing.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Used for a file outside every package.
const DEFAULT_EDITION: &str = "2024";

/// The edition of the package a file belongs to, as `cargo fmt` reads it.
fn edition(file: &Path) -> String {
    let default = || DEFAULT_EDITION.to_string();
    let manifests = || {
        file.ancestors().skip(1).filter(|dir| dir.is_absolute()).filter_map(|dir| {
            std::fs::read_to_string(dir.join("Cargo.toml")).ok()?.parse::<toml::Table>().ok()
        })
    };
    let Some(package) = manifests().find_map(|m| m.get("package").cloned()) else {
        return default();
    };
    let found = match package.get("edition") {
        // What Cargo uses when the package does not say it.
        None => return "2015".into(),
        Some(toml::Value::String(edition)) => Some(edition.clone()),
        // `edition.workspace = true`: it is in the manifest of the workspace.
        Some(_) => manifests().find_map(|m| {
            Some(m.get("workspace")?.get("package")?.get("edition")?.as_str()?.to_string())
        }),
    };
    found
        .filter(|e| e.len() == 4 && e.bytes().all(|b| b.is_ascii_digit()))
        .unwrap_or_else(default)
}

fn run_rustfmt(code: String, edition: &str) -> Result<String, String> {
    let mut child = Command::new("rustfmt")
        .args(["--emit", "stdout", "--edition", edition, "--quiet"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|_| "rustfmt non trovato. Installa Rust per formattare i file .rs.".to_string())?;
    let mut stdin = child.stdin.take().ok_or("rustfmt non disponibile.")?;
    // Write from another thread: a full output pipe would otherwise block both sides.
    let writer = std::thread::spawn(move || stdin.write_all(code.as_bytes()));
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    let _ = writer.join();
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    let text = String::from_utf8(output.stdout).map_err(|e| e.to_string())?;
    Ok(text.replace("\r\n", "\n"))
}

#[tauri::command]
pub async fn format_rust(path: String, code: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || run_rustfmt(code, &edition(Path::new(&path))))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_reports_syntax_errors() {
        let out = run_rustfmt("fn main( ){let a=1;}".into(), "2024").unwrap();
        assert_eq!(out, "fn main() {\n    let a = 1;\n}\n");
        assert!(run_rustfmt("fn (".into(), "2024").is_err());
        // A name that is a keyword only since 2018.
        assert!(run_rustfmt("fn async() {}".into(), "2015").is_ok());
        assert!(run_rustfmt("fn async() {}".into(), "2021").is_err());
    }

    #[test]
    fn reads_the_edition_of_the_package() {
        let root = std::env::temp_dir().join(format!("text-editor-edition-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("Cargo.toml", "[workspace]\nmembers = [\"*\"]\n[workspace.package]\nedition = \"2018\"\n");
        write("own/Cargo.toml", "[package]\nname = \"own\"\nedition = \"2021\" # nota\n");
        write("shared/Cargo.toml", "[package]\nname = \"shared\"\nedition.workspace = true\n");
        write("old/Cargo.toml", "[package]\nname = \"old\"\n");
        write("odd/Cargo.toml", "[package]\nname = \"odd\"\nedition = \"--help\"\n");
        let of = |path: &str| edition(&root.join(path));
        assert_eq!(of("own/src/main.rs"), "2021");
        assert_eq!(of("shared/src/a/b.rs"), "2018");
        assert_eq!(of("old/build.rs"), "2015");
        assert_eq!(of("odd/build.rs"), DEFAULT_EDITION);
        assert_eq!(of("script.rs"), DEFAULT_EDITION);
        std::fs::remove_dir_all(root).unwrap();
    }
}
