//! Unreal Engine 4/5 localization module for `arabizer-engines`.
//! Supports `.po` and StringTable `.csv` (`Key,SourceString`), safely skipping binary `.pak` and `.locres`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{bail, Context, Result};
use arabizer_core::arabic::shape_and_reverse_rtl;
use arabizer_core::models::{EngineId, ExtractedEntry, TextKind};
use regex::Regex;
use walkdir::WalkDir;

use crate::GameEngine;

#[derive(Debug, Default, Clone, Copy)]
pub struct UnrealEngine;

impl UnrealEngine {
    pub fn new() -> Self {
        Self
    }
}

impl GameEngine for UnrealEngine {
    fn id(&self) -> EngineId {
        EngineId::Unreal
    }

    fn extract(&self, game_dir: &Path) -> Result<Vec<ExtractedEntry>> {
        let mut entries = Vec::new();
        for file_path in collect_localization_files(game_dir)? {
            let rel_path = normalize_rel_path(game_dir, &file_path);
            match extension_lower(&file_path).as_deref() {
                Some("po") => {
                    entries.extend(extract_po_file(&file_path, &rel_path)?);
                }
                Some("csv") if is_unreal_string_table_csv(&file_path) => {
                    entries.extend(extract_csv_file(&file_path, &rel_path)?);
                }
                _ => {}
            }
        }
        Ok(entries)
    }

    fn inject(
        &self,
        game_dir: &Path,
        translations: &HashMap<(String, String), String>,
        shape_rtl: bool,
    ) -> Result<Vec<String>> {
        let mut touched = Vec::new();
        for file_path in collect_localization_files(game_dir)? {
            let rel_path = normalize_rel_path(game_dir, &file_path);
            let file_map: HashMap<&str, &str> = translations
                .iter()
                .filter(|((f, _), _)| f == &rel_path)
                .map(|((_, k), v)| (k.as_str(), v.as_str()))
                .collect();
            if file_map.is_empty() {
                continue;
            }
            let updated = match extension_lower(&file_path).as_deref() {
                Some("po") => inject_po_file(&file_path, &file_map, shape_rtl)?,
                Some("csv") if is_unreal_string_table_csv(&file_path) => {
                    inject_csv_file(&file_path, &file_map, shape_rtl)?
                }
                _ => 0,
            };
            if updated > 0 {
                touched.push(rel_path);
            }
        }
        Ok(touched)
    }
}

fn normalize_rel_path(base: &Path, path: &Path) -> String {
    path.strip_prefix(base)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn extension_lower(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
}

fn collect_localization_files(root: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in WalkDir::new(root).follow_links(false) {
        let entry = entry.with_context(|| format!("Failed to walk {}", root.display()))?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        match extension_lower(path).as_deref() {
            Some("pak") => eprintln!(
                "[WARN] Skipping binary Unreal archive '{}': unpack and export .po/.csv first.",
                path.display()
            ),
            Some("locres") => eprintln!(
                "[WARN] Skipping binary Unreal .locres '{}': export .po or StringTable .csv first.",
                path.display()
            ),
            Some("po" | "csv") => files.push(path.to_path_buf()),
            _ => {}
        }
    }
    files.sort();
    Ok(files)
}

fn shape_unreal_text(text: &str, shape_rtl: bool) -> String {
    if !shape_rtl || text.is_empty() {
        return text.to_string();
    }
    static PLACEHOLDER_RE: OnceLock<Regex> = OnceLock::new();
    let re = PLACEHOLDER_RE.get_or_init(|| {
        Regex::new(r"(<[^>]*>|\{[^}]+\}|%[0-9]*(?:\.[0-9]+)?[sdifuxXc]|\\[nrt])").unwrap()
    });
    if !re.is_match(text) {
        return text
            .split('\n')
            .map(shape_and_reverse_rtl)
            .collect::<Vec<_>>()
            .join("\n");
    }
    let mut tokens: Vec<String> = Vec::new();
    let masked = re.replace_all(text, |caps: &regex::Captures<'_>| {
        let idx = tokens.len();
        tokens.push(caps[0].to_string());
        format!("\u{E000}{idx}\u{E001}")
    });
    let mut restored = masked
        .split('\n')
        .map(shape_and_reverse_rtl)
        .collect::<Vec<_>>()
        .join("\n");
    for (idx, token) in tokens.iter().enumerate() {
        restored = restored.replace(&format!("\u{E000}{idx}\u{E001}"), token);
    }
    restored
}

