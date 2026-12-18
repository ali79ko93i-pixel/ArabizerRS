use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{Context, Result};
use arabizer_core::arabic::shape_and_reverse_rtl;
use arabizer_core::models::{EngineId, ExtractedEntry, TextKind};
use regex::{Captures, Regex};
use serde_json::{Map, Value};
use walkdir::WalkDir;

use crate::GameEngine;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GenericFormat {
    Xml,
    Json,
    Po,
}

impl GenericFormat {
    fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "xml" => Some(Self::Xml),
            "json" => Some(Self::Json),
            "po" => Some(Self::Po),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct GenericEngine;

impl GenericEngine {
    pub fn new() -> Self {
        Self
    }

    fn collect_files(root: &Path) -> Vec<(PathBuf, GenericFormat)> {
        if root.is_file() {
            return GenericFormat::from_path(root)
                .map(|fmt| vec![(root.to_path_buf(), fmt)])
                .unwrap_or_default();
        }
        WalkDir::new(root)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file())
            .filter_map(|e| {
                let path = e.into_path();
                GenericFormat::from_path(&path).map(|fmt| (path, fmt))
            })
            .collect()
    }
}

impl GameEngine for GenericEngine {
    fn id(&self) -> EngineId {
        EngineId::Generic
    }

    fn extract(&self, game_dir: &Path) -> Result<Vec<ExtractedEntry>> {
        let mut entries = Vec::new();
        for (path, fmt) in Self::collect_files(game_dir) {
            let content = fs::read_to_string(&path)
                .with_context(|| format!("failed to read localization file: {}", path.display()))?;
            let rel_path = normalize_rel_path(game_dir, &path);

            let mut file_entries = match fmt {
                GenericFormat::Xml => extract_xml(&content, &rel_path),
                GenericFormat::Json => extract_json(&content, &rel_path)?,
                GenericFormat::Po => extract_po(&content, &rel_path),
            };
            entries.append(&mut file_entries);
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
        for (path, fmt) in Self::collect_files(game_dir) {
            let rel_path = normalize_rel_path(game_dir, &path);
            let file_map: HashMap<&str, &str> = translations
                .iter()
                .filter(|((f, _), _)| f == &rel_path)
                .map(|((_, k), v)| (k.as_str(), v.as_str()))
                .collect();
            if file_map.is_empty() {
                continue;
            }
            let content = fs::read_to_string(&path)
                .with_context(|| format!("failed to read source file: {}", path.display()))?;
            let updated = match fmt {
                GenericFormat::Xml => inject_xml(&content, &file_map, shape_rtl),
                GenericFormat::Json => inject_json(&content, &file_map, shape_rtl)?,
                GenericFormat::Po => inject_po(&content, &file_map, shape_rtl),
            };
            if updated != content {
                fs::write(&path, updated)
                    .with_context(|| format!("failed to write updated file: {}", path.display()))?;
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

fn prepare(text: &str, shape_rtl: bool) -> String {
    if shape_rtl {
        shape_and_reverse_rtl(text)
    } else {
        text.to_string()
    }
}

fn xml_entry_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?s)(<entry\s+[^>]*\bname\s*=\s*(?:"([^"]+)"|'([^']+)')[^>]*>)(.*?)(</entry>)"#)
            .expect("valid XML entry regex")
    })
}

fn extract_xml(content: &str, rel_path: &str) -> Vec<ExtractedEntry> {
    xml_entry_regex()
        .captures_iter(content)
        .filter_map(|caps| {
            let key = caps.get(2).or_else(|| caps.get(3))?.as_str();
            let text = unescape_xml(caps.get(4)?.as_str());
            if text.trim().is_empty() {
                return None;
            }
            Some(ExtractedEntry {
                file_rel_path: rel_path.to_string(),
                key: key.to_string(),
                original_text: text,
                context: None,
                speaker: None,
                kind: TextKind::Ui,
            })
        })
        .collect()
}

fn inject_xml(content: &str, map: &HashMap<&str, &str>, shape_rtl: bool) -> String {
    xml_entry_regex()
        .replace_all(content, |caps: &Captures| {
            let open_tag = &caps[1];
            let key = caps.get(2).or_else(|| caps.get(3)).map(|m| m.as_str()).unwrap_or_default();
            let original_body = &caps[4];
            let close_tag = &caps[5];
            if let Some(&tr) = map.get(key) {
                format!("{open_tag}{}{close_tag}", escape_xml(&prepare(tr, shape_rtl)))
            } else {
                format!("{open_tag}{original_body}{close_tag}")
            }
        })
        .into_owned()
}

fn unescape_xml(input: &str) -> String {
    input
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#xA;", "\n")
        .replace("&#10;", "\n")
        .replace("&#xD;", "\r")
        .replace("&#13;", "\r")
        .replace("&amp;", "&")
}

fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn extract_json(content: &str, rel_path: &str) -> Result<Vec<ExtractedEntry>> {
    let value: Value = serde_json::from_str(content)
        .with_context(|| format!("invalid JSON in {rel_path}"))?;
    let Some(map) = value.as_object() else {
        return Ok(Vec::new());
    };
    Ok(map
        .iter()
        .filter_map(|(k, v)| {
            let text = v.as_str()?;
            if text.trim().is_empty() {
                return None;
            }
            Some(ExtractedEntry {
                file_rel_path: rel_path.to_string(),
                key: k.clone(),
                original_text: text.to_string(),
                context: None,
                speaker: None,
                kind: TextKind::Ui,
            })
        })
        .collect())
}

fn inject_json(content: &str, map: &HashMap<&str, &str>, shape_rtl: bool) -> Result<String> {
    let mut obj: Map<String, Value> = serde_json::from_str(content)
        .context("expected top-level JSON object for translation injection")?;
    for (key, value) in obj.iter_mut() {
        if value.is_string() {
            if let Some(&tr) = map.get(key.as_str()) {
                *value = Value::String(prepare(tr, shape_rtl));
            }
        }
    }
    let mut serialized = serde_json::to_string_pretty(&obj)?;
    if content.ends_with('\n') {
        serialized.push('\n');
    }
    Ok(serialized)
}

#[derive(Debug, Default)]
struct PoRecord {
    msgctxt: Option<String>,
    msgid: String,
    has_msgid: bool,
}

impl PoRecord {
    fn key(&self) -> String {
        match &self.msgctxt {
            Some(ctx) if !ctx.is_empty() => format!("{ctx}::{}", self.msgid),
            _ => self.msgid.clone(),
        }
    }
}

fn extract_po(content: &str, rel_path: &str) -> Vec<ExtractedEntry> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Sec {
        None,
        Ctx,
        Id,
        Str,
    }
    let mut entries = Vec::new();
    let mut cur = PoRecord::default();
    let mut sec = Sec::None;

