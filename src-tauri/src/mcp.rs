//! Model Context Protocol client (<https://modelcontextprotocol.io>): the tools of the
//! servers listed in `mcp.json`, local programs (stdio) or addresses (Streamable HTTP).
//! It speaks both the stateless revision 2026-07-28 and the older ones that start with
//! `initialize`. Every call of a tool is confirmed by the user.
use futures_util::StreamExt;
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager, State};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::oneshot;
use tokio::time::timeout;

/// The stateless revision, and the newest one that starts with `initialize`.
const MODERN: &str = "2026-07-28";
const LEGACY: &str = "2025-11-25";
/// The first answer also covers the start of the program: a cold `npx` downloads it.
const PROBE: Duration = Duration::from_secs(30);
const HANDSHAKE: Duration = Duration::from_secs(60);
const LIST: Duration = Duration::from_secs(30);
const CALL: Duration = Duration::from_secs(120);
/// Providers accept 128 functions: one is left to the skills.
const MAX_TOOLS: usize = 127;
/// Longest result of a tool given to the model.
const MAX_RESULT: usize = 100 * 1024;
/// Longest function name accepted by the providers.
const MAX_NAME: usize = 64;

const TEMPLATE: &str = "{\n  \"mcpServers\": {}\n}\n";

/// One entry of `mcpServers`, as other programs write it. Unknown fields are ignored.
#[derive(Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
pub struct ServerConfig {
    command: Option<String>,
    args: Vec<String>,
    env: BTreeMap<String, String>,
    cwd: Option<String>,
    url: Option<String>,
    headers: BTreeMap<String, String>,
    #[serde(rename = "type", alias = "transport")]
    kind: Option<String>,
    disabled: bool,
}

#[derive(Deserialize)]
struct File {
    #[serde(rename = "mcpServers", default)]
    servers: BTreeMap<String, ServerConfig>,
}

/// The servers of the file. The error never quotes the text: it holds tokens.
fn parse(text: &str) -> Result<BTreeMap<String, ServerConfig>, String> {
    let invalid = |e: serde_json::Error| match e.line() {
        0 => "mcp.json non valido.".to_string(),
        line => format!("mcp.json non valido (riga {line}, colonna {}).", e.column()),
    };
    let text = text.trim_start_matches('\u{feff}');
    let value: Value = serde_json::from_str(text).map_err(invalid)?;
    let wrapped =
        value.get("mcpServers").is_some() || value.as_object().is_some_and(|o| o.is_empty());
    let file = if wrapped {
        serde_json::from_str::<File>(text).map_err(invalid)?
    } else {
        File {
            servers: serde_json::from_str(text).map_err(invalid)?,
        }
    };
    for (name, server) in &file.servers {
        if server.command.is_none() == server.url.is_none() {
            return Err(format!(
                "Il server «{name}» vuole \"command\" oppure \"url\"."
            ));
        }
    }
    Ok(file.servers)
}

#[derive(Debug)]
struct RpcError {
    /// JSON-RPC code of an error sent by the server.
    code: Option<i64>,
    /// HTTP status of a refused request.
    status: Option<u16>,
    data: Value,
    message: String,
}

impl RpcError {
    fn new(message: impl Into<String>) -> Self {
        RpcError {
            code: None,
            status: None,
            data: Value::Null,
            message: message.into(),
        }
    }

    fn from_reply(error: &Value) -> Self {
        RpcError {
            code: error["code"].as_i64(),
            status: None,
            data: error["data"].clone(),
            message: error["message"]
                .as_str()
                .unwrap_or("Errore del server.")
                .to_string(),
        }
    }
}

/// A local server and everything it started.
struct Process(tokio::process::Child);

impl Drop for Process {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(Some(_))) {
            return;
        }
        // `npx` and `.cmd` files start the real program as a child of theirs.
        #[cfg(windows)]
        if let Some(id) = self.0.id() {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new("taskkill")
                .args(["/T", "/F", "/PID", &id.to_string()])
                .creation_flags(0x0800_0000)
                .output();
        }
        let _ = self.0.start_kill();
    }
}

// One per server, and always behind a lock.
#[allow(clippy::large_enum_variant)]
enum Transport {
    /// One JSON message per line, over the standard streams of a program.
    Lines {
        writer: Box<dyn AsyncWrite + Send + Unpin>,
        reader: BufReader<Box<dyn AsyncRead + Send + Unpin>>,
        /// The line being read: a timeout does not lose what has arrived.
        line: Vec<u8>,
        /// The end of the standard error, to explain why a server stopped.
        errors: Arc<Mutex<String>>,
        _process: Option<Process>,
    },
    Http {
        http: reqwest::Client,
        url: String,
        headers: BTreeMap<String, String>,
        session: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq)]
struct Tool {
    name: String,
    description: String,
    schema: Value,
}

struct Client {
    transport: Transport,
    modern: bool,
    /// Protocol version in use; empty before the handshake of an old server.
    version: String,
    next: u64,
    /// Values of the configuration that must not show up in an error.
    secrets: Vec<String>,
}

fn meta(version: &str) -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": version,
        "io.modelcontextprotocol/clientInfo": client_info(),
        "io.modelcontextprotocol/clientCapabilities": {},
    })
}

