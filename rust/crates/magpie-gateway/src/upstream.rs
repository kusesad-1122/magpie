//! Upstream HTTP transport for the gateway (reqwest + rustls, streaming).

use std::time::Duration;

use reqwest::Client;
use serde_json::Value;

use magpie_core::GatewayError;

use crate::WireProtocol;

use crate::hooks::ProviderRequest;
use crate::pool::Account;
use crate::server::ClientEndpoint;

/// Build protocol-specific authentication headers.
///
/// Keys are placed in headers only (never query strings) so transport errors
/// and access logs cannot leak them.
pub fn auth_headers(protocol: WireProtocol, key: &str) -> Vec<(String, String)> {
    let mut headers = Vec::new();
    if !key.is_empty() {
        match protocol {
            WireProtocol::OpenAiChat | WireProtocol::OpenAiResponses => {
                headers.push(("authorization".to_string(), format!("Bearer {key}")));
            }
            WireProtocol::AnthropicMessages => {
                // Go sends both headers to Anthropic-compatible upstreams.
                headers.push(("x-api-key".to_string(), key.to_string()));
                headers.push(("authorization".to_string(), format!("Bearer {key}")));
            }
            WireProtocol::GeminiGenerateContent => {
                headers.push(("x-goog-api-key".to_string(), key.to_string()));
            }
        }
    }
    if protocol == WireProtocol::AnthropicMessages {
        headers.push(("anthropic-version".to_string(), "2023-06-01".to_string()));
    }
    headers
}

/// Compute the upstream URL for one account, endpoint and model.
pub fn upstream_url(
    account: &Account,
    endpoint: ClientEndpoint,
    model: &str,
    stream: bool,
) -> Result<String, GatewayError> {
    let base = account.base_url.trim_end_matches('/');
    let url = match account.protocol {
        WireProtocol::OpenAiChat => match endpoint {
            ClientEndpoint::Embeddings => format!("{base}/embeddings"),
            _ => format!("{base}/chat/completions"),
        },
        WireProtocol::OpenAiResponses => format!("{base}/responses"),
        WireProtocol::AnthropicMessages => {
            let root = base.strip_suffix("/v1").unwrap_or(base);
            format!("{root}/v1/messages")
        }
        WireProtocol::GeminiGenerateContent => {
            // Go always targets /v1beta/models/...; normalize bases that omit it.
            let root = if base.ends_with("/v1beta") {
                base.to_string()
            } else {
                format!("{base}/v1beta")
            };
            let action = if stream {
                "streamGenerateContent?alt=sse"
            } else {
                "generateContent"
            };
            format!("{root}/models/{model}:{action}")
        }
    };
    Ok(url)
}

/// Build the [`ProviderRequest`] for one account and endpoint.
pub fn build_provider_request(
    account: &Account,
    endpoint: ClientEndpoint,
    bare_model: &str,
    body: &Value,
    stream: bool,
) -> Result<ProviderRequest, GatewayError> {
    let converted =
        crate::server::convert_request(endpoint, account.protocol, body, bare_model, stream)?;
    let url = upstream_url(account, endpoint, bare_model, stream)?;
    let headers = auth_headers(account.protocol, &account.key);
    Ok(ProviderRequest {
        provider_id: account.provider_id.clone(),
        protocol: account.protocol,
        url,
        headers,
        body: converted,
    })
}

/// Thin reqwest wrapper used by the gateway data plane.
#[derive(Debug, Clone)]
pub struct UpstreamClient {
    client: Client,
}

impl UpstreamClient {
    /// Build a client with connect timeout 10s and total timeout `timeout`.
    pub fn new(timeout: Duration) -> Self {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(timeout)
            .build()
            .unwrap_or_default();
        Self { client }
    }

    /// Send a provider request and return the streaming response.
    pub async fn send(&self, request: &ProviderRequest) -> Result<reqwest::Response, GatewayError> {
        let mut builder = self.client.post(&request.url);
        for (name, value) in &request.headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        builder = builder.json(&request.body);
        builder
            .send()
            .await
            .map_err(|error| GatewayError::Transport(error.to_string()))
    }
}

/// Boxed byte stream returned by reqwest for one response body.
pub type UpstreamBytes =
    std::pin::Pin<Box<dyn futures::Stream<Item = Result<bytes::Bytes, reqwest::Error>> + Send>>;

/// Convert a reqwest response body into a boxed byte stream.
pub fn response_stream(response: reqwest::Response) -> UpstreamBytes {
    Box::pin(response.bytes_stream())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(protocol: WireProtocol, base: &str) -> Account {
        Account {
            id: "p".to_string(),
            provider_id: "p".to_string(),
            provider_name: "p".to_string(),
            protocol,
            base_url: base.to_string(),
            key: "synthetic-key".to_string(),
            priority: 0,
            weight: 1,
            models: Vec::new(),
        }
    }

    #[test]
    fn urls_follow_protocol_conventions() {
        let chat = account(WireProtocol::OpenAiChat, "http://127.0.0.1:1/v1/");
        assert_eq!(
            upstream_url(&chat, ClientEndpoint::Chat, "m", false).expect("url"),
            "http://127.0.0.1:1/v1/chat/completions"
        );
        assert_eq!(
            upstream_url(&chat, ClientEndpoint::Embeddings, "m", false).expect("url"),
            "http://127.0.0.1:1/v1/embeddings"
        );
        let anthropic = account(WireProtocol::AnthropicMessages, "http://127.0.0.1:1");
        assert_eq!(
            upstream_url(&anthropic, ClientEndpoint::Messages, "m", true).expect("url"),
            "http://127.0.0.1:1/v1/messages"
        );
        let gemini = account(
            WireProtocol::GeminiGenerateContent,
            "http://127.0.0.1:1/v1beta",
        );
        assert_eq!(
            upstream_url(&gemini, ClientEndpoint::Gemini, "gemini-x", false).expect("url"),
            "http://127.0.0.1:1/v1beta/models/gemini-x:generateContent"
        );
        assert_eq!(
            upstream_url(&gemini, ClientEndpoint::GeminiStream, "gemini-x", true).expect("url"),
            "http://127.0.0.1:1/v1beta/models/gemini-x:streamGenerateContent?alt=sse"
        );
        // A base without /v1beta is normalized to the Gemini v1beta path.
        let bare = account(WireProtocol::GeminiGenerateContent, "http://127.0.0.1:1");
        assert_eq!(
            upstream_url(&bare, ClientEndpoint::Gemini, "gemini-x", false).expect("url"),
            "http://127.0.0.1:1/v1beta/models/gemini-x:generateContent"
        );
    }

    #[test]
    fn auth_headers_use_headers_only() {
        let openai = auth_headers(WireProtocol::OpenAiChat, "secret");
        assert_eq!(
            openai,
            vec![("authorization".to_string(), "Bearer secret".to_string())]
        );
        let anthropic = auth_headers(WireProtocol::AnthropicMessages, "secret");
        assert!(
            anthropic
                .iter()
                .any(|(n, v)| n == "x-api-key" && v == "secret")
        );
        assert!(anthropic.iter().any(|(n, _)| n == "anthropic-version"));
        assert!(
            anthropic
                .iter()
                .any(|(n, v)| n == "authorization" && v == "Bearer secret")
        );
        let gemini = auth_headers(WireProtocol::GeminiGenerateContent, "secret");
        assert!(
            gemini
                .iter()
                .any(|(n, v)| n == "x-goog-api-key" && v == "secret")
        );
    }
}
