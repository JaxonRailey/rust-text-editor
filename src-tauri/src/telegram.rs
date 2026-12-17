//! Remote control through a Telegram bot. It works while the app is open.
//! One chat is accepted, paired with a one-time code shown in the app.
use crate::chat::{self, Message};
use crate::config::{self, Features};
use crate::context;
use crate::remote;
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, Manager, State};

const CODE_LIFE: Duration = Duration::from_secs(600);
const CODE_ATTEMPTS: u32 = 5;
const POLL_SECONDS: u64 = 30;
/// Telegram accepts 4096 characters per message.
const MESSAGE_LIMIT: usize = 4000;
const MAX_MESSAGES: usize = 5;
const HISTORY: usize = 20;

#[derive(Serialize, Clone, Default, PartialEq)]
pub struct Status {
    /// "off", "connecting", "pairing", "connected" or "error".
    state: &'static str,
    bot: Option<String>,
    /// Pairing code, while no chat is paired.
    code: Option<String>,
    message: Option<String>,
}

#[derive(Default)]
struct Inner {
    task: Option<JoinHandle<()>>,
    status: Status,
    /// Folder open in the app.
    root: Option<String>,
}

#[derive(Default)]
pub struct TelegramState(Mutex<Inner>);

struct Bot {
    client: reqwest::Client,
    url: String,
}

/// An API error: the HTTP-like code Telegram gives (0 without one) and a text.
#[derive(Debug)]
struct ApiError(u64, String);

impl Bot {
    fn new(token: &str) -> Result<Self, String> {
        // Tests point the app to a local fake server. Only the loopback address
        // is accepted, so the variable cannot send the token elsewhere.
        let base = std::env::var("TEXT_EDITOR_TELEGRAM_URL")
            .ok()
            .filter(|u| u.starts_with("http://127.0.0.1:"))
            .unwrap_or_else(|| "https://api.telegram.org".into());
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(POLL_SECONDS + 15))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            client,
            url: format!("{base}/bot{token}"),
        })
    }

    async fn call(&self, method: &str, body: Value) -> Result<Value, ApiError> {
        // `without_url`: the address holds the token and must not reach an error text.
        let network = |e: reqwest::Error| ApiError(0, e.without_url().to_string());
        let response = self
            .client
            .post(format!("{}/{method}", self.url))
            .json(&body)
            .send()
            .await
            .map_err(network)?;
        let mut value: Value = response.json().await.map_err(network)?;
        if value["ok"] == true {
            Ok(value["result"].take())
        } else {
            let code = value["error_code"].as_u64().unwrap_or(0);
            let text = value["description"].as_str().unwrap_or("Errore di Telegram.");
            Err(ApiError(code, text.to_string()))
        }
    }

    async fn send(&self, chat: i64, text: &str) {
        for part in split(text) {
            // A lost reply is not worth stopping the control for.
            let _ = self
                .call("sendMessage", json!({ "chat_id": chat, "text": part }))
                .await;
        }
    }
}

/// Cuts a long reply at line ends; after some messages the rest is dropped.
fn split(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut rest = text.trim_end();
    while !rest.is_empty() && parts.len() < MAX_MESSAGES {
        let mut units = 0;
        let end = rest
            .char_indices()
            .find(|(_, c)| {
                units += c.len_utf16();
                units > MESSAGE_LIMIT
            })
            .map_or(rest.len(), |(i, _)| i);
        let cut = if end == rest.len() {
            end
        } else {
            rest[..end].rfind('\n').filter(|&i| i > 0).unwrap_or(end)
        };
        parts.push(rest[..cut].to_string());
        rest = rest[cut..].trim_start_matches('\n');
    }
    if !rest.is_empty() {
        let note = format!("\n(troncato: {} caratteri in più)", rest.chars().count());
        if let Some(last) = parts.last_mut() {
            last.push_str(&note);
        }
    }
    parts.retain(|p| !p.trim().is_empty());
    if parts.is_empty() {
        parts.push("(nessun testo)".into());
    }
    parts
}

struct Pairing {
    code: String,
    created: Instant,
    wrong: u32,
}

