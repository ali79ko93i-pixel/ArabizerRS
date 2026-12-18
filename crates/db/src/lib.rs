pub mod extended;

use anyhow::Result;
use arabizer_core::models::{EngineId, ExtractedEntry, GlossaryEntry, Project, TranslationStatus};
use arabizer_core::text_hash;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let db = Self { conn };
        db.init_schema()?;
        Ok(db)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS projects (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL,
                game_path TEXT NOT NULL UNIQUE,
                engine_id TEXT NOT NULL,
                fingerprint TEXT NOT NULL DEFAULT '',
                source_lang TEXT NOT NULL DEFAULT 'en',
                style_profile TEXT NOT NULL DEFAULT 'fusha',
                needs_arabic_shaping INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS source_texts (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                file_rel_path TEXT NOT NULL,
                key TEXT NOT NULL,
                original_text TEXT NOT NULL,
                context TEXT,
                speaker TEXT,
                kind TEXT NOT NULL DEFAULT 'dialogue',
                hash TEXT NOT NULL,
                UNIQUE(project_id, file_rel_path, key)
            );

            CREATE INDEX IF NOT EXISTS idx_source_texts_hash ON source_texts(hash);

            CREATE TABLE IF NOT EXISTS translations (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                source_text_id INTEGER NOT NULL UNIQUE REFERENCES source_texts(id) ON DELETE CASCADE,
                translated_text TEXT NOT NULL,
                provider TEXT NOT NULL,
                model TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'translated',
                reviewed_by_human INTEGER NOT NULL DEFAULT 0,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS glossary (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                project_id INTEGER REFERENCES projects(id) ON DELETE CASCADE,
                source_term TEXT NOT NULL,
                target_term TEXT NOT NULL,
                category TEXT NOT NULL DEFAULT 'term',
                locked INTEGER NOT NULL DEFAULT 1
            );

            CREATE TABLE IF NOT EXISTS translation_memory (
                hash TEXT PRIMARY KEY,
                source_text TEXT NOT NULL,
                target_text TEXT NOT NULL,
                style_profile TEXT NOT NULL DEFAULT 'fusha',
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS backups (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                file_rel_path TEXT NOT NULL,
                backup_abs_path TEXT NOT NULL,
                sha256 TEXT NOT NULL,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                UNIQUE(project_id, file_rel_path)
            );

            CREATE TABLE IF NOT EXISTS applied_patches (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
                file_rel_path TEXT NOT NULL,
                sha256 TEXT NOT NULL,
                applied_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );
            "#,
        )?;
        extended::init_extended_schema(&self.conn)?;
        Ok(())
    }

    pub fn upsert_project(
        &self,
        name: &str,
        game_path: &str,
        engine: EngineId,
        needs_arabic_shaping: bool,
    ) -> Result<i64> {
        self.conn.execute(
            r#"
            INSERT INTO projects (name, game_path, engine_id, needs_arabic_shaping)
            VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT(game_path) DO UPDATE SET
                name = excluded.name,
                engine_id = excluded.engine_id,
                needs_arabic_shaping = excluded.needs_arabic_shaping
            "#,
            params![name, game_path, engine.as_str(), needs_arabic_shaping as i32],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM projects WHERE game_path = ?1",
            params![game_path],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn get_project(&self, id: i64) -> Result<Option<Project>> {
        self.conn
            .query_row(
                "SELECT id, name, game_path, engine_id, fingerprint, source_lang, style_profile, needs_arabic_shaping FROM projects WHERE id = ?1",
                params![id],
                |r| {
                    let eng_s: String = r.get(3)?;
                    let shaping_i: i32 = r.get(7)?;
                    Ok(Project {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        game_path: r.get(2)?,
                        engine_id: EngineId::from_str_lossy(&eng_s),
                        fingerprint: r.get(4)?,
                        source_lang: r.get(5)?,
                        style_profile: r.get(6)?,
                        needs_arabic_shaping: shaping_i != 0,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn insert_extracted_entries(&mut self, project_id: i64, entries: &[ExtractedEntry]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut count = 0usize;
        {
            let mut stmt = tx.prepare(
                r#"
                INSERT INTO source_texts (project_id, file_rel_path, key, original_text, context, speaker, kind, hash)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                ON CONFLICT(project_id, file_rel_path, key) DO UPDATE SET
                    original_text = excluded.original_text,
                    context = excluded.context,
                    speaker = excluded.speaker,
                    kind = excluded.kind,
                    hash = excluded.hash
                "#,
            )?;
            for e in entries {
                let h = text_hash(&e.original_text);
                stmt.execute(params![
                    project_id,
                    e.file_rel_path,
                    e.key,
                    e.original_text,
                    e.context,
                    e.speaker,
                    e.kind.as_str(),
                    h
                ])?;
                count += 1;
            }
        }
        tx.commit()?;
        Ok(count)
    }

    pub fn list_untranslated(&self, project_id: i64, limit: usize) -> Result<Vec<(i64, String, Option<String>, Option<String>, String)>> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT s.id, s.original_text, s.context, s.speaker, s.hash
            FROM source_texts s
            LEFT JOIN translations t ON t.source_text_id = s.id
            WHERE s.project_id = ?1 AND t.id IS NULL
            ORDER BY s.id ASC
            LIMIT ?2
            "#,
        )?;
        let rows = stmt
            .query_map(params![project_id, limit as i64], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn list_translated_for_file(&self, project_id: i64) -> Result<Vec<(String, String, String)>> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT s.file_rel_path, s.key, t.translated_text
            FROM source_texts s
            INNER JOIN translations t ON t.source_text_id = s.id
            WHERE s.project_id = ?1
            ORDER BY s.file_rel_path, s.id
            "#,
        )?;
        let rows = stmt
            .query_map(params![project_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn lookup_tm(&self, hash: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT target_text FROM translation_memory WHERE hash = ?1",
                params![hash],
                |r| r.get(0),
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn save_translation(
        &self,
        source_text_id: i64,
        hash: &str,
        source_text: &str,
        translated_text: &str,
        provider: &str,
        model: &str,
        status: TranslationStatus,
        style_profile: &str,
    ) -> Result<()> {
        self.conn.execute(
            r#"
            INSERT INTO translations (source_text_id, translated_text, provider, model, status)
            VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(source_text_id) DO UPDATE SET
                translated_text = excluded.translated_text,
                provider = excluded.provider,
                model = excluded.model,
                status = excluded.status,
                updated_at = CURRENT_TIMESTAMP
            "#,
            params![source_text_id, translated_text, provider, model, status.as_str()],
        )?;
        if matches!(status, TranslationStatus::Translated | TranslationStatus::Approved) {
            self.conn.execute(
                r#"
                INSERT INTO translation_memory (hash, source_text, target_text, style_profile)
                VALUES (?1, ?2, ?3, ?4)
                ON CONFLICT(hash) DO UPDATE SET
                    target_text = excluded.target_text,
                    updated_at = CURRENT_TIMESTAMP
                "#,
                params![hash, source_text, translated_text, style_profile],
            )?;
        }
        Ok(())
    }

    pub fn list_glossary(&self, project_id: i64) -> Result<Vec<GlossaryEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, source_term, target_term, category, locked FROM glossary WHERE project_id IS NULL OR project_id = ?1",
        )?;
        let rows = stmt
            .query_map(params![project_id], |r| {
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

    pub fn record_backup(&self, project_id: i64, file_rel: &str, backup_abs: &str, sha256: &str) -> Result<()> {
        self.conn.execute(
            r#"
            INSERT INTO backups (project_id, file_rel_path, backup_abs_path, sha256)
            VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT(project_id, file_rel_path) DO NOTHING
            "#,
            params![project_id, file_rel, backup_abs, sha256],
        )?;
        Ok(())
    }

    pub fn list_backups(&self, project_id: i64) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT file_rel_path, backup_abs_path FROM backups WHERE project_id = ?1",
        )?;
        let rows = stmt
            .query_map(params![project_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn record_patch(&self, project_id: i64, file_rel: &str, sha256: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO applied_patches (project_id, file_rel_path, sha256) VALUES (?1, ?2, ?3)",
            params![project_id, file_rel, sha256],
        )?;
        Ok(())
    }
}
