// @feature tickets
// @spec docs/features/tickets.md
// @boundary ticket-test-json: exercise public MCP and CLI through a local daemon.
#![cfg(feature = "sqlite")]
mod support;

use serde_json::{json, Value};
use support::{assert_success, Harness};

#[test]
fn ticket_mcp_intake_and_cli_follow_up_share_the_project() {
    let mut harness = Harness::start();
    let receipt = harness.call(
        "nexus_tickets",
        json!({
            "action":"create", "key":"assignment-19", "title":"Inspect report delivery",
            "summary":"Make deliveries inspectable."
        }),
    );
    assert_eq!(receipt["ok"], true, "{receipt}");
    let ticket = receipt["ticket"]["id"].as_str().unwrap();
    let comment = harness.feature_cli(
        "tickets",
        &[
            "comment",
            ticket,
            "--key",
            "observed-1",
            "--kind",
            "resolution",
            "--body",
            "Source report reached the dispatcher.",
        ],
    );
    assert_success("append ticket resolution", &comment);
    let search = harness.feature_cli("tickets", &["search", "source report"]);
    assert_success("find ticket resolution", &search);
    let page: Value = serde_json::from_slice(&search.stdout).unwrap();
    assert_eq!(page["project_id"], receipt["project_id"]);
    assert_eq!(page["items"][0]["ticket"]["id"], ticket);
    assert_eq!(page["items"][0]["matching_entry"]["kind"], "resolution");
}

fn large_targets() -> Vec<Value> {
    (0..12)
        .map(|index| {
            json!({
                "kind":"external_issue", "provider":"github", "repository":"r".repeat(512),
                "id":format!("{index}-{}", "i".repeat(500)),
                "url":format!("https://example.com/{}", "p".repeat(1000)),
            })
        })
        .collect()
}

#[test]
fn ticket_timeline_pages_fit_the_mcp_response_budget() {
    let mut harness = Harness::start();
    let receipt = harness.call(
        "nexus_tickets",
        json!({
            "action":"create", "key":"broad-assignment", "title":"Inspect many links",
            "summary":"Retain an extensive timeline."
        }),
    );
    let ticket = receipt["ticket"]["id"].as_str().unwrap();
    for index in 0..16 {
        let entry = harness.call(
            "nexus_tickets",
            json!({
                "action":"comment", "ticket_id":ticket, "key":format!("note-{index}"),
                "body":"\\".repeat(8192), "links":large_targets(),
            }),
        );
        assert_eq!(entry["ok"], true, "{entry}");
    }
    let mut after = Value::Null;
    let mut seen = 0;
    loop {
        let response = harness.request(
            "tools/call",
            json!({
                "name":"nexus_tickets","arguments":{"action":"get","ticket_id":ticket,"after":after}
            }),
        );
        let bytes = serde_json::to_vec(&response).unwrap().len();
        assert!(bytes < 1024 * 1024, "ticket page is {bytes} MCP bytes");
        let page = &response["result"]["structuredContent"];
        assert_eq!(page["ok"], true, "{page}");
        seen += page["entries"].as_array().unwrap().len();
        after = page["next_cursor"].clone();
        if after.is_null() {
            break;
        }
        assert!(seen < 16, "cursor must advance through the timeline");
    }
    assert_eq!(seen, 16);
}