impl Pairing {
    fn new() -> Result<Self, String> {
        // No letters and digits that look alike.
        const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
        let mut bytes = [0; 8];
        getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
        let code = bytes
            .iter()
            .map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char)
            .collect();
        Ok(Self {
            code,
            created: Instant::now(),
            wrong: 0,
        })
    }

    fn expired(&self) -> bool {
        self.created.elapsed() > CODE_LIFE || self.wrong >= CODE_ATTEMPTS
    }

    /// Accepts "/start CODE", "/abbina CODE" or the code alone.
    fn matches(&mut self, text: &str) -> bool {
        let text = text.trim();
        let given = text
            .strip_prefix("/start ")
            .or_else(|| text.strip_prefix("/abbina "))
            .unwrap_or(text);
        let ok = !self.expired() && given.trim().eq_ignore_ascii_case(&self.code);
        // A plain "/start" is how a chat begins, not a wrong guess.
        if !ok && text != "/start" {
            self.wrong += 1;
        }
        ok
    }
}

fn set_status(app: &AppHandle, status: Status) {
    let state = app.state::<TelegramState>();
    let mut inner = state.0.lock().unwrap();
    if inner.status != status {
        inner.status = status.clone();
        let _ = app.emit("telegram-status", status);
    }
}

fn root(app: &AppHandle) -> Option<String> {
    app.state::<TelegramState>().0.lock().unwrap().root.clone()
}

/// The text of the files of the folder, in the format the chat panel uses.
fn folder_text(root: &str) -> String {
    let files = context::files(root)
        .into_iter()
        .map(|(name, content)| format!("<file path=\"{name}\">\n{content}\n</file>"));
    std::iter::once("File del progetto dell'utente, come contesto:".to_string())
        .chain(files)
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// A message without "/": the assistant answers with the project as context.
async fn ask(app: &AppHandle, history: &mut Vec<Message>, text: &str) -> Result<String, String> {
    if !config::features(app).ai {
        return Err("L'assistente AI è disattivato nelle impostazioni dell'IDE.".into());
    }
    let config = config::load(app)?;
    if config.model.is_empty() {
        return Err("Imposta il modello nelle impostazioni della chat dell'IDE.".into());
    }
    let context = match root(app) {
        Some(root) => Some(
            tauri::async_runtime::spawn_blocking(move || folder_text(&root))
                .await
                .map_err(|e| e.to_string())?,
        ),
        None => None,
    };
    history.push(Message::new("user", text));
    let messages = chat::with_system(&config.system_prompt, context.as_deref(), history.clone());
    let mut answer = String::new();
    let result = chat::stream(config, messages, |delta| answer.push_str(&delta)).await;
    if let Err(e) = result {
        history.pop();
        return Err(e);
    }
    history.push(Message::new("assistant", &answer));
    let extra = history.len().saturating_sub(HISTORY);
    history.drain(..extra);
    Ok(answer)
}

/// Why a command cannot run with the features turned off.
fn blocked(features: Features, command: &str) -> Option<&'static str> {
    match command {
        "/git" | "/diff" | "/commit" | "/pull" | "/push" if !features.git => {
            Some("Il supporto Git è disattivato nelle impostazioni dell'IDE.")
        }
        "/run" if !features.terminal => {
            Some("Il supporto al terminale è disattivato nelle impostazioni dell'IDE.")
        }
        _ => None,
    }
}

