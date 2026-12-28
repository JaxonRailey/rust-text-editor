//! A small static server for the open folder, with live reload.
//! It listens on 127.0.0.1 only.

use notify::{RecursiveMode, Watcher};
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const FIRST_PORT: u16 = 5500;
const EVENTS: &str = "/__ide_live";
const SCRIPT: &str = "/__ide_live.js";
/// Sent with every answer. Another site open in the browser cannot load a file of the folder
/// as its own script or picture, and a file is only what its type says.
const PROTECTION: &str = "Cross-Origin-Resource-Policy: same-origin\r\nX-Content-Type-Options: nosniff\r\n";
/// Reloads the page at each change. In the browser tab of the editor (and in no other
/// page that frames it) it also tells the address, which the editor cannot read by itself.
const SCRIPT_BODY: &str = r#"new EventSource("/__ide_live").onmessage = () => location.reload();
const host = location.ancestorOrigins?.[0];
if (host === "http://tauri.localhost" || host === "http://localhost:1420") {
  const tell = () => parent.postMessage({ idePage: location.href }, host);
  addEventListener("hashchange", tell);
  addEventListener("pageshow", tell);
}
"#;

struct Shared {
    root: PathBuf,
    port: u16,
    stop: AtomicBool,
    /// Grows at every change in the folder.
    changes: AtomicU64,
}

pub struct Server {
    shared: Arc<Shared>,
    accept: Option<thread::JoinHandle<()>>,
    _watcher: notify::RecommendedWatcher,
}

impl Drop for Server {
    /// Returns once the port is free again.
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

#[derive(Default)]
pub struct LiveState(Mutex<Option<Server>>);

/// Something already answers on this port. Windows would still let us bind
/// 127.0.0.1 next to a server that listens on every address.
fn taken(port: u16) -> bool {
    [
        SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
    ]
    .iter()
    .any(|address| TcpStream::connect_timeout(address, Duration::from_millis(200)).is_ok())
}

fn bind(first: u16) -> Result<TcpListener, String> {
    (first..first.saturating_add(100))
        .filter(|&port| !taken(port))
        .find_map(|port| TcpListener::bind((Ipv4Addr::LOCALHOST, port)).ok())
        .ok_or_else(|| format!("Nessuna porta libera a partire dalla {first}."))
}

fn start(root: &Path, first: u16) -> Result<Server, String> {
    let root = fs::canonicalize(root).map_err(|e| e.to_string())?;
    let listener = bind(first)?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let shared = Arc::new(Shared {
        port: listener.local_addr().map_err(|e| e.to_string())?.port(),
        root,
        stop: AtomicBool::new(false),
        changes: AtomicU64::new(0),
    });

    let watched = shared.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let Ok(event) = event else { return };
        if event.kind.is_access() {
            return;
        }
        let ignored = |path: &PathBuf| {
            // A save goes through another file for a moment: the page would load twice.
            if crate::watch::is_passing(&path.to_string_lossy()) {
                return true;
            }
            path.strip_prefix(&watched.root).is_ok_and(|p| {
                p.components()
                    .any(|c| c.as_os_str() == ".git" || c.as_os_str() == "node_modules")
            })
        };
        // Windows tells of lost changes without a path.
        if event.need_rescan() || !event.paths.iter().all(ignored) {
            watched.changes.fetch_add(1, Ordering::Relaxed);
        }
    })
    .map_err(|e| e.to_string())?;
    watcher
        .watch(&shared.root, RecursiveMode::Recursive)
        .map_err(|e| e.to_string())?;

    let server = shared.clone();
    let accept = thread::spawn(move || {
        while !server.stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let shared = server.clone();
                    thread::spawn(move || {
                        let _ = handle(stream, &shared);
                    });
                }
                Err(_) => thread::sleep(Duration::from_millis(30)),
            }
        }
    });

    Ok(Server {
        shared,
        accept: Some(accept),
        _watcher: watcher,
    })
}

