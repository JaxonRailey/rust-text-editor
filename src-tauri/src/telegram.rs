//! Remote control through a Telegram bot. It works while the app is open.
//! One chat is accepted, paired with a one-time code shown in the app.
use crate::config::{self, Features};
use crate::remote;
use crate::share::{self, Item};
use serde::Serialize;
use serde_json::{Value, json};
use std::path::Path;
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
/// How long a "/ai" waits for the assistant panel.
const AI_WAIT: Duration = Duration::from_secs(900);
/// Shared messages and files kept for the panel.
const ITEMS: usize = 100;
/// Uploads and downloads take longer than the other calls.
const TRANSFER_TIME: Duration = Duration::from_secs(600);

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
    items: Vec<Item>,
    /// Id of the latest item.
    last_item: u64,
    /// Id of the "/ai" request waiting for the assistant panel.
    ai_id: u64,
    /// The panel's answer to it, until the command takes it.
    ai_reply: Option<Result<String, String>>,
}

/// A question from the phone, sent to the assistant panel.
#[derive(Serialize, Clone)]
struct AiRequest {
    id: u64,
    text: String,
}

/// The state, and the signal that the panel has answered a "/ai".
#[derive(Default)]
pub struct TelegramState(Mutex<Inner>, tokio::sync::Notify);

struct Bot {
    client: reqwest::Client,
    url: String,
    /// Address of the files to download.
    files: String,
}

/// An API error: the HTTP-like code Telegram gives (0 without one) and a text.
#[derive(Debug)]
struct ApiError(u64, String);

/// The address of a server on this PC, made again from its port: in a text such as
/// "http://127.0.0.1:x@example.com" the server is another one.
fn local_server(address: &str) -> Option<String> {
    let url = reqwest::Url::parse(address).ok()?;
    let local = url.scheme() == "http" && url.host_str() == Some("127.0.0.1");
    url.port().filter(|_| local).map(|port| format!("http://127.0.0.1:{port}"))
}

impl Bot {
    fn new(token: &str) -> Result<Self, String> {
        // Tests point the app to a local fake server. Only the loopback address
        // is accepted, so the variable cannot send the token elsewhere.
        let base = std::env::var("TEXT_EDITOR_TELEGRAM_URL")
            .ok()
            .and_then(|u| local_server(&u))
            .unwrap_or_else(|| "https://api.telegram.org".into());
        Self::at(&base, token)
    }

