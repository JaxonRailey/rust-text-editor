//! Streaming chat with any OpenAI-compatible `/chat/completions` endpoint.
use crate::config::{self, Endpoint};
use crate::mcp::{self, Answer, McpState, Offered};
use crate::skills::{self, Skill};
use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, Manager, State};

/// Most times the model may use tools before it has to answer.
const MAX_ROUNDS: usize = 16;
/// How long a confirmation waits for the user before it counts as a refusal.
const CONFIRM: std::time::Duration = std::time::Duration::from_secs(300);

#[derive(Default)]
pub struct ChatState(Mutex<Option<JoinHandle<()>>>);

#[derive(Serialize, Deserialize, Clone)]
pub struct Message {
    role: String,
    content: String,
}

#[derive(Serialize, Clone)]
struct ChatEvent {
    id: u64,
    delta: Option<String>,
    error: Option<String>,
    /// Something done for the answer, shown under the question.
    note: Option<String>,
    /// A tool call that waits for the user.
    confirm: Option<Confirm>,
    done: bool,
}

#[derive(Serialize, Clone)]
struct Confirm {
    call: u64,
    server: String,
    tool: String,
    arguments: String,
}

/// Runs a call, given the function name and the arguments.
type Runner = Box<dyn Fn(String, String) -> BoxFuture<'static, String> + Send + Sync>;

/// The tools of the MCP servers: what the model sees, and how a call of one is run.
#[derive(Default)]
struct Extra {
    definitions: Vec<Value>,
    run: Option<Runner>,
}

#[derive(Debug, PartialEq)]
enum Item {
    Delta(String),
    /// A piece of a tool call: the arguments arrive a few characters at a time.
    Call {
        index: Option<u64>,
        id: String,
        name: String,
        arguments: String,
    },
    /// Why the model has stopped.
    Finish(String),
    Error(String),
    Done,
}

/// Splits a byte stream into server-sent event lines.
/// It buffers bytes, so a UTF-8 character split across two chunks stays intact.
#[derive(Default)]
struct SseParser {
    buffer: Vec<u8>,
}

impl SseParser {
    fn push(&mut self, chunk: &[u8]) -> Vec<Item> {
        self.buffer.extend_from_slice(chunk);
        let mut items = Vec::new();
        while let Some(end) = self.buffer.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let Some(data) = line.trim().strip_prefix("data:").map(str::trim) else {
                continue;
            };
            if data == "[DONE]" {
                items.push(Item::Done);
                continue;
            }
            let Ok(value) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            if let Some(msg) = value["error"]["message"].as_str() {
                items.push(Item::Error(msg.to_string()));
                continue;
            }
            let delta = &value["choices"][0]["delta"];
            if let Some(text) = delta["content"].as_str()
                && !text.is_empty()
            {
                items.push(Item::Delta(text.to_string()));
            }
            for call in delta["tool_calls"].as_array().into_iter().flatten() {
                let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
                items.push(Item::Call {
                    index: call["index"].as_u64(),
                    id: text(&call["id"]),
                    name: text(&call["function"]["name"]),
                    arguments: text(&call["function"]["arguments"]),
                });
            }
            if let Some(reason) = value["choices"][0]["finish_reason"].as_str()
                && !reason.is_empty()
            {
                items.push(Item::Finish(reason.to_string()));
            }
        }
        items
    }
}

/// Puts the system prompt and the code context in one leading system message:
/// some providers reject more than one.
pub(crate) fn with_system(
    prompt: &str,
    context: Option<&str>,
    history: Vec<Message>,
) -> Vec<Message> {
    let system = [prompt.trim(), context.unwrap_or("")]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut messages = Vec::new();
    if !system.is_empty() {
        messages.push(Message {
            role: "system".into(),
            content: system,
        });
    }
    messages.extend(history);
    messages
}

/// A tool call of the answer, put back together.
#[derive(Debug, Default, PartialEq)]
struct Call {
    index: Option<u64>,
    id: String,
    name: String,
    arguments: String,
}

