use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use arabizer_core::arabic::shape_and_reverse_rtl;
use arabizer_core::models::{EngineId, ExtractedEntry, TextKind};
use walkdir::WalkDir;

use crate::generic::GenericEngine;
use crate::GameEngine;

const MAX_BINARY_ASSET_BYTES: u64 = 128 * 1024 * 1024;
const MAX_ENTRIES_PER_ASSET: usize = 10_000;
const MAX_TEXT_FILE_BYTES: u64 = 15 * 1024 * 1024;

#[derive(Debug, Default)]
pub struct UnityEngine;

impl UnityEngine {
    pub fn new() -> Self {
        Self
    }

    fn collect_asset_files(game_dir: &Path) -> Vec<PathBuf> {
        let mut files = Vec::new();
        for entry in WalkDir::new(game_dir)
            .max_depth(4)
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let file_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();

            if file_name.ends_with(".assets") || file_name.ends_with(".bundle") {
                if let Ok(meta) = fs::metadata(path) {
                    if meta.len() > 0 && meta.len() <= MAX_BINARY_ASSET_BYTES {
                        files.push(path.to_path_buf());
                    }
                }
            }
        }
        // Prioritize resources.assets first so game dialogue/UI appears at the top.
        files.sort_by(|a, b| {
            let score = |p: &Path| {
                let n = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if n == "resources.assets" {
                    0
                } else if n.starts_with("sharedassets") {
                    1
                } else if n.ends_with(".assets") {
                    2
                } else {
                    3
                }
            };
            score(a).cmp(&score(b)).then_with(|| a.cmp(b))
        });
        files
    }

    fn collect_extra_text_files(game_dir: &Path) -> Vec<PathBuf> {
        let mut files = Vec::new();
        for entry in WalkDir::new(game_dir)
            .max_depth(5)
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if matches!(ext.as_str(), "txt" | "csv" | "tsv" | "ini" | "lang" | "strings") {
                let path_lower = path.to_string_lossy().to_ascii_lowercase();
                if path_lower.contains("readme")
                    || path_lower.contains("license")
                    || path_lower.contains("changelog")
                    || path_lower.contains("output_log")
                    || path_lower.contains("player.log")
                {
                    continue;
                }
                if let Ok(meta) = fs::metadata(path) {
                    if meta.len() > 0 && meta.len() <= MAX_TEXT_FILE_BYTES {
                        files.push(path.to_path_buf());
                    }
                }
            }
        }
        files
    }
}

impl GameEngine for UnityEngine {
    fn id(&self) -> EngineId {
        EngineId::Unity
    }