    fn at(base: &str, token: &str) -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(POLL_SECONDS + 15))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            client,
            url: format!("{base}/bot{token}"),
            files: format!("{base}/file/bot{token}"),
        })
    }

    async fn call(&self, method: &str, body: Value) -> Result<Value, ApiError> {
        let request = self.client.post(format!("{}/{method}", self.url));
        Self::answer(request.json(&body)).await
    }

    async fn answer(request: reqwest::RequestBuilder) -> Result<Value, ApiError> {
        // `without_url`: the address holds the token and must not reach an error text.
        let network = |e: reqwest::Error| ApiError(0, e.without_url().to_string());
        let response = request.send().await.map_err(network)?;
        let mut value: Value = response.json().await.map_err(network)?;
        if value["ok"] == true {
            Ok(value["result"].take())
        } else {
            let code = value["error_code"].as_u64().unwrap_or(0);
            let text = value["description"].as_str().unwrap_or("Errore di Telegram.");
            Err(ApiError(code, text.to_string()))
        }
    }

    async fn upload(&self, chat: i64, name: String, content: Vec<u8>) -> Result<(), ApiError> {
        let part = reqwest::multipart::Part::bytes(content).file_name(name);
        // Telegram reads the plain name, not the encoded `filename*` form.
        let form = reqwest::multipart::Form::new()
            .percent_encode_noop()
            .text("chat_id", chat.to_string())
            .part("document", part);
        let request = self.client.post(format!("{}/sendDocument", self.url));
        Self::answer(request.multipart(form).timeout(TRANSFER_TIME))
            .await
            .map(|_| ())
    }

    async fn download(&self, file_id: &str) -> Result<Vec<u8>, String> {
        let network = |e: reqwest::Error| e.without_url().to_string();
        let file = self
            .call("getFile", json!({ "file_id": file_id }))
            .await
            .map_err(|e| e.1)?;
        let path = file["file_path"].as_str().ok_or("Telegram non ha dato il file.")?;
        let mut response = self
            .client
            .get(format!("{}/{path}", self.files))
            .timeout(TRANSFER_TIME)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(network)?;
        let mut content = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(network)? {
            content.extend_from_slice(&chunk);
            if content.len() as u64 > share::RECEIVE_LIMIT {
                return Err("Il file supera il limite di 20 MB.".into());
            }
        }
        Ok(content)
    }

    /// Sends one message and returns its id, to delete it later.
    async fn send_one(&self, chat: i64, text: &str) -> Option<i64> {
        let sent = self
            .call("sendMessage", json!({ "chat_id": chat, "text": text }))
            .await
            .ok()?;
        sent["message_id"].as_i64()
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

/// Cuts a text at line ends; returns the messages and what does not fit in them.
fn cut(text: &str) -> (Vec<String>, &str) {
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
    parts.retain(|p: &String| !p.trim().is_empty());
    (parts, rest)
}

/// Like `cut`, for a reply: what does not fit is dropped.
fn split(text: &str) -> Vec<String> {
    let (mut parts, rest) = cut(text);
    if !rest.is_empty() {
        let note = format!("\n(troncato: {} caratteri in più)", rest.chars().count());
        if let Some(last) = parts.last_mut() {
            last.push_str(&note);
        }
    }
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

/// "/ai": the question goes to the assistant panel, which answers like for a typed
/// question (project context, file edits). The chat sees a waiting notice meanwhile.
async fn ask(app: &AppHandle, bot: &Bot, chat: i64, text: &str) -> Result<String, String> {
    if !config::features(app).ai {
        return Err("L'assistente AI è disattivato nelle impostazioni dell'IDE.".into());
    }
    config::load(app)?.endpoint(None)?;
    let id = {
        let state = app.state::<TelegramState>();
        let mut inner = state.0.lock().unwrap();
        inner.ai_id += 1;
        inner.ai_reply = None;
        inner.ai_id
    };
    let waiting = bot
        .send_one(chat, "⏳ In attesa della risposta dell'assistente…")
        .await;
    let _ = app.emit("telegram-ai", AiRequest { id, text: text.to_string() });
    let started = Instant::now();
    let mut typed: Option<Instant> = None;
    let state = app.state::<TelegramState>();
    let result = loop {
        {
            let mut inner = state.0.lock().unwrap();
            if let Some(reply) = inner.ai_reply.take() {
                break reply;
            }
            if started.elapsed() > AI_WAIT {
                // A late answer must not be taken for the next question.
                inner.ai_id += 1;
                drop(inner);
                let _ = app.emit("telegram-ai-cancel", id);
                break Err("L'assistente non ha risposto in tempo.".into());
            }
        }
        // The "typing…" sign lasts 5 seconds.
        if typed.is_none_or(|t| t.elapsed() > Duration::from_secs(4)) {
            let _ = bot
                .call("sendChatAction", json!({ "chat_id": chat, "action": "typing" }))
                .await;
            typed = Some(Instant::now());
        }
        // Woken by the answer, or after a while to send "typing…" again.
        let _ = tokio::time::timeout(Duration::from_secs(4), state.1.notified()).await;
    };
    if let Some(message) = waiting {
        let _ = bot
            .call("deleteMessage", json!({ "chat_id": chat, "message_id": message }))
            .await;
    }
    result
}

/// The assistant panel gives the answer to a "/ai" of the phone.
#[tauri::command]
pub fn telegram_ai_reply(
    state: State<'_, TelegramState>,
    id: u64,
    text: Option<String>,
    error: Option<String>,
) {
    let mut inner = state.0.lock().unwrap();
    if inner.ai_id == id {
        inner.ai_reply = Some(match error {
            Some(error) => Err(error),
            None => Ok(text.unwrap_or_default()),
        });
        // A permit is kept if the command is not waiting yet: the answer is never missed.
        state.1.notify_one();
    }
}

/// Adds a shared message or file to the list of the panel.
fn add_item(app: &AppHandle, incoming: bool, text: String, file: Option<String>) {
    let item = {
        let state = app.state::<TelegramState>();
        let mut inner = state.0.lock().unwrap();
        inner.last_item += 1;
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let item = Item { id: inner.last_item, incoming, text, file, time };
        inner.items.push(item.clone());
        let extra = inner.items.len().saturating_sub(ITEMS);
        inner.items.drain(..extra);
        item
    };
    let _ = app.emit("telegram-item", item);
}

/// Saves a file sent from the phone and returns the reply for the chat.
async fn receive(
    app: &AppHandle,
    bot: &Bot,
    file: share::Attachment,
    caption: &str,
) -> Result<String, String> {
    let folder = root(app).ok_or("Apri una cartella nell'IDE, poi invia di nuovo il file.")?;
    if file.size > share::RECEIVE_LIMIT {
        return Err(format!("{}: supera il limite di 20 MB.", file.name));
    }
    let content = bot.download(&file.file_id).await?;
    let path = share::save(&folder, &file.name, &content)?;
    let name = Path::new(&path)
        .file_name()
        .map_or_else(|| file.name.clone(), |n| n.to_string_lossy().into_owned());
    add_item(app, true, caption.to_string(), Some(path));
    let _ = app.emit("telegram-changed", ());
    Ok(format!("Ricevuto: {}/{name}", share::INBOX))
}

/// Why a command cannot run with the features turned off.
fn blocked(features: Features, command: &str) -> Option<&'static str> {
    match command {
        "/git" | "/diff" | "/commit" | "/pull" | "/push" if !features.git => {
            Some("Il supporto Git è disattivato nelle impostazioni dell'IDE.")
        }
        "/run" if !features.telegram_run => {
            Some("Il comando /run è spento. Si accende sul PC: Impostazioni, Funzionalità, Comandi da Telegram.")
        }
        _ => None,
    }
}

/// Answers one command of the paired chat.
async fn handle(app: &AppHandle, bot: &Bot, chat: i64, text: &str) -> String {
    let (command, rest) = remote::parse(text);
    match command.as_str() {
        "/ai" if rest.trim().is_empty() => "Uso: /ai domanda".into(),
        "/ai" => ask(app, bot, chat, rest).await.unwrap_or_else(|e| e),
        "/start" | "/aiuto" | "/help" => remote::HELP.into(),
        "/nuova" => {
            let _ = app.emit("telegram-ai-new", ());
            "Nuova conversazione.".into()
        }
        _ => {
            let features = config::features(app);
            if let Some(reason) = blocked(features, &command) {
                return reason.into();
            }
            let folder = root(app);
            let rest = rest.to_string();
            let result = tauri::async_runtime::spawn_blocking(move || {
                remote::execute(folder.as_deref(), &command, &rest, features.telegram_run)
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
                // Confirm the message first: if a command closes the app,
                // it must not run again at the next start.
                let _ = bot
                    .call("getUpdates", json!({ "offset": offset, "timeout": 0, "limit": 1 }))
                    .await;
                let reply = match (text, share::attachment(message)) {
                    (Some(text), _) if text.starts_with('/') => {
                        Some(handle(&app, &bot, chat, text).await)
                    }
                    (Some(text), _) => {
                        add_item(&app, true, text.to_string(), None);
                        None
                    }
                    (None, Some(file)) => {
                        let caption = message["caption"].as_str().unwrap_or("");
                        Some(receive(&app, &bot, file, caption).await.unwrap_or_else(|e| e))
                    }
                    (None, None) => {
                        Some("Posso ricevere solo testo, foto, audio, video e file.".into())
                    }
                };
                if let Some(reply) = reply {
                    bot.send(chat, &reply).await;
                }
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
    tokio::time::sleep(time).await;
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

fn forget_items(app: &AppHandle) {
    app.state::<TelegramState>().0.lock().unwrap().items.clear();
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
    forget_items(&app);
    restart(&app)
}

#[tauri::command]
pub fn telegram_disconnect(app: AppHandle) -> Result<(), String> {
    config::update(&app, |c| {
        c.telegram_token.clear();
        c.telegram_chat = None;
    })?;
    forget_items(&app);
    restart(&app)
}

/// The connection and the chat to share with.
fn peer(app: &AppHandle) -> Result<(Bot, i64), String> {
    let config = config::load(app)?;
    match config.telegram_chat {
        Some(chat) if !config.telegram_token.is_empty() && config::features(app).telegram => {
            Ok((Bot::new(&config.telegram_token)?, chat))
        }
        _ => Err("Nessuna chat Telegram abbinata.".into()),
    }
}

#[tauri::command]
pub async fn telegram_send_text(app: AppHandle, text: String) -> Result<(), String> {
    let (bot, chat) = peer(&app)?;
    let (parts, rest) = cut(text.trim_end());
    if !rest.is_empty() {
        return Err("Il testo è troppo lungo: invialo come file.".into());
    }
    if parts.is_empty() {
        return Err("Scrivi un messaggio.".into());
    }
    for part in parts {
        bot.call("sendMessage", json!({ "chat_id": chat, "text": part }))
            .await
            .map_err(|e| e.1)?;
    }
    add_item(&app, false, text, None);
    Ok(())
}

#[tauri::command]
pub async fn telegram_send_file(app: AppHandle, path: String) -> Result<(), String> {
    let (bot, chat) = peer(&app)?;
    let source = path.clone();
    let (name, content) = tauri::async_runtime::spawn_blocking(move || share::load(&source))
        .await
        .map_err(|e| e.to_string())??;
    bot.upload(chat, name, content).await.map_err(|e| e.1)?;
    add_item(&app, false, String::new(), Some(path));
    Ok(())
}

#[tauri::command]
pub fn telegram_items(state: State<'_, TelegramState>) -> Vec<Item> {
    state.0.lock().unwrap().items.clone()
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
        let off = Features { git: false, telegram: true, ai: true, terminal: true, telegram_run: false };
        assert!(blocked(off, "/push").is_some());
        assert!(blocked(off, "/run").is_some());
        assert!(blocked(off, "/cat").is_none());
        let on = Features { git: true, telegram_run: true, ..off };
        assert!(blocked(on, "/push").is_none() && blocked(on, "/run").is_none());
    }

    #[test]
    fn sends_the_token_only_to_this_pc() {
        assert_eq!(local_server("http://127.0.0.1:8081/").as_deref(), Some("http://127.0.0.1:8081"));
        for bad in [
            "http://127.0.0.1:x@example.com",
            "http://127.0.0.1:80@example.com:81",
            "http://127.0.0.1.example.com:80",
            "https://example.com:81",
            "http://127.0.0.1",
            "",
        ] {
            assert_eq!(local_server(bad), None, "{bad}");
        }
    }

    /// A server on this PC that answers one request and returns what it received.
    fn serve(reply: &'static str) -> (String, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut data = Vec::new();
            let mut chunk = [0; 4096];
            loop {
                let n = socket.read(&mut chunk).unwrap();
                data.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&data);
                let Some((head, body)) = text.split_once("\r\n\r\n") else {
                    continue;
                };
                let length = head
                    .lines()
                    .find_map(|l| l.to_lowercase().strip_prefix("content-length: ")?.parse().ok())
                    .unwrap_or(0);
                if n == 0 || body.len() >= length {
                    break;
                }
            }
            let length = reply.len();
            let head = format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {length}");
            write!(socket, "{head}\r\n\r\n{reply}").unwrap();
            String::from_utf8_lossy(&data).into_owned()
        });
        (base, server)
    }

    #[test]
    fn uploads_a_file_with_its_name() {
        let (base, server) = serve(r#"{"ok":true,"result":{}}"#);
        let bot = Bot::at(&base, "1:a").unwrap();
        let send = bot.upload(42, "città nuova.txt".into(), b"ciao".to_vec());
        tauri::async_runtime::block_on(send).unwrap();
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /bot1:a/sendDocument "), "{request}");
        assert!(request.contains(r#"name="document"; filename="città nuova.txt""#), "{request}");
        assert!(request.contains("42") && request.contains("ciao"));
    }

    #[test]
    fn keeps_the_token_out_of_download_errors() {
        let (base, server) = serve(r#"{"ok":false,"error_code":400,"description":"troppo grande"}"#);
        let bot = Bot::at(&base, "1:segreto").unwrap();
        let error = tauri::async_runtime::block_on(bot.download("x")).unwrap_err();
        assert_eq!(error, "troppo grande");
        server.join().unwrap();
        let bot = Bot::at("http://127.0.0.1:1", "1:segreto").unwrap();
        let error = tauri::async_runtime::block_on(bot.download("x")).unwrap_err();
        assert!(!error.contains("segreto"), "{error}");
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
