//! Provider settings, stored in `config.json` inside the app config folder.
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub base_url: String,
    pub model: String,
    /// Model names last fetched from the provider.
    pub models: Vec<String>,
    pub api_key: String,
    /// Instructions sent before every chat request.
    pub system_prompt: String,
    /// Bot token from @BotFather. Like the key, it never reaches the frontend.
    pub telegram_token: String,
    /// The only Telegram chat allowed to give commands.
    pub telegram_chat: Option<i64>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            base_url: "https://api.openai.com/v1".into(),
            model: String::new(),
            models: Vec::new(),
            api_key: String::new(),
            system_prompt: String::new(),
            telegram_token: String::new(),
            telegram_chat: None,
        }
    }
}

/// What the frontend can see: the key itself never leaves the backend.
#[derive(Serialize)]
pub struct PublicConfig {
    base_url: String,
    model: String,
    models: Vec<String>,
    has_key: bool,
    system_prompt: String,
}

impl From<Config> for PublicConfig {
    fn from(c: Config) -> Self {
        Self {
            has_key: !c.api_key.is_empty(),
            base_url: c.base_url,
            model: c.model,
            models: c.models,
            system_prompt: c.system_prompt,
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
        Ok(text) => serde_json::from_str(&text).map_err(|_| "config.json non valido.".into()),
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

/// `api_key: None` keeps the stored key. An empty string removes it.
#[tauri::command]
pub fn save_config(
    app: AppHandle,
    base_url: String,
    model: String,
    models: Vec<String>,
    api_key: Option<String>,
    system_prompt: String,
) -> Result<PublicConfig, String> {
    let path = path(&app)?;
    // A broken file must not be replaced: it may hold the Telegram token.
    let old = read(&path)?;
    let config = Config {
        base_url: base_url.trim().trim_end_matches('/').to_string(),
        model: model.trim().to_string(),
        models,
        api_key: api_key.map(|k| k.trim().to_string()).unwrap_or_else(|| old.api_key.clone()),
        system_prompt: system_prompt.trim().to_string(),
        ..old
    };
    write(&path, &config)?;
    Ok(config.into())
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
            model: "m".into(),
            api_key: "test-key".into(),
            ..Config::default()
        };
        write(&file, &config).unwrap();
        assert_eq!(read(&file).unwrap(), config);
        // A file written before the system prompt existed still loads.
        fs::write(&file, r#"{"base_url":"u","model":"m","api_key":""}"#).unwrap();
        assert_eq!(read(&file).unwrap().system_prompt, "");
        fs::remove_dir_all(dir).unwrap();
    }
}