    let flush = |rec: &mut PoRecord, out: &mut Vec<ExtractedEntry>| {
        if rec.has_msgid && !rec.msgid.is_empty() {
            out.push(ExtractedEntry {
                file_rel_path: rel_path.to_string(),
                key: rec.key(),
                original_text: std::mem::take(&mut rec.msgid),
                context: rec.msgctxt.clone(),
                speaker: None,
                kind: TextKind::Ui,
            });
        }
        *rec = PoRecord::default();
    };

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            flush(&mut cur, &mut entries);
            sec = Sec::None;
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("msgctxt ") {
            if cur.has_msgid {
                flush(&mut cur, &mut entries);
            }
            sec = Sec::Ctx;
            if let Some(s) = parse_po_quoted(rest.trim()) {
                cur.msgctxt.get_or_insert_with(String::new).push_str(&s);
            }
        } else if let Some(rest) = line.strip_prefix("msgid ") {
            if cur.has_msgid {
                flush(&mut cur, &mut entries);
            }
            sec = Sec::Id;
            cur.has_msgid = true;
            if let Some(s) = parse_po_quoted(rest.trim()) {
                cur.msgid.push_str(&s);
            }
        } else if line.starts_with("msgstr ") {
            sec = Sec::Str;
        } else if line.starts_with('"') {
            if let Some(s) = parse_po_quoted(line) {
                match sec {
                    Sec::Ctx => cur.msgctxt.get_or_insert_with(String::new).push_str(&s),
                    Sec::Id => cur.msgid.push_str(&s),
                    Sec::Str | Sec::None => {}
                }
            }
        }
    }
    flush(&mut cur, &mut entries);
    entries
}

fn inject_po(content: &str, map: &HashMap<&str, &str>, shape_rtl: bool) -> String {
    let mut out = String::with_capacity(content.len());
    let mut msgctxt: Option<String> = None;
    let mut msgid = String::new();
    let mut has_msgid = false;
    let mut skip_cont = false;

    for raw_line in content.split_inclusive('\n') {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            msgctxt = None;
            msgid.clear();
            has_msgid = false;
            skip_cont = false;
            out.push_str(raw_line);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("msgctxt ") {
            if has_msgid {
                msgctxt = None;
                msgid.clear();
                has_msgid = false;
            }
            skip_cont = false;
            if let Some(s) = parse_po_quoted(rest.trim()) {
                msgctxt.get_or_insert_with(String::new).push_str(&s);
            }
            out.push_str(raw_line);
        } else if let Some(rest) = trimmed.strip_prefix("msgid ") {
            has_msgid = true;
            msgid.clear();
            skip_cont = false;
            if let Some(s) = parse_po_quoted(rest.trim()) {
                msgid.push_str(&s);
            }
            out.push_str(raw_line);
        } else if trimmed.starts_with("msgstr ") {
            let key = match &msgctxt {
                Some(ctx) if !ctx.is_empty() => format!("{ctx}::{msgid}"),
                _ => msgid.clone(),
            };
            if has_msgid && !msgid.is_empty() {
                if let Some(&tr) = map.get(key.as_str()) {
                    let ending = if raw_line.ends_with("\r\n") {
                        "\r\n"
                    } else if raw_line.ends_with('\n') {
                        "\n"
                    } else {
                        ""
                    };
                    out.push_str(&format!("msgstr \"{}\"{ending}", escape_po(&prepare(tr, shape_rtl))));
                    skip_cont = true;
                    continue;
                }
            }
            skip_cont = false;
            out.push_str(raw_line);
        } else if trimmed.starts_with('"') && skip_cont {
            continue;
        } else {
            out.push_str(raw_line);
        }
    }
    out
}

fn parse_po_quoted(input: &str) -> Option<String> {
    let inner = input.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

fn escape_po(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out
}
