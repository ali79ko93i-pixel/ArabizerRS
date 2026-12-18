use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{Context, Result};
use arabizer_core::arabic::shape_and_reverse_rtl;
use arabizer_core::models::{EngineId, ExtractedEntry, TextKind};
use regex::Regex;
use walkdir::WalkDir;

use crate::GameEngine;

pub struct RenPyEngine;

impl RenPyEngine {
    pub fn new() -> Self {
        Self
    }
}

impl Default for RenPyEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl GameEngine for RenPyEngine {
    fn id(&self) -> EngineId {
        EngineId::RenPy
    }

    fn extract(&self, game_dir: &Path) -> Result<Vec<ExtractedEntry>> {
        let files = collect_rpy_files(game_dir)?;
        let mut entries = Vec::new();

        for abs_path in files {
            let rel_path = normalize_rel_path(game_dir, &abs_path);
            let content = fs::read_to_string(&abs_path)
                .with_context(|| format!("Failed to read Ren'Py script: {}", abs_path.display()))?;

            let mut python_block_indent: Option<usize> = None;

            for (idx, raw_line) in content.lines().enumerate() {
                let line_no = idx + 1;
                let trimmed = raw_line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }

                let indent = raw_line.len() - raw_line.trim_start().len();
                if let Some(py_indent) = python_block_indent {
                    if indent <= py_indent {
                        python_block_indent = None;
                    }
                }
                if is_python_block_start(trimmed) {
                    python_block_indent = Some(indent);
                    continue;
                }

                for (ui_idx, span) in find_ui_strings(raw_line).iter().enumerate() {
                    let unescaped = unescape_renpy(&raw_line[span.inner_start..span.inner_end]);
                    if unescaped.trim().is_empty() {
                        continue;
                    }
                    let key = if ui_idx == 0 {
                        format!("L{line_no}:ui")
                    } else {
                        format!("L{line_no}:ui:{}", ui_idx + 1)
                    };
                    entries.push(ExtractedEntry {
                        file_rel_path: rel_path.clone(),
                        key,
                        original_text: unescaped,
                        context: None,
                        speaker: None,
                        kind: TextKind::Ui,
                    });
                }

                if python_block_indent.is_some() || trimmed.starts_with('$') {
                    continue;
                }

                if let Some(parsed) = parse_dialogue_or_choice(raw_line) {
                    let unescaped =
                        unescape_renpy(&raw_line[parsed.span.inner_start..parsed.span.inner_end]);
                    if unescaped.trim().is_empty() {
                        continue;
                    }
                    let (key, kind) = match parsed.kind {
                        LineKind::Dialogue => (format!("L{line_no}:dlg"), TextKind::Dialogue),
                        LineKind::Choice => (format!("L{line_no}:choice"), TextKind::Choice),
                    };
                    entries.push(ExtractedEntry {
                        file_rel_path: rel_path.clone(),
                        key,
                        original_text: unescaped,
                        context: None,
                        speaker: parsed.speaker,
                        kind,
                    });
                }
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
        let files = collect_rpy_files(game_dir)?;
        let mut modified_files = Vec::new();

        for abs_path in files {
            let rel_path = normalize_rel_path(game_dir, &abs_path);
            let content = fs::read_to_string(&abs_path)
                .with_context(|| format!("Failed to read Ren'Py script: {}", abs_path.display()))?;

            let mut out = String::with_capacity(content.len());
            let mut file_modified = false;
            let mut python_block_indent: Option<usize> = None;

            for (idx, chunk) in content.split_inclusive('\n').enumerate() {
                let line_no = idx + 1;
                let (raw_line, line_ending) = split_line_ending(chunk);
                let trimmed = raw_line.trim();

                if trimmed.is_empty() || trimmed.starts_with('#') {
                    out.push_str(raw_line);
                    out.push_str(line_ending);
                    continue;
                }

                let indent = raw_line.len() - raw_line.trim_start().len();
                if let Some(py_indent) = python_block_indent {
                    if indent <= py_indent {
                        python_block_indent = None;
                    }
                }
                if is_python_block_start(trimmed) {
                    python_block_indent = Some(indent);
                    out.push_str(raw_line);
                    out.push_str(line_ending);
                    continue;
                }

                let mut replacements: Vec<(usize, usize, String)> = Vec::new();

                for (ui_idx, span) in find_ui_strings(raw_line).iter().enumerate() {
                    let key = if ui_idx == 0 {
                        format!("L{line_no}:ui")
                    } else {
                        format!("L{line_no}:ui:{}", ui_idx + 1)
                    };
                    if let Some(translated) = translations.get(&(rel_path.clone(), key)) {
                        replacements.push((
                            span.inner_start,
                            span.inner_end,
                            prepare_for_injection(translated, shape_rtl),
                        ));
                    }
                }

                if python_block_indent.is_none() && !trimmed.starts_with('$') {
                    if let Some(parsed) = parse_dialogue_or_choice(raw_line) {
                        let key = match parsed.kind {
                            LineKind::Dialogue => format!("L{line_no}:dlg"),
                            LineKind::Choice => format!("L{line_no}:choice"),
                        };
                        if let Some(translated) = translations.get(&(rel_path.clone(), key)) {
                            replacements.push((
                                parsed.span.inner_start,
                                parsed.span.inner_end,
                                prepare_for_injection(translated, shape_rtl),
                            ));
                        }
                    }
                }

                if replacements.is_empty() {
                    out.push_str(raw_line);
                } else {
                    replacements.sort_by(|a, b| b.0.cmp(&a.0));
                    let mut line_buf = raw_line.to_string();
                    for (start, end, rep) in replacements {
                        line_buf.replace_range(start..end, &rep);
                    }
                    out.push_str(&line_buf);
                    file_modified = true;
                }
                out.push_str(line_ending);
            }

            if file_modified {
                fs::write(&abs_path, out).with_context(|| {
                    format!("Failed to write Ren'Py script: {}", abs_path.display())
                })?;
                modified_files.push(rel_path);
            }
        }

        Ok(modified_files)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineKind {
    Dialogue,
    Choice,
}

#[derive(Debug, Clone, Copy)]
struct StringSpan {
    inner_start: usize,
    inner_end: usize,
}

#[derive(Debug)]
struct ParsedLine {
    kind: LineKind,
    speaker: Option<String>,
    span: StringSpan,
}

fn collect_rpy_files(game_dir: &Path) -> Result<Vec<PathBuf>> {
    let search_root = if game_dir.join("game").is_dir() {
        game_dir.join("game")
    } else {
        game_dir.to_path_buf()
    };

    let mut files = Vec::new();
    for entry in WalkDir::new(&search_root).follow_links(false) {
        let entry = entry.with_context(|| format!("Failed to walk {}", search_root.display()))?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("rpy"))
            .unwrap_or(false)
        {
            let is_tl_or_cache = path.components().any(|c| {
                let s = c.as_os_str();
                s == "tl" || s == "cache"
            });
            if !is_tl_or_cache {
                files.push(path.to_path_buf());
            }
        }
    }
    files.sort();
    Ok(files)
}

fn normalize_rel_path(base: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(base).unwrap_or(path);
    rel.to_string_lossy().replace('\\', "/")
}

fn split_line_ending(chunk: &str) -> (&str, &str) {
    if let Some(stripped) = chunk.strip_suffix("\r\n") {
        (stripped, "\r\n")
    } else if let Some(stripped) = chunk.strip_suffix('\n') {
        (stripped, "\n")
    } else {
        (chunk, "")
    }
}

fn is_python_block_start(trimmed: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"^(?:init(?:\s+-?\d+)?\s+)?python(?:\s+early|\s+hide)?\s*:").unwrap()
    });
    re.is_match(trimmed)
}

