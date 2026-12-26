// @feature execution
// @spec docs/features/execution.md
// @boundary provider-fixture: validate scoped HTTP forwarding with synthetic credentials.
use super::*;
use axum::{routing::post, Json};
use serde_json::{json, Value};

#[tokio::test]
async fn gateway_reserves_only_authorized_provider_requests() {
    let upstream = start(Router::new().route(
        "/v1/responses",
        post(|headers: HeaderMap, Json(input): Json<Value>| async move {
            assert_eq!(
                headers[header::AUTHORIZATION],
                "Bearer upstream-key-fixture"
            );
            assert_eq!(input["model"], "fixture-model");
            assert_eq!(input["store"], false);
            assert_eq!(input["background"], false);
            assert_eq!(input["max_output_tokens"], 8192);
            Json(json!({"fixture":"response"}))
        }),
    ))
    .await;
    let allowed = Arc::new(Upstream {
        provider: Provider::Codex,
        model: "fixture-model".into(),
        token: "scoped-key-fixture".into(),
        credential: HeaderValue::from_static("upstream-key-fixture"),
        requests_left: Mutex::new(1),
        concurrency: Arc::new(Semaphore::new(IN_FLIGHT_REQUESTS)),
        deadline: Instant::now() + Duration::from_secs(10),
        http: reqwest::Client::builder().no_proxy().build().unwrap(),
        test_upstream: Some(format!("{}/v1/responses", upstream.0)),
    });
    let gateway = start(Router::new().fallback(proxy).with_state(allowed)).await;
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    assert_unapproved_requests(&client, &gateway.0).await;
    let result = submit(&client, &gateway.0, "/v1/responses", "fixture-model").await;
    assert_eq!(
        result.json::<Value>().await.unwrap(),
        json!({"fixture":"response"})
    );
    assert_eq!(
        submit(&client, &gateway.0, "/v1/responses", "fixture-model")
            .await
            .status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    gateway.1.abort();
    upstream.1.abort();
}

async fn assert_unapproved_requests(client: &reqwest::Client, gateway: &str) {
    assert_eq!(
        client
            .post(format!("{gateway}/v1/responses"))
            .json(&json!({"model":"fixture-model"}))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        submit(client, gateway, "/v1/models", "fixture-model")
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        submit(client, gateway, "/v1/responses", "wrong-model")
            .await
            .status(),
        StatusCode::BAD_REQUEST
    );
}

async fn submit(
    client: &reqwest::Client,
    base: &str,
    path: &str,
    model: &str,
) -> reqwest::Response {
    client
        .post(format!("{base}{path}"))
        .bearer_auth("scoped-key-fixture")
        .json(&json!({"model":model,"store":true,"background":true,"max_output_tokens":20000}))
        .send()
        .await
        .unwrap()
}

async fn start(app: Router) -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{address}"), task)
}

#[tokio::test]
async fn messages_gateway_preserves_the_fixed_anthropic_header_contract() {
    let upstream = start(Router::new().route(
        "/v1/messages",
        post(|headers: HeaderMap, Json(input): Json<Value>| async move {
            assert_eq!(headers["x-api-key"], "upstream-key-fixture");
            assert_eq!(headers["anthropic-version"], "2023-06-01");
            assert_eq!(headers["anthropic-beta"], "fixture-beta");
            assert_eq!(input["model"], "fixture-model");
            assert_eq!(input["max_tokens"], 8192);
            Json(json!({"fixture": "claude-response"}))
        }),
    ))
    .await;
    let allowed = Arc::new(Upstream {
        provider: Provider::Claude,
        model: "fixture-model".into(),
        token: "scoped-key-fixture".into(),
        credential: HeaderValue::from_static("upstream-key-fixture"),
        requests_left: Mutex::new(1),
        concurrency: Arc::new(Semaphore::new(IN_FLIGHT_REQUESTS)),
        deadline: Instant::now() + Duration::from_secs(10),
        http: reqwest::Client::builder().no_proxy().build().unwrap(),
        test_upstream: Some(format!("{}/v1/messages", upstream.0)),
    });
    let gateway = start(Router::new().fallback(proxy).with_state(allowed)).await;
    let response = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(format!("{}/v1/messages?beta=true", gateway.0))
        .bearer_auth("scoped-key-fixture")
        .header("anthropic-beta", "fixture-beta")
        .json(&json!({"model": "fixture-model", "max_tokens": 10000}))
        .send()
        .await
        .unwrap();
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"fixture":"claude-response"})
    );
    gateway.1.abort();
    upstream.1.abort();
}