fn handle(mut stream: TcpStream, shared: &Shared) -> std::io::Result<()> {
    // On Windows an accepted socket inherits the non-blocking mode.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;

    let mut request = Vec::new();
    let mut buffer = [0; 2048];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        let read = stream.read(&mut buffer)?;
        if read == 0 || request.len() > 16 * 1024 {
            return Ok(());
        }
        request.extend_from_slice(&buffer[..read]);
    }
    let request = String::from_utf8_lossy(&request);
    let mut lines = request.lines();
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    let host = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("host"))
        .map(|(_, value)| value.trim());
    // Another site could point its own name to 127.0.0.1 and read the files.
    let allowed = [
        format!("127.0.0.1:{}", shared.port),
        format!("localhost:{}", shared.port),
    ];
    if !host.is_some_and(|h| allowed.iter().any(|a| a == h)) {
        return respond(&mut stream, "403 Forbidden", "text/plain", b"Forbidden", true);
    }
    let body = method != "HEAD";
    if method != "GET" && method != "HEAD" {
        return respond(&mut stream, "405 Method Not Allowed", "text/plain", b"", body);
    }
    let url = target.split(['?', '#']).next().unwrap_or("");
    match url {
        EVENTS => events(stream, shared),
        SCRIPT => respond(
            &mut stream,
            "200 OK",
            "text/javascript; charset=utf-8",
            SCRIPT_BODY.as_bytes(),
            body,
        ),
        _ => file(&mut stream, shared, url, body),
    }
}

fn respond(
    stream: &mut TcpStream,
    status: &str,
    mime: &str,
    content: &[u8],
    body: bool,
) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n{PROTECTION}\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        content.len()
    )?;
    if body {
        stream.write_all(content)?;
    }
    Ok(())
}

/// Server-sent events: one message after the folder has changed and settled.
fn events(mut stream: TcpStream, shared: &Shared) -> std::io::Result<()> {
    let mut seen = shared.changes.load(Ordering::Relaxed);
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n{PROTECTION}\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
    )?;
    let mut idle = 0;
    while !shared.stop.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(100));
        let mut now = shared.changes.load(Ordering::Relaxed);
        if now != seen {
            // A save is often several events.
            loop {
                thread::sleep(Duration::from_millis(100));
                let next = shared.changes.load(Ordering::Relaxed);
                if next == now {
                    break;
                }
                now = next;
            }
            seen = now;
            stream.write_all(b"data: reload\n\n")?;
        }
        idle += 1;
        // A comment line finds out that the page is gone.
        if idle == 50 {
            idle = 0;
            stream.write_all(b": ping\n\n")?;
        }
    }
    Ok(())
}

