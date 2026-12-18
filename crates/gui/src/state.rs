use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use arabizer_core::models::{GlossaryEntry, Project, TranslationStatus};
use arabizer_db::extended::{ProjectStats, SearchEntry};
use arabizer_engines::scanner::DiscoveredGame;
use arabizer_overlay::OverlayConfig;
use serde::{Deserialize, Serialize};

const MAX_LOG_ENTRIES: usize = 500;
const DEFAULT_EDITOR_LIMIT: i64 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppTab {
    #[default]
    Home,
    Projects,
    Editor,
    Glossary,
    Providers,
    Overlay,
    Settings,
}

impl AppTab {
    pub const ALL: [AppTab; 7] = [
        AppTab::Home,
        AppTab::Projects,
        AppTab::Editor,
        AppTab::Glossary,
        AppTab::Providers,
        AppTab::Overlay,
        AppTab::Settings,
    ];

    pub fn label_ar(self) -> &'static str {
        match self {
            AppTab::Home => "الرئيسية",
            AppTab::Projects => "المشاريع",
            AppTab::Editor => "المحرر",
            AppTab::Glossary => "القاموس",
            AppTab::Providers => "المزودون",
            AppTab::Overlay => "التراكب",
            AppTab::Settings => "الإعدادات",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub db_path: String,
    pub backup_dir: String,
    pub provider: String,
    pub model: String,
    pub base_url: String,
    pub api_version: String,
    pub style_profile: String,
    pub shape_rtl: bool,
    pub batch_limit: usize,
    pub encrypted_gemini_key: String,
    pub encrypted_openai_key: String,
    pub encrypted_azure_key: String,
    pub overlay: OverlayConfig,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            db_path: "data/arabizer.db".to_string(),
            backup_dir: "data/backups".to_string(),
            provider: "ollama".to_string(),
            model: "qwen2.5:14b".to_string(),
            base_url: "http://localhost:11434".to_string(),
            api_version: "2024-10-21".to_string(),
            style_profile: "fusha".to_string(),
            shape_rtl: true,
            batch_limit: 25,
            encrypted_gemini_key: String::new(),
            encrypted_openai_key: String::new(),
            encrypted_azure_key: String::new(),
            overlay: OverlayConfig::default(),
        }
    }
}

impl AppSettings {
    pub fn settings_path() -> PathBuf {
        if let Ok(custom) = std::env::var("ARABIZER_SETTINGS_PATH") {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        PathBuf::from("data/settings.json")
    }

    pub fn load_or_default() -> Self {
        let path = Self::settings_path();
        Self::load_from_path(&path).unwrap_or_default()
    }

    pub fn load_from_path(path: &Path) -> Result<Self> {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read settings from {}", path.display()))?;
        let parsed = serde_json::from_str::<Self>(&raw)
            .with_context(|| format!("failed to parse settings JSON at {}", path.display()))?;
        Ok(parsed)
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::settings_path();
        self.save_to_path(&path)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).with_context(|| {
                    format!("failed to create settings directory {}", parent.display())
                })?;
            }
        }
        let json =
            serde_json::to_string_pretty(self).context("failed to serialize settings to JSON")?;
        fs::write(path, json)
            .with_context(|| format!("failed to write settings to {}", path.display()))?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub enum WorkerTask {
    LoadProjects,
    UpdateSettings(AppSettings),
    ScanGames,
    CreateOrExtract {
        game_dir: String,
        name: Option<String>,
        shape_rtl: bool,
    },
    LoadProjectData {
        project_id: i64,
    },
    SearchEntries {
        project_id: i64,
        query: String,
        status: String,
        offset: i64,
        limit: i64,
    },
    SaveTranslation {
        project_id: i64,
        source_text_id: i64,
        original_text: String,
        translated_text: String,
        status: TranslationStatus,
        style_profile: String,
    },
    TranslatePending {
        project_id: i64,
        limit: usize,
    },
    RunQa {
        project_id: i64,
    },
    ApplyPatch {
        project_id: i64,
    },
    RestoreBackup {
        project_id: i64,
    },
    ExportJson {
        project_id: i64,
        out_path: String,
        only_approved: bool,
    },
    SaveGlossaryTerm {
        project_id: Option<i64>,
        source_term: String,
        target_term: String,
        category: String,
        locked: bool,
    },
    DeleteGlossaryTerm {
        id: i64,
        project_id: Option<i64>,
    },
}

