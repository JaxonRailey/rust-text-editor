//! Integrated terminal: one shell per tab, run in a pseudo console (ConPTY on Windows).
//! Output goes to the frontend as raw bytes, so characters split across reads stay intact.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use tauri::ipc::{Channel, InvokeResponseBody};

/// Input of one shell. It has its own lock: a slow write must not stop the other terminals.
type Writer = Arc<Mutex<Box<dyn Write + Send>>>;

struct Session {
    master: Box<dyn MasterPty + Send>,
    writer: Writer,
    killer: Box<dyn ChildKiller + Send + Sync>,
}

#[derive(Default)]
pub struct TerminalState {
    sessions: Arc<Mutex<HashMap<u32, Session>>>,
    next: Mutex<u32>,
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize { rows: rows.max(1), cols: cols.max(1), pixel_width: 0, pixel_height: 0 }
}

/// PowerShell 7 when it is on PATH, otherwise Windows PowerShell.
fn shell() -> CommandBuilder {
    let on_path = |name: &str| {
        std::env::var_os("PATH")
            .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
    };
    let mut cmd = CommandBuilder::new(if on_path("pwsh.exe") { "pwsh.exe" } else { "powershell.exe" });
    cmd.arg("-NoLogo");
    cmd
}

/// Starts `cmd` in a new pseudo console and streams its output to `on_output`.
/// An empty message means the process has ended.
fn spawn(
    state: &TerminalState,
    mut cmd: CommandBuilder,
    cwd: Option<&str>,
    cols: u16,
    rows: u16,
    on_output: impl Fn(Vec<u8>) + Send + 'static,
) -> Result<u32, String> {
    let dir = cwd
        .filter(|dir| Path::new(dir).is_dir())
        .map(str::to_owned)
        .or_else(|| std::env::var("USERPROFILE").ok());
    if let Some(dir) = dir {
        cmd.cwd(dir);
    }
    cmd.env("TERM", "xterm-256color");
    let pair = native_pty_system().openpty(size(cols, rows)).map_err(|e| e.to_string())?;
    let mut child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
    // Without the slave handle, the reader gets end-of-file when the shell exits.
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
    let writer = pair.master.take_writer().map_err(|e| e.to_string())?;

    let id = {
        let mut next = state.next.lock().unwrap();
        *next += 1;
        *next
    };
    let killer = child.clone_killer();
    state
        .sessions
        .lock()
        .unwrap()
        .insert(id, Session { master: pair.master, writer: Arc::new(Mutex::new(writer)), killer });

    // ConPTY ends the output only when the pseudo console closes:
    // when the shell exits, its session is dropped, and the reader below stops.
    let sessions = Arc::clone(&state.sessions);
    std::thread::spawn(move || {
        let _ = child.wait();
        sessions.lock().unwrap().remove(&id);
    });

    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => on_output(buf[..n].to_vec()),
            }
        }
        on_output(Vec::new());
    });
    Ok(id)
}

#[tauri::command]
pub fn term_spawn(
    state: tauri::State<'_, TerminalState>,
    cwd: Option<String>,
    cols: u16,
    rows: u16,
    on_output: Channel<InvokeResponseBody>,
) -> Result<u32, String> {
    spawn(&state, shell(), cwd.as_deref(), cols, rows, move |bytes| {
        let _ = on_output.send(InvokeResponseBody::Raw(bytes));
    })
}

/// Stays on the main thread: there the keys arrive in the order they were typed.
#[tauri::command]
pub fn term_write(state: tauri::State<'_, TerminalState>, id: u32, data: String) -> Result<(), String> {
    write(&state, id, &data)
}

fn write(state: &TerminalState, id: u32, data: &str) -> Result<(), String> {
    // The list is locked only to find the shell, not during the write.
    let writer = {
        let sessions = state.sessions.lock().unwrap();
        Arc::clone(&sessions.get(&id).ok_or("terminale chiuso")?.writer)
    };
    let mut writer = writer.lock().unwrap();
    writer.write_all(data.as_bytes()).map_err(|e| e.to_string())?;
    writer.flush().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn term_resize(
    state: tauri::State<'_, TerminalState>,
    id: u32,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    let sessions = state.sessions.lock().unwrap();
    let session = sessions.get(&id).ok_or("terminale chiuso")?;
    session.master.resize(size(cols, rows)).map_err(|e| e.to_string())
}

/// Ends the shell and frees its pseudo console. Unknown ids are ignored.
#[tauri::command]
pub fn term_kill(state: tauri::State<'_, TerminalState>, id: u32) {
    if let Some(mut session) = state.sessions.lock().unwrap().remove(&id) {
        let _ = session.killer.kill();
    }
}

impl Drop for TerminalState {
    fn drop(&mut self) {
        if let Ok(mut sessions) = self.sessions.lock() {
            for session in sessions.values_mut() {
                let _ = session.killer.kill();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn runs_a_command_and_reports_the_end() {
        let state = TerminalState::default();
        let (tx, rx) = mpsc::channel();
        let mut cmd = CommandBuilder::new("cmd.exe");
        cmd.args(["/c", "echo terminale-ok"]);
        let id = spawn(&state, cmd, None, 80, 24, move |bytes| {
            let _ = tx.send(bytes);
        })
        .unwrap();
        let mut output = Vec::new();
        loop {
            let chunk = rx.recv_timeout(Duration::from_secs(20)).expect("no end of output");
            if chunk.is_empty() {
                break;
            }
            // ConPTY asks for the cursor position before it runs anything; xterm.js answers by itself.
            if chunk.windows(4).any(|w| w == b"\x1b[6n") {
                write(&state, id, "\x1b[1;1R").unwrap();
            }
            output.extend(chunk);
        }
        assert!(String::from_utf8_lossy(&output).contains("terminale-ok"));
    }
}