/// Adds a piece to the calls. Providers number them; without a number a new id is a new call.
fn gather(calls: &mut Vec<Call>, index: Option<u64>, id: String, name: String, arguments: String) {
    let at = match index {
        Some(_) => calls.iter().position(|c| c.index == index),
        None => calls
            .len()
            .checked_sub(1)
            .filter(|&last| id.is_empty() || calls[last].id == id),
    };
    let at = at.unwrap_or_else(|| {
        calls.push(Call {
            index,
            ..Call::default()
        });
        calls.len() - 1
    });
    let call = &mut calls[at];
    if !id.is_empty() {
        call.id = id;
    }
    // The name comes whole, and some providers repeat it.
    if !name.is_empty() {
        call.name = name;
    }
    call.arguments.push_str(&arguments);
}

struct Failure {
    /// The HTTP status of a refused request.
    status: Option<u16>,
    message: String,
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Failure {
            status: None,
            message,
        }
    }
}

/// Why an answer is not whole, if it is not. `reason` is what the provider said at the end;
/// `ended` tells whether it closed the stream with its mark. Every provider gives one of the two.
fn cut(reason: Option<&str>, ended: bool) -> Option<&'static str> {
    match reason.map(str::to_ascii_lowercase).as_deref() {
        Some("length" | "max_tokens" | "model_length") => Some(
            "Risposta incompleta: il modello si è fermato al limite di lunghezza. Riprova con una richiesta più piccola.",
        ),
        Some("content_filter") => Some("Risposta incompleta: un filtro del provider l'ha interrotta."),
        Some("error") => Some("Risposta incompleta: il provider ha avuto un errore. Riprova."),
        None if !ended => {
            Some("Risposta incompleta: il provider ha chiuso la connessione prima della fine. Riprova.")
        }
        _ => None,
    }
}

/// One request: the text goes to `on_delta` as it arrives, the tool calls come back.
async fn request(
    config: &Endpoint,
    body: &Value,
    on_delta: &mut impl FnMut(String),
) -> Result<Vec<Call>, Failure> {
    let url = format!("{}/chat/completions", config.base_url);
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .read_timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;
    let mut request = client.post(url).json(body);
    // Local providers need no key.
    if !config.api_key.is_empty() {
        request = request.bearer_auth(&config.api_key);
    }
    let response = request.send().await.map_err(|e| e.to_string())?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        let body: String = body.chars().take(500).collect();
        return Err(Failure {
            status: Some(status.as_u16()),
            message: format!("Errore {status}: {body}"),
        });
    }
    let mut parser = SseParser::default();
    let mut bytes = response.bytes_stream();
    let mut calls = Vec::new();
    let mut received = false;
    let mut reason = None;
    let mut ended = false;
    while !ended {
        let chunk = bytes.next().await.transpose().map_err(|e| e.to_string())?;
        let last = chunk.is_none();
        // At the end, a line break closes a last line left without one.
        for item in parser.push(chunk.as_deref().unwrap_or(b"\n")) {
            match item {
                Item::Delta(text) => {
                    received = true;
                    on_delta(text);
                }
                Item::Call {
                    index,
                    id,
                    name,
                    arguments,
                } => gather(&mut calls, index, id, name, arguments),
                Item::Finish(why) => reason = Some(why),
                Item::Error(msg) => return Err(msg.into()),
                Item::Done => ended = true,
            }
        }
        if last {
            break;
        }
    }
    if !received && calls.is_empty() && reason.is_none() && !ended {
        return Err("Risposta vuota: controlla base URL e modello."
            .to_string()
            .into());
    }
    match cut(reason.as_deref(), ended) {
        Some(why) => Err(why.to_string().into()),
        None => Ok(calls),
    }
}

pub(crate) async fn stream(
    config: Endpoint,
    messages: Vec<Message>,
    mut on_delta: impl FnMut(String),
) -> Result<(), String> {
    let body = json!({
        "model": config.model,
        "messages": messages,
        "stream": true,
    });
    request(&config, &body, &mut on_delta)
        .await
        .map(|_| ())
        .map_err(|f| f.message)
}