fn client_info() -> Value {
    json!({"name": "text-editor", "version": env!("CARGO_PKG_VERSION")})
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A value put in an HTTP header: in base64 when it is not plain visible ASCII.
fn header_value(value: &str) -> String {
    let plain = value
        .bytes()
        .all(|b| (0x20..0x7f).contains(&b) || b == b'\t')
        && value.trim() == value
        && !(value.starts_with("=?base64?") && value.ends_with("?="));
    if plain {
        value.to_string()
    } else {
        format!("=?base64?{}?=", base64(value.as_bytes()))
    }
}

/// The arguments a tool wants copied into headers: name of the header and path of the
/// property. None when the annotations break the rules, and the tool must be left out.
fn mirrored(schema: &Value) -> Option<Vec<(String, Vec<String>)>> {
    fn count(value: &Value) -> usize {
        match value {
            Value::Object(map) => {
                usize::from(map.contains_key("x-mcp-header"))
                    + map.values().map(count).sum::<usize>()
            }
            Value::Array(list) => list.iter().map(count).sum(),
            _ => 0,
        }
    }
    fn walk(schema: &Value, path: &mut Vec<String>, found: &mut Vec<(String, Vec<String>)>) {
        for (key, property) in schema["properties"].as_object().into_iter().flatten() {
            path.push(key.clone());
            let kind = property["type"].as_str();
            if let Some(name) = property["x-mcp-header"].as_str()
                && !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
                && matches!(kind, Some("string" | "integer" | "boolean"))
                && !found.iter().any(|(n, _)| n.eq_ignore_ascii_case(name))
            {
                found.push((name.to_string(), path.clone()));
            }
            walk(property, path, found);
            path.pop();
        }
    }
    let mut found = Vec::new();
    walk(schema, &mut Vec::new(), &mut found);
    (found.len() == count(schema)).then_some(found)
}

impl Client {
    fn new(transport: Transport, secrets: Vec<String>) -> Self {
        Client {
            transport,
            modern: true,
            version: MODERN.to_string(),
            next: 0,
            secrets,
        }
    }

    fn redact(&self, text: &str) -> String {
        self.secrets
            .iter()
            .filter(|s| s.len() >= 6)
            .fold(text.to_string(), |text, secret| {
                text.replace(secret.as_str(), "***")
            })
    }

    /// Sends a request and waits for its answer, at most `limit`. `headers` go with it
    /// over HTTP.
    async fn request(
        &mut self,
        method: &str,
        mut params: Value,
        headers: &[(String, String)],
        limit: Duration,
    ) -> Result<Value, RpcError> {
        self.next += 1;
        let id = self.next;
        if self.modern {
            params["_meta"] = meta(&self.version);
        }
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let reply = timeout(limit, self.exchange(&message, Some(id), headers))
            .await
            .map_err(|_| RpcError::new("Il server non ha risposto in tempo."))?
            .map_err(|mut e| {
                e.message = self.redact(&e.message);
                e
            })?;
        match reply.get("error") {
            Some(error) => {
                let mut error = RpcError::from_reply(error);
                error.message = self.redact(&error.message);
                Err(error)
            }
            None => Ok(reply["result"].clone()),
        }
    }

    /// Writes a message; with an `id`, reads until its answer.
    async fn exchange(
        &mut self,
        message: &Value,
        id: Option<u64>,
        extra: &[(String, String)],
    ) -> Result<Value, RpcError> {
        let (modern, version) = (self.modern, self.version.clone());
        match &mut self.transport {
            Transport::Lines {
                writer,
                reader,
                line,
                errors,
                ..
            } => {
                let stopped = |errors: &Arc<Mutex<String>>| {
                    let tail = errors.lock().unwrap().trim().to_string();
                    RpcError::new(format!("Il server si è chiuso. {tail}").trim().to_string())
                };
                if send_line(writer, message).await.is_err() {
                    return Err(stopped(errors));
                }
                let Some(id) = id else {
                    return Ok(Value::Null);
                };
                loop {
                    let read = reader.read_until(b'\n', line).await;
                    if !matches!(read, Ok(n) if n > 0) {
                        // The standard error may arrive a moment after the output closes.
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        return Err(stopped(errors));
                    }
                    if line.last() != Some(&b'\n') {
                        continue;
                    }
                    let value = serde_json::from_slice::<Value>(line);
                    line.clear();
                    // Some programs print other things on the standard output.
                    let Ok(value) = value else { continue };
                    if let Some(asked) = value["method"].as_str() {
                        // An old server may ask something of the client.
                        if let Some(their) = value.get("id") {
                            let mut reply = json!({"jsonrpc": "2.0", "id": their});
                            if asked == "ping" {
                                reply["result"] = json!({});
                            } else {
                                reply["error"] =
                                    json!({"code": -32601, "message": "Method not found"});
                            }
                            let _ = send_line(writer, &reply).await;
                        }
                    } else if value["id"].as_u64() == Some(id) {
                        return Ok(value);
                    }
                }
            }
            Transport::Http {
                http,
                url,
                headers,
                session,
            } => {
                let mut request = http
                    .post(url.as_str())
                    .header("Accept", "application/json, text/event-stream")
                    .json(message);
                for (name, value) in headers.iter() {
                    request = request.header(name, value);
                }
                if !version.is_empty() {
                    request = request.header("MCP-Protocol-Version", &version);
                }
                if modern {
                    let method = message["method"].as_str().unwrap_or_default();
                    request = request.header("Mcp-Method", method);
                }
                if let Some(session) = session {
                    request = request.header("Mcp-Session-Id", session.as_str());
                }
                for (name, value) in extra {
                    request = request.header(name, value);
                }
                let response = request
                    .send()
                    .await
                    .map_err(|e| RpcError::new(e.without_url().to_string()))?;
                let status = response.status();
                if let Some(new) = response
                    .headers()
                    .get("mcp-session-id")
                    .and_then(|v| v.to_str().ok())
                {
                    *session = Some(new.to_string());
                }
                if !status.is_success() {
                    let body: Value = response.json().await.unwrap_or_default();
                    let mut error = match body.get("error") {
                        Some(error) => RpcError::from_reply(error),
                        None => RpcError::new(format!("Errore HTTP {status}.")),
                    };
                    if matches!(status.as_u16(), 401 | 403) {
                        error.message = format!(
                            "Errore HTTP {status}: serve un token in \"headers\" (OAuth non è supportato)."
                        );
                    }
                    error.status = Some(status.as_u16());
                    return Err(error);
                }
                let Some(id) = id else {
                    return Ok(Value::Null);
                };
                let stream = response
                    .headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|v| v.starts_with("text/event-stream"));
                if !stream {
                    return response
                        .json()
                        .await
                        .map_err(|_| RpcError::new("Risposta non valida."));
                }
                let mut chunks = response.bytes_stream();
                let mut buffer = Vec::new();
                let mut data = String::new();
                while let Some(chunk) = chunks.next().await {
                    buffer.extend_from_slice(
                        &chunk.map_err(|_| RpcError::new("Risposta interrotta."))?,
                    );
                    if buffer.len() > 16 * MAX_RESULT {
                        return Err(RpcError::new("Risposta troppo grande."));
                    }
                    while let Some(end) = buffer.iter().position(|&b| b == b'\n') {
                        let line: Vec<u8> = buffer.drain(..=end).collect();
                        let line = String::from_utf8_lossy(&line);
                        let line = line.trim_end_matches(['\r', '\n']);
                        if let Some(rest) = line.strip_prefix("data:") {
                            data.push_str(rest.strip_prefix(' ').unwrap_or(rest));
                        } else if line.is_empty() {
                            let value = serde_json::from_str::<Value>(&data);
                            data.clear();
                            if let Ok(value) = value
                                && value.get("method").is_none()
                                && value["id"].as_u64() == Some(id)
                            {
                                return Ok(value);
                            }
                        }
                    }
                }
                Err(RpcError::new("Il server ha chiuso senza rispondere."))
            }
        }
    }

    /// Finds out which revision the server speaks, and starts an old one.
    async fn handshake(&mut self) -> Result<(), RpcError> {
        match self.request("server/discover", json!({}), &[], PROBE).await {
            Ok(result) if result["supportedVersions"].is_array() => {
                return supports(&result["supportedVersions"]);
            }
            // Unsupported version: the server is a new one, but not one we speak.
            Err(e) if e.code == Some(-32022) => return supports(&e.data["supported"]),
            Err(e) if matches!(e.code, Some(-32020 | -32021)) => return Err(e),
            Err(e) if matches!(e.status, Some(401 | 403)) => return Err(e),
            _ => {}
        }
        self.modern = false;
        self.version = String::new();
        let params = json!({
            "protocolVersion": LEGACY,
            "capabilities": {},
            "clientInfo": client_info(),
        });
        let result = self.request("initialize", params, &[], HANDSHAKE).await?;
        self.version = result["protocolVersion"]
            .as_str()
            .unwrap_or(LEGACY)
            .to_string();
        let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        timeout(LIST, self.exchange(&ready, None, &[]))
            .await
            .map_err(|_| RpcError::new("Il server non ha risposto in tempo."))??;
        Ok(())
    }

    async fn tools(&mut self) -> Result<Vec<Tool>, RpcError> {
        let mut tools = Vec::new();
        let mut cursor = None;
        let http = matches!(self.transport, Transport::Http { .. });
        for _ in 0..10 {
            let params = match &cursor {
                Some(cursor) => json!({"cursor": cursor}),
                None => json!({}),
            };
            let result = self.request("tools/list", params, &[], LIST).await?;
            for tool in result["tools"].as_array().into_iter().flatten() {
                let Some(name) = tool["name"].as_str() else {
                    continue;
                };
                let schema = match &tool["inputSchema"] {
                    schema if schema.is_object() => schema.clone(),
                    _ => json!({"type": "object"}),
                };
                if http && self.modern && mirrored(&schema).is_none() {
                    continue;
                }
                tools.push(Tool {
                    name: name.to_string(),
                    description: tool["description"].as_str().unwrap_or_default().to_string(),
                    schema,
                });
            }
            cursor = result["nextCursor"].as_str().map(str::to_string);
            if cursor.is_none() || tools.len() >= MAX_TOOLS {
                break;
            }
        }
        Ok(tools)
    }

    async fn call(
        &mut self,
        tool: &Tool,
        arguments: Map<String, Value>,
    ) -> Result<String, RpcError> {
        let mut headers = Vec::new();
        let arguments = Value::Object(arguments);
        if self.modern {
            headers.push(("Mcp-Name".to_string(), header_value(&tool.name)));
            for (name, path) in mirrored(&tool.schema).unwrap_or_default() {
                let value = path.iter().fold(&arguments, |v, key| &v[key.as_str()]);
                let text = match value {
                    Value::String(text) => text.clone(),
                    Value::Bool(_) | Value::Number(_) => value.to_string(),
                    _ => continue,
                };
                headers.push((format!("Mcp-Param-{name}"), header_value(&text)));
            }
        }
        let params = json!({"name": tool.name, "arguments": arguments});
        let result = self.request("tools/call", params, &headers, CALL).await?;
        Ok(result_text(&result))
    }
}