fn scan_double_quoted(line: &str, quote_idx: usize) -> Option<(StringSpan, usize)> {
    let bytes = line.as_bytes();
    if bytes.get(quote_idx).copied() != Some(b'"') {
        return None;
    }
    if line[quote_idx..].starts_with("\"\"\"") {
        return None;
    }
    let mut i = quote_idx + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => {
                return Some((
                    StringSpan {
                        inner_start: quote_idx + 1,
                        inner_end: i,
                    },
                    i + 1,
                ));
            }
            _ => i += 1,
        }
    }
    None
}

fn find_ui_strings(line: &str) -> Vec<StringSpan> {
    let mut spans = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        match bytes[i] {
            b'#' => break,
            b'"' => {
                if let Some((_, after)) = scan_double_quoted(line, i) {
                    i = after;
                } else {
                    i += 1;
                }
            }
            b'_' => {
                let prev_is_ident = i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                if !prev_is_ident && line[i..].starts_with("_(") {
                    let mut j = i + 2;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < bytes.len() && bytes[j] == b'"' {
                        if let Some((span, after)) = scan_double_quoted(line, j) {
                            spans.push(span);
                            i = after;
                            continue;
                        }
                    }
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    spans
}

fn is_renpy_keyword(ident: &str) -> bool {
    matches!(
        ident,
        "add" | "action" | "alt" | "as" | "at" | "call" | "default" | "define" | "elif"
            | "else" | "for" | "frame" | "has" | "hbox" | "hide" | "if" | "image" | "init"
            | "jump" | "key" | "label" | "layeredimage" | "menu" | "mousearea" | "nvl"
            | "on" | "pass" | "pause" | "play" | "python" | "queue" | "renpy" | "return"
            | "scene" | "screen" | "show" | "stop" | "style" | "tag" | "text" | "textbutton"
            | "timer" | "tooltip" | "transform" | "translate" | "use" | "vbox" | "voice"
            | "while" | "window" | "with"
    )
}

fn parse_dialogue_or_choice(line: &str) -> Option<ParsedLine> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }

    if bytes[i] == b'"' {
        let (span, after) = scan_double_quoted(line, i)?;
        let rest_no_comment = strip_trailing_comment(line[after..].trim_start()).trim_end();

        if rest_no_comment == ":" || (rest_no_comment.starts_with("if ") && rest_no_comment.ends_with(':')) {
            return Some(ParsedLine {
                kind: LineKind::Choice,
                speaker: None,
                span,
            });
        }
        if rest_no_comment.is_empty()
            || rest_no_comment == "nointeract"
            || rest_no_comment.starts_with('(')
            || rest_no_comment.starts_with("with ")
        {
            return Some(ParsedLine {
                kind: LineKind::Dialogue,
                speaker: None,
                span,
            });
        }
        return None;
    }

    static SPEAKER_RE: OnceLock<Regex> = OnceLock::new();
    let speaker_re = SPEAKER_RE.get_or_init(|| {
        Regex::new(r#"^([A-Za-z_][A-Za-z0-9_]*)(?:\s+[A-Za-z_][A-Za-z0-9_]*)*\s+""#).unwrap()
    });
    let caps = speaker_re.captures(&line[i..])?;
    let speaker = caps.get(1)?.as_str();
    if is_renpy_keyword(speaker) {
        return None;
    }
    let quote_offset = i + caps.get(0)?.end() - 1;
    let (span, after) = scan_double_quoted(line, quote_offset)?;
    let rest_no_comment = strip_trailing_comment(line[after..].trim_start()).trim_end();
    if rest_no_comment.ends_with(':') {
        return None;
    }
    Some(ParsedLine {
        kind: LineKind::Dialogue,
        speaker: Some(speaker.to_string()),
        span,
    })
}

fn strip_trailing_comment(s: &str) -> &str {
    match s.find('#') {
        Some(idx) => &s[..idx],
        None => s,
    }
}

fn unescape_renpy(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'"') {
            out.push('"');
            chars.next();
            continue;
        }
        out.push(c);
    }
    out
}

