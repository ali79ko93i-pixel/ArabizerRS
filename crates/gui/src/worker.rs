use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::thread::JoinHandle;

use anyhow::{anyhow, Context, Result};
use arabizer_core::models::{EngineId, GlossaryEntry, Project, TranslationStatus};
use arabizer_core::qa::check_translation;
use arabizer_core::tags::{protect_tags, restore_tags};
use arabizer_core::text_hash;
use arabizer_db::extended::{export_translations_json, get_project_stats, search_entries};
use arabizer_db::Database;
use arabizer_engines::backup::{backup_file, file_sha256, restore_file};
use arabizer_engines::scanner::scan_all_libraries;
use arabizer_engines::{detect_engine, get_engine};
use arabizer_providers::{
    translate_azure_openai, translate_gemini, translate_ollama, translate_openai_compat,
    unprotect_secret, TranslationRequest,
};
use reqwest::Client;
use rusqlite::params;

use crate::state::{AppSettings, WorkerEvent, WorkerTask};

struct BusyGuard<'a> {
    tx: &'a Sender<WorkerEvent>,
}

impl<'a> BusyGuard<'a> {
    fn new(tx: &'a Sender<WorkerEvent>, label: impl Into<String>) -> Self {
        let _ = tx.send(WorkerEvent::Busy(true, label.into()));
        Self { tx }
    }
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        let _ = self.tx.send(WorkerEvent::Busy(false, String::new()));
    }
}

pub fn spawn_worker(
    mut settings: AppSettings,
    rx: Receiver<WorkerTask>,
    tx: Sender<WorkerEvent>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut db = open_db_with_log(&settings.db_path, &tx);

        while let Ok(task) = rx.recv() {
            if let WorkerTask::UpdateSettings(new_settings) = task {
                let db_changed = new_settings.db_path != settings.db_path;
                settings = new_settings;
                if db_changed || db.is_none() {
                    db = open_db_with_log(&settings.db_path, &tx);
                } else {
                    let _ = tx.send(WorkerEvent::Log("Worker settings updated.".to_string()));
                }
                continue;
            }

            if matches!(task, WorkerTask::ScanGames) {
                let _guard = BusyGuard::new(&tx, "جارٍ مسح الألعاب المثبتة...");
                let games = scan_all_libraries();
                let _ = tx.send(WorkerEvent::GamesScanned(games));
                continue;
            }

            let Some(database) = db.as_mut() else {
                let _ = tx.send(WorkerEvent::Error(
                    "قاعدة البيانات غير مفتوحة. تحقق من المسار في الإعدادات.".to_string(),
                ));
                continue;
            };

            if let Err(err) = handle_db_task(database, &settings, &tx, task) {
                let _ = tx.send(WorkerEvent::Error(err.to_string()));
            }
        }
    })
}

fn open_db_with_log(path: &str, tx: &Sender<WorkerEvent>) -> Option<Database> {
    let p = Path::new(path);
    if let Some(parent) = p.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    match Database::open(p) {
        Ok(db) => {
            let _ = tx.send(WorkerEvent::Log(format!("Opened database: {path}")));
            Some(db)
        }
        Err(e) => {
            let _ = tx.send(WorkerEvent::Error(format!(
                "Failed to open database ({path}): {e}"
            )));
            None
        }
    }
}