    fn extract(&self, game_dir: &Path) -> Result<Vec<ExtractedEntry>> {
        let mut entries = Vec::new();

        // 1. Loose JSON / XML / PO files via GenericEngine.
        let generic = GenericEngine::new();
        if let Ok(mut loose) = generic.extract(game_dir) {
            entries.append(&mut loose);
        }

        // 2. Loose TXT / CSV / TSV / INI / LANG / STRINGS files.
        for path in Self::collect_extra_text_files(game_dir) {
            let rel_path = normalize_rel_path(game_dir, &path);
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let mut extracted = if ext == "csv" || ext == "tsv" {
                let sep = if ext == "tsv" { '\t' } else { ',' };
                extract_delimited_text(&content, &rel_path, sep)
            } else {
                extract_kv_or_lines(&content, &rel_path)
            };
            entries.append(&mut extracted);
        }

        // 3. Binary Unity SerializedFiles (*.assets, *.bundle).
        // Extracts length-prefixed UTF-8 strings (used by Unity TextAsset / MonoBehaviour / StringTable)
        // across Unity 4.x, 5.x (e.g. Ori and the Blind Forest DE), 2017-2023, and Unity 6.
        for asset_path in Self::collect_asset_files(game_dir) {
            let rel_path = normalize_rel_path(game_dir, &asset_path);
            let Ok(bytes) = fs::read(&asset_path) else {
                continue;
            };
            let mut asset_entries = extract_unity_binary_strings(&bytes, &rel_path);
            entries.append(&mut asset_entries);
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

        // 1. Inject loose JSON / XML / PO files directly.
        let generic = GenericEngine::new();
        if let Ok(mut g_touched) = generic.inject(game_dir, translations, shape_rtl) {
            touched.append(&mut g_touched);
        }

        // 2. Inject loose TXT / INI / LANG / STRINGS files directly.
        for path in Self::collect_extra_text_files(game_dir) {
            let rel_path = normalize_rel_path(game_dir, &path);
            let file_map: HashMap<&str, &str> = translations
                .iter()
                .filter(|((f, _), _)| f == &rel_path)
                .map(|((_, k), v)| (k.as_str(), v.as_str()))
                .collect();
            if file_map.is_empty() {
                continue;
            }
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let updated = inject_kv_or_lines(&content, &file_map, shape_rtl);
            if updated != content {
                fs::write(&path, updated)
                    .with_context(|| format!("failed to write {}", path.display()))?;
                touched.push(rel_path);
            }
        }

        // 3. For binary *.assets entries, export a safe sidecar JSON patch file instead of
        // mutating raw Unity binary offsets in place (prevents corrupting game files).
        let mut by_asset: HashMap<String, HashMap<String, String>> = HashMap::new();
        for ((rel_path, key), translated) in translations {
            let lower = rel_path.to_ascii_lowercase();
            if lower.ends_with(".assets") || lower.ends_with(".bundle") {
                let prepared = if shape_rtl {
                    shape_and_reverse_rtl(translated)
                } else {
                    translated.clone()
                };
                by_asset
                    .entry(rel_path.clone())
                    .or_default()
                    .insert(key.clone(), prepared);
            }
        }

        if !by_asset.is_empty() {
            let export_dir = game_dir.join("_arabizer_unity_export");
            fs::create_dir_all(&export_dir)?;
            for (rel_path, map) in by_asset {
                let safe_name = rel_path.replace(['/', '\\', ':'], "_");
                let out_path = export_dir.join(format!("{safe_name}.translations.json"));
                let json = serde_json::to_string_pretty(&map)?;
                fs::write(&out_path, json)?;
                touched.push(normalize_rel_path(game_dir, &out_path));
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

/// Scans a Unity SerializedFile byte buffer for 4-byte-aligned length-prefixed UTF-8 strings
/// matching natural-language game dialogue or UI text.
fn extract_unity_binary_strings(bytes: &[u8], rel_path: &str) -> Vec<ExtractedEntry> {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let len = bytes.len();
    let mut i = 0usize;

    while i + 8 <= len && entries.len() < MAX_ENTRIES_PER_ASSET {
        let str_len = u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]) as usize;
        if (6..=1024).contains(&str_len) {
            let start = i + 4;
            let end = start + str_len;
            if end <= len {
                let slice = &bytes[start..end];
                if let Ok(s) = std::str::from_utf8(slice) {
                    let trimmed = s.trim();
                    if looks_like_game_text(trimmed) && seen.insert(trimmed.to_string()) {
                        let key = format!("u_{:08x}", i);
                        let kind = if trimmed.contains(' ') && trimmed.len() >= 18 {
                            TextKind::Dialogue
                        } else {
                            TextKind::Ui
                        };
                        entries.push(ExtractedEntry {
                            file_rel_path: rel_path.to_string(),
                            key,
                            original_text: trimmed.to_string(),
                            context: Some("unity_asset".to_string()),
                            speaker: None,
                            kind,
                        });
                        // Advance past string body aligned to 4-byte boundary.
                        let aligned = (str_len + 3) & !3;
                        i = start + aligned;
                        continue;
                    }
                }
            }
        }
        i += 4;
    }

    entries
}

fn looks_like_game_text(s: &str) -> bool {
    let char_count = s.chars().count();
    if !(6..=800).contains(&char_count) {
        return false;
    }
    // Reject control characters other than newline/tab/carriage return.
    if s.chars().any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t') {
        return false;
    }
    // Reject obvious internal paths, URLs, shaders, XML/code noise, and Unity symbols.
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("assets/")
        || lower.starts_with("unityengine")
        || lower.starts_with("system.")
        || lower.starts_with("microsoft.")
        || lower.starts_with("hidden/")
        || lower.starts_with("shaders/")
        || lower.starts_with("library/")
        || lower.starts_with("packages/")
        || lower.starts_with("m_")
        || lower.contains(":\\")
        || lower.contains(".dll")
        || lower.contains(".shader")
        || lower.contains(".prefab")
        || lower.contains(".png")
        || lower.contains(".wav")
        || lower.contains(".ogg")
        || lower.contains(".fbx")
        || lower.contains(".mat")
        || lower.contains("assembly-csharp")
        || lower.contains("vec4")
        || lower.contains("float4")
        || lower.contains("texcoord")
    {
        return false;
    }

    // Must contain enough alphabetic letters (Latin or Unicode letters).
    let alpha_count = s.chars().filter(|c| c.is_alphabetic()).count();
    if alpha_count < 4 {
        return false;
    }
    let ratio = alpha_count as f32 / char_count as f32;
    if ratio < 0.45 {
        return false;
    }

    // If single token without spaces, reject snake_case, camelCase identifiers, and hex hashes.
    if !s.contains(' ') {
        if s.contains('_') || s.contains('/') || s.contains('\\') || s.contains('.') {
            return false;
        }
        // Reject long hex strings / GUIDs.
        if s.chars().all(|c| c.is_ascii_hexdigit() || c == '-') && s.len() >= 8 {
            return false;
        }
        // Require a sentence-like single word (starts uppercase or ends with punctuation)
        let first_upper = s.chars().next().map(|c| c.is_uppercase()).unwrap_or(false);
        if !first_upper || char_count < 7 {
            return false;
        }
    }

    true
}

fn extract_delimited_text(content: &str, rel_path: &str, sep: char) -> Vec<ExtractedEntry> {
    let mut entries = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = trimmed.split(sep).collect();
        if cols.len() >= 2 {
            let key = cols[0].trim().trim_matches('"');
            let text = cols[1].trim().trim_matches('"');
            if !key.is_empty() && text.len() >= 2 && text.chars().any(|c| c.is_alphabetic()) {
                if idx == 0 && (key.eq_ignore_ascii_case("key") || key.eq_ignore_ascii_case("id")) {
                    continue;
                }
                entries.push(ExtractedEntry {
                    file_rel_path: rel_path.to_string(),
                    key: key.to_string(),
                    original_text: text.to_string(),
                    context: None,
                    speaker: None,
                    kind: TextKind::Ui,
                });
            }
        }
    }
    entries
}

fn extract_kv_or_lines(content: &str, rel_path: &str) -> Vec<ExtractedEntry> {
    let mut entries = Vec::new();
    for (idx, raw_line) in content.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') || line.starts_with("//") {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim().trim_matches('"');
            let val = v.trim().trim_end_matches(';').trim().trim_matches('"');
            if !key.is_empty() && !val.is_empty() && val.chars().any(|c| c.is_alphabetic()) {
                entries.push(ExtractedEntry {
                    file_rel_path: rel_path.to_string(),
                    key: key.to_string(),
                    original_text: val.to_string(),
                    context: None,
                    speaker: None,
                    kind: TextKind::Ui,
                });
                continue;
            }
        }
        if line.len() >= 4 && line.chars().any(|c| c.is_alphabetic()) {
            entries.push(ExtractedEntry {
                file_rel_path: rel_path.to_string(),
                key: format!("line_{}", idx + 1),
                original_text: line.to_string(),
                context: None,
                speaker: None,
                kind: TextKind::Dialogue,
            });
        }
    }
    entries
}

fn inject_kv_or_lines(content: &str, map: &HashMap<&str, &str>, shape_rtl: bool) -> String {
    let mut out = String::with_capacity(content.len());
    for (idx, raw_line) in content.split_inclusive('\n').enumerate() {
        let ending = if raw_line.ends_with("\r\n") {
            "\r\n"
        } else if raw_line.ends_with('\n') {
            "\n"
        } else {
            ""
        };
        let line = raw_line.trim_end_matches(['\r', '\n']);
        let trimmed = line.trim();
        if let Some((k, _)) = trimmed.split_once('=') {
            let key = k.trim().trim_matches('"');
            if let Some(&tr) = map.get(key) {
                let prepared = if shape_rtl {
                    shape_and_reverse_rtl(tr)
                } else {
                    tr.to_string()
                };
                out.push_str(&format!("{k}={prepared}{ending}"));
                continue;
            }
        }
        let line_key = format!("line_{}", idx + 1);
        if let Some(&tr) = map.get(line_key.as_str()) {
            let prepared = if shape_rtl {
                shape_and_reverse_rtl(tr)
            } else {
                tr.to_string()
            };
            out.push_str(&format!("{prepared}{ending}"));
            continue;
        }
        out.push_str(raw_line);
    }
    out
}
