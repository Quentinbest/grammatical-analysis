use std::future::Future;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

use futures_util::StreamExt;
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::domain::types::{AnalysisStreamEvent, ProviderConfig};

use super::anthropic::AnthropicProvider;
use super::ollama::OllamaProvider;
use super::openai_compat::OpenAiCompatProvider;
use super::schema::StructuredOutputSpec;

/// Cooperative, cloneable cancellation token for interrupting in-flight LLM streams.
#[derive(Debug, Clone, Default)]
pub struct CancellationToken {
    inner: Arc<CancellationInner>,
}

#[derive(Debug, Default)]
struct CancellationInner {
    cancelled: AtomicBool,
    notify: Notify,
}

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        if !self.inner.cancelled.swap(true, Ordering::Release) {
            self.inner.notify.notify_waiters();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::Acquire)
    }

    pub async fn cancelled(&self) {
        let notified = self.inner.notify.notified();
        if self.is_cancelled() {
            return;
        }
        notified.await;
    }
}

/// Prompt payload and execution controls passed to any `LlmProvider`.
#[derive(Debug, Clone)]
pub struct AnalysisPromptRequest {
    pub system_prompt: String,
    pub user_prompt: String,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    pub reasoning_effort: Option<String>,
    pub structured_output: Option<StructuredOutputSpec>,
    pub timeout: Duration,
    pub cancel: CancellationToken,
}

impl AnalysisPromptRequest {
    pub fn new(system_prompt: impl Into<String>, user_prompt: impl Into<String>) -> Self {
        Self {
            system_prompt: system_prompt.into(),
            user_prompt: user_prompt.into(),
            temperature: Some(0.2),
            max_tokens: None,
            reasoning_effort: None,
            structured_output: None,
            timeout: Duration::from_secs(60),
            cancel: CancellationToken::new(),
        }
    }
}

/// Structured error categories emitted by local and cloud LLM providers.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    #[error("unauthorized (HTTP {status}): {message}")]
    Unauthorized { status: u16, message: String },

    #[error("rate limited (HTTP {status}): {message}")]
    RateLimited { status: u16, message: String },

    #[error("request timed out after {timeout_ms}ms")]
    Timeout { timeout_ms: u64 },

    #[error("request cancelled")]
    Cancelled,

    #[error("network error: {message}")]
    Network { message: String },

    #[error("protocol error: {message}")]
    Protocol { message: String },
}

impl ProviderError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unauthorized { .. } => "unauthorized",
            Self::RateLimited { .. } => "rate-limited",
            Self::Timeout { .. } => "timeout",
            Self::Cancelled => "cancelled",
            Self::Network { .. } => "network",
            Self::Protocol { .. } => "protocol",
        }
    }

    pub fn to_failed_event(&self) -> AnalysisStreamEvent {
        AnalysisStreamEvent::Failed {
            code: self.code().to_string(),
            message: self.to_string(),
        }
    }
}

/// Unified streaming interface implemented by all local and cloud LLM providers.
pub trait LlmProvider: Send + Sync {
    fn stream_analysis(
        &self,
        request: AnalysisPromptRequest,
        on_event: impl Fn(AnalysisStreamEvent) + Send + Sync,
    ) -> impl Future<Output = Result<(), ProviderError>> + Send;
}

/// Equal-status provider dispatcher covering Ollama, OpenAI-compatible, and Anthropic.
#[derive(Debug, Clone)]
pub enum ProviderClient {
    Ollama(OllamaProvider),
    OpenaiCompatible(OpenAiCompatProvider),
    Anthropic(AnthropicProvider),
}

impl LlmProvider for ProviderClient {
    fn stream_analysis(
        &self,
        request: AnalysisPromptRequest,
        on_event: impl Fn(AnalysisStreamEvent) + Send + Sync,
    ) -> impl Future<Output = Result<(), ProviderError>> + Send {
        async move {
            match self {
                Self::Ollama(provider) => provider.stream_analysis(request, on_event).await,
                Self::OpenaiCompatible(provider) => provider.stream_analysis(request, on_event).await,
                Self::Anthropic(provider) => provider.stream_analysis(request, on_event).await,
            }
        }
    }
}

