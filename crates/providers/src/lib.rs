pub mod dpapi;
pub mod openai;

use anyhow::{anyhow, Result};
use arabizer_core::models::GlossaryEntry;
use reqwest::Client;
use serde_json::json;

pub use dpapi::{protect_secret, unprotect_secret};
pub use openai::{chunk_batches, retry_with_backoff, translate_azure_openai, translate_openai_compat, RetryError};

pub struct TranslationRequest<'a> {
    pub text: &'a str,
    pub style_profile: &'a str,
    pub speaker: Option<&'a str>,
    pub context: Option<&'a str>,
    pub glossary: &'a [GlossaryEntry],
}

pub fn build_prompt(req: &TranslationRequest<'_>) -> String {
    let mut prompt = format!(
        "Translate the following video game string into natural Arabic (style: {}).\n\
         Preserve every placeholder like __TAG_0__ verbatim.\n\
         Output ONLY the translated Arabic text with no quotes or explanation.\n",
        req.style_profile
    );
    if let Some(sp) = req.speaker {
        prompt.push_str(&format!("Speaker (match Arabic gender): {sp}\n"));
    }
    if let Some(ctx) = req.context {
        prompt.push_str(&format!("Context: {ctx}\n"));
    }
    if !req.glossary.is_empty() {
        prompt.push_str("Locked glossary terms:\n");
        for g in req.glossary {
            prompt.push_str(&format!("- {} => {}\n", g.source_term, g.target_term));
        }
    }
    prompt.push_str("\nText:\n");
    prompt.push_str(req.text);
    prompt
}

/// Translates using a local Ollama instance (`http://localhost:11434/api/generate`).
pub async fn translate_ollama(
    client: &Client,
    base_url: &str,
    model: &str,
    req: &TranslationRequest<'_>,
) -> Result<String> {
    let url = format!("{}/api/generate", base_url.trim_end_matches('/'));
    let body = json!({
        "model": model,
        "prompt": build_prompt(req),
        "stream": false
    });
    let resp: serde_json::Value = client.post(&url).json(&body).send().await?.json().await?;
    resp.get("response")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .ok_or_else(|| anyhow!("Ollama returned unexpected JSON: {resp}"))
}

/// Translates using Google Gemini REST API.
pub async fn translate_gemini(
    client: &Client,
    api_key: &str,
    model: &str,
    req: &TranslationRequest<'_>,
) -> Result<String> {
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
    );
    let body = json!({
        "contents": [{ "parts": [{ "text": build_prompt(req) }] }]
    });
    let resp: serde_json::Value = client
        .post(&url)
        .header("x-goog-api-key", api_key.trim())
        .json(&body)
        .send()
        .await?
        .json()
        .await?;
    resp["candidates"][0]["content"]["parts"][0]["text"]
        .as_str()
        .map(|s| s.trim().to_string())
        .ok_or_else(|| anyhow!("Gemini returned unexpected JSON: {resp}"))
}
