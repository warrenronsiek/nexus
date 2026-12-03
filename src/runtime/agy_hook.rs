// @feature runtime
// @feature coordination
// @feature work-history
// @feature usage-analytics
// @feature agent-memory
// @spec docs/features/runtime.md
// @spec docs/features/coordination.md
// @spec docs/features/work-history.md
// @spec docs/features/usage-analytics.md
// @spec docs/features/agent-memory.md
// @entrypoint agy_hook
// @boundary dynamic-json
use crate::config::{Config, LoadedConfig};
use crate::coordination::api::{ServiceRequest, ToolHookPhase};
use crate::coordination::domain::{
    HookContext, ToolCompletion, ToolHookInput, ToolPayload, UserPromptInput,
};
use crate::runtime::bounded_io;
use crate::runtime::client::NexusClient;
use crate::runtime::internal_process;
use crate::runtime::mcp::{pre_tool_advisory_text, prompt_injection_text, PromptGuidance};
use crate::runtime::work_capture;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Deserialize)]
struct AgyHookInput {
    #[serde(default, rename = "conversationId")]
    conversation_id: String,
    #[serde(default, rename = "hookEventName")]
    hook_event_name: String,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default, rename = "workspacePaths")]
    workspace_paths: Vec<String>,
    #[serde(
        default,
        rename = "modelName",
        deserialize_with = "crate::optional_hint::deserialize"
    )]
    model_name: Option<String>,
    #[serde(default, rename = "lastUserInput")]
    last_user_input: Option<String>,
    #[serde(default, rename = "invocationNum")]
    invocation_num: Option<u64>,
    #[serde(default, rename = "initialNumSteps")]
    initial_num_steps: Option<u64>,
    #[serde(default, rename = "terminationReason")]
    termination_reason: Option<String>,
    #[serde(default, rename = "fullyIdle")]
    fully_idle: Option<bool>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default, rename = "toolCall")]
    tool_call: Option<AgyToolCall>,
}

#[derive(Debug, Deserialize)]
struct AgyToolCall {
    id: String,
    name: String,
    #[serde(default)]
    args: ToolPayload,
}

struct AgyRuntime<'a> {
    loaded: &'a LoadedConfig,
    explicit_config: Option<&'a Path>,
    project_root: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeliveryMode {
    QueueOnly,
    FlushBeforeExit,
}

pub async fn agy_hook(explicit_config: Option<&Path>) {
    let response = process_agy_hook(explicit_config).await;
    println!("{response}");
}

async fn process_agy_hook(explicit_config: Option<&Path>) -> Value {
    let Ok(bytes) = bounded_io::read_json_document(&mut std::io::stdin().lock()) else {
        return json!({});
    };
    let Ok(input) = serde_json::from_slice::<AgyHookInput>(&bytes) else {
        return json!({});
    };
    let fallback = default_output(&input.hook_event_name);
    if internal_process::active() || !valid_identity(&input.conversation_id) {
        return fallback;
    }
    let resolved_config = resolve_explicit_config(explicit_config);
    let project_root = input
        .cwd
        .as_deref()
        .and_then(non_empty)
        .or_else(|| {
            input
                .workspace_paths
                .iter()
                .find_map(|path| non_empty(path))
        })
        .map(canonicalize_existing);
    let Ok(loaded) = Config::load(
        resolved_config.as_deref(),
        project_root.as_deref().map(Path::new),
    ) else {
        return fallback;
    };
    let runtime = AgyRuntime {
        loaded: &loaded,
        explicit_config: resolved_config.as_deref(),
        project_root,
    };
    dispatch_event(input, &runtime).await
}

async fn dispatch_event(input: AgyHookInput, runtime: &AgyRuntime<'_>) -> Value {
    match input.hook_event_name.as_str() {
        "SessionStart" => {
            record_work_boundary(runtime, &input, "SessionStart", DeliveryMode::QueueOnly).await;
            json!({})
        }
        "PreInvocation" => handle_pre_invocation(input, runtime).await,
        "PreToolUse" => handle_pre_tool_use(input, runtime).await,
        "PostToolUse" => handle_post_tool_use(input, runtime).await,
        "Stop" => {
            let event_name = match input.termination_reason.as_deref() {
                Some("USER_CANCELED") => "Interrupt",
                Some("ERROR") => "StopFailure",
                _ => "Stop",
            };
            let delivery = if input.fully_idle.unwrap_or(true) {
                DeliveryMode::FlushBeforeExit
            } else {
                DeliveryMode::QueueOnly
            };
            record_work_boundary(runtime, &input, event_name, delivery).await;
            json!({"decision": "stop"})
        }
        _ => default_output(&input.hook_event_name),
    }
}

