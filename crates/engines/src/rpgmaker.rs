use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use arabizer_core::arabic::shape_and_reverse_rtl;
use arabizer_core::models::{EngineId, ExtractedEntry, TextKind};
use serde_json::Value;
use walkdir::WalkDir;

use crate::GameEngine;

const DATABASE_FILES: &[&str] = &[
    "Actors.json",
    "Items.json",
    "Skills.json",
    "Weapons.json",
    "Armors.json",
    "Enemies.json",
    "States.json",
];

const DATABASE_FIELDS: &[&str] = &[
    "name",
    "description",
    "profile",
    "message1",
    "message2",
    "message3",
    "message4",
];

#[derive(Debug, Default, Clone, Copy)]
pub struct RpgMakerEngine;

impl GameEngine for RpgMakerEngine {
    fn id(&self) -> EngineId {
        EngineId::RpgMaker
    }

    fn extract(&self, game_dir: &Path) -> Result<Vec<ExtractedEntry>> {
        let data_dir = find_data_dir(game_dir)?;
        let mut entries = Vec::new();

        for path in collect_json_files(&data_dir)? {
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let rel_path = relative_slash_path(game_dir, &path)?;

            if DATABASE_FILES.contains(&file_name) {
                let root = read_json(&path)?;
                extract_database_file(&rel_path, file_name, &root, &mut entries);
            } else if file_name == "System.json" {
                let root = read_json(&path)?;
                extract_system_file(&rel_path, &root, &mut entries);
            } else if file_name == "CommonEvents.json" {
                let root = read_json(&path)?;
                extract_common_events_file(&rel_path, &root, &mut entries);
            } else if is_map_file(file_name) {
                let root = read_json(&path)?;
                extract_map_file(&rel_path, file_name, &root, &mut entries);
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
        let data_dir = find_data_dir(game_dir)?;
        let mut modified_files = Vec::new();

        for path in collect_json_files(&data_dir)? {
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let rel_path = relative_slash_path(game_dir, &path)?;

            let file_translations: HashMap<&str, &str> = translations
                .iter()
                .filter(|((file, _), _)| file == &rel_path)
                .map(|((_, key), val)| (key.as_str(), val.as_str()))
                .collect();

            if file_translations.is_empty() {
                continue;
            }

            let mut root = read_json(&path)?;
            let modified = if DATABASE_FILES.contains(&file_name) {
                inject_database_file(&mut root, &file_translations, shape_rtl)
            } else if file_name == "System.json" {
                inject_system_file(&mut root, &file_translations, shape_rtl)
            } else if file_name == "CommonEvents.json" {
                inject_common_events_file(&mut root, &file_translations, shape_rtl)
            } else if is_map_file(file_name) {
                inject_map_file(&mut root, &file_translations, shape_rtl)
            } else {
                false
            };

            if modified {
                write_json(&path, &root)?;
                modified_files.push(rel_path);
            }
        }

        Ok(modified_files)
    }
}

fn find_data_dir(game_dir: &Path) -> Result<PathBuf> {
    let mv_data = game_dir.join("www").join("data");
    if mv_data.is_dir() {
        return Ok(mv_data);
    }
    let mz_data = game_dir.join("data");
    if mz_data.is_dir() {
        return Ok(mz_data);
    }
    bail!(
        "Could not find RPG Maker MV/MZ data directory in '{}'",
        game_dir.display()
    );
}

fn collect_json_files(data_dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in WalkDir::new(data_dir)
        .min_depth(1)
        .max_depth(1)
        .sort_by_file_name()
    {
        let entry = entry.with_context(|| {
            format!("Failed to traverse directory '{}'", data_dir.display())
        })?;
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("json") {
            files.push(path.to_path_buf());
        }
    }
    Ok(files)
}

fn relative_slash_path(base: &Path, path: &Path) -> Result<String> {
    let rel = path.strip_prefix(base).with_context(|| {
        format!("Path '{}' is not inside '{}'", path.display(), base.display())
    })?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Ok(parts.join("/"))
}

fn read_json(path: &Path) -> Result<Value> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("Failed to read JSON file '{}'", path.display()))?;
    let trimmed = raw.trim_start_matches('\u{FEFF}');
    serde_json::from_str(trimmed)
        .with_context(|| format!("Failed to parse JSON file '{}'", path.display()))
}

fn write_json(path: &Path, value: &Value) -> Result<()> {
    let serialized = serde_json::to_string(value)
        .with_context(|| format!("Failed to serialize JSON for '{}'", path.display()))?;
    fs::write(path, serialized)
        .with_context(|| format!("Failed to write JSON file '{}'", path.display()))?;
    Ok(())
}