/// Like `stream`, with the skills and the tools: the model uses those it needs and
/// then answers.
/// A provider that refuses tools gets the plain request.
async fn answer(
    config: Endpoint,
    messages: Vec<Message>,
    skills: &[Skill],
    extra: &Extra,
    mut on_delta: impl FnMut(String),
    mut on_note: impl FnMut(String),
) -> Result<(), String> {
    if skills.is_empty() && extra.definitions.is_empty() {
        return stream(config, messages, on_delta).await;
    }
    let mut history: Vec<Value> = messages
        .iter()
        .map(|m| json!({"role": m.role, "content": m.content}))
        .collect();
    let mut tools = Vec::new();
    if !skills.is_empty() {
        let catalog = skills::catalog(skills);
        match messages.first() {
            Some(first) if first.role == "system" => {
                history[0]["content"] = json!(format!("{}\n\n{catalog}", first.content));
            }
            _ => history.insert(0, json!({"role": "system", "content": catalog})),
        }
        tools.extend(
            skills::tools(skills)
                .as_array()
                .cloned()
                .unwrap_or_default(),
        );
    }
    tools.extend(extra.definitions.iter().cloned());
    let mut spoken = false;
    for round in 0..=MAX_ROUNDS {
        let mut body = json!({
            "model": config.model,
            "messages": history,
            "stream": true,
            "tools": tools,
        });
        if round == MAX_ROUNDS {
            body["tool_choice"] = json!("none");
        }
        let mut said = String::new();
        let result = request(&config, &body, &mut |text| {
            // Text of a new round starts a new paragraph.
            if spoken && said.is_empty() {
                on_delta("\n\n".into());
            }
            said.push_str(&text);
            on_delta(text);
        })
        .await;
        let calls = match result {
            Ok(calls) => calls,
            // If tools were not the problem, the plain request fails the same way.
            Err(f) if round == 0 && matches!(f.status, Some(400 | 404 | 422)) => {
                on_note("Il provider ha rifiutato gli strumenti".into());
                return stream(config, messages, on_delta).await;
            }
            Err(f) => return Err(f.message),
        };
        if calls.is_empty() || round == MAX_ROUNDS {
            return Ok(());
        }
        spoken |= !said.is_empty();
        let ids: Vec<String> = calls
            .iter()
            .enumerate()
            .map(|(n, c)| match c.id.is_empty() {
                true => format!("call_{round}_{n}"),
                false => c.id.clone(),
            })
            .collect();
        let asked: Vec<Value> = calls
            .iter()
            .zip(&ids)
            .map(|(c, id)| {
                json!({
                    "id": id,
                    "type": "function",
                    "function": {"name": c.name, "arguments": c.arguments},
                })
            })
            .collect();
        history.push(json!({"role": "assistant", "content": said, "tool_calls": asked}));
        for (call, id) in calls.iter().zip(&ids) {
            let result = match &extra.run {
                Some(run) if call.name != skills::TOOL => {
                    run(call.name.clone(), call.arguments.clone()).await
                }
                _ => {
                    let (result, read) = skills::run(skills, &call.name, &call.arguments);
                    if let Some(read) = read {
                        on_note(format!("Letta la skill {read}"));
                    }
                    result
                }
            };
            history.push(json!({"role": "tool", "tool_call_id": id, "content": result}));
        }
    }
    Ok(())
}

fn cancel(state: &ChatState) {
    if let Some(task) = state.0.lock().unwrap().take() {
        task.abort();
    }
}