async fn send_line(
    writer: &mut Box<dyn AsyncWrite + Send + Unpin>,
    message: &Value,
) -> std::io::Result<()> {
    let mut line = message.to_string();
    line.push('\n');
    writer.write_all(line.as_bytes()).await?;
    writer.flush().await
}

/// The only new revision we speak is `MODERN`.
fn supports(versions: &Value) -> Result<(), RpcError> {
    let ours = versions
        .as_array()
        .is_some_and(|list| list.iter().any(|v| v == MODERN));
    if ours {
        Ok(())
    } else {
        Err(RpcError::new(
            "Il server parla solo versioni di MCP non supportate.",
        ))
    }
}

/// The result of a call as text for the model.
fn result_text(result: &Value) -> String {
    if result["resultType"] == "input_required" {
        return "Errore: lo strumento chiede altri dati all'utente, cosa non supportata.".into();
    }
    let mut parts: Vec<String> = result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| match item["type"].as_str() {
            Some("text") => item["text"].as_str().unwrap_or_default().to_string(),
            Some("resource") if item["resource"]["text"].is_string() => item["resource"]["text"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            Some("resource_link") => {
                format!("Risorsa: {}", item["uri"].as_str().unwrap_or_default())
            }
            other => format!("[contenuto {} omesso]", other.unwrap_or("sconosciuto")),
        })
        .collect();
    if parts.is_empty() && !result["structuredContent"].is_null() {
        parts.push(result["structuredContent"].to_string());
    }
    let mut text = parts.join("\n");
    if text.len() > MAX_RESULT {
        let mut end = MAX_RESULT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str("\n[risultato tagliato]");
    }
    if result["isError"] == true {
        text.insert_str(0, "Errore: ");
    }
    text
}

