use crate::GameEngine;
use anyhow::Result;
use arabizer_core::arabic::shape_and_reverse_rtl;
use arabizer_core::models::{EngineId, ExtractedEntry, TextKind};
use regex::Regex;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;
use walkdir::WalkDir;

/// Paradox localisation engine (`.yml` UTF-8 BOM files, e.g., CK3, HOI4, Victoria 3).
pub struct ParadoxEngine;

fn line_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"^(\s*)([A-Za-z0-9_.\-]+)(:\d+)?(\s+)"(.*)"(\s*)$"#).unwrap())
}

impl GameEngine for ParadoxEngine {
    fn id(&self) -> EngineId {
        EngineId::Paradox
    }

    fn extract(&self, game_dir: &Path) -> Result<Vec<ExtractedEntry>> {
        let re = line_regex();
        let mut out = Vec::new();

        for entry in WalkDir::new(game_dir).into_iter().filter_map(|e| e.ok()) {
            let p = entry.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
            if !name.ends_with("_l_english.yml") {
                continue;
            }
            let rel = p
                .strip_prefix(game_dir)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/");

            let raw = fs::read_to_string(p)?;
            let text = raw.strip_prefix('\u{FEFF}').unwrap_or(&raw);
            for line in text.lines() {
                if let Some(caps) = re.captures(line) {
                    let key = caps[2].to_string();
                    let val = caps[5].to_string();
                    if val.trim().is_empty() {
                        continue;
                    }
                    out.push(ExtractedEntry {
                        file_rel_path: rel.clone(),
                        key,
                        original_text: val,
                        context: None,
                        speaker: None,
                        kind: TextKind::Ui,
                    });
                }
            }
        }
        Ok(out)
    }

    fn inject(
        &self,
        game_dir: &Path,
        translations: &HashMap<(String, String), String>,
        shape_rtl: bool,
    ) -> Result<Vec<String>> {
        let re = line_regex();
        let mut touched = Vec::new();

        for entry in WalkDir::new(game_dir).into_iter().filter_map(|e| e.ok()) {
            let p = entry.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
            if !name.ends_with("_l_english.yml") {
                continue;
            }
            let rel = p
                .strip_prefix(game_dir)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/");

            let raw = fs::read_to_string(p)?;
            let has_bom = raw.starts_with('\u{FEFF}');
            let text = raw.strip_prefix('\u{FEFF}').unwrap_or(&raw);
            let mut modified = false;
            let mut lines_out = Vec::new();

            for line in text.lines() {
                if let Some(caps) = re.captures(line) {
                    let key = caps[2].to_string();
                    if let Some(tr) = translations.get(&(rel.clone(), key)) {
                        let rendered = if shape_rtl {
                            shape_and_reverse_rtl(tr)
                        } else {
                            tr.clone()
                        };
                        let escaped = rendered.replace('"', "\\\"");
                        let ver = caps.get(3).map(|m| m.as_str()).unwrap_or("");
                        lines_out.push(format!("{}{}{}{}\"{}\"{}", &caps[1], &caps[2], ver, &caps[4], escaped, &caps[6]));
                        modified = true;
                        continue;
                    }
                }
                lines_out.push(line.to_string());
            }

            if modified {
                let mut final_text = String::new();
                if has_bom {
                    final_text.push('\u{FEFF}');
                }
                final_text.push_str(&lines_out.join("\n"));
                final_text.push('\n');
                fs::write(p, final_text.as_bytes())?;
                touched.push(rel);
            }
        }

        Ok(touched)
    }
}
