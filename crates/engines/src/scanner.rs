use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use arabizer_core::models::EngineId;
use regex::Regex;
use serde_json::Value;
use walkdir::WalkDir;

#[derive(Debug, Clone)]
pub struct DiscoveredGame {
    pub name: String,
    pub install_path: PathBuf,
    pub launcher: String,
    pub engine: EngineId,
}

pub fn scan_all_libraries() -> Vec<DiscoveredGame> {
    let mut games = Vec::new();
    let mut seen_paths = HashSet::new();

    let mut push_if_detected = |name: String, install_path: PathBuf, launcher: &str| {
        if !install_path.is_dir() {
            return;
        }
        let canonical = fs::canonicalize(&install_path).unwrap_or_else(|_| install_path.clone());
        if !seen_paths.insert(canonical) {
            return;
        }
        let engine = crate::detect_engine(&install_path);
        games.push(DiscoveredGame {
            name,
            install_path,
            launcher: launcher.to_string(),
            engine,
        });
    };

    for (name, path) in scan_steam() {
        push_if_detected(name, path, "Steam");
    }
    for (name, path) in scan_epic() {
        push_if_detected(name, path, "Epic Games");
    }
    for (name, path) in scan_gog() {
        push_if_detected(name, path, "GOG Galaxy");
    }
    for (name, path) in scan_xbox() {
        push_if_detected(name, path, "Xbox");
    }

    games.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    games
}

fn scan_steam() -> Vec<(String, PathBuf)> {
    let mut results = Vec::new();
    let mut library_paths = Vec::new();
    let mut seen_libs = HashSet::new();

    let path_re = Regex::new(r#""path"\s+"([^"]+)""#).expect("valid Steam library path regex");
    let name_re = Regex::new(r#""name"\s+"([^"]+)""#).expect("valid Steam app name regex");
    let installdir_re =
        Regex::new(r#""installdir"\s+"([^"]+)""#).expect("valid Steam installdir regex");

    let mut steam_roots = vec![
        PathBuf::from(r"C:\Program Files (x86)\Steam"),
        PathBuf::from(r"C:\Program Files\Steam"),
    ];
    if let Ok(pf86) = std::env::var("PROGRAMFILES(X86)") {
        steam_roots.push(PathBuf::from(pf86).join("Steam"));
    }
    if let Ok(pf) = std::env::var("PROGRAMFILES") {
        steam_roots.push(PathBuf::from(pf).join("Steam"));
    }

    for root in steam_roots {
        if !root.is_dir() {
            continue;
        }
        if seen_libs.insert(root.clone()) {
            library_paths.push(root.clone());
        }

        let vdf_candidates = [
            root.join("steamapps").join("libraryfolders.vdf"),
            root.join("config").join("libraryfolders.vdf"),
        ];

        for vdf_path in &vdf_candidates {
            if let Ok(content) = fs::read_to_string(vdf_path) {
                for cap in path_re.captures_iter(&content) {
                    let raw_path = cap[1].replace(r"\\", r"\");
                    let lib_path = PathBuf::from(raw_path);
                    if lib_path.is_dir() && seen_libs.insert(lib_path.clone()) {
                        library_paths.push(lib_path);
                    }
                }
            }
        }
    }

    for lib_path in library_paths {
        let steamapps = lib_path.join("steamapps");
        if !steamapps.is_dir() {
            continue;
        }

        for entry in WalkDir::new(&steamapps)
            .min_depth(1)
            .max_depth(1)
            .into_iter()
            .filter_map(Result::ok)
        {
            let path = entry.path();
            let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !file_name.starts_with("appmanifest_") || !file_name.ends_with(".acf") {
                continue;
            }
            let Ok(content) = fs::read_to_string(path) else {
                continue;
            };
            let name = name_re
                .captures(&content)
                .map(|c| c[1].to_string())
                .unwrap_or_default();
            let installdir = installdir_re
                .captures(&content)
                .map(|c| c[1].to_string())
                .unwrap_or_default();

            if name.is_empty() || installdir.is_empty() {
                continue;
            }
            let install_path = steamapps.join("common").join(installdir);
            if install_path.is_dir() {
                results.push((name, install_path));
            }
        }
    }

    results
}

fn scan_epic() -> Vec<(String, PathBuf)> {
    let mut results = Vec::new();
    let manifests_dir = Path::new(r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests");
    if !manifests_dir.is_dir() {
        return results;
    }

    for entry in WalkDir::new(manifests_dir)
        .min_depth(1)
        .max_depth(1)
        .into_iter()
        .filter_map(Result::ok)
    {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("item") {
            continue;
        }
        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<Value>(&content) else {
            continue;
        };
        if json
            .get("bIsIncompleteInstall")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let Some(name) = json.get("DisplayName").and_then(Value::as_str) else {
            continue;
        };
        let Some(install_loc) = json.get("InstallLocation").and_then(Value::as_str) else {
            continue;
        };
        let install_path = PathBuf::from(install_loc);
        if install_path.is_dir() {
            results.push((name.to_string(), install_path));
        }
    }

    results
}

fn scan_gog() -> Vec<(String, PathBuf)> {
    let mut results = Vec::new();
    let mut gog_roots = vec![
        PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games"),
        PathBuf::from(r"C:\Program Files\GOG Galaxy\Games"),
        PathBuf::from(r"C:\GOG Games"),
    ];
    if let Ok(pf86) = std::env::var("PROGRAMFILES(X86)") {
        gog_roots.push(PathBuf::from(pf86).join("GOG Galaxy").join("Games"));
    }
    if let Ok(pf) = std::env::var("PROGRAMFILES") {
        gog_roots.push(PathBuf::from(pf).join("GOG Galaxy").join("Games"));
    }

    let mut seen_roots = HashSet::new();
    for root in gog_roots {
        if !root.is_dir() || !seen_roots.insert(root.clone()) {
            continue;
        }
        for entry in WalkDir::new(&root)
            .min_depth(1)
            .max_depth(1)
            .into_iter()
            .filter_map(Result::ok)
        {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                results.push((name.to_string(), path.to_path_buf()));
            }
        }
    }

    results
}

fn scan_xbox() -> Vec<(String, PathBuf)> {
    let mut results = Vec::new();
    let xbox_root = Path::new(r"C:\XboxGames");
    if !xbox_root.is_dir() {
        return results;
    }

    for entry in WalkDir::new(xbox_root)
        .min_depth(1)
        .max_depth(1)
        .into_iter()
        .filter_map(Result::ok)
    {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if matches!(
            name.to_ascii_lowercase().as_str(),
            "gamesave" | "temp" | "cache" | "microsoftstore"
        ) {
            continue;
        }
        let content_dir = path.join("Content");
        let install_path = if content_dir.is_dir() {
            content_dir
        } else {
            path.to_path_buf()
        };
        results.push((name.to_string(), install_path));
    }

    results
}