fn handle_db_task(
    db: &mut Database,
    settings: &AppSettings,
    tx: &Sender<WorkerEvent>,
    task: WorkerTask,
) -> Result<()> {
    match task {
        WorkerTask::ScanGames | WorkerTask::UpdateSettings(_) => Ok(()),

        WorkerTask::LoadProjects => {
            let _guard = BusyGuard::new(tx, "جارٍ تحميل المشاريع...");
            let projects = query_all_projects(db)?;
            let first_id = projects.first().map(|p| p.id);
            let _ = tx.send(WorkerEvent::ProjectsLoaded(projects));
            if let Some(pid) = first_id {
                send_project_data(db, tx, pid)?;
            }
            Ok(())
        }

        WorkerTask::CreateOrExtract {
            game_dir,
            name,
            shape_rtl,
        } => {
            let _guard = BusyGuard::new(tx, "جارٍ استخراج نصوص اللعبة...");
            let game_path = PathBuf::from(game_dir.trim());
            if !game_path.exists() {
                return Err(anyhow!("المجلد غير موجود: {}", game_path.display()));
            }
            let engine_id = detect_engine(&game_path);
            let project_name = name
                .and_then(|n| {
                    let t = n.trim().to_string();
                    if t.is_empty() { None } else { Some(t) }
                })
                .unwrap_or_else(|| {
                    game_path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "Game".to_string())
                });

            let project_id = db.upsert_project(
                &project_name,
                &game_path.to_string_lossy(),
                engine_id,
                shape_rtl,
            )?;

            let engine = get_engine(engine_id)
                .ok_or_else(|| anyhow!("لا يوجد محرك داعم للنوع {:?}", engine_id))?;
            let entries = engine.extract(&game_path)?;
            let extracted_count = db.insert_extracted_entries(project_id, &entries)?;

            let projects = query_all_projects(db)?;
            let _ = tx.send(WorkerEvent::ProjectCreatedOrExtracted {
                project_id,
                projects,
                extracted_count,
            });
            send_project_data(db, tx, project_id)?;
            Ok(())
        }

        WorkerTask::LoadProjectData { project_id } => {
            let _guard = BusyGuard::new(tx, "جارٍ تحميل بيانات المشروع...");
            send_project_data(db, tx, project_id)
        }

        WorkerTask::SearchEntries {
            project_id,
            query,
            status,
            offset,
            limit,
        } => {
            let _guard = BusyGuard::new(tx, "جارٍ البحث في النصوص...");
            let q_opt = if query.trim().is_empty() {
                None
            } else {
                Some(query.trim())
            };
            let s_opt = if status.trim().is_empty() || status.trim() == "all" {
                None
            } else {
                Some(status.trim())
            };
            let page = search_entries(db.conn(), project_id, q_opt, s_opt, offset, limit)?;
            let _ = tx.send(WorkerEvent::EntriesSearched {
                total: page.total_matches,
                offset: page.offset,
                entries: page.items,
            });
            Ok(())
        }

        WorkerTask::SaveTranslation {
            project_id,
            source_text_id,
            original_text,
            translated_text,
            status,
            style_profile,
        } => {
            let _guard = BusyGuard::new(tx, "جارٍ حفظ الترجمة...");
            let hash = text_hash(&original_text);
            db.save_translation(
                source_text_id,
                &hash,
                &original_text,
                &translated_text,
                "manual",
                "human",
                status,
                &style_profile,
            )?;
            let _ = tx.send(WorkerEvent::TranslationSaved {
                source_text_id,
                translated_text,
                status,
            });
            let stats = get_project_stats(db.conn(), project_id)?;
            let glossary = db.list_glossary(project_id)?;
            let _ = tx.send(WorkerEvent::ProjectDataLoaded {
                project_id,
                stats,
                glossary,
            });
            Ok(())
        }

        WorkerTask::TranslatePending { project_id, limit } => {
            let _guard = BusyGuard::new(tx, "جارٍ ترجمة النصوص...");
            handle_translate_pending(db, settings, tx, project_id, limit)
        }

        WorkerTask::RunQa { project_id } => {
            let _guard = BusyGuard::new(tx, "جارٍ فحص الجودة...");
            let glossary = db.list_glossary(project_id)?;
            let mut stmt = db.conn().prepare(
                "SELECT st.id, st.original_text, t.translated_text
                 FROM source_texts st
                 INNER JOIN translations t ON t.source_text_id = st.id
                 WHERE st.project_id = ?1
                 ORDER BY st.id ASC",
            )?;
            let rows = stmt.query_map(params![project_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?;

            let mut report = Vec::new();
            for row in rows {
                let (sid, orig, trans) = row?;
                let protected = protect_tags(&orig);
                let issues = check_translation(&orig, &trans, &protected.tokens, &glossary);
                if !issues.is_empty() {
                    let details = issues
                        .iter()
                        .map(|i| i.to_string())
                        .collect::<Vec<_>>()
                        .join(" | ");
                    report.push(format!("#{sid}: {details}"));
                }
            }
            let _ = tx.send(WorkerEvent::QaCompleted { project_id, report });
            Ok(())
        }

        WorkerTask::ApplyPatch { project_id } => {
            let _guard = BusyGuard::new(tx, "جارٍ حقن التعريب في ملفات اللعبة...");
            let project = db
                .get_project(project_id)?
                .ok_or_else(|| anyhow!("المشروع #{project_id} غير موجود"))?;
            let game_dir = Path::new(&project.game_path);
            let backup_root = Path::new(&settings.backup_dir);
            let engine = get_engine(project.engine_id)
                .ok_or_else(|| anyhow!("لا يوجد محرك داعم للنوع {:?}", project.engine_id))?;

            let rows = db.list_translated_for_file(project_id)?;
            if rows.is_empty() {
                return Err(anyhow!("لا توجد نصوص مترجمة لحقنها في المشروع."));
            }

            let mut unique_files = HashSet::new();
            let mut translations: HashMap<(String, String), String> = HashMap::new();
            for (rel, key, text) in rows {
                unique_files.insert(rel.clone());
                translations.insert((rel, key), text);
            }

            for rel in &unique_files {
                let full_src = game_dir.join(rel);
                if full_src.exists() {
                    let (backup_abs, sha) = backup_file(game_dir, backup_root, project_id, rel)?;
                    db.record_backup(
                        project_id,
                        rel,
                        &backup_abs.to_string_lossy(),
                        &sha,
                    )?;
                }
            }

            let modified = engine.inject(game_dir, &translations, project.needs_arabic_shaping)?;
            for rel in &modified {
                let patched_path = game_dir.join(rel);
                let sha = if patched_path.exists() {
                    file_sha256(&patched_path).unwrap_or_default()
                } else {
                    String::new()
                };
                db.record_patch(project_id, rel, &sha)?;
            }

            let _ = tx.send(WorkerEvent::PatchApplied {
                project_id,
                files_patched: modified.len(),
            });
            Ok(())
        }

        WorkerTask::RestoreBackup { project_id } => {
            let _guard = BusyGuard::new(tx, "جارٍ استعادة الملفات الأصلية...");
            let project = db
                .get_project(project_id)?
                .ok_or_else(|| anyhow!("المشروع #{project_id} غير موجود"))?;
            let game_dir = Path::new(&project.game_path);
            let backups = db.list_backups(project_id)?;
            let mut restored = 0usize;
            for (rel, backup_abs) in backups {
                let bp = Path::new(&backup_abs);
                if bp.exists() {
                    restore_file(game_dir, &rel, bp)?;
                    restored += 1;
                }
            }
            let _ = tx.send(WorkerEvent::BackupRestored {
                project_id,
                files_restored: restored,
            });
            Ok(())
        }

        WorkerTask::ExportJson {
            project_id,
            out_path,
            only_approved,
        } => {
            let _guard = BusyGuard::new(tx, "جارٍ تصدير JSON...");
            let json = export_translations_json(db.conn(), project_id, only_approved, true)?;
            let count = serde_json::from_str::<serde_json::Value>(&json)
                .ok()
                .and_then(|v| v.get("count").and_then(|c| c.as_u64()))
                .unwrap_or(0) as usize;
            let p = Path::new(&out_path);
            if let Some(parent) = p.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent)?;
                }
            }
            fs::write(p, json)
                .with_context(|| format!("failed to write export file {}", p.display()))?;
            let _ = tx.send(WorkerEvent::JsonExported {
                project_id,
                out_path,
                count,
            });
            Ok(())
        }

        WorkerTask::SaveGlossaryTerm {
            project_id,
            source_term,
            target_term,
            category,
            locked,
        } => {
            let _guard = BusyGuard::new(tx, "جارٍ إضافة المصطلح...");
            let cat = if category.trim().is_empty() {
                "term"
            } else {
                category.trim()
            };
            db.conn().execute(
                "INSERT INTO glossary (project_id, source_term, target_term, category, locked)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    project_id,
                    source_term.trim(),
                    target_term.trim(),
                    cat,
                    locked as i32
                ],
            )?;
            let glossary = list_glossary_for_view(db, project_id)?;
            let _ = tx.send(WorkerEvent::GlossaryUpdated { glossary });
            Ok(())
        }

        WorkerTask::DeleteGlossaryTerm { id, project_id } => {
            let _guard = BusyGuard::new(tx, "جارٍ حذف المصطلح...");
            db.conn()
                .execute("DELETE FROM glossary WHERE id = ?1", params![id])?;
            let glossary = list_glossary_for_view(db, project_id)?;
            let _ = tx.send(WorkerEvent::GlossaryUpdated { glossary });
            Ok(())
        }
    }
}