fn escape_renpy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => out.push_str("\\\""),
            '\r' => {}
            '\n' => out.push_str("\\n"),
            '\\' => {
                if chars.peek().is_none() {
                    out.push_str("\\\\");
                } else {
                    out.push('\\');
                }
            }
            _ => out.push(c),
        }
    }
    out
}

fn prepare_for_injection(translated: &str, shape_rtl: bool) -> String {
    let shaped = if shape_rtl {
        shape_renpy_text(translated)
    } else {
        translated.to_string()
    };
    escape_renpy(&shaped)
}

fn shape_renpy_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut seg_start = 0;

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i + 1] == b'n' {
            if seg_start < i {
                out.push_str(&shape_and_reverse_rtl(&text[seg_start..i]));
            }
            out.push_str("\\n");
            i += 2;
            seg_start = i;
            continue;
        }
        if bytes[i] == b'{' {
            if let Some(end_rel) = text[i..].find('}') {
                if seg_start < i {
                    out.push_str(&shape_and_reverse_rtl(&text[seg_start..i]));
                }
                let end = i + end_rel + 1;
                out.push_str(&text[i..end]);
                i = end;
                seg_start = i;
                continue;
            }
        }
        if bytes[i] == b'[' {
            if let Some(end_rel) = text[i..].find(']') {
                if seg_start < i {
                    out.push_str(&shape_and_reverse_rtl(&text[seg_start..i]));
                }
                let end = i + end_rel + 1;
                out.push_str(&text[i..end]);
                i = end;
                seg_start = i;
                continue;
            }
        }
        let ch_len = text[i..].chars().next().map_or(1, char::len_utf8);
        i += ch_len;
    }

    if seg_start < text.len() {
        out.push_str(&shape_and_reverse_rtl(&text[seg_start..]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dialogue_narrator_choice_and_ui() {
        let dlg = parse_dialogue_or_choice(r#"    e "Hello, \"World\"!""#).unwrap();
        assert_eq!(dlg.kind, LineKind::Dialogue);
        assert_eq!(dlg.speaker.as_deref(), Some("e"));

        let nar = parse_dialogue_or_choice(r#"    "It was a dark night.""#).unwrap();
        assert_eq!(nar.kind, LineKind::Dialogue);
        assert_eq!(nar.speaker, None);

        let choice = parse_dialogue_or_choice(r#"        "Open the door":"#).unwrap();
        assert_eq!(choice.kind, LineKind::Choice);

        let cond_choice = parse_dialogue_or_choice(r#"        "Use key" if has_key:"#).unwrap();
        assert_eq!(cond_choice.kind, LineKind::Choice);

        let ui_line = r#"    textbutton _("Start Game") action Start()"#;
        let ui_spans = find_ui_strings(ui_line);
        assert_eq!(ui_spans.len(), 1);
        assert_eq!(&ui_line[ui_spans[0].inner_start..ui_spans[0].inner_end], "Start Game");
    }
}
