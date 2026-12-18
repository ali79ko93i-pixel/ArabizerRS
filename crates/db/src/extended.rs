use anyhow::{Context, Result};
use rusqlite::{params, params_from_iter, types::Value, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdaptiveCacheEntry {
    pub key: String,
    pub value: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModFolder {
    pub id: i64,
    pub project_id: i64,
    pub path: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModPatch {
    pub id: i64,
    pub mod_folder_id: i64,
    pub file_rel_path: String,
    pub sha256: String,
    pub applied_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearnedShape {
    pub id: i64,
    pub game_fingerprint: String,
    pub raw_char: String,
    pub shaped_char: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectStats {
    pub total: i64,
    pub translated: i64,
    pub flagged: i64,
    pub approved: i64,
    pub pending: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchEntry {
    pub source_id: i64,
    pub project_id: i64,
    pub key: Option<String>,
    pub original_text: String,
    pub context: Option<String>,
    pub translation_id: Option<i64>,
    pub translated_text: Option<String>,
    pub status: String,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchPage {
    pub items: Vec<SearchEntry>,
    pub total_matches: i64,
    pub offset: i64,
    pub limit: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportedTranslation {
    pub source_id: i64,
    pub key: Option<String>,
    pub original_text: String,
    pub context: Option<String>,
    pub translated_text: Option<String>,
    pub status: String,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectTranslationExport {
    pub project_id: i64,
    pub only_approved: bool,
    pub count: usize,
    pub entries: Vec<ExportedTranslation>,
}

/// Initializes the extended Miqbas-inspired schema tables and indexes idempotently.
pub fn init_extended_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS adaptive_cache (
            key        TEXT PRIMARY KEY,
            value      TEXT NOT NULL,
            updated_at TEXT NOT NULL DEFAULT (datetime('now'))
        );

        CREATE TABLE IF NOT EXISTS mod_folders (
            id         INTEGER PRIMARY KEY AUTOINCREMENT,
            project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            path       TEXT NOT NULL,
            enabled    INTEGER NOT NULL DEFAULT 1,
            UNIQUE(project_id, path)
        );

        CREATE TABLE IF NOT EXISTS mod_patches (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            mod_folder_id INTEGER NOT NULL REFERENCES mod_folders(id) ON DELETE CASCADE,
            file_rel_path TEXT NOT NULL,
            sha256        TEXT NOT NULL,
            applied_at    TEXT NOT NULL DEFAULT (datetime('now')),
            UNIQUE(mod_folder_id, file_rel_path)
        );

        CREATE TABLE IF NOT EXISTS learned_shapes (
            id               INTEGER PRIMARY KEY AUTOINCREMENT,
            game_fingerprint TEXT NOT NULL,
            raw_char         TEXT NOT NULL,
            shaped_char      TEXT NOT NULL,
            UNIQUE(game_fingerprint, raw_char)
        );

        CREATE INDEX IF NOT EXISTS idx_mod_folders_project ON mod_folders(project_id);
        CREATE INDEX IF NOT EXISTS idx_mod_patches_folder ON mod_patches(mod_folder_id);
        CREATE INDEX IF NOT EXISTS idx_learned_shapes_fingerprint ON learned_shapes(game_fingerprint);
        "#,
    )
    .context("failed to initialize extended schema")?;

    Ok(())
}

pub fn cache_get(conn: &Connection, key: &str) -> Result<Option<AdaptiveCacheEntry>> {
    conn.query_row(
        "SELECT key, value, updated_at FROM adaptive_cache WHERE key = ?1",
        params![key],
        |row| {
            Ok(AdaptiveCacheEntry {
                key: row.get(0)?,
                value: row.get(1)?,
                updated_at: row.get(2)?,
            })
        },
    )
    .optional()
    .with_context(|| format!("failed to read adaptive_cache entry for key '{key}'"))
}

pub fn cache_set(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        r#"
        INSERT INTO adaptive_cache (key, value, updated_at)
        VALUES (?1, ?2, datetime('now'))
        ON CONFLICT(key) DO UPDATE SET
            value = excluded.value,
            updated_at = datetime('now')
        "#,
        params![key, value],
    )
    .with_context(|| format!("failed to upsert adaptive_cache entry for key '{key}'"))?;

    Ok(())
}

pub fn upsert_mod_folder(conn: &Connection, project_id: i64, path: &str, enabled: bool) -> Result<i64> {
    conn.query_row(
        r#"
        INSERT INTO mod_folders (project_id, path, enabled)
        VALUES (?1, ?2, ?3)
        ON CONFLICT(project_id, path) DO UPDATE SET enabled = excluded.enabled
        RETURNING id
        "#,
        params![project_id, path, i64::from(enabled)],
        |row| row.get(0),
    )
    .with_context(|| format!("failed to upsert mod_folder '{path}' for project {project_id}"))
}

pub fn list_mod_folders(conn: &Connection, project_id: i64, only_enabled: bool) -> Result<Vec<ModFolder>> {
    let sql = if only_enabled {
        "SELECT id, project_id, path, enabled FROM mod_folders WHERE project_id = ?1 AND enabled != 0 ORDER BY id ASC"
    } else {
        "SELECT id, project_id, path, enabled FROM mod_folders WHERE project_id = ?1 ORDER BY id ASC"
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params![project_id], |row| {
        let enabled_int: i64 = row.get(3)?;
        Ok(ModFolder {
            id: row.get(0)?,
            project_id: row.get(1)?,
            path: row.get(2)?,
            enabled: enabled_int != 0,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn record_mod_patch(conn: &Connection, mod_folder_id: i64, file_rel_path: &str, sha256: &str) -> Result<i64> {
    conn.query_row(
        r#"
        INSERT INTO mod_patches (mod_folder_id, file_rel_path, sha256, applied_at)
        VALUES (?1, ?2, ?3, datetime('now'))
        ON CONFLICT(mod_folder_id, file_rel_path) DO UPDATE SET
            sha256 = excluded.sha256,
            applied_at = datetime('now')
        RETURNING id
        "#,
        params![mod_folder_id, file_rel_path, sha256],
        |row| row.get(0),
    )
    .with_context(|| format!("failed to record mod_patch '{file_rel_path}'"))
}

pub fn upsert_learned_shape(conn: &Connection, game_fingerprint: &str, raw_char: &str, shaped_char: &str) -> Result<i64> {
    conn.query_row(
        r#"
        INSERT INTO learned_shapes (game_fingerprint, raw_char, shaped_char)
        VALUES (?1, ?2, ?3)
        ON CONFLICT(game_fingerprint, raw_char) DO UPDATE SET shaped_char = excluded.shaped_char
        RETURNING id
        "#,
        params![game_fingerprint, raw_char, shaped_char],
        |row| row.get(0),
    )
    .with_context(|| format!("failed to upsert learned_shape '{raw_char}'"))
}

pub fn get_learned_shapes(conn: &Connection, game_fingerprint: &str) -> Result<Vec<LearnedShape>> {
    let mut stmt = conn.prepare(
        "SELECT id, game_fingerprint, raw_char, shaped_char FROM learned_shapes WHERE game_fingerprint = ?1 ORDER BY id ASC",
    )?;
    let rows = stmt.query_map(params![game_fingerprint], |row| {
        Ok(LearnedShape {
            id: row.get(0)?,
            game_fingerprint: row.get(1)?,
            raw_char: row.get(2)?,
            shaped_char: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn get_project_stats(conn: &Connection, project_id: i64) -> Result<ProjectStats> {
    conn.query_row(
        r#"
        SELECT
            COUNT(*) AS total,
            COALESCE(SUM(CASE
                WHEN t.id IS NOT NULL
                 AND TRIM(COALESCE(t.translated_text, '')) != ''
                 AND LOWER(COALESCE(t.status, '')) != 'pending'
                THEN 1 ELSE 0
            END), 0) AS translated,
            COALESCE(SUM(CASE
                WHEN LOWER(COALESCE(t.status, '')) = 'flagged'
                THEN 1 ELSE 0
            END), 0) AS flagged,
            COALESCE(SUM(CASE
                WHEN LOWER(COALESCE(t.status, '')) = 'approved'
                THEN 1 ELSE 0
            END), 0) AS approved,
            COALESCE(SUM(CASE
                WHEN t.id IS NULL
                  OR LOWER(COALESCE(t.status, 'pending')) = 'pending'
                  OR TRIM(COALESCE(t.translated_text, '')) = ''
                THEN 1 ELSE 0
            END), 0) AS pending
        FROM source_texts st
        LEFT JOIN translations t ON t.source_text_id = st.id
        WHERE st.project_id = ?1
        "#,
        params![project_id],
        |row| {
            Ok(ProjectStats {
                total: row.get(0)?,
                translated: row.get(1)?,
                flagged: row.get(2)?,
                approved: row.get(3)?,
                pending: row.get(4)?,
            })
        },
    )
    .with_context(|| format!("failed to compute project stats for project {project_id}"))
}

fn escape_like_pattern(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len() + 4);
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            _ => escaped.push(ch),
        }
    }
    escaped
}

pub fn search_entries(
    conn: &Connection,
    project_id: i64,
    query: Option<&str>,
    status_filter: Option<&str>,
    offset: i64,
    limit: i64,
) -> Result<SearchPage> {
    let safe_offset = offset.max(0);
    let safe_limit = limit.clamp(1, 1000);

    let mut conditions = vec!["st.project_id = ?".to_string()];
    let mut bind_values: Vec<Value> = vec![Value::Integer(project_id)];

    if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
        let pattern = format!("%{}%", escape_like_pattern(q));
        conditions.push(
            r#"(
                st.original_text LIKE ? ESCAPE '\'
                OR COALESCE(st.key, '') LIKE ? ESCAPE '\'
                OR COALESCE(st.context, '') LIKE ? ESCAPE '\'
                OR COALESCE(t.translated_text, '') LIKE ? ESCAPE '\'
            )"#
            .to_string(),
        );
        for _ in 0..4 {
            bind_values.push(Value::Text(pattern.clone()));
        }
    }

    if let Some(status) = status_filter.map(str::trim).filter(|s| !s.is_empty()) {
        if status.eq_ignore_ascii_case("pending") {
            conditions.push("(t.id IS NULL OR LOWER(COALESCE(t.status, 'pending')) = 'pending')".to_string());
        } else {
            conditions.push("LOWER(COALESCE(t.status, '')) = LOWER(?)".to_string());
            bind_values.push(Value::Text(status.to_string()));
        }
    }

    let where_clause = conditions.join(" AND ");
    let count_sql = format!(
        "SELECT COUNT(*) FROM source_texts st LEFT JOIN translations t ON t.source_text_id = st.id WHERE {where_clause}"
    );
    let total_matches: i64 = conn.query_row(&count_sql, params_from_iter(bind_values.iter()), |row| row.get(0))?;

    let mut page_binds = bind_values;
    page_binds.push(Value::Integer(safe_limit));
    page_binds.push(Value::Integer(safe_offset));

    let data_sql = format!(
        r#"
        SELECT st.id, st.project_id, st.key, st.original_text, st.context,
               t.id, t.translated_text, COALESCE(t.status, 'pending') AS status, t.updated_at
        FROM source_texts st
        LEFT JOIN translations t ON t.source_text_id = st.id
        WHERE {where_clause}
        ORDER BY st.id ASC
        LIMIT ? OFFSET ?
        "#
    );

    let mut stmt = conn.prepare(&data_sql)?;
    let rows = stmt.query_map(params_from_iter(page_binds.iter()), |row| {
        Ok(SearchEntry {
            source_id: row.get(0)?,
            project_id: row.get(1)?,
            key: row.get(2)?,
            original_text: row.get(3)?,
            context: row.get(4)?,
            translation_id: row.get(5)?,
            translated_text: row.get(6)?,
            status: row.get(7)?,
            updated_at: row.get(8)?,
        })
    })?;

    Ok(SearchPage {
        items: rows.collect::<std::result::Result<Vec<_>, _>>()?,
        total_matches,
        offset: safe_offset,
        limit: safe_limit,
    })
}

pub fn export_translations_json(
    conn: &Connection,
    project_id: i64,
    only_approved: bool,
    pretty: bool,
) -> Result<String> {
    let sql = if only_approved {
        r#"
        SELECT st.id, st.key, st.original_text, st.context, t.translated_text,
               COALESCE(t.status, 'pending') AS status, t.updated_at
        FROM source_texts st
        LEFT JOIN translations t ON t.source_text_id = st.id
        WHERE st.project_id = ?1 AND LOWER(COALESCE(t.status, '')) = 'approved'
        ORDER BY st.id ASC
        "#
    } else {
        r#"
        SELECT st.id, st.key, st.original_text, st.context, t.translated_text,
               COALESCE(t.status, 'pending') AS status, t.updated_at
        FROM source_texts st
        LEFT JOIN translations t ON t.source_text_id = st.id
        WHERE st.project_id = ?1
        ORDER BY st.id ASC
        "#
    };

    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params![project_id], |row| {
        Ok(ExportedTranslation {
            source_id: row.get(0)?,
            key: row.get(1)?,
            original_text: row.get(2)?,
            context: row.get(3)?,
            translated_text: row.get(4)?,
            status: row.get(5)?,
            updated_at: row.get(6)?,
        })
    })?;
    let entries = rows.collect::<std::result::Result<Vec<_>, _>>()?;

    let payload = ProjectTranslationExport {
        project_id,
        only_approved,
        count: entries.len(),
        entries,
    };

    if pretty {
        serde_json::to_string_pretty(&payload).context("failed to serialize export payload")
    } else {
        serde_json::to_string(&payload).context("failed to serialize export payload")
    }
}
