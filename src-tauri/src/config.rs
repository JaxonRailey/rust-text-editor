//! Provider settings, stored in `config.json` inside the app config folder.
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

/// Instructions used when the user has not written their own.
pub const DEFAULT_SYSTEM_PROMPT: &str = "\
Sei l'assistente di programmazione integrato in Text Editor, un editor di codice per Windows.
Rispondi in italiano, salvo diversa richiesta.
Sii breve e diretto: niente premesse e niente riassunti finali.
Scrivi il codice in blocchi con il nome del linguaggio.
Usa solo il codice e i file che ricevi nel contesto.
Non inventare file, funzioni o librerie.
Se manca un'informazione, dillo e chiedila.
Rispetta lo stile e le convenzioni del progetto.";

/// An OpenAI-compatible service, with its own address, key and models.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Provider {
    /// Stable name used in model references; it never contains ":".
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub api_key: String,
    /// Model names offered in the chat.
    pub models: Vec<String>,
}

/// Where and how a chat request is sent.
#[derive(Debug, PartialEq)]
pub struct Endpoint {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

/// A model of a provider is written `provider id::model name`.
pub fn model_ref(provider: &str, model: &str) -> String {
    format!("{provider}::{model}")
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Config {
    pub providers: Vec<Provider>,
    /// The default model, as a reference (`provider id::model name`).
    pub model: String,
    // The first versions kept a single provider here. They are read once, moved into
    // `providers` by `migrate`, and never written again.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub base_url: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub api_key: String,
    /// Instructions sent before every chat request.
    pub system_prompt: String,
    /// Bot token from @BotFather. Like the key, it never reaches the frontend.
    pub telegram_token: String,
    /// The only Telegram chat allowed to give commands.
    pub telegram_chat: Option<i64>,
}

/// A readable name taken from an address: `https://api.openai.com/v1` gives `api.openai.com`.
fn host_name(base_url: &str) -> String {
    let rest = base_url.split_once("://").map_or(base_url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if host.is_empty() { "Provider".into() } else { host.into() }
}

impl Config {
    /// Moves the single provider of an older file into the list.
    fn migrate(&mut self) {
        if self.base_url.is_empty() {
            return;
        }
        let name = host_name(&self.base_url);
        let provider = Provider {
            id: "p1".into(),
            name,
            base_url: std::mem::take(&mut self.base_url),
            api_key: std::mem::take(&mut self.api_key),
            models: std::mem::take(&mut self.models),
        };
        // The old default model is a plain name.
        if !self.model.is_empty() && !self.model.contains("::") {
            if !provider.models.contains(&self.model) {
                // Kept in the list, so the choice stays visible.
                let mut models = provider.models.clone();
                models.insert(0, self.model.clone());
                self.providers.push(Provider { models, ..provider });
            } else {
                self.providers.push(provider);
            }
            self.model = model_ref("p1", &self.model);
        } else {
            self.providers.push(provider);
        }
    }

    /// The address, key and model of a request: the model asked for, or the default one.
    pub fn endpoint(&self, wanted: Option<&str>) -> Result<Endpoint, String> {
        let reference = wanted.map(str::trim).filter(|m| !m.is_empty()).unwrap_or(&self.model);
        if reference.is_empty() {
            return Err("Imposta il modello nelle impostazioni, nella scheda Provider.".into());
        }
        let provider = reference
            .split_once("::")
            .and_then(|(id, model)| {
                self.providers.iter().find(|p| p.id == id).map(|p| (p, model))
            });
        let Some((provider, model)) = provider else {
            return Err("Il provider di questo modello non esiste più: scegli un altro modello.".into());
        };
        Ok(Endpoint {
            base_url: provider.base_url.clone(),
            api_key: provider.api_key.clone(),
            model: model.to_string(),
        })
    }

    /// The prompt in use: the user's, or the default when theirs is empty.
    pub fn prompt(&self) -> &str {
        match self.system_prompt.trim() {
            "" => DEFAULT_SYSTEM_PROMPT,
            own => own,
        }
    }
}

/// What the frontend can see: the key itself never leaves the backend.
#[derive(Serialize)]
pub struct PublicProvider {
    id: String,
    name: String,
    base_url: String,
    models: Vec<String>,
    has_key: bool,
}

#[derive(Serialize)]
pub struct PublicConfig {
    providers: Vec<PublicProvider>,
    model: String,
    /// The prompt in use, so the settings show the default too.
    system_prompt: String,
    default_system_prompt: &'static str,
}

impl From<Config> for PublicConfig {
    fn from(c: Config) -> Self {
        Self {
            system_prompt: c.prompt().to_string(),
            providers: c
                .providers
                .into_iter()
                .map(|p| PublicProvider {
                    has_key: !p.api_key.is_empty(),
                    id: p.id,
                    name: p.name,
                    base_url: p.base_url,
                    models: p.models,
                })
                .collect(),
            model: c.model,
            default_system_prompt: DEFAULT_SYSTEM_PROMPT,
        }
    }
}

fn path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("config.json"))
}

fn read(path: &Path) -> Result<Config, String> {
    match fs::read_to_string(path) {
        // The error text must not echo the file content: it holds the key.
        Ok(text) => serde_json::from_str::<Config>(&text)
            .map(|mut config| {
                config.migrate();
                config
            })
            .map_err(|_| "config.json non valido.".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e.to_string()),
    }
}

fn write(path: &Path, config: &Config) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    fs::write(path, text).map_err(|e| e.to_string())
}