/// Validate that a provider base URL uses `http` or `https` and includes a non-empty host.
pub fn validate_provider_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("provider base URL cannot be empty".to_string());
    }
    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|err| format!("invalid provider base URL: {err}"))?;
    match parsed.scheme() {
        "http" | "https" => {}
        scheme => {
            return Err(format!(
                "unsupported provider URL scheme '{scheme}': expected http or https"
            ));
        }
    }
    if parsed.host_str().is_none_or(|host| host.is_empty()) {
        return Err("provider base URL must include a host".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim().to_ascii_lowercase();
    let unbracketed = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(&trimmed);
    let normalized = unbracketed.strip_suffix('.').unwrap_or(unbracketed);
    if normalized.is_empty() || normalized.starts_with('.') || normalized.ends_with('.') {
        return false;
    }
    if normalized == "localhost" {
        return true;
    }
    if let Some(prefix) = normalized.strip_suffix(".localhost") {
        return !prefix.is_empty() && !prefix.starts_with('.') && !prefix.ends_with('.');
    }
    if let Ok(ip) = normalized.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => v4.is_loopback(),
            std::net::IpAddr::V6(v6) => {
                v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
            }
        };
    }
    false
}

/// Returns true only for `http://` URLs pointing at a non-loopback host
/// (excluding `localhost`, `*.localhost`, `127.0.0.0/8`, `::1`, and IPv4-mapped loopback).
pub fn is_insecure_remote_http_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Ok(parsed) = reqwest::Url::parse(trimmed) else {
        return false;
    };
    if parsed.scheme() != "http" {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if host.trim().is_empty() {
        return false;
    }
    !is_loopback_host(host)
}

/// Construct an equal-status `ProviderClient` from a `ProviderConfig` and optional resolved API key.
pub fn create_provider(
    config: &ProviderConfig,
    api_key: Option<String>,
) -> Result<ProviderClient, ProviderError> {
    let client = build_http_client()?;
    create_provider_with_client(client, config, api_key)
}

pub fn create_provider_with_client(
    client: reqwest::Client,
    config: &ProviderConfig,
    api_key: Option<String>,
) -> Result<ProviderClient, ProviderError> {
    let raw_base_url = match config {
        ProviderConfig::Ollama { base_url, .. }
        | ProviderConfig::OpenaiCompatible { base_url, .. }
        | ProviderConfig::Anthropic { base_url, .. } => base_url,
    };
    let validated_base_url = validate_provider_base_url(raw_base_url)
        .map_err(|message| ProviderError::Protocol { message })?;

    let normalized_key = api_key.and_then(|k| {
        let trimmed = k.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    });

    match config {
        ProviderConfig::Ollama { model, .. } => Ok(ProviderClient::Ollama(OllamaProvider::new(
            client,
            validated_base_url,
            model.clone(),
        ))),
        ProviderConfig::OpenaiCompatible { model, .. } => Ok(ProviderClient::OpenaiCompatible(
            OpenAiCompatProvider::new(client, validated_base_url, model.clone(), normalized_key),
        )),
        ProviderConfig::Anthropic { model, .. } => Ok(ProviderClient::Anthropic(
            AnthropicProvider::new(client, validated_base_url, model.clone(), normalized_key),
        )),
    }
}

pub fn build_http_client() -> Result<reqwest::Client, ProviderError> {
    reqwest::Client::builder()
        .no_proxy()
        .tcp_nodelay(true)
        .pool_idle_timeout(Duration::from_secs(90))
        .build()
        .map_err(|err| ProviderError::Network {
            message: format!("failed to build HTTP client: {err}"),
        })
}

pub(crate) fn split_url_tail(url: &str) -> (&str, &str) {
    match url.find(['?', '#']) {
        Some(idx) => (&url[..idx], &url[idx..]),
        None => (url, ""),
    }
}

fn url_path(base_without_query: &str) -> &str {
    if let Some(scheme_pos) = base_without_query.find("://") {
        let after_scheme = &base_without_query[scheme_pos + 3..];
        match after_scheme.find('/') {
            Some(path_start) => &after_scheme[path_start..],
            None => "",
        }
    } else {
        base_without_query
    }
}