/// Answers one message of the paired chat.
async fn handle(app: &AppHandle, history: &mut Vec<Message>, text: &str) -> String {
    if !text.starts_with('/') {
        return ask(app, history, text).await.unwrap_or_else(|e| e);
    }
    let (command, rest) = remote::parse(text);
    match command.as_str() {
        "/start" | "/aiuto" | "/help" => remote::HELP.into(),
        "/nuova" => {
            history.clear();
            "Nuova conversazione.".into()
        }
        _ => {
            if let Some(reason) = blocked(config::features(app), &command) {
                return reason.into();
            }
            let folder = root(app);
            let rest = rest.to_string();
            let result = tauri::async_runtime::spawn_blocking(move || {
                remote::execute(folder.as_deref(), &command, &rest)
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);
            match result {
                Ok(reply) => {
                    if reply.changed {
                        let _ = app.emit("telegram-changed", ());
                    }
                    reply.text
                }
                Err(e) => e,
            }
        }
    }
}

/// Connects the bot and answers its messages until the task is stopped.
async fn run(app: AppHandle, bot: Bot, mut paired: Option<i64>) {
    let failed = |message: String| Status {
        state: "error",
        message: Some(message),
        ..Status::default()
    };
    // A wrong token stops here; a network problem is retried.
    let name = loop {
        match bot.call("getMe", json!({})).await {
            Ok(me) => break me["username"].as_str().unwrap_or("bot").to_string(),
            Err(ApiError(401 | 404, _)) => {
                return set_status(&app, failed("Token non valido.".into()));
            }
            Err(ApiError(_, text)) => set_status(&app, failed(text)),
        }
        sleep(Duration::from_secs(5)).await;
    };
    // Messages sent while the app was closed are dropped: an old command must not run now.
    let mut offset = loop {
        match bot.call("getUpdates", json!({ "offset": -1, "timeout": 0 })).await {
            Ok(updates) => {
                break updates[0]["update_id"].as_i64().map_or(0, |id| id + 1);
            }
            Err(ApiError(_, text)) => set_status(&app, failed(text)),
        }
        sleep(Duration::from_secs(5)).await;
    };
    let mut history = Vec::new();
    let mut pairing: Option<Pairing> = None;
    loop {
        if paired.is_none() && pairing.as_ref().is_none_or(Pairing::expired) {
            match Pairing::new() {
                Ok(new) => pairing = Some(new),
                Err(e) => return set_status(&app, failed(e)),
            }
        }
        let ready = Status {
            state: if paired.is_some() { "connected" } else { "pairing" },
            bot: Some(name.clone()),
            code: pairing.as_ref().map(|p| p.code.clone()),
            message: None,
        };
        set_status(&app, ready);
        let body = json!({
            "offset": offset,
            "timeout": POLL_SECONDS,
            "allowed_updates": ["message"],
        });
        let updates = match bot.call("getUpdates", body).await {
            Ok(updates) => updates,
            Err(ApiError(401 | 404, _)) => {
                return set_status(&app, failed("Token non valido.".into()));
            }
            Err(ApiError(code, text)) => {
                let text = if code == 409 {
                    format!("Il bot è usato altrove (altro IDE o webhook attivo): {text}")
                } else {
                    text
                };
                set_status(&app, failed(text));
                sleep(Duration::from_secs(5)).await;
                continue;
            }
        };
        for update in updates.as_array().into_iter().flatten() {
            offset = offset.max(update["update_id"].as_i64().unwrap_or(0) + 1);
            let message = &update["message"];
            // Groups are ignored: anyone in them could give commands.
            if message["chat"]["type"] != "private" {
                continue;
            }
            let Some(chat) = message["chat"]["id"].as_i64() else {
                continue;
            };
            let text = message["text"].as_str();
            if let Some(owner) = paired {
                if chat != owner {
                    continue;
                }
                let reply = match text {
                    Some(text) => {
                        // Confirm the message first: if the command closes the app,
                        // it must not run again at the next start.
                        let _ = bot
                            .call("getUpdates", json!({ "offset": offset, "timeout": 0, "limit": 1 }))
                            .await;
                        handle(&app, &mut history, text).await
                    }
                    None => "Accetto solo messaggi di testo.".into(),
                };
                bot.send(chat, &reply).await;
            } else if let (Some(text), Some(code)) = (text, pairing.as_mut())
                && code.matches(text)
            {
                if let Err(e) = config::update(&app, |c| c.telegram_chat = Some(chat)) {
                    bot.send(chat, &e).await;
                    continue;
                }
                paired = Some(chat);
                pairing = None;
                bot.send(chat, &format!("Chat abbinata.\n\n{}", remote::HELP)).await;
            }
        }
    }
}

async fn sleep(time: Duration) {
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(time)).await;
}

