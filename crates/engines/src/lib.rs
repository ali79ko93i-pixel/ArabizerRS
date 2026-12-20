pub mod backup;
pub mod generic;
pub mod paradox;
pub mod renpy;
pub mod rpgmaker;
pub mod unity;
pub mod scanner;
pub mod unreal;

use anyhow::Result;
use arabizer_core::models::{EngineId, ExtractedEntry};
use std::collections::HashMap;
use std::path::Path;
use walkdir::WalkDir;

pub trait GameEngine: Send + Sync {
    fn id(&self) -> EngineId;
    fn extract(&self, game_dir: &Path) -> Result<Vec<ExtractedEntry>>;
    fn inject(
        &self,
        game_dir: &Path,
        translations: &HashMap<(String, String), String>,
        shape_rtl: bool,
    ) -> Result<Vec<String>>;
}

/// Scans a game folder and detects its underlying engine.
pub fn detect_engine(game_dir: &Path) -> EngineId {
    if !game_dir.is_dir() {
        return EngineId::Generic;
    }

    let mut has_unity = false;
    let mut has_unreal = false;
    let mut has_renpy = false;
    let mut has_rpgmaker = false;
    let mut has_paradox = false;

    for entry in WalkDir::new(game_dir).max_depth(4).into_iter().filter_map(|e| e.ok()) {
        let p = entry.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
        let s = p.to_string_lossy().to_lowercase();

        if name == "gameassembly.dll"
            || name == "unityplayer.dll"
            || s.contains("_data/managed")
            || s.contains("_data\\managed")
        {
            has_unity = true;
        }
        if (name.ends_with(".pak") && (s.contains("content/paks") || s.contains("content\\paks")))
            || name.ends_with(".uproject")
            || name.ends_with(".locres")
        {
            has_unreal = true;
        }
        if name.ends_with(".rpy") && (s.contains("/game/") || s.contains("\\game\\")) {
            has_renpy = true;
        }
        if (name == "actors.json" || name == "map001.json") && s.contains("data") {
            has_rpgmaker = true;
        }
        if name.ends_with("_l_english.yml") {
            has_paradox = true;
        }
    }

    if has_paradox {
        EngineId::Paradox
    } else if has_rpgmaker {
        EngineId::RpgMaker
    } else if has_renpy {
        EngineId::RenPy
    } else if has_unreal {
        EngineId::Unreal
    } else if has_unity {
        EngineId::Unity
    } else {
        EngineId::Generic
    }
}

pub fn get_engine(id: EngineId) -> Option<Box<dyn GameEngine>> {
    match id {
        EngineId::Paradox => Some(Box::new(paradox::ParadoxEngine)),
        EngineId::RpgMaker => Some(Box::new(rpgmaker::RpgMakerEngine)),
        EngineId::RenPy => Some(Box::new(renpy::RenPyEngine::new())),
        EngineId::Unreal => Some(Box::new(unreal::UnrealEngine::new())),
        EngineId::Generic => Some(Box::new(generic::GenericEngine::new())),
        EngineId::Unity => Some(Box::new(unity::UnityEngine::new())),
    }
}
