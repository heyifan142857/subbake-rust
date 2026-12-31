mod anthropic;
mod gemini;
mod openai_chat;
mod openai_responses;

use reqwest::RequestBuilder;
use serde_json::Value;
use subbake_core::entities::Usage;
use subbake_core::ports::{ChatMessage, ReasoningPolicy, ResponseContract};

use crate::providers::{ApiFormat, BackendConfig};

pub(super) fn endpoint(format: ApiFormat, config: &BackendConfig) -> String {
    if let Some(url) = &config.endpoint_url {
        return url.trim().to_owned();
    }
    match format {
        ApiFormat::OpenaiChat => openai_chat::endpoint(config),
        ApiFormat::OpenaiResponses => openai_responses::endpoint(config),
        ApiFormat::AnthropicMessages => anthropic::endpoint(config),
        ApiFormat::GeminiGenerateContent => gemini::endpoint(config),
    }
}

pub(super) fn authenticate(
    format: ApiFormat,
    config: &BackendConfig,
    key: &str,
    request: RequestBuilder,
) -> RequestBuilder {
    if key.is_empty() {
        return match format {
            ApiFormat::AnthropicMessages => request.header("anthropic-version", "2023-06-01"),
            _ => request,
        };
    }
    if let Some(header) = &config.auth_header {
        return request.header(
            header,
            format!("{}{}", config.auth_prefix.as_deref().unwrap_or(""), key),
        );
    }
    match format {
        ApiFormat::OpenaiChat => openai_chat::authenticate(key, request),
        ApiFormat::OpenaiResponses => openai_responses::authenticate(key, request),
        ApiFormat::AnthropicMessages => anthropic::authenticate(key, request),
        ApiFormat::GeminiGenerateContent => gemini::authenticate(key, request),
    }
}

pub(super) fn request_body(
    format: ApiFormat,
    model: &str,
    messages: &[ChatMessage],
    contract: ResponseContract,
) -> Value {
    match format {
        ApiFormat::OpenaiChat => openai_chat::request_body(model, messages, contract),
        ApiFormat::OpenaiResponses => openai_responses::request_body(model, messages, contract),
        ApiFormat::AnthropicMessages => anthropic::request_body(model, messages),
        ApiFormat::GeminiGenerateContent => gemini::request_body(messages),
    }
}

pub(super) fn apply_reasoning_policy(
    format: ApiFormat,
    config: &BackendConfig,
    policy: ReasoningPolicy,
    body: &mut Value,
) {
    if (!config.disable_thinking && policy != ReasoningPolicy::Disabled)
        || !config.id.eq_ignore_ascii_case("deepseek")
    {
        return;
    }
    if matches!(format, ApiFormat::AnthropicMessages | ApiFormat::OpenaiChat) {
        body["thinking"] = serde_json::json!({"type": "disabled"});
    }
}

pub(super) fn response_text(format: ApiFormat, body: &Value) -> Option<String> {
    match format {
        ApiFormat::OpenaiChat => openai_chat::response_text(body),
        ApiFormat::OpenaiResponses => openai_responses::response_text(body),
        ApiFormat::AnthropicMessages => anthropic::response_text(body),
        ApiFormat::GeminiGenerateContent => gemini::response_text(body),
    }
}

pub(super) fn usage(format: ApiFormat, body: &Value, text: &str, payload: &Value) -> Usage {
    let usage = &body["usage"];
    let input = match format {
        ApiFormat::AnthropicMessages => usage["input_tokens"].as_u64(),
        ApiFormat::GeminiGenerateContent => body["usageMetadata"]["promptTokenCount"].as_u64(),
        ApiFormat::OpenaiChat | ApiFormat::OpenaiResponses => usage["prompt_tokens"]
            .as_u64()
            .or_else(|| usage["input_tokens"].as_u64()),
    }
    .map(|tokens| tokens as usize)
    .unwrap_or_else(|| estimate(&payload.to_string()));
    let output = match format {
        ApiFormat::AnthropicMessages => usage["output_tokens"].as_u64(),
        ApiFormat::GeminiGenerateContent => body["usageMetadata"]["candidatesTokenCount"].as_u64(),
        ApiFormat::OpenaiChat | ApiFormat::OpenaiResponses => usage["completion_tokens"]
            .as_u64()
            .or_else(|| usage["output_tokens"].as_u64()),
    }
    .map(|tokens| tokens as usize)
    .unwrap_or_else(|| estimate(text));
    let total = usage["total_tokens"]
        .as_u64()
        .or_else(|| body["usageMetadata"]["totalTokenCount"].as_u64())
        .map(|tokens| tokens as usize)
        .unwrap_or(input + output);
    Usage {
        input_tokens: input,
        output_tokens: output,
        total_tokens: total,
        cached_input_tokens: cached_input_tokens(format, body),
        requests: 1,
        retries: 0,
    }
}