pub(crate) fn has_path_suffix(base_without_query: &str, suffix: &str) -> bool {
    let path = url_path(base_without_query).trim_end_matches('/');
    let clean_suffix = suffix.trim_matches('/');
    if clean_suffix.is_empty() {
        return true;
    }
    let with_slash = format!("/{clean_suffix}");
    path == clean_suffix || path == with_slash || path.ends_with(&with_slash)
}

pub(crate) fn join_endpoint(base_url: &str, suffix: &str) -> String {
    let (base_part, tail) = split_url_tail(base_url.trim());
    let base = base_part.trim_end_matches('/');
    let clean_suffix = suffix.trim_matches('/');
    if has_path_suffix(base, clean_suffix) {
        format!("{base}{tail}")
    } else {
        format!("{base}/{clean_suffix}{tail}")
    }
}

pub(crate) fn map_http_status(status: u16, body: &str) -> ProviderError {
    let detail = truncate_error_body(body);
    match status {
        401 | 403 => ProviderError::Unauthorized {
            status,
            message: detail,
        },
        429 => ProviderError::RateLimited {
            status,
            message: detail,
        },
        _ => ProviderError::Protocol {
            message: format!("HTTP {status}: {detail}"),
        },
    }
}

fn truncate_error_body(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return "empty response body".to_string();
    }
    const MAX_LEN: usize = 2048;
    if trimmed.len() <= MAX_LEN {
        trimmed.to_string()
    } else {
        let mut end = MAX_LEN;
        while !trimmed.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}...", &trimmed[..end])
    }
}

pub(crate) fn emit_and_return_err(
    err: ProviderError,
    on_event: &(impl Fn(AnalysisStreamEvent) + Send + Sync),
) -> Result<(), ProviderError> {
    on_event(err.to_failed_event());
    Err(err)
}

pub(crate) enum StreamFrame<'a> {
    Chunk(&'a [u8]),
    Eof,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StreamControl {
    Continue,
    Done,
}

pub(crate) async fn send_and_stream<FChunk>(
    request_builder: reqwest::RequestBuilder,
    timeout: Duration,
    cancel: &CancellationToken,
    on_event: &(impl Fn(AnalysisStreamEvent) + Send + Sync),
    mut on_frame: FChunk,
) -> Result<(), ProviderError>
where
    FChunk: FnMut(StreamFrame<'_>) -> Result<StreamControl, ProviderError>,
{
    if cancel.is_cancelled() {
        return emit_and_return_err(ProviderError::Cancelled, on_event);
    }

    let timeout_ms = timeout.as_millis() as u64;
    let deadline = Instant::now() + timeout;

    let response = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            return emit_and_return_err(ProviderError::Cancelled, on_event);
        }
        res = tokio::time::timeout_at(deadline, request_builder.send()) => {
            match res {
                Ok(Ok(resp)) => resp,
                Ok(Err(err)) => {
                    let provider_err = if err.is_timeout() {
                        ProviderError::Timeout { timeout_ms }
                    } else {
                        ProviderError::Network {
                            message: err.to_string(),
                        }
                    };
                    return emit_and_return_err(provider_err, on_event);
                }
                Err(_) => {
                    return emit_and_return_err(ProviderError::Timeout { timeout_ms }, on_event);
                }
            }
        }
    };

    let status = response.status();
    if !status.is_success() {
        let body = tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                return emit_and_return_err(ProviderError::Cancelled, on_event);
            }
            text = tokio::time::timeout_at(deadline, response.text()) => {
                match text {
                    Ok(Ok(t)) => t,
                    Ok(Err(err)) => format!("failed reading error body: {err}"),
                    Err(_) => return emit_and_return_err(ProviderError::Timeout { timeout_ms }, on_event),
                }
            }
        };
        return emit_and_return_err(map_http_status(status.as_u16(), &body), on_event);
    }

    let mut byte_stream = response.bytes_stream();
    let mut saw_terminal = false;
    loop {
        if cancel.is_cancelled() {
            return emit_and_return_err(ProviderError::Cancelled, on_event);
        }

        let next_item = tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                return emit_and_return_err(ProviderError::Cancelled, on_event);
            }
            item = tokio::time::timeout_at(deadline, byte_stream.next()) => {
                match item {
                    Ok(item) => item,
                    Err(_) => {
                        return emit_and_return_err(ProviderError::Timeout { timeout_ms }, on_event);
                    }
                }
            }
        };

        match next_item {
            Some(Ok(bytes)) => {
                let step = match on_frame(StreamFrame::Chunk(&bytes)) {
                    Ok(step) => step,
                    Err(err) => {
                        if cancel.is_cancelled() {
                            return emit_and_return_err(ProviderError::Cancelled, on_event);
                        }
                        return emit_and_return_err(err, on_event);
                    }
                };
                if cancel.is_cancelled() {
                    return emit_and_return_err(ProviderError::Cancelled, on_event);
                }
                if step == StreamControl::Done {
                    saw_terminal = true;
                    break;
                }
            }
            Some(Err(err)) => {
                let provider_err = if err.is_timeout() {
                    ProviderError::Timeout { timeout_ms }
                } else {
                    ProviderError::Network {
                        message: err.to_string(),
                    }
                };
                return emit_and_return_err(provider_err, on_event);
            }
            None => break,
        }
    }

    if !saw_terminal {
        let step = match on_frame(StreamFrame::Eof) {
            Ok(step) => step,
            Err(err) => {
                if cancel.is_cancelled() {
                    return emit_and_return_err(ProviderError::Cancelled, on_event);
                }
                return emit_and_return_err(err, on_event);
            }
        };
        if cancel.is_cancelled() {
            return emit_and_return_err(ProviderError::Cancelled, on_event);
        }
        saw_terminal = step == StreamControl::Done;
    }

    if cancel.is_cancelled() {
        return emit_and_return_err(ProviderError::Cancelled, on_event);
    }

    if !saw_terminal {
        return emit_and_return_err(
            ProviderError::Protocol {
                message: "stream ended before protocol completion marker".to_string(),
            },
            on_event,
        );
    }

    Ok(())
}