pub fn load(app: &AppHandle) -> Result<Config, String> {
    read(&path(app)?)
}

/// Changes some settings and keeps the others.
pub fn update(app: &AppHandle, change: impl FnOnce(&mut Config)) -> Result<(), String> {
    let path = path(app)?;
    let mut config = read(&path)?;
    change(&mut config);
    write(&path, &config)
}

#[tauri::command]
pub fn get_config(app: AppHandle) -> Result<PublicConfig, String> {
    load(&app).map(Into::into)
}

/// A provider as the settings send it. `api_key: None` keeps the stored key of the
/// provider with the same id; an empty string removes it.
#[derive(Deserialize)]
pub struct ProviderInput {
    id: String,
    name: String,
    base_url: String,
    models: Vec<String>,
    api_key: Option<String>,
}

/// Builds the stored list: keys that were not retyped stay, ids stay unique.
fn merge_providers(old: &[Provider], input: Vec<ProviderInput>) -> Result<Vec<Provider>, String> {
    let mut providers: Vec<Provider> = Vec::new();
    for item in input {
        let base_url = item.base_url.trim().trim_end_matches('/').to_string();
        if base_url.is_empty() {
            return Err("Ogni provider ha bisogno di un indirizzo (Base URL).".into());
        }
        let wanted = item.id.trim().replace(':', "");
        let mut id = wanted.clone();
        let mut n = 1;
        while id.is_empty() || providers.iter().any(|p| p.id == id) {
            id = format!("p{n}");
            n += 1;
        }
        let api_key = match item.api_key {
            Some(key) => key.trim().to_string(),
            // A key follows its provider, but never to a different address.
            None => old
                .iter()
                .find(|p| p.id == wanted && p.base_url == base_url)
                .map(|p| p.api_key.clone())
                .unwrap_or_default(),
        };
        let name = match item.name.trim() {
            "" => host_name(&base_url),
            name => name.to_string(),
        };
        let mut models: Vec<String> = Vec::new();
        for model in item.models {
            let model = model.trim().to_string();
            if !model.is_empty() && !models.contains(&model) {
                models.push(model);
            }
        }
        providers.push(Provider { id, name, base_url, api_key, models });
    }
    Ok(providers)
}

/// Saves the providers, the default model and the instructions; Telegram data stays.
#[tauri::command]
pub fn save_config(
    app: AppHandle,
    providers: Vec<ProviderInput>,
    model: String,
    system_prompt: String,
) -> Result<PublicConfig, String> {
    let path = path(&app)?;
    // A broken file must not be replaced: it may hold the Telegram token.
    let old = read(&path)?;
    let providers = merge_providers(&old.providers, providers)?;
    let model = model.trim().to_string();
    // A default model of a provider that is gone is dropped.
    let known = model
        .split_once("::")
        .is_some_and(|(id, _)| providers.iter().any(|p| p.id == id));
    let config = Config {
        providers,
        model: if known { model } else { String::new() },
        system_prompt: stored_prompt(&system_prompt),
        ..old
    };
    write(&path, &config)?;
    Ok(config.into())
}