fn cached_input_tokens(format: ApiFormat, body: &Value) -> usize {
    let value = match format {
        ApiFormat::OpenaiChat => body["usage"]["prompt_tokens_details"]["cached_tokens"].as_u64(),
        ApiFormat::OpenaiResponses => body["usage"]["input_tokens_details"]["cached_tokens"]
            .as_u64()
            .or_else(|| body["usage"]["prompt_tokens_details"]["cached_tokens"].as_u64()),
        ApiFormat::AnthropicMessages => body["usage"]["cache_read_input_tokens"].as_u64(),
        ApiFormat::GeminiGenerateContent => {
            body["usageMetadata"]["cachedContentTokenCount"].as_u64()
        }
    };
    value.unwrap_or(0) as usize
}

pub(super) fn openai_message(message: &ChatMessage) -> Value {
    openai_chat::message(message)
}

#[cfg(test)]
pub(super) fn apply_response_contract(
    format: ApiFormat,
    contract: ResponseContract,
    body: &mut Value,
) {
    match format {
        ApiFormat::OpenaiChat => openai_chat::apply_contract(contract, body),
        ApiFormat::OpenaiResponses => openai_responses::apply_contract(contract, body),
        ApiFormat::AnthropicMessages | ApiFormat::GeminiGenerateContent => {}
    }
}

fn estimate(value: &str) -> usize {
    value.chars().count().div_ceil(4).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers_for(
        format: ApiFormat,
        config: &BackendConfig,
        key: &str,
    ) -> reqwest::header::HeaderMap {
        let request = reqwest::Client::new().post("http://127.0.0.1:1/v1/test");
        authenticate(format, config, key, request)
            .build()
            .expect("request builds")
            .headers()
            .clone()
    }

    #[test]
    fn empty_key_omits_auth_headers_but_keeps_anthropic_version() {
        let mut config = BackendConfig::new("custom", "m");
        config.auth_header = Some("X-Custom-Auth".to_owned());
        config.auth_prefix = Some("Token ".to_owned());

        let openai = headers_for(ApiFormat::OpenaiChat, &config, "");
        assert!(!openai.contains_key("authorization"));
        assert!(!openai.contains_key("x-custom-auth"));

        let gemini = headers_for(ApiFormat::GeminiGenerateContent, &config, "");
        assert!(!gemini.contains_key("x-goog-api-key"));
        assert!(!gemini.contains_key("x-custom-auth"));

        let anthropic = headers_for(ApiFormat::AnthropicMessages, &config, "");
        assert!(!anthropic.contains_key("x-api-key"));
        assert!(!anthropic.contains_key("x-custom-auth"));
        assert_eq!(
            anthropic
                .get("anthropic-version")
                .and_then(|v| v.to_str().ok()),
            Some("2023-06-01")
        );

        let mut default_config = BackendConfig::new("custom", "m");
        let plain = headers_for(ApiFormat::OpenaiChat, &default_config, "");
        assert!(!plain.contains_key("authorization"));
        default_config.auth_header = Some("X-Custom-Auth".to_owned());
        default_config.auth_prefix = Some("Token ".to_owned());
        let with_key = headers_for(ApiFormat::OpenaiChat, &default_config, "secret");
        assert_eq!(
            with_key.get("x-custom-auth").and_then(|v| v.to_str().ok()),
            Some("Token secret")
        );
    }
}
