use std::io::Write;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

/// Keeps a console window from flashing.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn run_rustfmt(code: String) -> Result<String, String> {
    let mut child = Command::new("rustfmt")
        .args(["--emit", "stdout", "--edition", "2024", "--quiet"])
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
pub async fn format_rust(code: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || run_rustfmt(code))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_reports_syntax_errors() {
        let out = run_rustfmt("fn main( ){let a=1;}".into()).unwrap();
        assert_eq!(out, "fn main() {\n    let a = 1;\n}\n");
        assert!(run_rustfmt("fn (".into()).is_err());
    }
}