fn is_map_file(file_name: &str) -> bool {
    file_name
        .strip_prefix("Map")
        .and_then(|s| s.strip_suffix(".json"))
        .map(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .unwrap_or(false)
}

fn prepare_text(text: &str, shape_rtl: bool) -> String {
    if shape_rtl {
        shape_and_reverse_rtl(text)
    } else {
        text.to_string()
    }
}

fn push_if_non_empty(
    entries: &mut Vec<ExtractedEntry>,
    file_rel_path: &str,
    key: String,
    text: &str,
    context: Option<String>,
    speaker: Option<String>,
    kind: TextKind,
) {
    if text.trim().is_empty() {
        return;
    }
    entries.push(ExtractedEntry {
        file_rel_path: file_rel_path.to_string(),
        key,
        original_text: text.to_string(),
        context,
        speaker,
        kind,
    });
}

fn database_field_kind(file_name: &str, field: &str) -> TextKind {
    match (file_name, field) {
        ("Actors.json" | "Enemies.json", "name") => TextKind::Name,
        (_, "name" | "description") => TextKind::Item,
        (_, "profile") => TextKind::Ui,
        (_, "message1" | "message2" | "message3" | "message4") => TextKind::System,
        _ => TextKind::Ui,
    }
}

fn extract_database_file(
    file_rel_path: &str,
    file_name: &str,
    root: &Value,
    entries: &mut Vec<ExtractedEntry>,
) {
    let Some(items) = root.as_array() else {
        return;
    };
    let category = file_name.strip_suffix(".json").unwrap_or(file_name);

    for (idx, item) in items.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let entry_name = obj
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty());

        for &field in DATABASE_FIELDS {
            let Some(text) = obj.get(field).and_then(Value::as_str) else {
                continue;
            };
            let context = match entry_name {
                Some(name) if field != "name" => Some(format!("{category} #{idx} ({name})")),
                _ => Some(format!("{category} #{idx}")),
            };
            push_if_non_empty(
                entries,
                file_rel_path,
                format!("{idx}.{field}"),
                text,
                context,
                None,
                database_field_kind(file_name, field),
            );
        }
    }
}

fn inject_database_file(
    root: &mut Value,
    translations: &HashMap<&str, &str>,
    shape_rtl: bool,
) -> bool {
    let Some(items) = root.as_array_mut() else {
        return false;
    };

    let mut modified = false;
    for (idx, item) in items.iter_mut().enumerate() {
        let Some(obj) = item.as_object_mut() else {
            continue;
        };
        for &field in DATABASE_FIELDS {
            let key = format!("{idx}.{field}");
            if let Some(&translated) = translations.get(key.as_str()) {
                if let Some(slot) = obj.get_mut(field) {
                    if slot.is_string() {
                        *slot = Value::String(prepare_text(translated, shape_rtl));
                        modified = true;
                    }
                }
            }
        }
    }
    modified
}

fn extract_system_file(file_rel_path: &str, root: &Value, entries: &mut Vec<ExtractedEntry>) {
    let Some(obj) = root.as_object() else {
        return;
    };

    if let Some(title) = obj.get("gameTitle").and_then(Value::as_str) {
        push_if_non_empty(
            entries,
            file_rel_path,
            "gameTitle".to_string(),
            title,
            Some("System gameTitle".to_string()),
            None,
            TextKind::System,
        );
    }
    if let Some(currency) = obj.get("currencyUnit").and_then(Value::as_str) {
        push_if_non_empty(
            entries,
            file_rel_path,
            "currencyUnit".to_string(),
            currency,
            Some("System currencyUnit".to_string()),
            None,
            TextKind::Ui,
        );
    }

    let Some(terms) = obj.get("terms").and_then(Value::as_object) else {
        return;
    };
    for section in ["basic", "commands", "params"] {
        if let Some(arr) = terms.get(section).and_then(Value::as_array) {
            for (idx, val) in arr.iter().enumerate() {
                if let Some(text) = val.as_str() {
                    push_if_non_empty(
                        entries,
                        file_rel_path,
                        format!("terms.{section}.{idx}"),
                        text,
                        Some(format!("System terms.{section}[{idx}]")),
                        None,
                        TextKind::Ui,
                    );
                }
            }
        }
    }
    if let Some(messages) = terms.get("messages").and_then(Value::as_object) {
        for (msg_key, val) in messages {
            if let Some(text) = val.as_str() {
                push_if_non_empty(
                    entries,
                    file_rel_path,
                    format!("terms.messages.{msg_key}"),
                    text,
                    Some(format!("System terms.messages.{msg_key}")),
                    None,
                    TextKind::System,
                );
            }
        }
    }
}