fn handle_translate_pending(
    db: &mut Database,
    settings: &AppSettings,
    tx: &Sender<WorkerEvent>,
    project_id: i64,
    limit: usize,
) -> Result<()> {
    let project = db
        .get_project(project_id)?
        .ok_or_else(|| anyhow!("المشروع #{project_id} غير موجود"))?;
    let pending = db.list_untranslated(project_id, limit.max(1))?;
    if pending.is_empty() {
        let _ = tx.send(WorkerEvent::PendingTranslated {
            project_id,
            translated_count: 0,
            failed_count: 0,
        });
        return Ok(());
    }

    let glossary = db.list_glossary(project_id)?;
    let rt = tokio::runtime::Runtime::new()?;
    let client = Client::new();

    let api_key = match settings.provider.as_str() {
        "gemini" => resolve_api_key(&settings.encrypted_gemini_key, "GEMINI_API_KEY", tx)?,
        "openai" => resolve_api_key(&settings.encrypted_openai_key, "OPENAI_API_KEY", tx)?,
        "azure" => resolve_api_key(&settings.encrypted_azure_key, "AZURE_OPENAI_API_KEY", tx)?,
        _ => String::new(),
    };

    let mut translated_count = 0usize;
    let mut failed_count = 0usize;
    let mut first_error: Option<String> = None;
    let style = if settings.style_profile.trim().is_empty() {
        &project.style_profile
    } else {
        &settings.style_profile
    };

    for (source_id, orig_text, context, speaker, hash) in pending {
        if let Some(tm_hit) = db.lookup_tm(&hash)? {
            db.save_translation(
                source_id,
                &hash,
                &orig_text,
                &tm_hit,
                "tm",
                "memory",
                TranslationStatus::Translated,
                style,
            )?;
            translated_count += 1;
            continue;
        }

        let protected = protect_tags(&orig_text);
        let req = TranslationRequest {
            text: &protected.masked,
            style_profile: style,
            speaker: speaker.as_deref(),
            context: context.as_deref(),
            glossary: &glossary,
        };

        let result = match settings.provider.as_str() {
            "gemini" => rt.block_on(translate_gemini(&client, &api_key, &settings.model, &req)),
            "openai" => {
                let base = if settings.base_url.trim().is_empty() {
                    "https://api.openai.com/v1"
                } else {
                    settings.base_url.trim()
                };
                rt.block_on(translate_openai_compat(
                    &client,
                    base,
                    &api_key,
                    &settings.model,
                    &req,
                ))
            }
            "azure" => rt.block_on(translate_azure_openai(
                &client,
                settings.base_url.trim(),
                &settings.model,
                &settings.api_version,
                &api_key,
                &req,
            )),
            _ => {
                let base = if settings.base_url.trim().is_empty() {
                    "http://localhost:11434"
                } else {
                    settings.base_url.trim()
                };
                rt.block_on(translate_ollama(&client, base, &settings.model, &req))
            }
        };

        match result {
            Ok(raw_translated) => {
                let (restored, all_tags_ok) = restore_tags(&raw_translated, &protected.tokens);
                let issues = check_translation(&orig_text, &restored, &protected.tokens, &glossary);
                let status = if !all_tags_ok || !issues.is_empty() {
                    TranslationStatus::Flagged
                } else {
                    TranslationStatus::Translated
                };
                db.save_translation(
                    source_id,
                    &hash,
                    &orig_text,
                    &restored,
                    &settings.provider,
                    &settings.model,
                    status,
                    style,
                )?;
                translated_count += 1;
            }
            Err(e) => {
                failed_count += 1;
                let msg = format!("Translate #{source_id} failed: {e}");
                if first_error.is_none() {
                    first_error = Some(msg.clone());
                }
                let _ = tx.send(WorkerEvent::Log(msg));
            }
        }
    }

    let _ = tx.send(WorkerEvent::PendingTranslated {
        project_id,
        translated_count,
        failed_count,
    });
    if translated_count == 0 {
        if let Some(err_msg) = first_error {
            let _ = tx.send(WorkerEvent::Error(err_msg));
        }
    }
    send_project_data(db, tx, project_id)?;
    Ok(())
}