async fn handle_pre_invocation(input: AgyHookInput, runtime: &AgyRuntime<'_>) -> Value {
    if input.invocation_num.unwrap_or(0) > 0 {
        return json!({});
    }
    let initial_steps = input.initial_num_steps.unwrap_or(0);
    let request = ServiceRequest::UserPrompt(UserPromptInput {
        context: HookContext {
            session_id: input.conversation_id,
            project_root: runtime.project_root.clone(),
            agent: "agy".into(),
            turn_id: Some(format!("turn-{initial_steps}")),
            model: input.model_name,
        },
        prompt: input.last_user_input.unwrap_or_default(),
    });
    let result = NexusClient::new(runtime.loaded, runtime.explicit_config)
        .lifecycle_request(&request)
        .await;
    let guidance = if initial_steps == 0 {
        PromptGuidance::InitialTurn
    } else {
        PromptGuidance::FollowupTurn
    };
    prompt_injection_text(result, guidance).map_or_else(
        || json!({}),
        |message| json!({"injectSteps": [{"systemMessage": {"systemMessage": message}}]}),
    )
}

async fn handle_pre_tool_use(input: AgyHookInput, runtime: &AgyRuntime<'_>) -> Value {
    let Some(tool_input) = build_tool_input(input, runtime.project_root.clone(), None) else {
        return json!({"decision": "allow"});
    };
    let request = ServiceRequest::ToolHook {
        phase: ToolHookPhase::Before,
        input: tool_input,
    };
    let result = NexusClient::new(runtime.loaded, runtime.explicit_config)
        .lifecycle_request(&request)
        .await;
    pre_tool_advisory_text(result).map_or_else(
        || json!({"decision": "allow"}),
        |reason| json!({"decision": "allow", "reason": reason}),
    )
}

async fn handle_post_tool_use(input: AgyHookInput, runtime: &AgyRuntime<'_>) -> Value {
    let error = input
        .error
        .as_deref()
        .and_then(non_empty)
        .map(str::to_owned);
    let completion = if error.is_some() {
        ToolCompletion::Failed
    } else {
        ToolCompletion::Succeeded
    };
    let Some(tool_input) = build_tool_input(input, runtime.project_root.clone(), error) else {
        return json!({});
    };
    let request = ServiceRequest::ToolHook {
        phase: ToolHookPhase::After(completion),
        input: tool_input,
    };
    let _ = NexusClient::new(runtime.loaded, runtime.explicit_config)
        .lifecycle_request(&request)
        .await;
    json!({})
}

fn build_tool_input(
    input: AgyHookInput,
    project_root: Option<String>,
    error: Option<String>,
) -> Option<ToolHookInput> {
    let tool = input.tool_call?;
    if !valid_identity(&tool.id) || !valid_identity(&tool.name) {
        return None;
    }
    Some(ToolHookInput {
        client_path_intents: Vec::new(),
        context: HookContext {
            session_id: input.conversation_id,
            project_root,
            agent: "agy".into(),
            turn_id: None,
            model: input.model_name,
        },
        tool_use_id: tool.id,
        tool_name: tool.name,
        parent_tool_use_id: None,
        tool_input: tool.args,
        tool_output: None,
        error,
        is_interrupt: None,
        agent_id: None,
    })
}

async fn record_work_boundary(
    runtime: &AgyRuntime<'_>,
    input: &AgyHookInput,
    event_name: &str,
    delivery: DeliveryMode,
) {
    let payload = json!({
        "session_id": input.conversation_id,
        "hook_event_name": event_name,
        "cwd": runtime.project_root,
        "model": input.model_name,
    });
    let Ok(encoded) = serde_json::to_vec(&payload) else {
        return;
    };
    let Ok(command) = work_capture::host_event("agy", &encoded) else {
        return;
    };
    let _ = work_capture::capture_lifecycle_with_budget(
        runtime.loaded,
        command,
        Duration::from_millis(250),
    );
    if delivery == DeliveryMode::FlushBeforeExit {
        let _ = work_capture::flush_before_exit_with_budget(
            runtime.loaded,
            runtime.explicit_config,
            Duration::from_millis(750),
        )
        .await;
    }
}

fn resolve_explicit_config(explicit_config: Option<&Path>) -> Option<PathBuf> {
    let candidate = explicit_config
        .map(Path::to_path_buf)
        .or_else(|| std::env::var_os("NEXUS_CONFIG").map(PathBuf::from))?;
    if candidate.is_absolute() {
        Some(candidate)
    } else {
        std::env::current_dir().ok().map(|cwd| cwd.join(candidate))
    }
}

fn default_output(event: &str) -> Value {
    match event {
        "PreToolUse" => json!({"decision": "allow"}),
        "Stop" => json!({"decision": "stop"}),
        _ => json!({}),
    }
}

fn non_empty(value: &str) -> Option<&str> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn canonicalize_existing(path: &str) -> String {
    if path.len() > 4096 {
        return path.to_owned();
    }
    std::fs::canonicalize(path)
        .map(|resolved| resolved.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_owned())
}

fn valid_identity(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
}