/// The default is not stored: an empty prompt follows later changes to it.
fn stored_prompt(prompt: &str) -> String {
    let prompt = prompt.trim();
    if prompt.replace("\r\n", "\n") == DEFAULT_SYSTEM_PROMPT {
        String::new()
    } else {
        prompt.to_string()
    }
}

fn settings_file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(path(app)?.with_file_name("settings.json"))
}

/// The optional parts of the app, as chosen in `settings.json`.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Features {
    pub git: bool,
    pub telegram: bool,
    pub ai: bool,
    pub terminal: bool,
}

/// A missing entry is on. A file that cannot be understood turns everything off,
/// so a mistake never enables a remote command the user had disabled.
fn parse_features(text: &str) -> Features {
    let json = serde_json::from_str::<serde_json::Value>(text).ok();
    let valid = json.as_ref().is_some_and(serde_json::Value::is_object);
    let on = |name: &str| valid && json.as_ref().is_some_and(|j| j[name].as_bool().unwrap_or(true));
    Features {
        git: on("features.git"),
        telegram: on("features.telegram"),
        ai: on("features.ai"),
        terminal: on("features.terminal"),
    }
}

pub fn features(app: &AppHandle) -> Features {
    match settings_file(app).map(fs::read_to_string) {
        Ok(Ok(text)) => parse_features(&text),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => parse_features("{}"),
        _ => parse_features(""),
    }
}