/// Reads the model names from a `{"data": [{"id": ...}]}` answer.
fn parse_models(body: &Value) -> Vec<String> {
    let mut models: Vec<String> = body["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|model| model["id"].as_str().map(str::to_string))
        .collect();
    models.sort();
    models.dedup();
    models
}

/// Asks a provider for its models. The stored key of `provider` is used only for its
/// stored address, so typing another URL never sends it elsewhere.
#[tauri::command]
pub async fn list_models(
    app: AppHandle,
    provider: Option<String>,
    base_url: String,
    api_key: Option<String>,
) -> Result<Vec<String>, String> {
    let config = config::load(&app)?;
    let base = base_url.trim().trim_end_matches('/');
    let key = api_key
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
        .or_else(|| {
            config
                .providers
                .iter()
                .find(|p| Some(&p.id) == provider.as_ref() && p.base_url == base)
                .map(|p| p.api_key.clone())
        })
        .unwrap_or_default();
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let mut request = client.get(format!("{base}/models"));
    if !key.is_empty() {
        request = request.bearer_auth(key);
    }
    let response = request.send().await.map_err(|e| e.to_string())?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("Errore {status} nel leggere i modelli."));
    }
    let body: Value = response.json().await.map_err(|e| e.to_string())?;
    let models = parse_models(&body);
    if models.is_empty() {
        return Err("Il provider non ha restituito modelli.".into());
    }
    Ok(models)
}

fn emit(app: &AppHandle, event: ChatEvent) {
    let _ = app.emit("chat-event", event);
}

fn event(id: u64) -> ChatEvent {
    ChatEvent {
        id,
        delta: None,
        error: None,
        note: None,
        confirm: None,
        done: false,
    }
}

fn note(app: &AppHandle, id: u64, text: String) {
    emit(
        app,
        ChatEvent {
            note: Some(text),
            ..event(id)
        },
    );
}

/// Asks the user, unless already allowed, and runs one call of an MCP tool.
async fn use_tool(
    app: AppHandle,
    id: u64,
    offered: Arc<Vec<Offered>>,
    function: String,
    arguments: String,
) -> String {
    let Some(tool) = offered.iter().find(|t| t.function == function) else {
        return format!("Errore: lo strumento {function} non esiste.");
    };
    let parsed = match arguments.trim() {
        "" => Some(Default::default()),
        text => serde_json::from_str::<serde_json::Map<String, Value>>(text).ok(),
    };
    let Some(parsed) = parsed else {
        return "Errore: gli argomenti non sono un oggetto JSON.".into();
    };
    let state = app.state::<McpState>();
    if !state.is_allowed(tool) {
        let (call, answer) = state.ask();
        let confirm = Confirm {
            call,
            server: tool.server.clone(),
            tool: tool.name().to_string(),
            arguments: serde_json::to_string_pretty(&parsed).unwrap_or_default(),
        };
        emit(
            &app,
            ChatEvent {
                confirm: Some(confirm),
                ..event(id)
            },
        );
        match tokio::time::timeout(CONFIRM, answer).await {
            Ok(Ok(Answer::Once)) => {}
            Ok(Ok(Answer::Always)) => state.allow(tool),
            _ => {
                note(
                    &app,
                    id,
                    format!("Rifiutato {} · {}", tool.server, tool.name()),
                );
                return "Errore: l'utente non ha autorizzato la chiamata. Non riprovarla.".into();
            }
        }
    }
    note(&app, id, format!("Usato {} · {}", tool.server, tool.name()));
    state.call(tool, parsed, app.path().home_dir().ok()).await
}

/// Starts the MCP servers and offers their tools. A server that fails is told to the
/// user and left out.
async fn mcp_tools(app: &AppHandle, id: u64) -> Extra {
    let state = app.state::<McpState>();
    let listed = match mcp::read(app) {
        Ok(text) => state.tools(&text, app.path().home_dir().ok()).await,
        Err(e) => Err(e),
    };
    let (offered, errors) = match listed {
        Ok(listed) => listed,
        Err(e) => (Vec::new(), vec![e]),
    };
    for error in errors {
        note(app, id, error);
    }
    if offered.is_empty() {
        return Extra::default();
    }
    let definitions = offered.iter().map(Offered::definition).collect();
    let (offered, app) = (Arc::new(offered), app.clone());
    Extra {
        definitions,
        run: Some(Box::new(move |name, arguments| {
            Box::pin(use_tool(app.clone(), id, offered.clone(), name, arguments))
        })),
    }
}