fn resolve_api_key(encrypted: &str, env_var: &str, tx: &Sender<WorkerEvent>) -> Result<String> {
    let trimmed = encrypted.trim();
    if !trimmed.is_empty() {
        match unprotect_secret(trimmed) {
            Ok(secret) if !secret.trim().is_empty() => return Ok(secret),
            Ok(_) => {}
            Err(e) => {
                let _ = tx.send(WorkerEvent::Log(format!(
                    "DPAPI decrypt failed ({e}); checking {env_var}."
                )));
            }
        }
    }
    std::env::var(env_var).map_err(|_| anyhow!("مفتاح API مفقود ({env_var})."))
}

fn query_all_projects(db: &Database) -> Result<Vec<Project>> {
    let mut stmt = db.conn().prepare(
        "SELECT id, name, game_path, engine_id, fingerprint, source_lang, style_profile, needs_arabic_shaping
         FROM projects
         ORDER BY id DESC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let eng: String = r.get(3)?;
            let shape: i32 = r.get(7)?;
            Ok(Project {
                id: r.get(0)?,
                name: r.get(1)?,
                game_path: r.get(2)?,
                engine_id: EngineId::from_str_lossy(&eng),
                fingerprint: r.get(4)?,
                source_lang: r.get(5)?,
                style_profile: r.get(6)?,
                needs_arabic_shaping: shape != 0,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn list_glossary_for_view(db: &Database, project_id: Option<i64>) -> Result<Vec<GlossaryEntry>> {
    if let Some(pid) = project_id {
        return db.list_glossary(pid);
    }
    let mut stmt = db.conn().prepare(
        "SELECT id, project_id, source_term, target_term, category, locked
         FROM glossary
         ORDER BY id DESC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let locked_i: i32 = r.get(5)?;
            Ok(GlossaryEntry {
                id: r.get(0)?,
                project_id: r.get(1)?,
                source_term: r.get(2)?,
                target_term: r.get(3)?,
                category: r.get(4)?,
                locked: locked_i != 0,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn send_project_data(db: &Database, tx: &Sender<WorkerEvent>, project_id: i64) -> Result<()> {
    let stats = get_project_stats(db.conn(), project_id)?;
    let glossary = db.list_glossary(project_id)?;
    let _ = tx.send(WorkerEvent::ProjectDataLoaded {
        project_id,
        stats,
        glossary,
    });
    Ok(())
}
