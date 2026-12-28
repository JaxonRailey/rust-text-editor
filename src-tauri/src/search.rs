use crate::encoding;
use ignore::WalkBuilder;
use regex::{Captures, NoExpand, Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

const MAX_FILE_SIZE: u64 = 5 * 1024 * 1024;
const MAX_MATCHES: usize = 2000;
/// Characters of context kept around a match.
const BEFORE: usize = 30;
const AFTER: usize = 100;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Options {
    pub(crate) match_case: bool,
    pub(crate) whole_word: bool,
    pub(crate) regex: bool,
}

#[derive(Serialize)]
pub(crate) struct Match {
    /// 1-based line number.
    pub(crate) line: usize,
    /// Start and length in UTF-16 units, as JavaScript counts them.
    pub(crate) column: usize,
    pub(crate) length: usize,
    pub(crate) before: String,
    pub(crate) hit: String,
    pub(crate) after: String,
}

#[derive(Serialize)]
pub(crate) struct FileMatches {
    pub(crate) path: String,
    pub(crate) relative: String,
    pub(crate) matches: Vec<Match>,
}

#[derive(Serialize)]
pub(crate) struct Results {
    pub(crate) files: Vec<FileMatches>,
    pub(crate) total: usize,
    pub(crate) truncated: bool,
}

fn pattern(query: &str, options: &Options) -> Result<Regex, String> {
    let mut source = if options.regex {
        query.to_string()
    } else {
        regex::escape(query)
    };
    if options.whole_word {
        source = format!(r"\b{{start-half}}(?:{source})\b{{end-half}}");
    }
    RegexBuilder::new(&source)
        .case_insensitive(!options.match_case)
        .build()
        .map_err(|e| format!("Espressione non valida: {e}"))
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn found(number: usize, line: &str, start: usize, end: usize) -> Match {
    let head = &line[..start];
    let from = head
        .char_indices()
        .rev()
        .nth(BEFORE - 1)
        .map_or(0, |(i, _)| i);
    Match {
        line: number,
        column: utf16_len(head),
        length: utf16_len(&line[start..end]),
        before: head[from..].trim_start().to_string(),
        hit: line[start..end].chars().take(AFTER).collect(),
        after: line[end..].chars().take(AFTER).collect(),
    }
}

/// The files of a folder, without ignored ones, `.git` and `node_modules`.
pub(crate) fn walker(root: &str) -> WalkBuilder {
    let mut walker = WalkBuilder::new(root);
    walker
        .hidden(false)
        .require_git(false)
        .filter_entry(|e| e.file_name() != ".git" && e.file_name() != "node_modules")
        .sort_by_file_path(Path::cmp);
    walker
}

/// The text and the encoding of a file the search can read: not too large, not binary.
/// They are the files the editor opens.
fn text_of(path: &Path) -> Option<(String, &'static str)> {
    if fs::metadata(path).ok()?.len() > MAX_FILE_SIZE {
        return None;
    }
    encoding::decode(&fs::read(path).ok()?).ok()
}

/// The text typed as a replacement, in the syntax of the regex crate. It reads like
/// the one of the Ctrl+H panel: `$1`, `$&`, `$$`, `\n`, `\t`.
fn template(replacement: &str, groups: usize) -> String {
    let mut out = String::new();
    let mut chars = replacement.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some('$') => out.push_str("\\$$"),
                Some(other) => out.extend(['\\', other]),
                None => out.push('\\'),
            },
            '$' if chars.next_if_eq(&'$').is_some() => out.push_str("$$"),
            '$' if chars.next_if_eq(&'&').is_some() => out.push_str("${0}"),
            '$' => {
                let mut digits = String::new();
                while digits.len() < 2
                    && let Some(d) = chars.next_if(char::is_ascii_digit)
                {
                    digits.push(d);
                }
                // "$10" without a tenth group is group 1 and then "0". A group the
                // pattern does not have stays as typed.
                let valid = |text: &str| text.parse::<usize>().is_ok_and(|n| n < groups);
                let used = if valid(&digits) {
                    digits.len()
                } else if digits.len() == 2 && valid(&digits[..1]) {
                    1
                } else {
                    0
                };
                if used == 0 {
                    out.push_str("$$");
                    out.push_str(&digits);
                } else {
                    out.push_str(&format!("${{{}}}{}", &digits[..used], &digits[used..]));
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// Replaces line by line, as the search matches. Line endings and empty matches stay.
fn substitute(content: &str, pattern: &Regex, replacement: &str, regex: bool) -> (String, usize) {
    let template = regex.then(|| template(replacement, pattern.captures_len()));
    let crlf = content.contains("\r\n");
    let mut text = String::with_capacity(content.len());
    let mut count = 0;
    for line in content.split_inclusive('\n') {
        let body = line
            .strip_suffix('\n')
            .map_or(line, |l| l.strip_suffix('\r').unwrap_or(l));
        let replaced = pattern.replace_all(body, |found: &Captures| {
            if found[0].is_empty() {
                return String::new();
            }
            count += 1;
            let mut new = String::new();
            match &template {
                Some(template) => found.expand(template, &mut new),
                None => NoExpand(replacement).0.clone_into(&mut new),
            }
            if crlf {
                new = new.replace("\r\n", "\n").replace('\n', "\r\n");
            }
            new
        });
        text.push_str(&replaced);
        text.push_str(&line[body.len()..]);
    }
    (text, count)
}

/// Most files offered by "open by name".
const MAX_PROJECT_FILES: usize = 50_000;

/// The files of the folder, with "/", for "open by name": all but those in `.gitignore`.
/// The list of the chat is another one, which leaves out hidden files and secrets.
#[tauri::command(async)]
pub fn project_files(root: String) -> Vec<String> {
    walker(&root)
        .build()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_some_and(|t| !t.is_dir()))
        .filter_map(|e| {
            let inside = e.path().strip_prefix(&root).ok()?;
            Some(inside.to_string_lossy().replace('\\', "/"))
        })
        .take(MAX_PROJECT_FILES)
        .collect()
}

#[derive(Serialize)]
pub struct Replaced {
    content: String,
    count: usize,
}

/// Replaces in the text of a file open in the editor. Nothing is written.
#[tauri::command(async)]
pub fn replace_text(
    content: String,
    query: String,
    replacement: String,
    options: Options,
) -> Result<Replaced, String> {
    if query.is_empty() {
        return Ok(Replaced { content, count: 0 });
    }
    let pattern = pattern(&query, &options)?;
    let (content, count) = substitute(&content, &pattern, &replacement, options.regex);
    Ok(Replaced { content, count })
}

#[derive(Serialize, Default)]
pub struct Written {
    count: usize,
    files: usize,
    failed: Vec<String>,
}

/// Replaces in files that are not open, and saves them.
fn write_replacements(
    root: &str,
    files: &[String],
    query: &str,
    replacement: &str,
    options: &Options,
) -> Result<Written, String> {
    let mut written = Written::default();
    if query.is_empty() {
        return Ok(written);
    }
    let pattern = pattern(query, options)?;
    let root = fs::canonicalize(root).map_err(|e| e.to_string())?;
    for file in files {
        let inside = fs::canonicalize(file).is_ok_and(|p| {
            p.strip_prefix(&root)
                .is_ok_and(|r| !r.components().any(|c| c.as_os_str().eq_ignore_ascii_case(".git")))
        });
        let before = fs::metadata(file).and_then(|m| m.modified()).ok();
        let Some((content, encoding)) = inside.then(|| text_of(Path::new(file))).flatten() else {
            written.failed.push(file.clone());
            continue;
        };
        let (text, count) = substitute(&content, &pattern, replacement, options.regex);
        if count == 0 {
            continue;
        }
        // The encoding of the file may not have the new characters: it stays as it is.
        let Ok(bytes) = encoding::encode(&text, encoding) else {
            written.failed.push(file.clone());
            continue;
        };
        // Changed by another program while it was being read: left alone.
        let same = fs::metadata(file).and_then(|m| m.modified()).ok() == before;
        if same && crate::disk::write(Path::new(file), &bytes).is_ok() {
            written.count += count;
            written.files += 1;
        } else {
            written.failed.push(file.clone());
        }
    }
    Ok(written)
}

#[tauri::command]
pub async fn replace_files(
    root: String,
    files: Vec<String>,
    query: String,
    replacement: String,
    options: Options,
) -> Result<Written, String> {
    tauri::async_runtime::spawn_blocking(move || {
        write_replacements(&root, &files, &query, &replacement, &options)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The text of a tab with unsaved changes.
#[derive(Deserialize)]
pub struct OpenText {
    path: String,
    content: String,
}

/// Searches the folder, skipping ignored files, `.git`, `node_modules` and binaries.
pub(crate) fn run(root: &str, query: &str, options: &Options) -> Result<Results, String> {
    run_with(root, query, options, &[])
}

/// As `run`, but open files are searched as they are in the editor.
fn run_with(
    root: &str,
    query: &str,
    options: &Options,
    open: &[OpenText],
) -> Result<Results, String> {
    let open: HashMap<String, &str> = open
        .iter()
        .map(|o| (o.path.to_lowercase(), o.content.as_str()))
        .collect();
    let mut results = Results {
        files: Vec::new(),
        total: 0,
        truncated: false,
    };
    if query.is_empty() {
        return Ok(results);
    }
    let pattern = pattern(query, options)?;
    for entry in walker(root).build().filter_map(Result::ok) {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let key = entry.path().to_string_lossy().to_lowercase();
        let Some(content) = open
            .get(&key)
            .map(|text| text.to_string())
            .or_else(|| text_of(entry.path()).map(|(text, _)| text))
        else {
            continue;
        };
        let mut matches = Vec::new();
        'lines: for (index, line) in content.lines().enumerate() {
            for hit in pattern.find_iter(line).filter(|m| !m.is_empty()) {
                if results.total == MAX_MATCHES {
                    results.truncated = true;
                    break 'lines;
                }
                matches.push(found(index + 1, line, hit.start(), hit.end()));
                results.total += 1;
            }
        }
        if !matches.is_empty() {
            let path = entry.path();
            results.files.push(FileMatches {
                path: path.to_string_lossy().into_owned(),
                relative: path
                    .strip_prefix(root)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .into_owned(),
                matches,
            });
        }
        if results.truncated {
            break;
        }
    }
    Ok(results)
}

#[tauri::command]
pub async fn search_files(
    root: String,
    query: String,
    options: Options,
    open: Vec<OpenText>,
) -> Result<Results, String> {
    // Reading a large folder must not block the window.
    tauri::async_runtime::spawn_blocking(move || run_with(&root, &query, &options, &open))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_matches_and_skips_ignored_and_binary_files() {
        let root = std::env::temp_dir().join(format!("text-editor-search-{}", std::process::id()));
        fs::create_dir_all(root.join("node_modules")).unwrap();
        fs::write(root.join("a.txt"), "uno\r\nè Due due duetto\r\n").unwrap();
        fs::write(root.join(".gitignore"), "skip.txt\n").unwrap();
        fs::write(root.join("skip.txt"), "due").unwrap();
        fs::write(root.join("node_modules/m.js"), "due").unwrap();
        fs::write(root.join("bin"), b"due\0").unwrap();
        let dir = root.to_string_lossy().into_owned();

        let all = run(&dir, "due", &Options::default()).unwrap();
        assert_eq!((all.files.len(), all.total), (1, 3));
        let first = &all.files[0].matches[0];
        assert_eq!(
            (first.line, first.column, first.hit.as_str()),
            (2, 2, "Due")
        );

        let strict = Options {
            match_case: true,
            whole_word: true,
            regex: false,
        };
        assert_eq!(run(&dir, "due", &strict).unwrap().total, 1);

        let regex = Options {
            regex: true,
            ..Default::default()
        };
        assert_eq!(run(&dir, "du(e|x)tto", &regex).unwrap().total, 1);
        assert!(run(&dir, "(", &regex).is_err());
        assert_eq!(run(&dir, "(", &Options::default()).unwrap().total, 0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reads_and_writes_the_encodings_of_the_editor() {
        let root = std::env::temp_dir().join(format!("text-editor-search-enc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let utf16 = |text: &str| encoding::encode(text, encoding::UTF16LE).unwrap();
        fs::write(root.join("ansi.txt"), b"perch\xE9 no\r\n").unwrap();
        fs::write(root.join("utf16.txt"), utf16("perch\u{e9} no\r\n")).unwrap();
        fs::write(root.join("utf8.txt"), "perch\u{e9} no\r\n").unwrap();
        fs::write(root.join("bin"), b"perch\xE9 no\x01\x02").unwrap();
        let dir = root.to_string_lossy().into_owned();
        let found = run(&dir, "perch\u{e9}", &Options::default()).unwrap();
        let names: Vec<_> = found.files.iter().map(|f| f.relative.as_str()).collect();
        assert_eq!(names, ["ansi.txt", "utf16.txt", "utf8.txt"]);

        let files: Vec<String> = found.files.iter().map(|f| f.path.clone()).collect();
        let swap = |query: &str, with: &str| {
            write_replacements(&dir, &files, query, with, &Options::default()).unwrap()
        };
        let done = swap("no", "s\u{ec}");
        assert_eq!((done.count, done.files, done.failed.len()), (3, 3, 0));
        assert_eq!(fs::read(root.join("ansi.txt")).unwrap(), b"perch\xE9 s\xEC\r\n");
        assert_eq!(fs::read(root.join("utf16.txt")).unwrap(), utf16("perch\u{e9} s\u{ec}\r\n"));

        // Windows-1252 has no such character: that file is left alone, and the user is told.
        let done = swap("perch", "\u{4e2d}");
        assert_eq!((done.files, done.failed), (2, vec![files[0].clone()]));
        assert_eq!(fs::read(root.join("ansi.txt")).unwrap(), b"perch\xE9 s\xEC\r\n");
        fs::remove_dir_all(root).unwrap();
    }

    fn swap(content: &str, query: &str, with: &str, regex: bool) -> (String, usize) {
        let options = Options {
            regex,
            ..Default::default()
        };
        let done = replace_text(content.into(), query.into(), with.into(), options).unwrap();
        (done.content, done.count)
    }

    #[test]
    fn replaces_like_the_search_matches() {
        let same = |text: &str, count| (text.to_string(), count);
        // Literal mode: "$" is just a character; case is ignored.
        assert_eq!(swap("Ab ab", "ab", "$1", false), same("$1 $1", 2));
        // Regex groups, also followed by a letter, and the whole match.
        assert_eq!(swap("x=1", r"(\w)=(\d)", "$2a$&$$$9", true), same("1ax=1$$9", 1));
        assert_eq!(swap("5", r"(\d)", "$10", true), same("50", 1));
        // Empty matches insert nothing.
        assert_eq!(swap("baab", "a*", "-", true), same("b-b", 1));
        // Line endings stay, a match never crosses them, new lines follow the file.
        assert_eq!(swap("a \r\nb \r\n", r"\s+", "", true), same("a\r\nb\r\n", 2));
        assert_eq!(swap("a;b\r\n", ";", r"\n", true), same("a\r\nb\r\n", 1));
        assert_eq!(swap("uno\n", "o$", "a", true), same("una\n", 1));
        let word = Options {
            whole_word: true,
            match_case: true,
            regex: false,
        };
        let done = replace_text("due duetto Due".into(), "due".into(), "tre".into(), word).unwrap();
        assert_eq!((done.content.as_str(), done.count), ("tre duetto Due", 1));
    }

    #[test]
    fn writes_only_inside_the_project_and_searches_unsaved_text() {
        let base = std::env::temp_dir().join(format!("text-editor-replace-{}", std::process::id()));
        let root = base.join("p");
        fs::create_dir_all(root.join(".git")).unwrap();
        for file in ["p/a.txt", "p/.git/config", "out.txt"] {
            fs::write(base.join(file), "uno\r\n").unwrap();
        }
        let dir = root.to_string_lossy().into_owned();
        let path = |p: &str| base.join(p).to_string_lossy().into_owned();
        let files = [path("p/a.txt"), path("p/.git/config"), path("out.txt")];
        let done =
            write_replacements(&dir, &files, "uno", "due", &Options::default()).unwrap();
        assert_eq!((done.count, done.files, done.failed.len()), (1, 1, 2));
        assert_eq!(fs::read_to_string(base.join("p/a.txt")).unwrap(), "due\r\n");
        assert_eq!(fs::read_to_string(base.join("out.txt")).unwrap(), "uno\r\n");

        let open = [OpenText {
            path: root.join("a.txt").to_string_lossy().into_owned(),
            content: "nuovo".into(),
        }];
        let found = run_with(&dir, "nuovo", &Options::default(), &open).unwrap();
        assert_eq!(found.total, 1);
        fs::remove_dir_all(base).unwrap();
    }
}
