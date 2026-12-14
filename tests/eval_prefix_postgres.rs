// @feature evals
// @feature persistence
// @spec docs/features/evals.md
// @spec docs/features/persistence.md
// @boundary typed-fixture-and-query-plan: synthetic records exercise the PostgreSQL eval search access paths.
#![cfg(feature = "postgres")]
#[path = "support/eval_record.rs"]
mod eval_record;
use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use nexus::evals::{EvalProvenance, EvalQuery};
use nexus::persistence::Store;
use serde_json::json;

#[derive(QueryableByName)]
struct QueryPlan {
    #[diesel(sql_type = diesel::sql_types::Text, column_name = "QUERY PLAN")]
    plan: String,
}

#[test]
fn postgres_eval_search_and_id_prefix_are_literal_and_indexed() {
    let url = std::env::var("NEXUS_TEST_DATABASE_URL").expect("PostgreSQL fixture URL required");
    let mut store = Store::connect(&url).unwrap();
    let project = format!("eval-prefix-{}", uuid::Uuid::new_v4());
    let actor = EvalProvenance {
        agent: "fixture".into(),
        session_id: "prefix-query".into(),
        model_id: None,
        config_hash: "prefix-fixture".into(),
    };
    let records = (0..2000)
        .map(|i| {
            let id = match i {
                0 => "Sample_%!/α".into(),
                1 => "Sample_%!/β".into(),
                2 => "sample_%!/wrong-case".into(),
                _ => format!("unrelated/{i:04}"),
            };
            let reason = match i {
                0 | 1 => "Needle_%! with uppercase text",
                2 => "NeedleXY! must not match wildcard characters",
                _ => "Synthetic prefix fixture",
            };
            eval_record::record(
                &id,
                json!({"kind":"change","motivation":{"state":"missing","reason":reason}}),
            )
        })
        .collect::<Vec<_>>();
    for batch in records.chunks(64) {
        store.record_eval_bundle(&project, batch, &actor).unwrap();
    }
    let query: EvalQuery =
        serde_json::from_value(json!({"kind":"change","id_prefix":"Sample_%!/"})).unwrap();
    let page = store.list_eval_records(&project, &query).unwrap();
    assert_eq!(
        page.records
            .iter()
            .map(|r| r.id.as_str())
            .collect::<Vec<_>>(),
        ["Sample_%!/α", "Sample_%!/β"]
    );
    assert!(page.next_cursor.is_none());
    assert!(store
        .list_eval_records("other-project", &query)
        .unwrap()
        .records
        .is_empty());
    assert_prefix_plan(&url, &project);

    assert_search_pages(&mut store, &project);
    assert_search_plan(&url, &project);
}

fn assert_search_pages(store: &mut Store, project: &str) {
    let mut search: EvalQuery =
        serde_json::from_value(json!({"search":"nEEdLe_%!","limit":1})).unwrap();
    let page = store.list_eval_records(project, &search).unwrap();
    assert_eq!(page.records[0].id, "Sample_%!/α");
    search.after = page.next_cursor;
    assert!(search.after.is_some());
    let page = store.list_eval_records(project, &search).unwrap();
    assert_eq!(page.records[0].id, "Sample_%!/β");
    assert!(page.next_cursor.is_none());
}

fn assert_prefix_plan(url: &str, project: &str) {
    let mut connection = PgConnection::establish(url).unwrap();
    // Flush GIN pending entries as autovacuum would on a mature history table.
    connection
        .batch_execute("VACUUM (ANALYZE) eval_records")
        .unwrap();
    let plan = diesel::sql_query("EXPLAIN SELECT * FROM eval_records WHERE project_id=$1 AND kind='change' AND recorded_at<='2030-01-01' AND id LIKE 'Sample!_!%!!/%' ESCAPE '!' AND substr(id,1,10)='Sample_%!/' ORDER BY id LIMIT 65")
        .bind::<diesel::sql_types::Text,_>(project).load::<QueryPlan>(&mut connection).unwrap();
    let text = plan
        .into_iter()
        .map(|r| r.plan)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        text.contains("eval_records_id_prefix") && text.contains("~>=~") && text.contains("~<~"),
        "prefix must use its index bounds: {text}"
    );
}

fn assert_search_plan(url: &str, project: &str) {
    let mut connection = PgConnection::establish(url).unwrap();
    let plan = diesel::sql_query(
        "EXPLAIN SELECT * FROM eval_records WHERE project_id=$1 AND recorded_at<='2030-01-01' AND search_text LIKE $2 ESCAPE '!' ORDER BY id LIMIT 2",
    )
    .bind::<diesel::sql_types::Text, _>(project)
    .bind::<diesel::sql_types::Text, _>("%needle!_!%!!%")
    .load::<QueryPlan>(&mut connection)
    .unwrap();
    let text = plan
        .into_iter()
        .map(|row| row.plan)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        text.contains("eval_records_search_trgm"),
        "trigram index must serve selective searches: {text}"
    );
}

#[test]
fn postgres_eval_search_timeout_leaves_the_connection_usable() {
    let url = std::env::var("NEXUS_TEST_DATABASE_URL").expect("PostgreSQL fixture URL required");
    let mut store = Store::connect(&url).unwrap();
    let mut blocker = PgConnection::establish(&url).unwrap();
    blocker
        .batch_execute("BEGIN; SET LOCAL idle_in_transaction_session_timeout = '10s'; LOCK TABLE eval_records IN ACCESS EXCLUSIVE MODE")
        .unwrap();

    let search: EvalQuery = serde_json::from_value(json!({"search":"x"})).unwrap();
    let error = store
        .list_eval_records("timeout-fixture", &search)
        .unwrap_err();
    assert!(error.to_string().contains("statement timeout"), "{error:#}");

    blocker.batch_execute("ROLLBACK").unwrap();
    let page = store.list_eval_records("timeout-fixture", &search).unwrap();
    assert!(page.records.is_empty());
}
