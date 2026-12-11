// @feature work-history
// @feature runtime
// @spec docs/features/work-history.md
// @spec docs/features/runtime.md
// @boundary explicit-work-context: decode only bounded caller-supplied identity handoffs; never guess from checkout, PID, or time.
use super::lifecycle::stable_id;
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkHandoff {
    pub format_version: u8,
    pub work_session_id: String,
    pub parent_activity_id: Option<String>,
    #[serde(default)]
    pub request_activity_id: Option<String>,
    pub host_session_id: String,
    pub agent: String,
    pub turn_id: Option<String>,
    #[serde(default, deserialize_with = "crate::optional_hint::deserialize")]
    pub model: Option<String>,
}

pub fn host_handoff(
    agent: &str,
    session: &str,
    turn: Option<&str>,
    model: Option<&str>,
) -> WorkHandoff {
    WorkHandoff {
        format_version: 1,
        work_session_id: stable_id(&["work", agent, session]),
        parent_activity_id: Some(turn.map_or_else(
            || stable_id(&["agent", agent, session]),
            |turn| stable_id(&["turn", agent, session, turn]),
        )),
        request_activity_id: turn.map(|turn| stable_id(&["request", agent, session, turn])),
        host_session_id: session.into(),
        agent: agent.into(),
        turn_id: turn.map(str::to_owned),
        model: model.map(str::to_owned),
    }
}

pub(super) fn environment_handoff() -> Result<Option<WorkHandoff>> {
    std::env::var("NEXUS_WORK_CONTEXT")
        .ok()
        .map(|value| WorkHandoff::decode(value.as_bytes()))
        .transpose()
}

pub(super) struct ProcessHostIdentity {
    pub(super) agent: Option<String>,
    pub(super) session_id: Option<String>,
}

pub(super) fn process_host_identity(inherited: Option<&WorkHandoff>) -> ProcessHostIdentity {
    ProcessHostIdentity {
        agent: identity_value("NEXUS_AGENT", inherited.map(|handoff| &handoff.agent)),
        session_id: identity_value(
            "NEXUS_HOST_SESSION_ID",
            inherited.map(|handoff| &handoff.host_session_id),
        ),
    }
}

fn identity_value(variable: &str, inherited: Option<&String>) -> Option<String> {
    match std::env::var(variable) {
        Ok(value) => Some(value),
        Err(std::env::VarError::NotPresent) => inherited.cloned(),
        Err(std::env::VarError::NotUnicode(_)) => None,
    }
}

pub(crate) fn companion_host_session(agent: &str) -> Result<Option<String>> {
    let handoff = environment_handoff().ok().flatten();
    let identity = process_host_identity(handoff.as_ref());
    if identity.agent.as_deref().is_some_and(|host| host != agent) {
        return Ok(None);
    }
    let session = identity.session_id.or_else(|| native_host_session(agent));
    if session
        .as_deref()
        .is_some_and(|session| !valid_session(session))
    {
        bail!("invalid MCP host session identity");
    }
    Ok(session)
}

/// The session a host declares in one MCP request's `_meta`. Codex and agy start one MCP
/// server before any hook runs and export no session variable to it, but stamp every tool
/// call with the thread or conversation that made it — the same identity their hooks report.
/// Only the named host's own key counts, so one host cannot speak for another's session.
pub(crate) fn declared_host_session(agent: &str, meta: &serde_json::Value) -> Option<String> {
    let pointer = match agent {
        "codex" => "/x-codex-turn-metadata/session_id",
        "agy" => "/antigravity.google~1conversation_id",
        _ => return None,
    };
    meta.pointer(pointer)
        .and_then(serde_json::Value::as_str)
        .filter(|session| valid_session(session))
        .map(str::to_owned)
}

fn valid_session(session: &str) -> bool {
    !session.trim().is_empty() && session.len() <= 512 && !session.chars().any(char::is_control)
}

/// The session identity a host exports to every child it spawns, MCP servers included.
/// Hosts start MCP servers before any Nexus hook runs, so these processes never see the
/// hook-written `NEXUS_HOST_SESSION_ID`; without the native identity, a recipient's
/// acknowledgement would arrive under a synthetic session and be rejected.
fn native_host_session(agent: &str) -> Option<String> {
    match agent {
        "claude" => std::env::var("CLAUDE_CODE_SESSION_ID").ok(),
        _ => None,
    }
}

impl WorkHandoff {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > 16 * 1024 {
            bail!("work context exceeds 16 KiB");
        }
        let value: Self = serde_json::from_slice(bytes)?;
        if value.format_version != 1 {
            bail!("unsupported work context format");
        }
        if [
            Some(value.work_session_id.as_str()),
            value.parent_activity_id.as_deref(),
            value.request_activity_id.as_deref(),
            Some(value.host_session_id.as_str()),
            Some(value.agent.as_str()),
            value.turn_id.as_deref(),
            value.model.as_deref(),
        ]
        .into_iter()
        .flatten()
        .any(|text| {
            text.trim().is_empty() || text.len() > 512 || text.chars().any(char::is_control)
        }) {
            bail!("invalid work context identity");
        }
        Ok(value)
    }
}