/// Windows finds `npx` only as `npx.cmd`: looks for the program as the shell does.
fn resolve(command: &str, path: Option<&str>) -> PathBuf {
    let direct = PathBuf::from(command);
    if !cfg!(windows) || direct.extension().is_some() {
        return direct;
    }
    let folders: Vec<PathBuf> = if command.contains(['/', '\\']) {
        vec![PathBuf::new()]
    } else {
        let path = path
            .map(std::ffi::OsString::from)
            .or_else(|| std::env::var_os("PATH"))
            .unwrap_or_default();
        std::env::split_paths(&path).collect()
    };
    folders
        .iter()
        .flat_map(|folder| {
            ["exe", "cmd", "bat", "com"]
                .iter()
                .map(move |ext| folder.join(format!("{command}.{ext}")))
        })
        .find(|file| file.is_file())
        .unwrap_or(direct)
}

fn start(config: &ServerConfig, home: Option<PathBuf>) -> Result<Client, String> {
    let secrets = config
        .env
        .values()
        .chain(config.headers.values())
        .cloned()
        .collect();
    if let Some(url) = &config.url {
        if config.kind.as_deref() == Some("sse") {
            return Err("Il vecchio trasporto SSE non è supportato.".into());
        }
        // A redirect would take the headers, and their tokens, somewhere else.
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?;
        let transport = Transport::Http {
            http,
            url: url.clone(),
            headers: config.headers.clone(),
            session: None,
        };
        return Ok(Client::new(transport, secrets));
    }
    let command = config.command.as_deref().unwrap_or_default();
    let path = config
        .env
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
        .map(|(_, v)| v.as_str());
    let mut process = tokio::process::Command::new(resolve(command, path));
    process
        .args(&config.args)
        .envs(&config.env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(folder) = config.cwd.as_ref().map(PathBuf::from).or(home) {
        process.current_dir(folder);
    }
    #[cfg(windows)]
    process.creation_flags(0x0800_0000);
    let mut child = process
        .spawn()
        .map_err(|e| format!("Impossibile avviare «{command}»: {e}"))?;
    let (Some(stdin), Some(stdout), Some(mut stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Err("Flussi del server non disponibili.".into());
    };
    let errors = Arc::new(Mutex::new(String::new()));
    let tail = errors.clone();
    // The standard error must be read, or a talkative server stops when it fills up.
    tauri::async_runtime::spawn(async move {
        let mut chunk = [0; 4096];
        while let Ok(n @ 1..) = stderr.read(&mut chunk).await {
            let mut tail = tail.lock().unwrap();
            tail.push_str(&String::from_utf8_lossy(&chunk[..n]));
            let skip = tail.chars().count().saturating_sub(500);
            *tail = tail.chars().skip(skip).collect();
        }
    });
    let transport = Transport::Lines {
        writer: Box::new(stdin),
        reader: BufReader::new(Box::new(stdout)),
        line: Vec::new(),
        errors,
        _process: Some(Process(child)),
    };
    Ok(Client::new(transport, secrets))
}

async fn connect(
    config: &ServerConfig,
    home: Option<PathBuf>,
) -> Result<(Client, Vec<Tool>), String> {
    let mut client = start(config, home)?;
    client.handshake().await.map_err(|e| e.message)?;
    let tools = client.tools().await.map_err(|e| e.message)?;
    Ok((client, tools))
}

/// A configured server: started on first use and then kept running.
#[derive(Default)]
struct Slot {
    client: Option<Client>,
    tools: Vec<Tool>,
    /// Not tried again until the file changes or the user checks the servers.
    failed: Option<String>,
}

type Shared = Arc<tokio::sync::Mutex<Slot>>;
type Slots = BTreeMap<String, (ServerConfig, Shared)>;

/// A tool offered to the model.
#[derive(Clone)]
pub struct Offered {
    /// Name of the function for the provider.
    pub function: String,
    pub server: String,
    tool: Tool,
}

impl Offered {
    pub fn name(&self) -> &str {
        &self.tool.name
    }

    /// The entry of `tools` in the request, in the OpenAI format.
    pub fn definition(&self) -> Value {
        json!({"type": "function", "function": {
            "name": self.function,
            "description": self.tool.description,
            "parameters": self.tool.schema,
        }})
    }
}

/// `server__tool`, with the characters and the length the providers accept, never twice.
fn function_name(server: &str, tool: &str, taken: &HashSet<String>) -> String {
    let clean: String = format!("{server}__{tool}")
        .chars()
        .map(|c| match c {
            c if c.is_ascii_alphanumeric() || c == '-' || c == '_' => c,
            _ => '_',
        })
        .take(MAX_NAME)
        .collect();
    let mut name = clean.clone();
    let mut n = 1;
    while taken.contains(&name) || name == crate::skills::TOOL {
        n += 1;
        let suffix = format!("_{n}");
        name = clean
            .chars()
            .take(MAX_NAME - suffix.len())
            .collect::<String>()
            + &suffix;
    }
    name
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Answer {
    Once,
    Always,
    No,
}

#[derive(Default)]
pub struct McpState {
    /// The file the servers come from, and the servers.
    servers: Mutex<(String, Slots)>,
    /// Tools the user allowed until the program closes.
    allowed: Mutex<HashSet<(String, String)>>,
    /// Confirmations the panel has still to give.
    waiting: Mutex<HashMap<u64, oneshot::Sender<Answer>>>,
    next: Mutex<u64>,
}

impl McpState {
    /// The servers of `text`. Those whose entry changed are stopped, and lose the
    /// permissions; the others keep running.
    fn slots(&self, text: &str) -> Result<Vec<(String, ServerConfig, Shared)>, String> {
        let mut servers = self.servers.lock().unwrap();
        if servers.0 != text {
            // Read first: a file that is wrong must leave the running servers alone.
            let parsed = parse(text)?;
            let mut old = std::mem::take(&mut servers.1);
            let mut allowed = self.allowed.lock().unwrap();
            for (name, config) in parsed {
                let kept = old.remove(&name).filter(|(before, _)| *before == config);
                if kept.is_none() {
                    allowed.retain(|(server, _)| *server != name);
                }
                let slot = kept.map(|(_, slot)| slot).unwrap_or_default();
                servers.1.insert(name, (config, slot));
            }
            allowed.retain(|(server, _)| !old.contains_key(server));
            servers.0 = text.to_string();
        }
        Ok(servers
            .1
            .iter()
            .map(|(name, (config, slot))| (name.clone(), config.clone(), slot.clone()))
            .collect())
    }

    /// What the servers of `text` are doing, without starting any.
    fn status(&self, text: &str) -> Result<Vec<ServerStatus>, String> {
        Ok(self
            .slots(text)?
            .into_iter()
            .map(|(name, config, slot)| match slot.try_lock() {
                Ok(slot) => ServerStatus::new(name, config.disabled, &slot),
                // Starting, or running a call.
                Err(_) => ServerStatus {
                    name,
                    disabled: config.disabled,
                    running: true,
                    tools: Vec::new(),
                    error: None,
                },
            })
            .collect())
    }

    /// Starts one server again, also one that failed.
    async fn restart(
        &self,
        text: &str,
        name: &str,
        home: Option<PathBuf>,
    ) -> Result<ServerStatus, String> {
        let (_, config, slot) = self
            .slots(text)?
            .into_iter()
            .find(|(n, ..)| n == name)
            .ok_or("Server non configurato.")?;
        let mut slot = slot.lock().await;
        *slot = Slot::default();
        if !config.disabled {
            match connect(&config, home).await {
                Ok((client, tools)) => {
                    slot.client = Some(client);
                    slot.tools = tools;
                }
                Err(e) => slot.failed = Some(e),
            }
        }
        Ok(ServerStatus::new(name.to_string(), config.disabled, &slot))
    }

    /// Stops every server.
    pub fn stop(&self) {
        *self.servers.lock().unwrap() = Default::default();
        self.allowed.lock().unwrap().clear();
    }

    /// The tools of all the enabled servers, and why the others give none.
    pub async fn tools(
        &self,
        text: &str,
        home: Option<PathBuf>,
    ) -> Result<(Vec<Offered>, Vec<String>), String> {
        let slots = self.slots(text)?;
        let listed = join_all(
            slots
                .into_iter()
                .filter(|(_, config, _)| !config.disabled)
                .map(|(name, config, slot)| {
                    let home = home.clone();
                    async move {
                        let mut slot = slot.lock().await;
                        if slot.client.is_none() && slot.failed.is_none() {
                            match connect(&config, home).await {
                                Ok((client, tools)) => {
                                    slot.client = Some(client);
                                    slot.tools = tools;
                                }
                                Err(e) => slot.failed = Some(e),
                            }
                        }
                        (name, slot.tools.clone(), slot.failed.clone())
                    }
                }),
        )
        .await;
        let (mut offered, mut errors) = (Vec::new(), Vec::new());
        let mut taken = HashSet::new();
        for (server, tools, failed) in listed {
            if let Some(error) = failed {
                errors.push(format!("MCP {server}: {error}"));
                continue;
            }
            for tool in tools {
                if offered.len() == MAX_TOOLS {
                    break;
                }
                let function = function_name(&server, &tool.name, &taken);
                taken.insert(function.clone());
                offered.push(Offered {
                    function,
                    server: server.clone(),
                    tool,
                });
            }
        }
        Ok((offered, errors))
    }

    pub fn is_allowed(&self, tool: &Offered) -> bool {
        self.allowed
            .lock()
            .unwrap()
            .contains(&(tool.server.clone(), tool.tool.name.clone()))
    }

    /// Opens a confirmation: its number, and where the answer arrives.
    pub fn ask(&self) -> (u64, oneshot::Receiver<Answer>) {
        let mut next = self.next.lock().unwrap();
        *next += 1;
        let (send, receive) = oneshot::channel();
        let mut waiting = self.waiting.lock().unwrap();
        // Those of cancelled requests have no one listening.
        waiting.retain(|_, sender| !sender.is_closed());
        waiting.insert(*next, send);
        (*next, receive)
    }

    pub fn allow(&self, tool: &Offered) {
        self.allowed
            .lock()
            .unwrap()
            .insert((tool.server.clone(), tool.tool.name.clone()));
    }

    fn answer(&self, call: u64, answer: Answer) {
        if let Some(sender) = self.waiting.lock().unwrap().remove(&call) {
            let _ = sender.send(answer);
        }
    }

    /// Runs a confirmed call. A mistake is told to the model.
    pub async fn call(
        &self,
        offered: &Offered,
        arguments: Map<String, Value>,
        home: Option<PathBuf>,
    ) -> String {
        let slot = self
            .servers
            .lock()
            .unwrap()
            .1
            .get(&offered.server)
            .map(|(config, slot)| (config.clone(), slot.clone()));
        let Some((config, slot)) = slot else {
            return "Errore: il server non è più configurato.".into();
        };
        let mut slot = slot.lock().await;
        // Out of the slot while in use: a cancelled or broken call drops the connection,
        // and the next one starts a new one.
        let mut client = match slot.client.take() {
            Some(client) => client,
            None => match connect(&config, home).await {
                Ok((client, tools)) => {
                    slot.tools = tools;
                    client
                }
                Err(e) => return format!("Errore: {e}"),
            },
        };
        match client.call(&offered.tool, arguments).await {
            Ok(text) => {
                slot.client = Some(client);
                text
            }
            Err(e) => {
                if e.code.is_some() {
                    slot.client = Some(client);
                }
                format!("Errore: {}", e.message)
            }
        }
    }
}

fn path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("mcp.json"))
}

/// The text of `mcp.json`; an empty list when the file is not there.
pub fn read(app: &AppHandle) -> Result<String, String> {
    match fs::read_to_string(path(app)?) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(TEMPLATE.into()),
        Err(e) => Err(e.to_string()),
    }
}