#[tauri::command]
// The page passes each of these by name.
#[allow(clippy::too_many_arguments)]
pub fn chat_send(
    app: AppHandle,
    state: State<'_, ChatState>,
    id: u64,
    messages: Vec<Message>,
    context: Option<String>,
    model: Option<String>,
    root: Option<String>,
    // A question from Telegram gets no MCP tools: no one may be at the PC to confirm.
    remote: bool,
) -> Result<(), String> {
    let config = config::load(&app)?;
    // The composer may pick a model other than the default one.
    let endpoint = config.endpoint(model.as_deref())?;
    cancel(&state);
    let messages = with_system(config.prompt(), context.as_deref(), messages);
    let task = tauri::async_runtime::spawn(async move {
        let skills = skills::discover(root.as_deref(), app.path().home_dir().ok().as_deref());
        let extra = if remote {
            Extra::default()
        } else {
            mcp_tools(&app, id).await
        };
        let result = answer(
            endpoint,
            messages,
            &skills,
            &extra,
            |text| {
                emit(
                    &app,
                    ChatEvent {
                        delta: Some(text),
                        ..event(id)
                    },
                )
            },
            |text| note(&app, id, text),
        )
        .await;
        emit(
            &app,
            ChatEvent {
                error: result.err(),
                done: true,
                ..event(id)
            },
        );
    });
    *state.0.lock().unwrap() = Some(task);
    Ok(())
}

