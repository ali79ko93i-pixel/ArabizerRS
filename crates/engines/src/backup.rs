use anyhow::Result;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

pub fn file_sha256(path: &Path) -> Result<String> {
    let bytes = fs::read(path)?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(hex::encode(hasher.finalize()))
}

/// Copies a game file into `<backup_root>/<project_id>/<rel_path>` if not already backed up.
pub fn backup_file(
    game_dir: &Path,
    backup_root: &Path,
    project_id: i64,
    rel_path: &str,
) -> Result<(PathBuf, String)> {
    let src = game_dir.join(rel_path);
    let dst = backup_root.join(project_id.to_string()).join(rel_path);
    if !dst.exists() {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&src, &dst)?;
    }
    let sha = file_sha256(&dst)?;
    Ok((dst, sha))
}

/// Restores a backed-up file back into the game directory.
pub fn restore_file(game_dir: &Path, rel_path: &str, backup_abs_path: &Path) -> Result<()> {
    let dst = game_dir.join(rel_path);
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(backup_abs_path, &dst)?;
    Ok(())
}