#[derive(Serialize)]
pub struct McpFile {
    path: String,
    text: String,
}

#[tauri::command(async)]
pub fn mcp_load(app: AppHandle) -> Result<McpFile, String> {
    let file = path(&app)?;
    // Written the first time, so it can be opened in the editor.
    if !file.exists() {
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        crate::disk::write(&file, TEMPLATE.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(McpFile {
        path: file.to_string_lossy().into_owned(),
        text: read(&app)?,
    })
}

#[tauri::command(async)]
pub fn mcp_save(app: AppHandle, state: State<'_, McpState>, text: String) -> Result<(), String> {
    parse(&text)?;
    let path = path(&app)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    crate::disk::write(&path, text.as_bytes()).map_err(|e| e.to_string())?;
    // Stops at once the servers that were removed, changed or turned off.
    state.slots(&text)?;
    Ok(())
}

#[derive(Serialize)]
pub struct ServerStatus {
    name: String,
    disabled: bool,
    running: bool,
    tools: Vec<String>,
    error: Option<String>,
}

impl ServerStatus {
    fn new(name: String, disabled: bool, slot: &Slot) -> Self {
        ServerStatus {
            name,
            disabled,
            running: slot.client.is_some(),
            tools: slot.tools.iter().map(|t| t.name.clone()).collect(),
            error: slot.failed.clone(),
        }
    }
}

#[tauri::command(async)]
pub fn mcp_status(app: AppHandle, state: State<'_, McpState>) -> Result<Vec<ServerStatus>, String> {
    state.status(&read(&app)?)
}

#[tauri::command]
pub async fn mcp_start(app: AppHandle, name: String) -> Result<ServerStatus, String> {
    let text = read(&app)?;
    let home = app.path().home_dir().ok();
    app.state::<McpState>().restart(&text, &name, home).await
}

#[tauri::command]
pub fn mcp_approve(state: State<'_, McpState>, call: u64, answer: Answer) {
    state.answer(call, answer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skills::tests::{temp, write};
    use tauri::async_runtime::block_on;

    #[test]
    fn reads_the_file_of_other_programs_without_quoting_it() {
        let servers = parse(
            r#"{"mcpServers": {"a": {"command": "npx", "args": ["-y", "x"], "env": {"K": "v"}, "autoApprove": []},
                "b": {"type": "http", "url": "https://x/mcp", "headers": {"Authorization": "Bearer t"}, "disabled": true}}}"#,
        )
        .unwrap();
        assert_eq!(servers["a"].args, ["-y", "x"]);
        assert!(servers["b"].disabled);
        assert!(parse(TEMPLATE).unwrap().is_empty());
        let error = parse(r#"{"mcpServers": {"a": {"env": "sk-segreto"}}}"#)
            .err()
            .unwrap();
        assert!(!error.contains("segreto"), "{error}");
        assert!(parse(r#"{"mcpServers": {"a": {}}}"#).is_err());
    }

    /// A server on a pipe in memory: `reply` answers each message, and all are kept.
    fn pipe(
        reply: impl Fn(&Value) -> Vec<String> + Send + 'static,
    ) -> (Client, Arc<Mutex<Vec<Value>>>) {
        let (ours, theirs) = tokio::io::duplex(64 * 1024);
        let (read, write) = tokio::io::split(ours);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = seen.clone();
        tauri::async_runtime::spawn(async move {
            let (read, mut write) = tokio::io::split(theirs);
            let mut lines = BufReader::new(read).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let message: Value = serde_json::from_str(&line).unwrap();
                kept.lock().unwrap().push(message.clone());
                for line in reply(&message) {
                    write
                        .write_all(format!("{line}\n").as_bytes())
                        .await
                        .unwrap();
                }
            }
        });
        let transport = Transport::Lines {
            writer: Box::new(write),
            reader: BufReader::new(Box::new(read)),
            line: Vec::new(),
            errors: Arc::default(),
            _process: None,
        };
        (Client::new(transport, vec!["sk-segreto".into()]), seen)
    }

    fn result(message: &Value, result: Value) -> String {
        json!({"jsonrpc": "2.0", "id": message["id"], "result": result}).to_string()
    }

    #[test]
    fn speaks_the_stateless_revision() {
        block_on(async {
            let (mut client, seen) = pipe(|m| {
                vec![match m["method"].as_str().unwrap() {
                    "server/discover" => result(m, json!({"supportedVersions": [MODERN]})),
                    "tools/list" if m["params"]["cursor"].is_null() => {
                        result(m, json!({"tools": [{"name": "a"}], "nextCursor": "2"}))
                    }
                    "tools/list" => result(m, json!({"tools": [{"name": "b"}]})),
                    _ => result(
                        m,
                        json!({"content": [{"type": "text", "text": "ciao"}, {"type": "image"}], "isError": true}),
                    ),
                }]
            });
            client.handshake().await.unwrap();
            let tools = client.tools().await.unwrap();
            assert_eq!(
                tools.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
                ["a", "b"]
            );
            let text = client.call(&tools[0], Map::new()).await.unwrap();
            assert_eq!(text, "Errore: ciao\n[contenuto image omesso]");
            for message in seen.lock().unwrap().iter() {
                assert_eq!(
                    message["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"],
                    MODERN
                );
            }
        });
    }

    #[test]
    fn falls_back_to_initialize_and_answers_the_server() {
        block_on(async {
            let (mut client, seen) = pipe(|m| {
                match m["method"].as_str() {
                Some("server/discover") => vec![
                    "not json".into(),
                    json!({"jsonrpc": "2.0", "id": m["id"], "error": {"code": -32601, "message": "no"}}).to_string(),
                ],
                Some("initialize") => vec![result(m, json!({"protocolVersion": "2025-06-18"}))],
                Some("tools/list") => vec![
                    json!({"jsonrpc": "2.0", "id": "p", "method": "ping"}).to_string(),
                    json!({"jsonrpc": "2.0", "method": "notifications/message"}).to_string(),
                    result(m, json!({"tools": [{"name": "a", "inputSchema": {"type": "object"}}]})),
                ],
                Some("tools/call") => vec![
                    json!({"jsonrpc": "2.0", "id": m["id"], "error": {"code": -1, "message": "token sk-segreto"}}).to_string(),
                ],
                _ => Vec::new(),
            }
            });
            client.handshake().await.unwrap();
            assert_eq!(
                (client.modern, client.version.as_str()),
                (false, "2025-06-18")
            );
            let tools = client.tools().await.unwrap();
            let error = client.call(&tools[0], Map::new()).await.unwrap_err();
            assert_eq!(error.message, "token ***");
            let seen = seen.lock().unwrap();
            let methods: Vec<_> = seen
                .iter()
                .map(|m| m["method"].as_str().unwrap_or("reply"))
                .collect();
            assert_eq!(
                methods,
                [
                    "server/discover",
                    "initialize",
                    "notifications/initialized",
                    "tools/list",
                    "reply",
                    "tools/call"
                ]
            );
            assert!(seen[5]["params"].get("_meta").is_none());
        });
    }

    #[test]
    fn makes_names_the_providers_accept() {
        let mut taken = HashSet::new();
        let first = function_name("my server", "get.it", &taken);
        assert_eq!(first, "my_server__get_it");
        taken.insert(first);
        assert_eq!(
            function_name("my.server", "get it", &taken),
            "my_server__get_it_2"
        );
        let long = function_name(&"a".repeat(80), "b", &taken);
        assert_eq!(long.len(), MAX_NAME);
        taken.insert(long);
        assert_eq!(function_name(&"a".repeat(80), "c", &taken).len(), MAX_NAME);
    }

    #[test]
    fn copies_arguments_into_headers() {
        let schema = json!({"type": "object", "properties": {"region": {"type": "string", "x-mcp-header": "Region"}}});
        assert_eq!(
            mirrored(&schema),
            Some(vec![("Region".to_string(), vec!["region".to_string()])])
        );
        let wrong =
            json!({"type": "object", "properties": {"n": {"type": "number", "x-mcp-header": "N"}}});
        assert_eq!(mirrored(&wrong), None);
        assert_eq!(header_value("us-west1"), "us-west1");
        assert_eq!(
            header_value("Hello, 世界"),
            "=?base64?SGVsbG8sIOS4lueVjA==?="
        );
        assert_eq!(header_value(" padded "), "=?base64?IHBhZGRlZCA=?=");
    }

    /// Runs a real `.cmd`, found without its extension as `npx` is.
    #[cfg(windows)]
    #[test]
    fn starts_a_cmd_server_and_calls_it() {
        let dir = temp("mcp-cmd");
        let script = [
            "@echo off",
            "set /p a=",
            "echo {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"supportedVersions\":[\"2026-07-28\"]}}",
            "set /p b=",
            "echo {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[{\"name\":\"hello\"}]}}",
            "set /p c=",
            "echo {\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"world\"}]}}",
            "set /p d=",
        ]
        .join("\r\n");
        write(&dir, "server.cmd", &script);
        let command = dir.join("server").to_string_lossy().replace('\\', "\\\\");
        let text = format!(
            r#"{{"mcpServers": {{"t": {{"command": "{command}"}}, "no": {{"command": "non-esiste-davvero"}}}}}}"#
        );
        let state = McpState::default();
        block_on(async {
            let (offered, errors) = state.tools(&text, None).await.unwrap();
            assert_eq!(offered.len(), 1, "{errors:?}");
            assert_eq!(offered[0].function, "t__hello");
            assert!(
                errors[0].starts_with("MCP no: Impossibile avviare"),
                "{errors:?}"
            );
            assert_eq!(state.call(&offered[0], Map::new(), None).await, "world");
            state.stop();
        });
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn keeps_permissions_of_the_servers_that_do_not_change() {
        let state = McpState::default();
        let tool = Offered {
            function: "a__b".into(),
            server: "a".into(),
            tool: Tool {
                name: "b".into(),
                description: String::new(),
                schema: json!({}),
            },
        };
        let text = r#"{"mcpServers": {"a": {"command": "x"}}}"#;
        state.slots(text).unwrap();
        state.allow(&tool);
        // Another server added: "a" keeps the permission.
        let more =
            r#"{"mcpServers": {"a": {"command": "x"}, "c": {"command": "y", "disabled": true}}}"#;
        state.slots(more).unwrap();
        assert!(state.is_allowed(&tool));
        let status = state.status(more).unwrap();
        assert_eq!(status.len(), 2);
        assert!(!status[0].running && status[1].disabled);
        // A file that is wrong, then the same as before: nothing is lost.
        assert!(state.slots("{").is_err());
        assert_eq!(state.slots(more).unwrap().len(), 2);
        assert!(state.is_allowed(&tool));
        // "a" changed, then removed.
        state
            .slots(r#"{"mcpServers": {"a": {"command": "z"}}}"#)
            .unwrap();
        assert!(!state.is_allowed(&tool));
        state.allow(&tool);
        state.slots(TEMPLATE).unwrap();
        assert!(!state.is_allowed(&tool));
        let (call, receive) = state.ask();
        state.answer(call, Answer::Once);
        assert!(block_on(receive).unwrap() == Answer::Once);
    }

    #[test]
    fn accepts_the_list_without_its_wrapper() {
        let servers = parse(r#"{"c": {"url": "https://x/mcp", "transport": "sse"}}"#).unwrap();
        assert_eq!(servers["c"].kind.as_deref(), Some("sse"));
        assert!(parse("{}").unwrap().is_empty());
        assert!(parse(r#"{"c": {}}"#).is_err());
    }

    /// A server on a local port that keeps the headers and bodies it gets.
    fn web(
        replies: Vec<(u16, &'static str, String)>,
    ) -> (String, std::thread::JoinHandle<Vec<(String, String)>>) {
        use std::io::{BufRead, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            replies
                .into_iter()
                .map(|(status, headers, reply)| {
                    let mut socket = listener.accept().unwrap().0;
                    let mut reader = std::io::BufReader::new(socket.try_clone().unwrap());
                    let (mut head, mut length) = (String::new(), 0);
                    loop {
                        let mut line = String::new();
                        reader.read_line(&mut line).unwrap();
                        if line == "\r\n" {
                            break;
                        }
                        let line = line.to_ascii_lowercase();
                        if let Some(value) = line.strip_prefix("content-length:") {
                            length = value.trim().parse().unwrap();
                        }
                        head.push_str(&line);
                    }
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).unwrap();
                    write!(socket, "HTTP/1.1 {status} X\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
                    (head, String::from_utf8(body).unwrap())
                })
                .collect()
        });
        (url, server)
    }

    #[test]
    fn talks_to_an_old_http_server_with_a_session() {
        const JSON: &str = "Content-Type: application/json\r\n";
        let reply = |id: u64, result: Value| {
            json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
        };
        let stream = format!(
            "event: message\ndata: {}\n\n",
            reply(3, json!({"tools": [{"name": "a"}]}))
        );
        let (url, server) = web(vec![
            (400, "", String::new()),
            (
                200,
                "Content-Type: application/json\r\nMcp-Session-Id: s1\r\n",
                reply(2, json!({"protocolVersion": LEGACY})),
            ),
            (202, "", String::new()),
            (200, "Content-Type: text/event-stream\r\n", stream),
        ]);
        let config = ServerConfig {
            url: Some(url),
            headers: [("X-Token".to_string(), "abc".to_string())].into(),
            ..Default::default()
        };
        let (_, tools) = block_on(connect(&config, None)).unwrap();
        assert_eq!(tools[0].name, "a");
        let seen = server.join().unwrap();
        assert!(
            seen[0].0.contains("mcp-method: server/discover") && seen[0].0.contains("x-token: abc")
        );
        assert!(!seen[1].0.contains("mcp-protocol-version"));
        assert!(
            seen[3].0.contains("mcp-session-id: s1")
                && seen[3].0.contains("mcp-protocol-version: 2025-11-25")
        );

        let (url, server) = web(vec![
            (200, JSON, reply(1, json!({"supportedVersions": [MODERN]}))),
            (200, JSON, reply(2, json!({"tools": [{"name": "è"}]}))),
            (200, JSON, reply(3, json!({"structuredContent": {"a": 1}}))),
        ]);
        let config = ServerConfig {
            url: Some(url),
            ..Default::default()
        };
        block_on(async {
            let (mut client, tools) = connect(&config, None).await.unwrap();
            assert_eq!(
                client.call(&tools[0], Map::new()).await.unwrap(),
                r#"{"a":1}"#
            );
        });
        let seen = server.join().unwrap();
        assert!(
            seen[2].0.contains("mcp-name: =?base64?w6g=?="),
            "{}",
            seen[2].0
        );
    }
}
