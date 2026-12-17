//! Streaming chat with any OpenAI-compatible `/chat/completions` endpoint.
use crate::config::{self, Config};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Mutex;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, State};

#[derive(Default)]
pub struct ChatState(Mutex<Option<JoinHandle<()>>>);

#[derive(Serialize, Deserialize, Clone)]
pub struct Message {
    role: String,
    content: String,
}

impl Message {
    pub fn new(role: &str, content: &str) -> Self {
        Self {
            role: role.into(),
            content: content.into(),
        }
    }
}

#[derive(Serialize, Clone)]
struct ChatEvent {
    id: u64,
    delta: Option<String>,
    error: Option<String>,
    done: bool,
}

#[derive(Debug, PartialEq)]
enum Item {
    Delta(String),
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
            } else if let Some(text) = value["choices"][0]["delta"]["content"].as_str()
                && !text.is_empty()
            {
                items.push(Item::Delta(text.to_string()));
            }
        }
        items
    }
}

/// Puts the system prompt and the code context in one leading system message:
/// some providers reject more than one.
pub(crate) fn with_system(prompt: &str, context: Option<&str>, history: Vec<Message>) -> Vec<Message> {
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

pub(crate) async fn stream(
    config: Config,
    messages: Vec<Message>,
    mut on_delta: impl FnMut(String),
) -> Result<(), String> {
    let url = format!("{}/chat/completions", config.base_url);
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .read_timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;
    let mut request = client.post(url).json(&json!({
        "model": config.model,
        "messages": messages,
        "stream": true,
    }));
    // Local providers need no key.
    if !config.api_key.is_empty() {
        request = request.bearer_auth(&config.api_key);
    }
    let response = request.send().await.map_err(|e| e.to_string())?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        let body: String = body.chars().take(500).collect();
        return Err(format!("Errore {status}: {body}"));
    }
    let mut parser = SseParser::default();
    let mut bytes = response.bytes_stream();
    let mut received = false;
    while let Some(chunk) = bytes.next().await {
        for item in parser.push(&chunk.map_err(|e| e.to_string())?) {
            match item {
                Item::Delta(text) => {
                    received = true;
                    on_delta(text);
                }
                Item::Error(msg) => return Err(msg),
                Item::Done => return Ok(()),
            }
        }
    }
    if received {
        Ok(())
    } else {
        Err("Risposta vuota: controlla base URL e modello.".into())
    }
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

/// Asks the provider for its models. The stored key is used only for the stored address,
/// so typing another URL never sends it elsewhere.
#[tauri::command]
pub async fn list_models(
    app: AppHandle,
    base_url: String,
    api_key: Option<String>,
) -> Result<Vec<String>, String> {
    let config = config::load(&app)?;
    let base = base_url.trim().trim_end_matches('/');
    let key = api_key
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
        .or_else(|| (base == config.base_url).then(|| config.api_key.clone()))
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

#[tauri::command]
pub fn chat_send(
    app: AppHandle,
    state: State<'_, ChatState>,
    id: u64,
    messages: Vec<Message>,
    context: Option<String>,
    model: Option<String>,
) -> Result<(), String> {
    let mut config = config::load(&app)?;
    // The composer may pick a model other than the default one.
    if let Some(model) = model.filter(|m| !m.trim().is_empty()) {
        config.model = model;
    }
    if config.model.is_empty() {
        return Err("Imposta il modello nelle impostazioni della chat.".into());
    }
    cancel(&state);
    let messages = with_system(&config.system_prompt, context.as_deref(), messages);
    let task = tauri::async_runtime::spawn(async move {
        let emit = |delta, error, done| {
            let _ = app.emit(
                "chat-event",
                ChatEvent {
                    id,
                    delta,
                    error,
                    done,
                },
            );
        };
        let result = stream(config, messages, |text| emit(Some(text), None, false)).await;
        emit(None, result.err(), true);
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
        assert_eq!((only[0].role.as_str(), only[0].content.as_str()), ("system", "Sii breve."));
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

    /// Needs the network. A fake key must be rejected by the server, which proves TLS works.
    #[test]
    #[ignore]
    fn https_handshake_reaches_the_provider() {
        let config = Config {
            model: "x".into(),
            api_key: "chiave-finta".into(),
            ..Config::default()
        };
        let error = tauri::async_runtime::block_on(stream(config, Vec::new(), |_| {})).unwrap_err();
        assert!(error.contains("401"), "{error}");
    }
}
