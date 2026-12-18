use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineId {
    Unity,
    Unreal,
    RenPy,
    RpgMaker,
    Paradox,
    Generic,
}

impl EngineId {
    pub fn as_str(&self) -> &'static str {
        match self {
            EngineId::Unity => "unity",
            EngineId::Unreal => "unreal",
            EngineId::RenPy => "renpy",
            EngineId::RpgMaker => "rpgmaker",
            EngineId::Paradox => "paradox",
            EngineId::Generic => "generic",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "unity" => EngineId::Unity,
            "unreal" => EngineId::Unreal,
            "renpy" => EngineId::RenPy,
            "rpgmaker" => EngineId::RpgMaker,
            "paradox" => EngineId::Paradox,
            _ => EngineId::Generic,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextKind {
    Dialogue,
    Choice,
    Ui,
    Item,
    Name,
    System,
}

impl TextKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            TextKind::Dialogue => "dialogue",
            TextKind::Choice => "choice",
            TextKind::Ui => "ui",
            TextKind::Item => "item",
            TextKind::Name => "name",
            TextKind::System => "system",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranslationStatus {
    Pending,
    Translated,
    Flagged,
    Approved,
}

impl TranslationStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            TranslationStatus::Pending => "pending",
            TranslationStatus::Translated => "translated",
            TranslationStatus::Flagged => "flagged",
            TranslationStatus::Approved => "approved",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub game_path: String,
    pub engine_id: EngineId,
    pub fingerprint: String,
    pub source_lang: String,
    pub style_profile: String,
    pub needs_arabic_shaping: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceText {
    pub id: i64,
    pub project_id: i64,
    pub file_rel_path: String,
    pub key: String,
    pub original_text: String,
    pub context: Option<String>,
    pub speaker: Option<String>,
    pub kind: TextKind,
    pub hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Translation {
    pub id: i64,
    pub source_text_id: i64,
    pub translated_text: String,
    pub provider: String,
    pub model: String,
    pub status: TranslationStatus,
    pub reviewed_by_human: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlossaryEntry {
    pub id: i64,
    pub project_id: Option<i64>,
    pub source_term: String,
    pub target_term: String,
    pub category: String,
    pub locked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractedEntry {
    pub file_rel_path: String,
    pub key: String,
    pub original_text: String,
    pub context: Option<String>,
    pub speaker: Option<String>,
    pub kind: TextKind,
}
