// @feature execution
// @spec docs/features/execution.md
// @feature observability-ui
// @spec docs/features/observability-ui.md
// @boundary execution-browser-fixture: seeded execution receipts with synthetic private output.
use super::Browser;
use chrono::Utc;
use nexus::execution::{
    Completion, ExecutionEvidence, ExecutionPublication, QueueAction, QueueDeadline,
    QueueSubmission, RunnerOffer,
};
use nexus::persistence::Store;
use reqwest::StatusCode;
use serde_json::{json, Value};
use uuid::Uuid;

#[tokio::test]
async fn execution_receipts_are_scoped_and_default_browser_reads_redact_process_content() {
    let app = Browser::start(None).await;
    let (run, attempt) = seed(&app);
    let cookie = app.cookie().await;
    let list = app
        .read(
            &cookie,
            json!({"kind":"execution_runs", "filter":{"hook":"package-update"}}),
        )
        .await;
    assert_eq!(list.status(), StatusCode::OK);
    let list: Value = list.json().await.unwrap();
    assert_eq!(list["runs"][0]["id"], run.to_string());
    assert_eq!(list["next_before"], Value::Null);

    let query = json!({"kind":"execution_run", "run_id":run, "include_output":true});
    let response = app.read(&cookie, query.clone()).await;
    let report: Value = response.json().await.unwrap();
    let evidence = &report["run"]["actions"][0]["attempt"]["evidence"];
    assert_eq!(evidence["result"], "succeeded");
    assert!(evidence.get("output").is_none());

    let response = app
        .post("/ui/api/read")
        .header("cookie", &cookie)
        .json(&json!({"project_id":"other-project","query":query}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.json::<Value>().await.unwrap()["run"], Value::Null);
    let logs = app
        .read(
            &cookie,
            json!({"kind":"execution_logs", "attempt_id":attempt}),
        )
        .await;
    assert_eq!(logs.status(), StatusCode::BAD_REQUEST);
}

fn seed(app: &Browser) -> (Uuid, Uuid) {
    let mut store = Store::open(&app._temporary.path().join("nexus.db")).unwrap();
    let now = Utc::now();
    let action = QueueAction {
        project: "workspace".into(),
        capability: "validate".into(),
        policy_revision: "a".repeat(64),
        inputs: json!({}),
        result_mapping: None,
    };
    let submission = QueueSubmission {
        project_id: "test-project".into(),
        source: "package-alerts".into(),
        delivery_id: "fixture-event-1".into(),
        event_fingerprint: None,
        max_concurrent_runs: None,
        runner: None,
        hook_id: "package-update".into(),
        hook_revision: "b".repeat(64),
        deadline: QueueDeadline::After { seconds: 300 },
        actions: vec![action],
    };
    let run = store.enqueue_execution(&submission, now).unwrap();
    let offer = RunnerOffer {
        runner: "fixture".into(),
        project_id: submission.project_id,
        project: "workspace".into(),
        capability: "validate".into(),
        policy_revision: "a".repeat(64),
    };
    let lease = store.lease_execution(&offer, now).unwrap().unwrap();
    store.start_execution(&lease.fence, now).unwrap();
    store
        .publish_execution(
            &lease.fence,
            &ExecutionPublication::Outcome {
                evidence: ExecutionEvidence {
                    result: Completion::Succeeded,
                    exit_code: Some(0),
                    timed_out: false,
                    output_truncated: false,
                    result_invalid: false,
                    output: Some(json!({"fixture":"private output"})),
                },
            },
            now,
        )
        .unwrap();
    (run, lease.fence.attempt_id)
}