#[derive(Debug, Clone)]
struct PoEntry {
    comments: Vec<String>,
    msgctxt: Option<String>,
    msgid: String,
    msgstr: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PoField {
    None,
    MsgCtxt,
    MsgId,
    MsgStr,
}

fn parse_po(content: &str) -> Result<Vec<PoEntry>> {
    let content = content.strip_prefix('\u{FEFF}').unwrap_or(content);
    let directive_re = Regex::new(r#"^(msgctxt|msgid|msgstr)\s+"(.*)"\s*$"#)?;
    let cont_re = Regex::new(r#"^"(.*)"\s*$"#)?;

    let mut entries = Vec::new();
    let mut comments = Vec::new();
    let mut msgctxt = None;
    let mut msgid = None;
    let mut msgstr = None;
    let mut active = PoField::None;

    let flush = |entries: &mut Vec<PoEntry>,
                 comments: &mut Vec<String>,
                 msgctxt: &mut Option<String>,
                 msgid: &mut Option<String>,
                 msgstr: &mut Option<String>,
                 active: &mut PoField| {
        if let Some(id) = msgid.take() {
            entries.push(PoEntry {
                comments: std::mem::take(comments),
                msgctxt: msgctxt.take(),
                msgid: id,
                msgstr: msgstr.take().unwrap_or_default(),
            });
        } else {
            comments.clear();
            *msgctxt = None;
            *msgstr = None;
        }
        *active = PoField::None;
    };

    for raw_line in content.lines() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() {
            flush(&mut entries, &mut comments, &mut msgctxt, &mut msgid, &mut msgstr, &mut active);
            continue;
        }
        if trimmed.starts_with('#') {
            if msgid.is_some() || msgstr.is_some() {
                flush(&mut entries, &mut comments, &mut msgctxt, &mut msgid, &mut msgstr, &mut active);
            }
            comments.push(line.to_string());
            continue;
        }
        if let Some(caps) = directive_re.captures(trimmed) {
            let val = unescape_po(&caps[2]);
            match &caps[1] {
                "msgctxt" => {
                    msgctxt = Some(val);
                    active = PoField::MsgCtxt;
                }
                "msgid" => {
                    msgid = Some(val);
                    active = PoField::MsgId;
                }
                "msgstr" => {
                    msgstr = Some(val);
                    active = PoField::MsgStr;
                }
                _ => {}
            }
        } else if let Some(caps) = cont_re.captures(trimmed) {
            let val = unescape_po(&caps[1]);
            match active {
                PoField::MsgCtxt => msgctxt.get_or_insert_with(String::new).push_str(&val),
                PoField::MsgId => msgid.get_or_insert_with(String::new).push_str(&val),
                PoField::MsgStr => msgstr.get_or_insert_with(String::new).push_str(&val),
                PoField::None => {}
            }
        }
    }
    flush(&mut entries, &mut comments, &mut msgctxt, &mut msgid, &mut msgstr, &mut active);
    Ok(entries)
}

fn unescape_po(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(o) => {
                    out.push('\\');
                    out.push(o);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn escape_po(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            o => out.push(o),
        }
    }
    out
}

fn serialize_po(entries: &[PoEntry]) -> String {
    let mut blocks = Vec::new();
    for e in entries {
        let mut lines = e.comments.clone();
        if let Some(ref ctx) = e.msgctxt {
            lines.push(format!("msgctxt \"{}\"", escape_po(ctx)));
        }
        lines.push(format!("msgid \"{}\"", escape_po(&e.msgid)));
        lines.push(format!("msgstr \"{}\"", escape_po(&e.msgstr)));
        blocks.push(lines.join("\n"));
    }
    let mut s = blocks.join("\n\n");
    if !s.is_empty() {
        s.push('\n');
    }
    s
}

fn extract_po_file(path: &Path, rel_path: &str) -> Result<Vec<ExtractedEntry>> {
    let content = fs::read_to_string(path)?;
    let mut out = Vec::new();
    for e in parse_po(&content)? {
        if e.msgid.is_empty() && e.msgctxt.as_deref().unwrap_or("").is_empty() {
            continue;
        }
        let key = e.msgctxt.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| e.msgid.clone());
        out.push(ExtractedEntry {
            file_rel_path: rel_path.to_string(),
            key,
            original_text: e.msgid,
            context: e.msgctxt,
            speaker: None,
            kind: TextKind::Ui,
        });
    }
    Ok(out)
}

fn inject_po_file(path: &Path, map: &HashMap<&str, &str>, shape_rtl: bool) -> Result<usize> {
    let content = fs::read_to_string(path)?;
    let mut entries = parse_po(&content)?;
    let mut updated = 0usize;
    for e in &mut entries {
        if e.msgid.is_empty() && e.msgctxt.as_deref().unwrap_or("").is_empty() {
            continue;
        }
        let key = e.msgctxt.as_deref().filter(|s| !s.is_empty()).unwrap_or(&e.msgid);
        if let Some(&tr) = map.get(key) {
            e.msgstr = shape_unreal_text(tr, shape_rtl);
            updated += 1;
        }
    }
    if updated > 0 {
        fs::write(path, serialize_po(&entries))?;
    }
    Ok(updated)
}

fn is_unreal_string_table_csv(path: &Path) -> bool {
    let Ok(content) = fs::read_to_string(path) else {
        return false;
    };
    let clean = content.strip_prefix('\u{FEFF}').unwrap_or(&content);
    let Some(first_line) = clean.lines().next() else {
        return false;
    };
    if let Ok(rows) = parse_csv_table(first_line.trim_end_matches('\r')) {
        if let Some(cols) = rows.first() {
            return cols.len() >= 2 && cols[0] == "Key" && cols[1] == "SourceString";
        }
    }
    false
}

fn parse_csv_table(content: &str) -> Result<Vec<Vec<String>>> {
    let content = content.strip_prefix('\u{FEFF}').unwrap_or(content);
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = content.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else {
            match ch {
                '"' if field.is_empty() => in_quotes = true,
                ',' => row.push(std::mem::take(&mut field)),
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(std::mem::take(&mut field));
                    if !(row.len() == 1 && row[0].is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    if !(row.len() == 1 && row[0].is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                other => field.push(other),
            }
        }
    }
    if in_quotes {
        bail!("Unterminated quoted field in Unreal StringTable CSV");
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}

fn escape_csv_field(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

fn serialize_csv_table(rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    for row in rows {
        out.push_str(&row.iter().map(|f| escape_csv_field(f)).collect::<Vec<_>>().join(","));
        out.push('\n');
    }
    out
}

fn extract_csv_file(path: &Path, rel_path: &str) -> Result<Vec<ExtractedEntry>> {
    let content = fs::read_to_string(path)?;
    let rows = parse_csv_table(&content)?;
    let mut out = Vec::new();
    for row in rows.iter().skip(1) {
        if row.len() < 2 || row[0].is_empty() {
            continue;
        }
        out.push(ExtractedEntry {
            file_rel_path: rel_path.to_string(),
            key: row[0].clone(),
            original_text: row[1].clone(),
            context: None,
            speaker: None,
            kind: TextKind::Ui,
        });
    }
    Ok(out)
}

fn inject_csv_file(path: &Path, map: &HashMap<&str, &str>, shape_rtl: bool) -> Result<usize> {
    let content = fs::read_to_string(path)?;
    let has_bom = content.starts_with('\u{FEFF}');
    let mut rows = parse_csv_table(&content)?;
    let mut updated = 0usize;
    for row in rows.iter_mut().skip(1) {
        if row.len() < 2 {
            continue;
        }
        if let Some(&tr) = map.get(row[0].as_str()) {
            row[1] = shape_unreal_text(tr, shape_rtl);
            updated += 1;
        }
    }
    if updated > 0 {
        let mut serialized = serialize_csv_table(&rows);
        if has_bom {
            serialized.insert(0, '\u{FEFF}');
        }
        fs::write(path, serialized)?;
    }
    Ok(updated)
}