/// Stops the running connection and starts one with the stored settings.
pub fn restart(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<TelegramState>();
    if let Some(task) = state.0.lock().unwrap().task.take() {
        task.abort();
    }
    let config = config::load(app)?;
    if config.telegram_token.is_empty() || !config::features(app).telegram {
        set_status(app, Status { state: "off", ..Status::default() });
        return Ok(());
    }
    let bot = Bot::new(&config.telegram_token)?;
    set_status(app, Status { state: "connecting", ..Status::default() });
    let task = tauri::async_runtime::spawn(run(app.clone(), bot, config.telegram_chat));
    state.0.lock().unwrap().task = Some(task);
    Ok(())
}

/// Starts or stops the bot after the settings changed. `reload` reconnects even a
/// running bot, to read a new `config.json`.
#[tauri::command]
pub fn telegram_sync(app: AppHandle, reload: bool) -> Result<(), String> {
    let running = app.state::<TelegramState>().0.lock().unwrap().task.is_some();
    if reload || running != config::features(&app).telegram {
        restart(&app)?;
    }
    Ok(())
}

#[tauri::command]
pub fn telegram_status(state: State<'_, TelegramState>) -> Status {
    let mut status = state.0.lock().unwrap().status.clone();
    if status.state.is_empty() {
        status.state = "off";
    }
    status
}

/// A new token forgets the paired chat.
#[tauri::command]
pub fn telegram_connect(app: AppHandle, token: String) -> Result<(), String> {
    let token = token.trim().to_string();
    // The token goes into an address: only the characters BotFather uses.
    let valid = token.split_once(':').is_some_and(|(id, secret)| {
        !id.is_empty()
            && id.bytes().all(|b| b.is_ascii_digit())
            && !secret.is_empty()
            && secret.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    });
    if !valid {
        return Err("Il token ha la forma 123456:ABC… che ricevi da @BotFather.".into());
    }
    config::update(&app, |c| {
        c.telegram_token = token;
        c.telegram_chat = None;
    })?;
    restart(&app)
}

#[tauri::command]
pub fn telegram_disconnect(app: AppHandle) -> Result<(), String> {
    config::update(&app, |c| {
        c.telegram_token.clear();
        c.telegram_chat = None;
    })?;
    restart(&app)
}

#[tauri::command]
pub fn telegram_unpair(app: AppHandle) -> Result<(), String> {
    config::update(&app, |c| c.telegram_chat = None)?;
    restart(&app)
}

#[tauri::command]
pub fn telegram_set_root(state: State<'_, TelegramState>, root: Option<String>) {
    state.0.lock().unwrap().root = root;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_commands_of_disabled_features() {
        let off = Features { git: false, telegram: true, ai: true, terminal: false };
        assert!(blocked(off, "/push").is_some());
        assert!(blocked(off, "/run").is_some());
        assert!(blocked(off, "/cat").is_none());
        let on = Features { git: true, terminal: true, ..off };
        assert!(blocked(on, "/push").is_none() && blocked(on, "/run").is_none());
    }

    #[test]
    fn splits_long_replies() {
        assert_eq!(split("ciao"), ["ciao"]);
        assert_eq!(split(" "), ["(nessun testo)"]);
        let lines = "riga\n".repeat(1500);
        let parts = split(&lines);
        assert_eq!(parts.len(), 2);
        assert!(parts.iter().all(|p| p.len() <= MESSAGE_LIMIT && p.ends_with("riga")));
        let huge = split(&"😀".repeat(20_000));
        assert_eq!(huge.len(), MAX_MESSAGES);
        assert!(huge[0].encode_utf16().count() <= MESSAGE_LIMIT);
        assert!(huge[4].contains("troncato"));
    }

    #[test]
    fn pairs_only_with_the_code_and_only_a_few_times() {
        let mut pairing = Pairing::new().unwrap();
        let code = pairing.code.clone();
        assert_eq!(code.len(), 8);
        assert!(!pairing.matches("/start"));
        assert!(!pairing.matches("/start ZZZZ"));
        assert!(pairing.matches(&format!("/start {}", code.to_lowercase())));
        for _ in 0..CODE_ATTEMPTS {
            pairing.matches("no");
        }
        assert!(pairing.expired());
        assert!(!pairing.matches(&code));
    }
}
