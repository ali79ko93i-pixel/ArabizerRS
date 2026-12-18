use std::future::Future;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use reqwest::header::RETRY_AFTER;
use reqwest::{Client, RequestBuilder, StatusCode};
use serde_json::{json, Value};
use tokio::time::sleep;

use crate::{build_prompt, TranslationRequest};

const DEFAULT_MAX_RETRIES: usize = 3;
const DEFAULT_BASE_DELAY: Duration = Duration::from_millis(500);
const DEFAULT_MAX_DELAY: Duration = Duration::from_secs(16);
const MAX_RETRY_AFTER: Duration = Duration::from_secs(60);

/// Outcome of an operation executed by [`retry_with_backoff`].
pub enum RetryError {
    /// Transient failure that may succeed if retried.
    Retryable {
        err: anyhow::Error,
        retry_after: Option<Duration>,
    },
    /// Permanent failure that should not be retried.
    Fatal(anyhow::Error),
}

/// Executes an async operation with exponential backoff on transient failures.
pub async fn retry_with_backoff<T, F, Fut>(
    max_retries: usize,
    base_delay: Duration,
    mut op: F,
) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = std::result::Result<T, RetryError>>,
{
    let mut attempt = 0usize;
    loop {
        match op().await {
            Ok(value) => return Ok(value),
            Err(RetryError::Fatal(err)) => return Err(err),
            Err(RetryError::Retryable { err, retry_after }) => {
                if attempt >= max_retries {
                    return Err(err.context(format!(
                        "operation failed after {} attempt(s)",
                        attempt + 1
                    )));
                }

                let exp_delay = exponential_delay(base_delay, attempt);
                let delay = retry_after
                    .map(|d| d.min(MAX_RETRY_AFTER))
                    .unwrap_or(exp_delay);

                sleep(delay).await;
                attempt += 1;
            }
        }
    }
}

/// Translates a [`TranslationRequest`] using OpenAI or any OpenAI-compatible
/// chat completions endpoint (vLLM, LM Studio, DeepSeek, Groq, etc.).
pub async fn translate_openai_compat(
    client: &Client,
    base_url: &str,
    api_key: &str,
    model: &str,
    req: &TranslationRequest<'_>,
) -> Result<String> {
    let base = base_url.trim_end_matches('/');
    if base.is_empty() {
        bail!("OpenAI-compatible base_url must not be empty");
    }
    if model.trim().is_empty() {
        bail!("OpenAI-compatible model must not be empty");
    }

    let url = format!("{base}/chat/completions");
    let prompt = build_prompt(req);
    let payload = json!({
        "model": model,
        "messages": [
            {
                "role": "user",
                "content": prompt
            }
        ]
    });

    send_chat_completion(client, || {
        let mut builder = client.post(&url).json(&payload);
        if !api_key.trim().is_empty() {
            builder = builder.bearer_auth(api_key);
        }
        builder
    })
    .await
}

/// Translates a [`TranslationRequest`] using an Azure OpenAI deployment.
pub async fn translate_azure_openai(
    client: &Client,
    endpoint: &str,
    deployment: &str,
    api_version: &str,
    api_key: &str,
    req: &TranslationRequest<'_>,
) -> Result<String> {
    let base = endpoint.trim_end_matches('/');
    if base.is_empty() {
        bail!("Azure OpenAI endpoint must not be empty");
    }
    if deployment.trim().is_empty() {
        bail!("Azure OpenAI deployment must not be empty");
    }
    if api_version.trim().is_empty() {
        bail!("Azure OpenAI api_version must not be empty");
    }
    if api_key.trim().is_empty() {
        bail!("Azure OpenAI api_key must not be empty");
    }

    let url = format!(
        "{base}/openai/deployments/{deployment}/chat/completions?api-version={api_version}"
    );
    let prompt = build_prompt(req);
    let payload = json!({
        "messages": [
            {
                "role": "user",
                "content": prompt
            }
        ]
    });

    send_chat_completion(client, || {
        client.post(&url).header("api-key", api_key).json(&payload)
    })
    .await
}

