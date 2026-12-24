use axum::body::{Body, to_bytes};
use tower::ServiceExt;

use super::*;

async fn ask(host: &str, path: &str) -> (StatusCode, String) {
    let request = Request::builder()
        .uri(path)
        .header(header::HOST, host)
        .body(Body::empty())
        .expect("a request");
    let response = router(Version::of("1.2.3"))
        .oneshot(request)
        .await
        .expect("an answer");
    let status = response.status();
    let body = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("a body");
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn says_its_version_in_the_envelope() {
    let (status, body) = ask("127.0.0.1:8460", "/api/version").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        r#"{"schema":1,"ok":true,"result":{"name":"anyrig","version":"1.2.3","schema_min":1,"schema_max":1}}"#
    );
}

#[tokio::test]
async fn an_unknown_api_path_is_a_refusal_in_json() {
    let (status, body) = ask("localhost:8460", "/api/servers").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        body.contains(r#""ok":false,"error":{"cause":"not-found""#),
        "{body}"
    );
}

#[tokio::test]
async fn another_hosts_name_reads_nothing() {
    for host in [
        "evil.example",
        "evil.example:8460",
        "127.0.0.1.evil.example",
        "",
    ] {
        for path in ["/api/version", "/"] {
            let (status, body) = ask(host, path).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{host:?} {path}");
            assert!(!body.contains("1.2.3"));
        }
    }
}

#[tokio::test]
async fn a_page_address_gives_the_app_and_a_missing_file_does_not() {
    let (status, body) = ask("127.0.0.1", "/some/page").await;
    // The app may not be built where the tests run, and then the page says how to build it.
    assert!(
        [StatusCode::OK, StatusCode::SERVICE_UNAVAILABLE].contains(&status),
        "{status}"
    );
    assert!(body.contains("<title>anyrig</title>"), "{body}");
    assert_eq!(
        ask("127.0.0.1", "/assets/none.js").await.0,
        StatusCode::NOT_FOUND
    );
}