fn decode(url: &str) -> Option<String> {
    let bytes = url.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = url.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn encode(path: &str) -> String {
    path.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The file behind a URL path. Nothing outside the folder, and nothing whose
/// name starts with a dot (.env, .git).
fn resolve(root: &Path, url: &str) -> Option<PathBuf> {
    let mut path = root.to_path_buf();
    for part in decode(url)?.split('/').filter(|p| !p.is_empty()) {
        if part.starts_with('.') || part.contains(['\\', ':']) {
            return None;
        }
        path.push(part);
    }
    // Also follows links and short names (ENV~1), so check the result again.
    let real = fs::canonicalize(path).ok()?;
    let hidden = real
        .strip_prefix(root)
        .ok()?
        .components()
        .any(|c| c.as_os_str().to_string_lossy().starts_with('.'));
    (!hidden).then_some(real)
}

fn mime(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    match extension.as_deref().unwrap_or("") {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" | "cjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        "pdf" => "application/pdf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "xml" => "application/xml",
        "txt" | "md" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Puts the reload script before `</body>`, or at the end.
fn inject(mut html: Vec<u8>) -> Vec<u8> {
    let tag = format!("<script src=\"{SCRIPT}\"></script>").into_bytes();
    let at = html
        .windows(7)
        .rposition(|w| w.eq_ignore_ascii_case(b"</body>"))
        .unwrap_or(html.len());
    html.splice(at..at, tag);
    html
}

/// The list of a folder without index.html.
fn listing(path: &Path) -> std::io::Result<Vec<u8>> {
    let escape = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let mut names: Vec<String> = fs::read_dir(path)?
        .filter_map(Result::ok)
        .map(|e| {
            let slash = if e.path().is_dir() { "/" } else { "" };
            format!("{}{slash}", e.file_name().to_string_lossy())
        })
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    let links: String = names
        .iter()
        .map(|n| format!("<li><a href=\"{}\">{}</a></li>", encode(n), escape(n)))
        .collect();
    Ok(format!("<!doctype html><meta charset=\"utf-8\"><body><ul>{links}</ul></body>").into_bytes())
}

fn file(stream: &mut TcpStream, shared: &Shared, url: &str, body: bool) -> std::io::Result<()> {
    let html = "text/html; charset=utf-8";
    let not_found = |stream: &mut TcpStream| {
        respond(stream, "404 Not Found", "text/plain", b"Not found", body)
    };
    let Some(mut path) = resolve(&shared.root, url) else {
        return not_found(stream);
    };
    if path.is_dir() {
        // Relative links need the final slash. `//host` would leave this server.
        if !url.ends_with('/') {
            let location = format!("/{}/", url.trim_start_matches('/'));
            return write!(
                stream,
                "HTTP/1.1 301 Moved Permanently\r\nLocation: {location}\r\n{PROTECTION}\
                 Content-Length: 0\r\nConnection: close\r\n\r\n"
            );
        }
        let index = path.join("index.html");
        if !index.is_file() {
            return respond(stream, "200 OK", html, &inject(listing(&path)?), body);
        }
        path = index;
    }
    let mime = mime(&path);
    match fs::read(&path) {
        Ok(content) if mime == html => respond(stream, "200 OK", mime, &inject(content), body),
        Ok(content) => respond(stream, "200 OK", mime, &content, body),
        Err(e) if e.kind() == ErrorKind::NotFound => not_found(stream),
        Err(e) => Err(e),
    }
}

/// Opens a URL that the backend built in the default browser.
pub(crate) fn open_browser(url: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    let (verb, url) = (wide("open"), wide(url));
    // SAFETY: both strings end with a null and outlive the call.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            url.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Values up to 32 are error codes.
    if result as usize > 32 {
        Ok(())
    } else {
        Err("Impossibile aprire il browser.".into())
    }
}

/// Opens a web page in the default browser. Only web addresses: Windows would run
/// a program or open a file just as well.
#[tauri::command]
pub async fn open_page(url: String) -> Result<(), String> {
    open_browser(&web_url(&url)?)
}

fn web_url(url: &str) -> Result<String, String> {
    match reqwest::Url::parse(url) {
        Ok(url) if matches!(url.scheme(), "http" | "https") => Ok(url.into()),
        _ => Err("Indirizzo non valido.".into()),
    }
}

/// Starts the server on the first free port from 5500 and returns the port. With
/// `browser` it also opens the default browser on `page` (an HTML file inside
/// `root`) or on the folder.
#[tauri::command]
pub async fn live_start(
    state: tauri::State<'_, LiveState>,
    root: String,
    page: Option<String>,
    browser: bool,
) -> Result<u16, String> {
    let mut slot = state.0.lock().map_err(|e| e.to_string())?;
    // Free the old port first, so a restart gets it back.
    *slot = None;
    let server = start(Path::new(&root), FIRST_PORT)?;
    let port = server.shared.port;
    if browser {
        let relative = page
            .and_then(|p| fs::canonicalize(p).ok())
            .and_then(|p| {
                let relative = p.strip_prefix(&server.shared.root).ok()?;
                Some(relative.to_string_lossy().replace('\\', "/"))
            })
            .unwrap_or_default();
        open_browser(&format!("http://127.0.0.1:{port}/{}", encode(&relative)))?;
    }
    *slot = Some(server);
    Ok(port)
}

#[tauri::command]
pub async fn live_stop(state: tauri::State<'_, LiveState>) -> Result<(), String> {
    *state.0.lock().map_err(|e| e.to_string())? = None;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("text-editor-live-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        dir
    }

    fn get(port: u16, url: &str, host: &str) -> String {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        write!(stream, "GET {url} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn serves_the_folder_and_nothing_else() {
        let outer = folder("serve");
        let root = outer.join("site");
        fs::create_dir_all(root.join("sub dir")).unwrap();
        fs::write(outer.join("secret.txt"), "SECRET").unwrap();
        fs::write(root.join(".env"), "SECRET").unwrap();
        fs::write(root.join("index.html"), "<body>ciao</body>").unwrap();
        fs::write(root.join("sub dir").join("a.js"), "let a;").unwrap();
        let server = start(&root, 47100).unwrap();
        let port = server.shared.port;
        let host = format!("127.0.0.1:{port}");

        let page = get(port, "/", &host);
        assert!(page.contains("ciao<script src=\"/__ide_live.js\"></script></body>"));
        assert!(get(port, "/sub%20dir/a.js", &host).contains("text/javascript"));
        assert!(get(port, "/sub%20dir", &host).contains("Location: /sub%20dir/"));
        assert!(get(port, "/sub%20dir/", &host).contains("a.js"));
        for url in ["/../secret.txt", "/%2e%2e/secret.txt", "/%2e%2e%5csecret.txt", "/.env"] {
            let answer = get(port, url, &host);
            assert!(answer.starts_with("HTTP/1.1 404"), "{url}");
            assert!(!answer.contains("SECRET"));
        }
        assert!(get(port, "/", "evil.example").starts_with("HTTP/1.1 403"));
        for url in ["/", "/sub%20dir", "/sub%20dir/", "/sub%20dir/a.js", "/manca", SCRIPT] {
            let answer = get(port, url, &host);
            let (head, _) = answer.split_once("\r\n\r\n").unwrap();
            assert!(head.contains("\r\nCross-Origin-Resource-Policy: same-origin"), "{url}");
            assert!(head.contains("\r\nX-Content-Type-Options: nosniff"), "{url}");
        }

        drop(server);
        fs::remove_dir_all(outer).unwrap();
    }

    #[test]
    fn opens_only_web_addresses() {
        assert_eq!(web_url("https://example.com/a b").unwrap(), "https://example.com/a%20b");
        assert!(web_url("http://127.0.0.1:5500/").is_ok());
        for url in ["C:\\Windows\\System32\\calc.exe", "file:///C:/", "calc.exe", "ms-settings:", "\\\\host\\x", ""] {
            assert!(web_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn skips_taken_ports_and_frees_its_own() {
        let root = folder("ports");
        // A server on every address, as many dev tools do.
        let other = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 47300)).unwrap();
        let server = start(&root, 47300).unwrap();
        let port = server.shared.port;
        assert!(port > 47300);
        drop(server);
        assert_eq!(start(&root, 47300).unwrap().shared.port, port);
        drop(other);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn lets_folders_be_renamed_and_deleted_while_watching() {
        let root = folder("watched");
        fs::create_dir_all(root.join("a").join("inner")).unwrap();
        let server = start(&root, 47700).unwrap();
        fs::rename(root.join("a"), root.join("b")).unwrap();
        fs::remove_dir_all(root.join("b")).unwrap();
        drop(server);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn tells_the_page_to_reload() {
        let root = folder("reload");
        let server = start(&root, 47500).unwrap();
        let port = server.shared.port;
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        write!(stream, "GET {EVENTS} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n").unwrap();
        let mut seen = String::new();
        let mut buffer = [0; 512];
        let mut changed = false;
        while !seen.contains("data: reload") {
            let read = stream.read(&mut buffer).unwrap();
            assert!(read > 0);
            seen.push_str(&String::from_utf8_lossy(&buffer[..read]));
            assert!(!seen.contains("\r\n\r\n") || seen.contains("Cross-Origin-Resource-Policy"));
            if !changed {
                fs::write(root.join("x.css"), "a{}").unwrap();
                changed = true;
            }
        }
        drop(server);
        fs::remove_dir_all(root).unwrap();
    }
}