#[cfg(test)]
mod url_tests {
    use super::*;

    #[test]
    fn validate_provider_base_url_accepts_http_and_https_and_rejects_bad_schemes() {
        assert_eq!(
            validate_provider_base_url("  https://api.openai.com/v1  ").unwrap(),
            "https://api.openai.com/v1"
        );
        assert_eq!(
            validate_provider_base_url("http://localhost:11434").unwrap(),
            "http://localhost:11434"
        );
        assert_eq!(
            validate_provider_base_url("http://[::1]:11434").unwrap(),
            "http://[::1]:11434"
        );

        for invalid in [
            "",
            "   ",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ftp://example.com/v1",
            "not-a-url",
            "http://",
        ] {
            assert!(
                validate_provider_base_url(invalid).is_err(),
                "expected error for invalid URL: {invalid}"
            );
        }
    }

    #[test]
    fn is_insecure_remote_http_url_classifies_loopback_vs_remote() {
        assert!(is_insecure_remote_http_url("http://example.com/v1"));
        assert!(is_insecure_remote_http_url("http://192.168.1.50:11434"));
        assert!(!is_insecure_remote_http_url("http://localhost:11434"));
        assert!(!is_insecure_remote_http_url("http://api.localhost:11434"));
        assert!(!is_insecure_remote_http_url("http://127.0.0.1:11434"));
        assert!(!is_insecure_remote_http_url("http://[::1]:11434"));
        assert!(!is_insecure_remote_http_url("https://example.com/v1"));
        assert!(!is_insecure_remote_http_url("file:///etc/passwd"));
        assert!(!is_insecure_remote_http_url("not-a-url"));
    }

    #[test]
    fn create_provider_with_client_rejects_non_http_schemes() {
        let client = build_http_client().expect("http client");
        let bad_config = ProviderConfig::OpenaiCompatible {
            id: "bad".into(),
            name: "Bad".into(),
            base_url: "file:///etc/passwd".into(),
            api_key_ref: String::new(),
            model: "m".into(),
        };
        let err = create_provider_with_client(client, &bad_config, None)
            .expect_err("file:// must be rejected");
        assert!(matches!(err, ProviderError::Protocol { .. }));
    }
}