/// Splits `items` into contiguous slices of at most `batch_size` elements.
pub fn chunk_batches<T>(items: &[T], batch_size: usize) -> Vec<&[T]> {
    if items.is_empty() {
        return Vec::new();
    }
    items.chunks(batch_size.max(1)).collect()
}

async fn send_chat_completion<F>(_client: &Client, mut make_request: F) -> Result<String>
where
    F: FnMut() -> RequestBuilder,
{
    retry_with_backoff(DEFAULT_MAX_RETRIES, DEFAULT_BASE_DELAY, || {
        let request = make_request();
        async move {
            let response = request.send().await.map_err(|err| {
                let is_transient =
                    err.is_timeout() || err.is_connect() || err.is_request() || err.is_body();
                let wrapped = anyhow!(err).context("failed to send chat completion request");
                if is_transient {
                    RetryError::Retryable {
                        err: wrapped,
                        retry_after: None,
                    }
                } else {
                    RetryError::Fatal(wrapped)
                }
            })?;

            let status = response.status();
            let retry_after = parse_retry_after(response.headers().get(RETRY_AFTER));
            let body_text = response
                .text()
                .await
                .context("failed to read response body")
                .map_err(|err| RetryError::Retryable { err, retry_after })?;

            if !status.is_success() {
                let err = anyhow!("HTTP {status}: {body_text}");
                return if is_retryable_status(status) {
                    Err(RetryError::Retryable { err, retry_after })
                } else {
                    Err(RetryError::Fatal(err))
                };
            }

            let parsed: Value = serde_json::from_str(&body_text)
                .context("failed to parse chat completion JSON response")
                .map_err(RetryError::Fatal)?;

            extract_chat_completion_content(&parsed).map_err(RetryError::Fatal)
        }
    })
    .await
}

fn extract_chat_completion_content(value: &Value) -> Result<String> {
    let content = value
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|choice| choice.get("message"))
        .and_then(|msg| msg.get("content"))
        .and_then(|c| c.as_str())
        .ok_or_else(|| anyhow!("missing choices[0].message.content in response: {value}"))?;

    if content.is_empty() {
        bail!("chat completion returned empty content");
    }

    Ok(content.to_string())
}

fn is_retryable_status(status: StatusCode) -> bool {
    status == StatusCode::TOO_MANY_REQUESTS
        || status == StatusCode::REQUEST_TIMEOUT
        || status.is_server_error()
}

fn parse_retry_after(header: Option<&reqwest::header::HeaderValue>) -> Option<Duration> {
    let secs = header?.to_str().ok()?.trim().parse::<u64>().ok()?;
    Some(Duration::from_secs(secs))
}

fn exponential_delay(base_delay: Duration, attempt: usize) -> Duration {
    let shift = u32::try_from(attempt).unwrap_or(u32::MAX).min(16);
    let factor = 1u32.checked_shl(shift).unwrap_or(u32::MAX);
    base_delay.saturating_mul(factor).min(DEFAULT_MAX_DELAY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn chunk_batches_splits_evenly_and_with_remainder() {
        let items = [1, 2, 3, 4, 5];
        assert_eq!(chunk_batches(&items, 2), vec![&[1, 2][..], &[3, 4][..], &[5][..]]);
        assert_eq!(chunk_batches(&items, 10), vec![&[1, 2, 3, 4, 5][..]]);
    }

    #[test]
    fn extract_content_reads_valid_payload() {
        let payload = json!({
            "choices": [{ "message": { "role": "assistant", "content": "مرحبا بالعالم" } }]
        });
        assert_eq!(extract_chat_completion_content(&payload).unwrap(), "مرحبا بالعالم");
    }

    #[tokio::test]
    async fn retry_with_backoff_retries_transient_then_succeeds() {
        let attempts = AtomicUsize::new(0);
        let result = retry_with_backoff(3, Duration::from_millis(1), || {
            let n = attempts.fetch_add(1, Ordering::SeqCst);
            async move {
                if n < 2 {
                    Err(RetryError::Retryable {
                        err: anyhow!("temporary"),
                        retry_after: None,
                    })
                } else {
                    Ok("ok")
                }
            }
        })
        .await
        .unwrap();

        assert_eq!(result, "ok");
        assert_eq!(attempts.load(Ordering::SeqCst), 3);
    }
}