#[derive(Debug, Clone)]
pub enum WorkerEvent {
    GamesScanned(Vec<DiscoveredGame>),
    ProjectsLoaded(Vec<Project>),
    ProjectCreatedOrExtracted {
        project_id: i64,
        projects: Vec<Project>,
        extracted_count: usize,
    },
    ProjectDataLoaded {
        project_id: i64,
        stats: ProjectStats,
        glossary: Vec<GlossaryEntry>,
    },
    EntriesSearched {
        total: i64,
        offset: i64,
        entries: Vec<SearchEntry>,
    },
    TranslationSaved {
        source_text_id: i64,
        translated_text: String,
        status: TranslationStatus,
    },
    PendingTranslated {
        project_id: i64,
        translated_count: usize,
        failed_count: usize,
    },
    QaCompleted {
        project_id: i64,
        report: Vec<String>,
    },
    PatchApplied {
        project_id: i64,
        files_patched: usize,
    },
    BackupRestored {
        project_id: i64,
        files_restored: usize,
    },
    JsonExported {
        project_id: i64,
        out_path: String,
        count: usize,
    },
    GlossaryUpdated {
        glossary: Vec<GlossaryEntry>,
    },
    Log(String),
    Error(String),
    Busy(bool, String),
}

#[derive(Debug, Clone)]
pub struct AppState {
    pub active_tab: AppTab,
    pub projects: Vec<Project>,
    pub selected_project_id: Option<i64>,
    pub stats: ProjectStats,
    pub discovered_games: Vec<DiscoveredGame>,
    pub scan_filter: String,

    pub editor_entries: Vec<SearchEntry>,
    pub editor_total: i64,
    pub editor_query: String,
    pub editor_status: String,
    pub editor_offset: i64,
    pub editor_limit: i64,
    pub editor_drafts: HashMap<i64, String>,

    pub glossary: Vec<GlossaryEntry>,
    pub glossary_filter: String,
    pub qa_report: Vec<String>,
    pub logs: Vec<String>,
    pub last_error: Option<String>,
    pub last_notice: Option<String>,

    pub busy: bool,
    pub busy_label: String,
    pub settings: AppSettings,

    // Home / Projects transient inputs
    pub manual_game_path: String,
    pub manual_game_name: String,
    pub export_path: String,
    pub export_only_approved: bool,

    // Glossary form inputs
    pub new_glossary_source: String,
    pub new_glossary_target: String,
    pub new_glossary_category: String,
    pub new_glossary_locked: bool,
    pub new_glossary_global: bool,

    // Providers transient inputs
    pub api_key_input: String,

    // Overlay string path buffers (synced with settings.overlay.*_path)
    pub overlay_ocr_path: String,
    pub overlay_mt_path: String,

    // Settings RTL tester
    pub shaper_test_input: String,
    pub shaper_wrap_width: usize,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new(AppSettings::load_or_default())
    }
}

impl AppState {
    pub fn new(settings: AppSettings) -> Self {
        let overlay_ocr_path = settings.overlay.ocr_model_path.to_string_lossy().to_string();
        let overlay_mt_path = settings.overlay.mt_model_path.to_string_lossy().to_string();
        Self {
            active_tab: AppTab::Home,
            projects: Vec::new(),
            selected_project_id: None,
            stats: ProjectStats::default(),
            discovered_games: Vec::new(),
            scan_filter: String::new(),

            editor_entries: Vec::new(),
            editor_total: 0,
            editor_query: String::new(),
            editor_status: String::new(),
            editor_offset: 0,
            editor_limit: DEFAULT_EDITOR_LIMIT,
            editor_drafts: HashMap::new(),

            glossary: Vec::new(),
            glossary_filter: String::new(),
            qa_report: Vec::new(),
            logs: Vec::new(),
            last_error: None,
            last_notice: None,

            busy: false,
            busy_label: String::new(),
            settings,

            manual_game_path: String::new(),
            manual_game_name: String::new(),
            export_path: "data/translations_export.json".to_string(),
            export_only_approved: false,

            new_glossary_source: String::new(),
            new_glossary_target: String::new(),
            new_glossary_category: "term".to_string(),
            new_glossary_locked: true,
            new_glossary_global: false,

            api_key_input: String::new(),

            overlay_ocr_path,
            overlay_mt_path,

            shaper_test_input: "مرحبا بك في عالم المغامرة!".to_string(),
            shaper_wrap_width: 42,
        }
    }

    pub fn push_log(&mut self, msg: impl Into<String>) {
        let entry = msg.into();
        if entry.is_empty() {
            return;
        }
        self.logs.push(entry);
        if self.logs.len() > MAX_LOG_ENTRIES {
            let excess = self.logs.len() - MAX_LOG_ENTRIES;
            self.logs.drain(0..excess);
        }
    }