fn inject_system_file(
    root: &mut Value,
    translations: &HashMap<&str, &str>,
    shape_rtl: bool,
) -> bool {
    let Some(obj) = root.as_object_mut() else {
        return false;
    };
    let mut modified = false;

    for field in ["gameTitle", "currencyUnit"] {
        if let Some(&translated) = translations.get(field) {
            if let Some(slot) = obj.get_mut(field) {
                if slot.is_string() {
                    *slot = Value::String(prepare_text(translated, shape_rtl));
                    modified = true;
                }
            }
        }
    }

    let Some(terms) = obj.get_mut("terms").and_then(Value::as_object_mut) else {
        return modified;
    };
    for section in ["basic", "commands", "params"] {
        if let Some(arr) = terms.get_mut(section).and_then(Value::as_array_mut) {
            for (idx, slot) in arr.iter_mut().enumerate() {
                if !slot.is_string() {
                    continue;
                }
                let key = format!("terms.{section}.{idx}");
                if let Some(&translated) = translations.get(key.as_str()) {
                    *slot = Value::String(prepare_text(translated, shape_rtl));
                    modified = true;
                }
            }
        }
    }
    if let Some(messages) = terms.get_mut("messages").and_then(Value::as_object_mut) {
        for (msg_key, slot) in messages.iter_mut() {
            if !slot.is_string() {
                continue;
            }
            let key = format!("terms.messages.{msg_key}");
            if let Some(&translated) = translations.get(key.as_str()) {
                *slot = Value::String(prepare_text(translated, shape_rtl));
                modified = true;
            }
        }
    }
    modified
}

fn extract_map_file(
    file_rel_path: &str,
    file_name: &str,
    root: &Value,
    entries: &mut Vec<ExtractedEntry>,
) {
    let Some(events) = root.get("events").and_then(Value::as_array) else {
        return;
    };
    let map_label = file_name.strip_suffix(".json").unwrap_or(file_name);

    for (ev_idx, event) in events.iter().enumerate() {
        let Some(ev_obj) = event.as_object() else {
            continue;
        };
        let ev_name = ev_obj
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty());
        let Some(pages) = ev_obj.get("pages").and_then(Value::as_array) else {
            continue;
        };
        for (page_idx, page) in pages.iter().enumerate() {
            let Some(list) = page.get("list").and_then(Value::as_array) else {
                continue;
            };
            let context_label = match ev_name {
                Some(name) => format!("{map_label} Event #{ev_idx} ({name}) Page {}", page_idx + 1),
                None => format!("{map_label} Event #{ev_idx} Page {}", page_idx + 1),
            };
            let prefix = format!("events.{ev_idx}.pages.{page_idx}.list");
            extract_command_list(file_rel_path, &prefix, &context_label, list, entries);
        }
    }
}

fn inject_map_file(
    root: &mut Value,
    translations: &HashMap<&str, &str>,
    shape_rtl: bool,
) -> bool {
    let Some(events) = root.get_mut("events").and_then(Value::as_array_mut) else {
        return false;
    };
    let mut modified = false;
    for (ev_idx, event) in events.iter_mut().enumerate() {
        let Some(ev_obj) = event.as_object_mut() else {
            continue;
        };
        let Some(pages) = ev_obj.get_mut("pages").and_then(Value::as_array_mut) else {
            continue;
        };
        for (page_idx, page) in pages.iter_mut().enumerate() {
            let Some(list) = page.get_mut("list").and_then(Value::as_array_mut) else {
                continue;
            };
            let prefix = format!("events.{ev_idx}.pages.{page_idx}.list");
            if inject_command_list(&prefix, list, translations, shape_rtl) {
                modified = true;
            }
        }
    }
    modified
}

fn extract_common_events_file(
    file_rel_path: &str,
    root: &Value,
    entries: &mut Vec<ExtractedEntry>,
) {
    let Some(common_events) = root.as_array() else {
        return;
    };
    for (ce_idx, ce) in common_events.iter().enumerate() {
        let Some(ce_obj) = ce.as_object() else {
            continue;
        };
        let ce_name = ce_obj
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty());
        let Some(list) = ce_obj.get("list").and_then(Value::as_array) else {
            continue;
        };
        let context_label = match ce_name {
            Some(name) => format!("CommonEvent #{ce_idx} ({name})"),
            None => format!("CommonEvent #{ce_idx}"),
        };
        let prefix = format!("common_events.{ce_idx}.list");
        extract_command_list(file_rel_path, &prefix, &context_label, list, entries);
    }
}

