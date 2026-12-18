use anyhow::{anyhow, Result};
use arabizer_core::arabic::shape_and_reverse_rtl;
use arabizer_core::models::TranslationStatus;
use arabizer_core::qa::{check_translation, wrap_arabic_lines};
use arabizer_core::tags::{protect_tags, restore_tags};
use arabizer_db::{extended, Database};
use arabizer_engines::{backup, detect_engine, get_engine, scanner};
use arabizer_providers::{
    protect_secret, translate_azure_openai, translate_gemini, translate_ollama,
    translate_openai_compat, TranslationRequest,
};
use clap::{Parser, Subcommand};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    name = "arabizer-rs",
    version,
    about = "ArabizerRS v1.0 — Clean-room Rust game localization tool (inspired by Miqbas)"
)]
struct Cli {
    /// Path to SQLite database
    #[arg(long, default_value = "arabizer.db")]
    db: PathBuf,

    /// Path to backups directory
    #[arg(long, default_value = "backups")]
    backup_dir: PathBuf,

    #[command(subcommand)]
    cmd: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Scan installed Windows games across Steam, Epic, GOG, and Xbox
    Scan,
    /// Detect the engine of a game directory
    Detect { game_dir: PathBuf },
    /// Create/update project and extract supported texts into SQLite
    Extract {
        game_dir: PathBuf,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        shape_rtl: bool,
    },
    /// Translate untranslated strings using ollama, gemini, openai, or azure
    Translate {
        project_id: i64,
        #[arg(long, default_value = "ollama")]
        provider: String,
        #[arg(long, default_value = "qwen2.5:7b")]
        model: String,
        #[arg(long, default_value = "http://localhost:11434")]
        base_url: String,
        #[arg(long, default_value = "2024-08-01-preview")]
        api_version: String,
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Show translation progress stats for a project
    Stats { project_id: i64 },
    /// Search extracted entries and translations with pagination
    Search {
        project_id: i64,
        query: Option<String>,
        #[arg(long)]
        status: Option<String>,
        #[arg(long, default_value_t = 0)]
        offset: i64,
        #[arg(long, default_value_t = 25)]
        limit: i64,
    },
    /// Export project translations to a JSON file
    Export {
        project_id: i64,
        out_path: PathBuf,
        #[arg(long)]
        only_approved: bool,
    },
    /// Run Arabic localization QA checks across translated strings
    Qa { project_id: i64 },
    /// Encrypt an API key with Windows DPAPI (hex output)
    ProtectKey { secret: String },
    /// Backup original files and inject translations into the game directory
    Apply { project_id: i64 },
    /// Restore original backed-up files for a project
    Restore { project_id: i64 },
    /// Test pure-Rust Arabic shaping and RTL visual reorder
    Shape {
        text: String,
        #[arg(long)]
        wrap: Option<usize>,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.cmd {
        Commands::Scan => {
            let games = scanner::scan_all_libraries();
            if games.is_empty() {
                println!("No installed games discovered.");
            } else {
                println!("Discovered {} game(s):", games.len());
                for g in games {
                    println!(
                        "  [{}] {} ({}) -> {}",
                        g.launcher,
                        g.name,
                        g.engine.as_str(),
                        g.install_path.display()
                    );
                }
            }
        }
        Commands::Detect { game_dir } => {
            let eng = detect_engine(&game_dir);
            println!("Detected engine: {:?}", eng);
        }
        Commands::Shape { text, wrap } => {
            let prepared = match wrap {
                Some(max_chars) => wrap_arabic_lines(&text, max_chars),
                None => text,
            };
            println!("{}", shape_and_reverse_rtl(&prepared));
        }
        Commands::ProtectKey { secret } => {
            let blob = protect_secret(&secret)?;
            println!("{blob}");
        }
        Commands::Extract {
            game_dir,
            name,
            shape_rtl,
        } => {
            let mut db = Database::open(&cli.db)?;
            let eng_id = detect_engine(&game_dir);
            let proj_name = name.unwrap_or_else(|| {
                game_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Game")
                    .to_string()
            });
            let project_id = db.upsert_project(
                &proj_name,
                &game_dir.to_string_lossy(),
                eng_id,
                shape_rtl,
            )?;
            println!("Project #{project_id} ({proj_name}) -> engine: {}", eng_id.as_str());

            let engine = get_engine(eng_id)
                .ok_or_else(|| anyhow!("Engine '{}' not available", eng_id.as_str()))?;
            let entries = engine.extract(&game_dir)?;
            let saved = db.insert_extracted_entries(project_id, &entries)?;
            println!("Extracted & saved {saved} entries into {}", cli.db.display());
        }
        Commands::Translate {
            project_id,
            provider,
            model,
            base_url,
            api_version,
            limit,
        } => {
            let db = Database::open(&cli.db)?;
            let project = db
                .get_project(project_id)?
                .ok_or_else(|| anyhow!("Project #{project_id} not found"))?;
            let glossary = db.list_glossary(project_id)?;
            let pending = db.list_untranslated(project_id, limit.unwrap_or(50))?;
            let client = reqwest::Client::new();

            let gemini_key = std::env::var("GEMINI_API_KEY").unwrap_or_default();
            let openai_key = std::env::var("OPENAI_API_KEY").unwrap_or_default();
            let azure_key = std::env::var("AZURE_OPENAI_API_KEY").unwrap_or_default();

            for (id, orig, ctx, speaker, hash) in pending {
                if let Some(tm_hit) = db.lookup_tm(&hash)? {
                    db.save_translation(
                        id,
                        &hash,
                        &orig,
                        &tm_hit,
                        "tm",
                        "cache",
                        TranslationStatus::Translated,
                        &project.style_profile,
                    )?;
                    continue;
                }

                let protected = protect_tags(&orig);
                let req = TranslationRequest {
                    text: &protected.masked,
                    style_profile: &project.style_profile,
                    speaker: speaker.as_deref(),
                    context: ctx.as_deref(),
                    glossary: &glossary,
                };

                let raw_tr = match provider.as_str() {
                    "ollama" => translate_ollama(&client, &base_url, &model, &req).await?,
                    "gemini" => {
                        if gemini_key.is_empty() {
                            return Err(anyhow!("Set GEMINI_API_KEY env var for Gemini provider"));
                        }
                        translate_gemini(&client, &gemini_key, &model, &req).await?
                    }
                    "openai" => {
                        let endpoint = if base_url == "http://localhost:11434" {
                            "https://api.openai.com/v1"
                        } else {
                            base_url.as_str()
                        };
                        translate_openai_compat(&client, endpoint, &openai_key, &model, &req)
                            .await?
                    }
                    "azure" => {
                        if azure_key.is_empty() {
                            return Err(anyhow!(
                                "Set AZURE_OPENAI_API_KEY env var for Azure OpenAI provider"
                            ));
                        }
                        translate_azure_openai(
                            &client,
                            &base_url,
                            &model,
                            &api_version,
                            &azure_key,
                            &req,
                        )
                        .await?
                    }
                    other => return Err(anyhow!("Unsupported provider: {other}")),
                };

                let (restored, ok) = restore_tags(&raw_tr, &protected.tokens);
                let qa_issues = check_translation(&orig, &restored, &protected.tokens, &glossary);
                let status = if ok && qa_issues.is_empty() {
                    TranslationStatus::Translated
                } else {
                    TranslationStatus::Flagged
                };
                db.save_translation(
                    id,
                    &hash,
                    &orig,
                    &restored,
                    &provider,
                    &model,
                    status,
                    &project.style_profile,
                )?;
                println!("[{:?}] #{id} -> {restored}", status);
            }
        }
        Commands::Stats { project_id } => {
            let db = Database::open(&cli.db)?;
            let s = extended::get_project_stats(db.conn(), project_id)?;
            println!(
                "Project #{project_id}: total={}, translated={}, approved={}, flagged={}, pending={}",
                s.total, s.translated, s.approved, s.flagged, s.pending
            );
        }
        Commands::Search {
            project_id,
            query,
            status,
            offset,
            limit,
        } => {
            let db = Database::open(&cli.db)?;
            let page = extended::search_entries(
                db.conn(),
                project_id,
                query.as_deref(),
                status.as_deref(),
                offset,
                limit,
            )?;
            println!(
                "Showing {} of {} matches (offset={}):",
                page.items.len(),
                page.total_matches,
                page.offset
            );
            for item in page.items {
                println!(
                    "  #{} [{}] {} => {}",
                    item.source_id,
                    item.status,
                    item.original_text,
                    item.translated_text.unwrap_or_default()
                );
            }
        }
        Commands::Export {
            project_id,
            out_path,
            only_approved,
        } => {
            let db = Database::open(&cli.db)?;
            let json = extended::export_translations_json(db.conn(), project_id, only_approved, true)?;
            std::fs::write(&out_path, json)?;
            println!("Exported translations for project #{project_id} to {}", out_path.display());
        }
        Commands::Qa { project_id } => {
            let db = Database::open(&cli.db)?;
            let glossary = db.list_glossary(project_id)?;
            let page = extended::search_entries(db.conn(), project_id, None, None, 0, 1000)?;
            let mut flagged_count = 0usize;
            for item in page.items {
                let Some(tr) = item.translated_text else {
                    continue;
                };
                let protected = protect_tags(&item.original_text);
                let issues = check_translation(&item.original_text, &tr, &protected.tokens, &glossary);
                if !issues.is_empty() {
                    flagged_count += 1;
                    println!("  #{} ({} issue(s)):", item.source_id, issues.len());
                    for issue in issues {
                        println!("    - {issue}");
                    }
                }
            }
            println!("QA finished: {flagged_count} entry/entries with issues.");
        }
        Commands::Apply { project_id } => {
            let db = Database::open(&cli.db)?;
            let project = db
                .get_project(project_id)?
                .ok_or_else(|| anyhow!("Project #{project_id} not found"))?;
            let engine = get_engine(project.engine_id)
                .ok_or_else(|| anyhow!("Engine '{}' not implemented", project.engine_id.as_str()))?;
            let game_dir = Path::new(&project.game_path);

            let rows = db.list_translated_for_file(project_id)?;
            let mut map = HashMap::new();
            let mut files = std::collections::HashSet::new();
            for (rel, key, tr) in rows {
                files.insert(rel.clone());
                map.insert((rel, key), tr);
            }

            for rel in &files {
                let (bpath, sha) = backup::backup_file(game_dir, &cli.backup_dir, project_id, rel)?;
                db.record_backup(project_id, rel, &bpath.to_string_lossy(), &sha)?;
            }

            let touched = engine.inject(game_dir, &map, project.needs_arabic_shaping)?;
            for rel in &touched {
                let sha = backup::file_sha256(&game_dir.join(rel))?;
                db.record_patch(project_id, rel, &sha)?;
            }
            println!("Applied translations to {} file(s).", touched.len());
        }
        Commands::Restore { project_id } => {
            let db = Database::open(&cli.db)?;
            let project = db
                .get_project(project_id)?
                .ok_or_else(|| anyhow!("Project #{project_id} not found"))?;
            let game_dir = Path::new(&project.game_path);
            let backups = db.list_backups(project_id)?;
            for (rel, bpath) in &backups {
                backup::restore_file(game_dir, rel, Path::new(bpath))?;
            }
            println!("Restored {} backed-up file(s).", backups.len());
        }
    }

    Ok(())
}