#[tauri::command]
pub fn chat_cancel(state: State<'_, ChatState>) {
    cancel(&state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_events_split_across_chunks() {
        let text =
            "data: {\"choices\":[{\"delta\":{\"content\":\"perché\"}}]}\r\n\r\ndata: [DONE]\n";
        let bytes = text.as_bytes();
        // Cut inside the two-byte "é".
        let cut = text.find('é').unwrap() + 1;
        let mut parser = SseParser::default();
        let mut items = parser.push(&bytes[..cut]);
        items.extend(parser.push(&bytes[cut..]));
        assert_eq!(items, vec![Item::Delta("perché".into()), Item::Done]);
    }

    #[test]
    fn sends_one_system_message_at_the_start() {
        let history = || {
            vec![Message {
                role: "user".into(),
                content: "q".into(),
            }]
        };
        assert_eq!(with_system("  ", None, history()).len(), 1);
        let only = with_system("Sii breve.", None, history());
        assert_eq!(
            (only[0].role.as_str(), only[0].content.as_str()),
            ("system", "Sii breve.")
        );
        let both = with_system("Sii breve.", Some("codice"), history());
        assert_eq!(both.len(), 2);
        assert_eq!(both[0].content, "Sii breve.\n\ncodice");
        assert_eq!(both[1].role, "user");
    }

    #[test]
    fn lists_models_sorted_and_once() {
        let body = json!({"data": [{"id": "b"}, {"id": "a"}, {"id": "b"}, {}]});
        assert_eq!(parse_models(&body), ["a", "b"]);
        assert!(parse_models(&json!({"error": "x"})).is_empty());
    }

    #[test]
    fn reports_provider_errors() {
        let mut parser = SseParser::default();
        let items = parser.push(b": ping\ndata: {\"error\":{\"message\":\"no\"}}\n");
        assert_eq!(items, vec![Item::Error("no".into())]);
    }

    #[test]
    fn puts_tool_calls_back_together() {
        let mut parser = SseParser::default();
        let items = parser.push(
            b"data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"a\",\"function\":{\"name\":\"read_skill\",\"arguments\":\"{\\\"na\"}}]}}]}\ndata: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"me\\\":1}\"}}]}}]}\n",
        );
        let mut calls = Vec::new();
        for item in items {
            let Item::Call {
                index,
                id,
                name,
                arguments,
            } = item
            else {
                panic!("{item:?}");
            };
            gather(&mut calls, index, id, name, arguments);
        }
        assert_eq!(calls.len(), 1);
        assert_eq!(
            (
                calls[0].id.as_str(),
                calls[0].name.as_str(),
                calls[0].arguments.as_str()
            ),
            ("a", "read_skill", "{\"name\":1}")
        );
        // Without a number, the id tells the calls apart.
        let mut calls = Vec::new();
        gather(&mut calls, None, "a".into(), "f".into(), "1".into());
        gather(&mut calls, None, String::new(), String::new(), "2".into());
        gather(&mut calls, None, "b".into(), "f".into(), "3".into());
        assert_eq!(
            calls
                .iter()
                .map(|c| c.arguments.as_str())
                .collect::<Vec<_>>(),
            ["12", "3"]
        );
    }

    /// A provider on a local port: answers the requests in order and keeps their bodies.
    fn provider(replies: Vec<(u16, String)>) -> (Endpoint, std::thread::JoinHandle<Vec<Value>>) {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            replies
                .into_iter()
                .map(|(status, reply)| {
                    let mut socket = listener.accept().unwrap().0;
                    let mut reader = BufReader::new(socket.try_clone().unwrap());
                    let mut length = 0;
                    loop {
                        let mut line = String::new();
                        reader.read_line(&mut line).unwrap();
                        if line == "\r\n" {
                            break;
                        }
                        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                            length = value.trim().parse().unwrap();
                        }
                    }
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).unwrap();
                    write!(socket, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
                    serde_json::from_slice(&body).unwrap()
                })
                .collect()
        });
        let config = Endpoint {
            base_url,
            model: "x".into(),
            api_key: String::new(),
        };
        (config, server)
    }

    fn event_data(delta: Value) -> String {
        format!("data: {}\n\n", json!({"choices": [{"delta": delta, "finish_reason": "stop"}]}))
    }

    #[test]
    fn a_cut_answer_is_an_error() {
        let ask = |reply: String| {
            let (config, server) = provider(vec![(200, reply)]);
            let mut text = String::new();
            let result = tauri::async_runtime::block_on(stream(config, Vec::new(), |d| text.push_str(&d)));
            server.join().unwrap();
            (text, result)
        };
        let piece = |reason: Value| {
            let choice = json!({"delta": {"content": "ciao"}, "finish_reason": reason});
            format!("data: {}\n\n", json!({"choices": [choice]}))
        };
        let done = "data: [DONE]\n\n";
        for (reason, said) in [("length", "limite di lunghezza"), ("content_filter", "filtro"), ("error", "errore")] {
            let (text, result) = ask(piece(json!(reason)) + done);
            // What has arrived stays.
            assert_eq!(text, "ciao");
            assert!(result.unwrap_err().contains(said), "{reason}");
        }
        assert!(ask(piece(Value::Null)).1.unwrap_err().contains("chiuso la connessione"));
        // One sign of the end is enough, also without the last line break.
        assert_eq!(ask(piece(Value::Null) + done), ("ciao".into(), Ok(())));
        assert_eq!(ask(piece(json!("stop"))), ("ciao".into(), Ok(())));
        assert_eq!(ask(piece(Value::Null) + "data: [DONE]"), ("ciao".into(), Ok(())));
        assert!(ask(String::new()).1.unwrap_err().contains("Risposta vuota"));
    }

    #[test]
    fn a_cut_call_is_not_run() {
        let call = json!({"tool_calls": [{"index": 0, "id": "c1", "function": {"name": "s__t", "arguments": "{}"}}]});
        let body = json!({"choices": [{"delta": call, "finish_reason": "length"}]});
        let (config, server) = provider(vec![(200, format!("data: {body}\n\n"))]);
        let extra = Extra {
            definitions: vec![json!({"type": "function", "function": {"name": "s__t"}})],
            run: Some(Box::new(|_, _| panic!("eseguito"))),
        };
        let result = tauri::async_runtime::block_on(answer(config, Vec::new(), &[], &extra, |_| {}, |_| {}));
        assert!(result.unwrap_err().contains("limite di lunghezza"));
        server.join().unwrap();
    }

    #[test]
    fn reads_a_skill_and_then_answers() {
        let root = skills::tests::temp("chat-skills");
        skills::tests::write(
            &root,
            ".agents/skills/review/SKILL.md",
            "---\ndescription: Rivede il codice\n---\nControlla tutto.",
        );
        let found = skills::discover(Some(&root.to_string_lossy()), None);
        let asked = || {
            vec![Message {
                role: "user".into(),
                content: "rivedi".into(),
            }]
        };
        let call = event_data(
            json!({"content": "Leggo.", "tool_calls": [{"index": 0, "id": "c1", "function": {"name": "read_skill", "arguments": "{\"name\":\"review\"}"}}]}),
        );
        let (config, server) = provider(vec![
            (200, call),
            (200, event_data(json!({"content": "Fatto."}))),
        ]);
        let (mut text, mut read) = (String::new(), Vec::new());
        tauri::async_runtime::block_on(answer(
            config,
            asked(),
            &found,
            &Extra::default(),
            |d| text.push_str(&d),
            |s| read.push(s),
        ))
        .unwrap();
        assert_eq!(text, "Leggo.\n\nFatto.");
        assert_eq!(read, ["Letta la skill review"]);
        let sent = server.join().unwrap();
        assert!(
            sent[0]["messages"][0]["content"]
                .as_str()
                .unwrap()
                .contains("- review: Rivede il codice")
        );
        assert_eq!(sent[0]["tools"][0]["function"]["name"], "read_skill");
        let last = sent[1]["messages"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()
            .clone();
        assert_eq!(
            last,
            json!({"role": "tool", "tool_call_id": "c1", "content": "Controlla tutto."})
        );

        // A provider without tools gets the question alone.
        let (config, server) = provider(vec![
            (400, "no tools".into()),
            (200, event_data(json!({"content": "Ok"}))),
        ]);
        let mut text = String::new();
        tauri::async_runtime::block_on(answer(
            config,
            asked(),
            &found,
            &Extra::default(),
            |d| text.push_str(&d),
            |_| {},
        ))
        .unwrap();
        assert_eq!(text, "Ok");
        let sent = server.join().unwrap();
        assert!(sent[1].get("tools").is_none());
        assert_eq!(
            sent[1]["messages"],
            json!([{"role": "user", "content": "rivedi"}])
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn runs_the_tools_of_the_servers() {
        let call = event_data(
            json!({"tool_calls": [{"index": 0, "id": "c1", "function": {"name": "s__t", "arguments": "{}"}}]}),
        );
        let (config, server) = provider(vec![
            (200, call),
            (200, event_data(json!({"content": "Fatto."}))),
        ]);
        let extra = Extra {
            definitions: vec![json!({"type": "function", "function": {"name": "s__t"}})],
            run: Some(Box::new(|name, arguments| {
                Box::pin(async move { format!("{name} {arguments}") })
            })),
        };
        let mut text = String::new();
        let asked = vec![Message {
            role: "user".into(),
            content: "vai".into(),
        }];
        tauri::async_runtime::block_on(answer(
            config,
            asked,
            &[],
            &extra,
            |d| text.push_str(&d),
            |_| {},
        ))
        .unwrap();
        assert_eq!(text, "Fatto.");
        let sent = server.join().unwrap();
        assert_eq!(
            sent[0]["messages"],
            json!([{"role": "user", "content": "vai"}])
        );
        assert_eq!(sent[1]["messages"][2]["content"], "s__t {}");
    }

    /// Needs the network. A fake key must be rejected by the server, which proves TLS works.
    #[test]
    #[ignore]
    fn https_handshake_reaches_the_provider() {
        let config = Endpoint {
            base_url: "https://api.openai.com/v1".into(),
            model: "x".into(),
            api_key: "chiave-finta".into(),
        };
        let error = tauri::async_runtime::block_on(stream(config, Vec::new(), |_| {})).unwrap_err();
        assert!(error.contains("401"), "{error}");
    }
}