fn inject_common_events_file(
    root: &mut Value,
    translations: &HashMap<&str, &str>,
    shape_rtl: bool,
) -> bool {
    let Some(common_events) = root.as_array_mut() else {
        return false;
    };
    let mut modified = false;
    for (ce_idx, ce) in common_events.iter_mut().enumerate() {
        let Some(ce_obj) = ce.as_object_mut() else {
            continue;
        };
        let Some(list) = ce_obj.get_mut("list").and_then(Value::as_array_mut) else {
            continue;
        };
        let prefix = format!("common_events.{ce_idx}.list");
        if inject_command_list(&prefix, list, translations, shape_rtl) {
            modified = true;
        }
    }
    modified
}

fn extract_command_list(
    file_rel_path: &str,
    prefix: &str,
    context_label: &str,
    list: &[Value],
    entries: &mut Vec<ExtractedEntry>,
) {
    let mut current_speaker: Option<String> = None;
    for (cmd_idx, cmd) in list.iter().enumerate() {
        let Some(code) = cmd.get("code").and_then(Value::as_i64) else {
            current_speaker = None;
            continue;
        };
        let Some(params) = cmd.get("parameters").and_then(Value::as_array) else {
            current_speaker = None;
            continue;
        };
        match code {
            101 => {
                current_speaker = params
                    .get(4)
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_string);
                if let Some(speaker) = &current_speaker {
                    push_if_non_empty(
                        entries,
                        file_rel_path,
                        format!("{prefix}.{cmd_idx}.speaker"),
                        speaker,
                        Some(context_label.to_string()),
                        None,
                        TextKind::Name,
                    );
                }
            }
            401 => {
                if let Some(text) = params.first().and_then(Value::as_str) {
                    push_if_non_empty(
                        entries,
                        file_rel_path,
                        format!("{prefix}.{cmd_idx}.0"),
                        text,
                        Some(context_label.to_string()),
                        current_speaker.clone(),
                        TextKind::Dialogue,
                    );
                }
            }
            405 => {
                current_speaker = None;
                if let Some(text) = params.first().and_then(Value::as_str) {
                    push_if_non_empty(
                        entries,
                        file_rel_path,
                        format!("{prefix}.{cmd_idx}.0"),
                        text,
                        Some(context_label.to_string()),
                        None,
                        TextKind::Dialogue,
                    );
                }
            }
            102 => {
                current_speaker = None;
                if let Some(choices) = params.first().and_then(Value::as_array) {
                    for (choice_idx, choice_val) in choices.iter().enumerate() {
                        if let Some(choice_text) = choice_val.as_str() {
                            push_if_non_empty(
                                entries,
                                file_rel_path,
                                format!("{prefix}.{cmd_idx}.choices.{choice_idx}"),
                                choice_text,
                                Some(context_label.to_string()),
                                None,
                                TextKind::Choice,
                            );
                        }
                    }
                }
            }
            _ => {
                current_speaker = None;
            }
        }
    }
}

fn inject_command_list(
    prefix: &str,
    list: &mut [Value],
    translations: &HashMap<&str, &str>,
    shape_rtl: bool,
) -> bool {
    let mut modified = false;
    for (cmd_idx, cmd) in list.iter_mut().enumerate() {
        let Some(code) = cmd.get("code").and_then(Value::as_i64) else {
            continue;
        };
        let Some(params) = cmd.get_mut("parameters").and_then(Value::as_array_mut) else {
            continue;
        };
        match code {
            101 => {
                let key = format!("{prefix}.{cmd_idx}.speaker");
                if let Some(&translated) = translations.get(key.as_str()) {
                    if let Some(slot) = params.get_mut(4) {
                        if slot.is_string() {
                            *slot = Value::String(prepare_text(translated, shape_rtl));
                            modified = true;
                        }
                    }
                }
            }
            401 | 405 => {
                let key = format!("{prefix}.{cmd_idx}.0");
                if let Some(&translated) = translations.get(key.as_str()) {
                    if let Some(slot) = params.get_mut(0) {
                        if slot.is_string() {
                            *slot = Value::String(prepare_text(translated, shape_rtl));
                            modified = true;
                        }
                    }
                }
            }
            102 => {
                if let Some(choices) = params.get_mut(0).and_then(Value::as_array_mut) {
                    for (choice_idx, slot) in choices.iter_mut().enumerate() {
                        if !slot.is_string() {
                            continue;
                        }
                        let key = format!("{prefix}.{cmd_idx}.choices.{choice_idx}");
                        if let Some(&translated) = translations.get(key.as_str()) {
                            *slot = Value::String(prepare_text(translated, shape_rtl));
                            modified = true;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    modified
}