    pub fn clear_glossary_form(&mut self) {
        self.new_glossary_source.clear();
        self.new_glossary_target.clear();
        self.new_glossary_category = "term".to_string();
        self.new_glossary_locked = true;
    }

    pub fn apply_event(&mut self, event: WorkerEvent) {
        match event {
            WorkerEvent::GamesScanned(games) => {
                let count = games.len();
                self.discovered_games = games;
                self.last_notice = Some(format!("تم العثور على {count} لعبة."));
                self.push_log(format!("Scanned games: discovered {count} game(s)."));
            }
            WorkerEvent::ProjectsLoaded(projects) => {
                if self.selected_project_id.is_none() {
                    if let Some(first) = projects.first() {
                        self.selected_project_id = Some(first.id);
                    }
                }
                self.projects = projects;
            }
            WorkerEvent::ProjectCreatedOrExtracted {
                project_id,
                projects,
                extracted_count,
            } => {
                self.projects = projects;
                self.selected_project_id = Some(project_id);
                self.editor_offset = 0;
                self.editor_drafts.clear();
                self.qa_report.clear();
                self.manual_game_path.clear();
                self.manual_game_name.clear();
                self.last_notice = Some(format!(
                    "المشروع #{project_id} جاهز ({extracted_count} نص)."
                ));
                self.push_log(format!(
                    "Project #{project_id} ready ({extracted_count} string(s) extracted)."
                ));
            }
            WorkerEvent::ProjectDataLoaded {
                project_id,
                stats,
                glossary,
            } => {
                self.selected_project_id = Some(project_id);
                self.stats = stats;
                self.glossary = glossary;
                self.last_error = None;
            }
            WorkerEvent::EntriesSearched {
                total,
                offset,
                entries,
            } => {
                self.editor_total = total;
                self.editor_offset = offset;
                self.editor_entries = entries;
            }
            WorkerEvent::TranslationSaved {
                source_text_id,
                translated_text,
                status,
            } => {
                self.editor_drafts.insert(source_text_id, translated_text.clone());
                if let Some(entry) = self
                    .editor_entries
                    .iter_mut()
                    .find(|e| e.source_id == source_text_id)
                {
                    entry.translated_text = Some(translated_text);
                    entry.status = status.as_str().to_string();
                }
                self.last_notice = Some(format!("تم حفظ الترجمة للنص #{source_text_id}."));
                self.push_log(format!(
                    "Saved translation for entry #{source_text_id} ({}).",
                    status.as_str()
                ));
            }
            WorkerEvent::PendingTranslated {
                project_id,
                translated_count,
                failed_count,
            } => {
                self.last_notice = Some(format!(
                    "تمت ترجمة {translated_count} نص (أخطاء: {failed_count})."
                ));
                self.push_log(format!(
                    "Batch translation for project #{project_id}: {translated_count} translated, {failed_count} failed."
                ));
            }
            WorkerEvent::QaCompleted { project_id, report } => {
                let issue_count = report.len();
                self.qa_report = report;
                self.last_notice = Some(format!("اكتمل فحص الجودة: {issue_count} ملاحظة."));
                self.push_log(format!(
                    "QA completed for project #{project_id}: {issue_count} issue(s)."
                ));
            }
            WorkerEvent::PatchApplied {
                project_id,
                files_patched,
            } => {
                self.last_notice = Some(format!("تم حقن التعريب في {files_patched} ملف."));
                self.push_log(format!(
                    "Applied patch for project #{project_id}: {files_patched} file(s)."
                ));
            }
            WorkerEvent::BackupRestored {
                project_id,
                files_restored,
            } => {
                self.last_notice = Some(format!("تمت استعادة {files_restored} ملف أصلي."));
                self.push_log(format!(
                    "Restored backup for project #{project_id}: {files_restored} file(s)."
                ));
            }
            WorkerEvent::JsonExported {
                project_id,
                out_path,
                count,
            } => {
                self.last_notice = Some(format!("تم تصدير {count} نص إلى {out_path}."));
                self.push_log(format!(
                    "Exported {count} entries from project #{project_id} to {out_path}."
                ));
            }
            WorkerEvent::GlossaryUpdated { glossary } => {
                self.glossary = glossary;
                self.clear_glossary_form();
                self.last_notice = Some("تم تحديث القاموس.".to_string());
                self.push_log("Glossary updated.");
            }
            WorkerEvent::Log(msg) => {
                self.push_log(msg);
            }
            WorkerEvent::Error(err) => {
                self.last_error = Some(err.clone());
                self.push_log(format!("ERROR: {err}"));
            }
            WorkerEvent::Busy(busy, label) => {
                self.busy = busy;
                self.busy_label = if busy { label } else { String::new() };
            }
        }
    }
}
