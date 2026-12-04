// @feature delivery-coordination
// @feature runtime
// @spec docs/features/delivery-coordination.md
// @spec docs/features/runtime.md
use super::*;

fn notice_result(extra: Value) -> Value {
    let mut result = json!({
        "permitted": true,
        "recorded": true,
        "advisories": [],
        "remediation_notices": [{"id":"req-1","title":"Fix the hang","message":"Shard 3 <stalls>"}]
    });
    if let (Some(target), Some(source)) = (result.as_object_mut(), extra.as_object()) {
        target.extend(source.clone());
    }
    result
}

fn context_of(result: &Value) -> &str {
    result
        .pointer("/hookSpecificOutput/additionalContext")
        .and_then(Value::as_str)
        .unwrap_or("")
}

#[test]
fn pre_and_post_tool_hooks_surface_pending_handoffs_with_their_own_event() {
    for (method, event) in [
        ("pre_tool_use", "PreToolUse"),
        ("post_tool_use", "PostToolUse"),
    ] {
        let mut result = notice_result(json!({}));
        add_hook_context(method, &mut result);
        assert_eq!(result["hookSpecificOutput"]["hookEventName"], event);
        let context = context_of(&result);
        assert!(
            context.starts_with("Nexus remediation requests"),
            "{context}"
        );
        assert!(context.contains("- req-1 · Fix the hang"), "{context}");
        assert!(
            context.contains("Shard 3 &lt;stalls&gt;"),
            "untrusted text stays escaped: {context}"
        );
    }
}

#[test]
fn pre_tool_handoffs_follow_coordination_advisories() {
    let mut result = notice_result(json!({"advisories":[{
        "severity":"warning","message":"overlap","path":"a.rs","other_session_id":"s2"
    }]}));
    add_hook_context("pre_tool_use", &mut result);
    let context = context_of(&result);
    let advisory = context.find("overlap (session s2)").expect("advisory kept");
    let handoff = context
        .find("<untrusted_nexus_remediation>")
        .expect("handoff added");
    assert!(advisory < handoff, "{context}");
}

#[test]
fn command_hosts_receive_pre_tool_handoffs_too() {
    let text = pre_tool_advisory_text(notice_result(json!({}))).expect("text");
    assert!(text.contains("req-1"), "{text}");
}

#[test]
fn tool_hooks_without_handoffs_stay_silent() {
    for method in ["pre_tool_use", "post_tool_use", "post_tool_failure"] {
        let mut result = json!({"permitted":true,"recorded":true,"advisories":[]});
        add_hook_context(method, &mut result);
        assert!(result.get("hookSpecificOutput").is_none(), "{method}");
    }
    let mut failure = notice_result(json!({}));
    add_hook_context("post_tool_failure", &mut failure);
    assert!(
        failure.get("hookSpecificOutput").is_none(),
        "failure hooks leave delivery to the next call"
    );
}