/// Opens `config.json`, or its folder, outside the app: the file holds the key and the
/// token, which never reach the frontend.
#[tauri::command]
pub fn open_config(app: AppHandle, folder: bool) -> Result<(), String> {
    let path = path(&app)?;
    if !path.exists() {
        write(&path, &Config::default())?;
    }
    let (program, target) = if folder {
        ("explorer.exe", path.parent().ok_or("Cartella non trovata.")?)
    } else {
        ("notepad.exe", path.as_path())
    };
    std::process::Command::new(program)
        .arg(target)
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Path of `settings.json`, the preferences. It holds no secrets, so it can be
/// opened as a file. It is created with the defaults when missing.
#[tauri::command]
pub fn settings_path(app: AppHandle) -> Result<String, String> {
    let path = settings_file(&app)?;
    if !path.exists() {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        fs::write(&path, "{}\n").map_err(|e| e.to_string())?;
    }
    Ok(path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_features() {
        let all = |on| Features { git: on, telegram: on, ai: on, terminal: on };
        assert_eq!(parse_features("{}"), all(true));
        assert_eq!(parse_features("{ broken"), all(false));
        assert_eq!(parse_features("[]"), all(false));
        let some = parse_features(r#"{"features.git": false, "features.ai": true}"#);
        assert_eq!(some, Features { git: false, ..all(true) });
    }

    #[test]
    fn saves_and_loads() {
        let dir = std::env::temp_dir().join(format!("text-editor-cfg-{}", std::process::id()));
        let file = dir.join("config.json");
        assert_eq!(read(&file).unwrap(), Config::default());
        let config = Config {
            providers: vec![Provider {
                id: "p1".into(),
                name: "Uno".into(),
                base_url: "https://uno.example/v1".into(),
                api_key: "test-key".into(),
                models: vec!["m".into()],
            }],
            model: "p1::m".into(),
            ..Config::default()
        };
        write(&file, &config).unwrap();
        assert_eq!(read(&file).unwrap(), config);
        // A file written before the system prompt existed still loads.
        fs::write(&file, r#"{"base_url":"u","model":"m","api_key":""}"#).unwrap();
        assert_eq!(read(&file).unwrap().system_prompt, "");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn moves_the_single_provider_of_an_old_file() {
        let old = r#"{"base_url":"https://api.openai.com/v1","model":"gpt-x","models":["a","b"],"api_key":"k","telegram_token":"t"}"#;
        let mut config: Config = serde_json::from_str(old).unwrap();
        config.migrate();
        assert_eq!(config.providers.len(), 1);
        let p = &config.providers[0];
        assert_eq!((p.id.as_str(), p.name.as_str(), p.api_key.as_str()), ("p1", "api.openai.com", "k"));
        assert_eq!(p.models, ["gpt-x", "a", "b"]);
        assert_eq!(config.model, "p1::gpt-x");
        assert_eq!(config.telegram_token, "t");
        // Written again, the old fields are gone.
        let saved = serde_json::to_value(&config).unwrap();
        for old in ["base_url", "models", "api_key"] {
            assert!(saved.get(old).is_none(), "{old}");
        }
        // Migrating twice changes nothing.
        let before = config.clone();
        config.migrate();
        assert_eq!(config, before);
    }

    #[test]
    fn picks_the_endpoint_of_a_model() {
        let provider = |id: &str, url: &str, key: &str| Provider {
            id: id.into(),
            base_url: url.into(),
            api_key: key.into(),
            ..Provider::default()
        };
        let config = Config {
            providers: vec![provider("a", "https://a/v1", "ka"), provider("b", "https://b/v1", "")],
            model: "a::m1".into(),
            ..Config::default()
        };
        let default = config.endpoint(None).unwrap();
        assert_eq!((default.base_url.as_str(), default.model.as_str()), ("https://a/v1", "m1"));
        // A model name may hold "/" and ":".
        let other = config.endpoint(Some("b::org/m:2")).unwrap();
        assert_eq!((other.base_url.as_str(), other.api_key.as_str(), other.model.as_str()), ("https://b/v1", "", "org/m:2"));
        assert!(config.endpoint(Some("zz::m")).is_err());
        assert!(config.endpoint(Some("senza-provider")).is_err());
        assert!(Config::default().endpoint(None).is_err());
    }

    #[test]
    fn keeps_keys_only_for_the_same_address() {
        let old = vec![Provider {
            id: "a".into(),
            base_url: "https://a/v1".into(),
            api_key: "secret".into(),
            ..Provider::default()
        }];
        let input = |id: &str, url: &str, key: Option<&str>| ProviderInput {
            id: id.into(),
            name: String::new(),
            base_url: url.into(),
            models: vec![" m ".into(), "m".into(), "".into()],
            api_key: key.map(Into::into),
        };
        let same = merge_providers(&old, vec![input("a", "https://a/v1/", None)]).unwrap();
        assert_eq!(same[0].api_key, "secret");
        assert_eq!((same[0].name.as_str(), same[0].models.as_slice()), ("a", ["m".to_string()].as_slice()));
        let moved = merge_providers(&old, vec![input("a", "https://evil/v1", None)]).unwrap();
        assert_eq!(moved[0].api_key, "");
        let removed = merge_providers(&old, vec![input("a", "https://a/v1", Some(""))]).unwrap();
        assert_eq!(removed[0].api_key, "");
        // New providers get unique ids; an empty address is refused.
        let two = merge_providers(&[], vec![input("", "https://x/v1", Some("k")), input("", "https://y/v1", None)]).unwrap();
        assert_ne!(two[0].id, two[1].id);
        assert!(merge_providers(&[], vec![input("", " ", None)]).is_err());
    }

    #[test]
    fn uses_the_default_prompt_until_the_user_writes_one() {
        let mut config = Config::default();
        assert_eq!(config.prompt(), DEFAULT_SYSTEM_PROMPT);
        config.system_prompt = "  Sii breve.  ".into();
        assert_eq!(config.prompt(), "Sii breve.");
        config.system_prompt = "   ".into();
        assert_eq!(config.prompt(), DEFAULT_SYSTEM_PROMPT);
    }

    #[test]
    fn does_not_store_the_default_prompt() {
        assert_eq!(stored_prompt(DEFAULT_SYSTEM_PROMPT), "");
        assert_eq!(stored_prompt(&DEFAULT_SYSTEM_PROMPT.replace('\n', "\r\n")), "");
        assert_eq!(stored_prompt("  "), "");
        assert_eq!(stored_prompt(" Sii breve. "), "Sii breve.");
    }
}
