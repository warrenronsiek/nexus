// @feature execution
// @spec docs/features/execution.md
// @boundary provider-request: bound provider JSON inputs and authorize one API route and model.
use crate::execution::Provider;
use anyhow::{ensure, Context, Result};
use axum::http::{Method, Uri};
use serde_json::{Map, Value};

const MAX_OUTPUT_TOKENS: u64 = 8192;

#[derive(Clone, Copy)]
pub(super) enum Route {
    Responses,
    Messages,
    CountTokens,
}

impl Route {
    pub(super) fn resolve(provider: Provider, method: &Method, uri: &Uri) -> Option<Self> {
        if method != Method::POST {
            return None;
        }
        match (provider, uri.path(), uri.query()) {
            (Provider::Codex, "/v1/responses", None) => Some(Self::Responses),
            (Provider::Claude, "/v1/messages", None | Some("beta=true")) => Some(Self::Messages),
            (Provider::Claude, "/v1/messages/count_tokens", None | Some("beta=true")) => {
                Some(Self::CountTokens)
            }
            _ => None,
        }
    }

    pub(super) fn upstream(self, query: Option<&str>) -> &'static str {
        match (self, query) {
            (Self::Responses, _) => "https://api.openai.com/v1/responses",
            (Self::Messages, Some("beta=true")) => {
                "https://api.anthropic.com/v1/messages?beta=true"
            }
            (Self::Messages, _) => "https://api.anthropic.com/v1/messages",
            (Self::CountTokens, Some("beta=true")) => {
                "https://api.anthropic.com/v1/messages/count_tokens?beta=true"
            }
            (Self::CountTokens, _) => "https://api.anthropic.com/v1/messages/count_tokens",
        }
    }

    pub(super) fn input(self, body: &[u8], allowed_model: &str) -> Result<Map<String, Value>> {
        let mut input: Map<String, Value> =
            serde_json::from_slice(body).context("invalid provider request")?;
        ensure!(
            input.get("model").and_then(Value::as_str) == Some(allowed_model),
            "provider request selects an unapproved model"
        );
        ensure!(
            input
                .keys()
                .all(|key| self.request_fields().contains(&key.as_str())),
            "provider request contains an unapproved option"
        );
        self.validate_tools(input.get("tools"))?;
        self.validate_content(&input)?;
        if matches!(self, Self::Responses) {
            prepare_responses(&mut input);
        }
        match self {
            Self::Responses => limit_tokens(&mut input, "max_output_tokens"),
            Self::Messages => limit_tokens(&mut input, "max_tokens"),
            Self::CountTokens => (),
        }
        Ok(input)
    }

    fn request_fields(self) -> &'static [&'static str] {
        match self {
            Self::Responses => &[
                "model",
                "instructions",
                "input",
                "tools",
                "tool_choice",
                "parallel_tool_calls",
                "reasoning",
                "store",
                "stream",
                "include",
                "prompt_cache_key",
                "prompt_cache_retention",
                "text",
                "service_tier",
                "max_output_tokens",
                "truncation",
                "safety_identifier",
                "metadata",
                "background",
            ],
            Self::Messages | Self::CountTokens => &[
                "model",
                "max_tokens",
                "messages",
                "metadata",
                "stream",
                "system",
                "temperature",
                "thinking",
                "tool_choice",
                "tools",
                "top_k",
                "top_p",
                "stop_sequences",
                "output_config",
                "context_management",
                "service_tier",
            ],
        }
    }

    fn validate_content(self, input: &Map<String, Value>) -> Result<()> {
        let content = match self {
            Self::Responses => input.get("input"),
            Self::Messages | Self::CountTokens => input.get("messages"),
        };
        ensure!(
            content.is_none_or(|value| self.text_content(value)),
            "only text and client-tool results are supported by this provider gateway"
        );
        Ok(())
    }

    fn text_content(self, value: &Value) -> bool {
        if value.is_string() {
            return true;
        }
        value
            .as_array()
            .is_some_and(|parts| parts.iter().all(|part| self.text_part(part)))
    }

    fn text_part(self, part: &Value) -> bool {
        let kind = part.get("type").and_then(Value::as_str);
        match kind {
            None | Some("message" | "tool_result") => part
                .get("content")
                .is_some_and(|value| self.text_content(value)),
            Some("function_call_output" | "custom_tool_call_output") => part
                .get("output")
                .is_some_and(|value| self.text_content(value)),
            Some(
                "input_text" | "output_text" | "text" | "refusal" | "reasoning" | "function_call"
                | "custom_tool_call" | "tool_use" | "thinking" | "redacted_thinking",
            ) => true,
            _ => false,
        }
    }

    fn validate_tools(self, tools: Option<&Value>) -> Result<()> {
        let Some(tools) = tools else {
            return Ok(());
        };
        let tools = tools.as_array().context("invalid provider tools field")?;
        ensure!(
            tools.iter().all(|tool| self.client_tool(tool)),
            "provider-hosted tools are outside the execution policy"
        );
        Ok(())
    }

    fn client_tool(self, tool: &Value) -> bool {
        let kind = tool.get("type").and_then(Value::as_str);
        match self {
            Self::Responses => matches!(kind, Some("function" | "custom")),
            Self::Messages | Self::CountTokens => {
                tool.is_object() && matches!(kind, None | Some("custom"))
            }
        }
    }
}

fn prepare_responses(input: &mut Map<String, Value>) {
    input.insert("store".into(), Value::Bool(false));
    input.insert("background".into(), Value::Bool(false));
}

fn limit_tokens(input: &mut Map<String, Value>, name: &str) {
    let requested = input
        .get(name)
        .and_then(Value::as_u64)
        .unwrap_or(MAX_OUTPUT_TOKENS);
    input.insert(name.into(), Value::from(requested.min(MAX_OUTPUT_TOKENS)));
}
