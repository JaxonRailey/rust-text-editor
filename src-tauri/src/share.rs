//! Messages and files exchanged with the paired Telegram chat.
use crate::{files, remote};
use std::fs;
use std::io::Write;
use std::path::Path;

/// Upload and download limits of the Bot API.
pub const SEND_LIMIT: u64 = 50 * 1000 * 1000;
pub const RECEIVE_LIMIT: u64 = 20 * 1000 * 1000;
/// Folder of the open project where the received files go.
pub const INBOX: &str = "telegram";
const NAME_LIMIT: usize = 120;

#[derive(serde::Serialize, Clone)]
pub struct Item {
    pub id: u64,
    /// True when it comes from the phone.
    pub incoming: bool,
    pub text: String,
    /// Full path of the file sent or received.
    pub file: Option<String>,
    /// Milliseconds since 1970.
    pub time: u64,
}

/// A file of an incoming message.
pub struct Attachment {
    pub file_id: String,
    pub name: String,
    pub size: u64,
}

pub fn attachment(message: &serde_json::Value) -> Option<Attachment> {
    let id = message["message_id"].as_i64().unwrap_or(0);
    // A photo comes in several sizes: the last one is the largest.
    let photo = message["photo"].as_array().and_then(|sizes| sizes.last());
    let (file, kind, extension) = [
        // An animation comes also as a document: the document has the same file.
        ("document", "file", "bin"),
        ("video", "video", "mp4"),
        ("animation", "animazione", "mp4"),
        ("audio", "audio", "mp3"),
        ("voice", "vocale", "ogg"),
        ("video_note", "videomessaggio", "mp4"),
    ]
    .iter()
    .find(|(key, ..)| message[*key].is_object())
    .map(|(key, kind, extension)| (&message[*key], *kind, *extension))
    .or_else(|| photo.map(|p| (p, "foto", "jpg")))?;
    let name = file["file_name"]
        .as_str()
        .map_or_else(|| format!("{kind}-{id}.{extension}"), str::to_string);
    Some(Attachment {
        file_id: file["file_id"].as_str()?.to_string(),
        name: safe_name(&name),
        size: file["file_size"].as_u64().unwrap_or(0),
    })
}

/// A name chosen on the phone made safe for a file of the project.
fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = last
        .chars()
        .map(|c| {
            if c.is_control() || r#":*?"<>|"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    // No hidden files, and Windows drops dots and spaces at the end.
    let clean = clean.trim_start_matches(['.', ' ']).trim_end_matches(['.', ' ']);
    let (stem, extension) = match clean.rfind('.') {
        Some(i) if clean.len() - i <= 16 => clean.split_at(i),
        _ => (clean, ""),
    };
    let keep = NAME_LIMIT - extension.chars().count();
    let stem: String = stem.chars().take(keep).collect();
    let result = format!("{stem}{extension}");
    if result.is_empty() {
        "file".into()
    } else if files::check_name(&result).is_err() {
        // Only a name reserved by Windows is left.
        format!("file_{result}")
    } else {
        result
    }
}

/// Writes a received file into the inbox folder, never over an existing one.
pub fn save(root: &str, name: &str, content: &[u8]) -> Result<String, String> {
    let folder = remote::inside(root, INBOX)?;
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let (stem, extension) = match name.rfind('.') {
        Some(i) => name.split_at(i),
        None => (name, ""),
    };
    let mut number = 1;
    loop {
        let candidate = match number {
            1 => name.to_string(),
            2 => format!("{stem} copia{extension}"),
            n => format!("{stem} copia {}{extension}", n - 1),
        };
        let path = folder.join(candidate);
        match fs::File::create_new(&path) {
            Ok(mut file) => {
                file.write_all(content).map_err(|e| e.to_string())?;
                return Ok(path.to_string_lossy().into_owned());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && number < 1000 => number += 1,
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// The name and the content of a file to send.
pub fn load(path: &str) -> Result<(String, Vec<u8>), String> {
    let path = Path::new(path);
    let name = path
        .file_name()
        .ok_or("Percorso non valido.")?
        .to_string_lossy()
        .into_owned();
    let info = fs::metadata(path).map_err(|e| format!("{name}: {e}"))?;
    if !info.is_file() {
        return Err(format!("{name}: si possono inviare solo file."));
    }
    if info.len() == 0 {
        return Err(format!("{name}: Telegram non accetta file vuoti."));
    }
    if info.len() > SEND_LIMIT {
        return Err(format!("{name}: supera il limite di 50 MB di Telegram."));
    }
    let content = fs::read(path).map_err(|e| format!("{name}: {e}"))?;
    Ok((name, content))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn makes_names_safe() {
        assert_eq!(safe_name(r"..\..\Windows\a.txt"), "a.txt");
        assert_eq!(safe_name("../.env"), "env");
        assert_eq!(safe_name("a:b?.txt. "), "a_b_.txt");
        assert_eq!(safe_name("CON.txt"), "file_CON.txt");
        assert_eq!(safe_name(".."), "file");
        let long = safe_name(&format!("{}.pdf", "è".repeat(300)));
        assert!(long.chars().count() == NAME_LIMIT && long.ends_with(".pdf"));
    }

    #[test]
    fn reads_the_files_of_a_message() {
        let photo = json!({ "message_id": 7, "photo": [
            { "file_id": "piccola" }, { "file_id": "grande", "file_size": 9 }
        ] });
        let photo = attachment(&photo).unwrap();
        assert_eq!((photo.file_id.as_str(), photo.name.as_str()), ("grande", "foto-7.jpg"));
        let document = json!({ "document": { "file_id": "d", "file_name": "note.md" } });
        assert_eq!(attachment(&document).unwrap().name, "note.md");
        assert!(attachment(&json!({ "sticker": { "file_id": "s" } })).is_none());
    }

    #[test]
    fn saves_without_overwriting() {
        let root = std::env::temp_dir().join(format!("text-editor-inbox-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let text = root.to_string_lossy().into_owned();
        let first = save(&text, "a.txt", b"uno").unwrap();
        let second = save(&text, "a.txt", b"due").unwrap();
        let third = save(&text, "a.txt", b"tre").unwrap();
        assert!(second.ends_with("a copia.txt") && third.ends_with("a copia 2.txt"));
        assert_eq!(load(&first).unwrap(), ("a.txt".into(), b"uno".to_vec()));
        assert!(load(&text).is_err());
        assert!(load(&save(&text, "vuoto", b"").unwrap()).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
