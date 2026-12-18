pub mod arabic;
pub mod models;
pub mod qa;
pub mod tags;

use sha2::{Digest, Sha256};

/// Stable hash used to deduplicate identical source texts across files.
pub fn text_hash(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    hex::encode(hasher.finalize())
}
