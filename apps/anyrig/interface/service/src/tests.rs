use anyrig_base::{clock::SystemClock, home::Home};
use anyrig_inventory::Program;
use axum::body::{Body, to_bytes};
use jiff::tz::TimeZone;
use tower::ServiceExt;

use super::*;

struct Rig {
    _dir: tempfile::TempDir,
    app: Arc<App>,
    key: String,
}

impl Rig {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let (sign_in, key) = SignIn::open(&home).expect("a token");
        let program = Program {
            version: "1.2.3".to_owned(),
            providers: Vec::new(),
            newer: |_| None,
        };
        let inventory = Inventory::new(home, program, Box::new(SystemClock), TimeZone::UTC);
        let app = Arc::new(App {
            version: Version::of("1.2.3"),
            inventory,
            sign_in,
        });
        Self {
            _dir: dir,
            app,
            key,
        }
    }

    async fn send(&self, request: Request) -> (StatusCode, String) {
        let response = router(self.app.clone())
            .oneshot(request)
            .await
            .expect("an answer");
        let status = response.status();
        let body = to_bytes(response.into_body(), 1 << 20)
            .await
            .expect("a body");
        (status, String::from_utf8_lossy(&body).into_owned())
    }

    async fn get(&self, path: &str, token: &str) -> (StatusCode, String) {
        let request = Request::get(path)
            .header(header::HOST, "127.0.0.1:8460")
            .header(header::AUTHORIZATION, format!("Bearer {token}"));
        self.send(request.body(Body::empty()).expect("a request"))
            .await
    }

    async fn post(&self, path: &str, token: &str, body: &str) -> (StatusCode, String) {
        let request = Request::post(path)
            .header(header::HOST, "127.0.0.1:8460")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json");
        self.send(
            request
                .body(Body::from(body.to_owned()))
                .expect("a request"),
        )
        .await
    }

    async fn token(&self) -> String {
        let (status, body) = self
            .post("/api/sign-in", "", &format!(r#"{{"key":"{}"}}"#, self.key))
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let body: Value = serde_json::from_str(&body).expect("JSON");
        body["result"]["token"]
            .as_str()
            .expect("a token")
            .to_owned()
    }
}

async fn ask(host: &str, path: &str) -> (StatusCode, String) {
    let request = Request::get(path).header(header::HOST, host);
    Rig::new()
        .send(request.body(Body::empty()).expect("a request"))
        .await
}

#[tokio::test]
async fn nobody_reads_or_changes_anything_without_signing_in() {
    let rig = Rig::new();
    for token in ["", "0000", &"0".repeat(64)] {
        for (status, body) in [
            rig.get("/api/snapshot", token).await,
            rig.post("/api/settings", token, r#"{"key":"caps.day","value":900}"#)
                .await,
        ] {
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            assert!(body.contains(r#""cause":"not-allowed""#), "{body}");
        }
    }
    assert!(!rig.app.inventory.home().config().exists());
}

#[tokio::test]
async fn the_link_works_once_and_its_token_lasts() {
    let rig = Rig::new();
    let wrong = rig.post("/api/sign-in", "", r#"{"key":"wrong"}"#).await;
    assert_eq!(wrong.0, StatusCode::FORBIDDEN);
    let token = rig.token().await;
    let again = format!(r#"{{"key":"{}"}}"#, rig.key);
    assert_eq!(
        rig.post("/api/sign-in", "", &again).await.0,
        StatusCode::FORBIDDEN
    );
    let (status, body) = rig.get("/api/snapshot", &token).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(r#""servers":[]"#), "{body}");
    // The same home after a restart knows the token, and gives a new key.
    let (after, key) = SignIn::open(rig.app.inventory.home()).expect("a token");
    assert_ne!(key, rig.key);
    after
        .check(Some(&format!("Bearer {token}")))
        .expect("still signed in");
}

#[tokio::test]
async fn a_change_answers_with_what_counts_now() {
    let rig = Rig::new();
    let token = rig.token().await;
    let (status, body) = rig
        .post(
            "/api/settings",
            &token,
            r#"{"key":"caps.day","value":"7.5"}"#,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains(r#""span":"day","cap":7500000"#), "{body}");
    for wrong in [r#"{"key":"caps.day","value":"-1"}"#, "{", r#"{"key":1}"#] {
        let (status, body) = rig.post("/api/settings", &token, wrong).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(body.contains(r#""ok":false"#), "{body}");
    }
}

#[tokio::test]
async fn every_answer_under_api_has_the_envelope() {
    let rig = Rig::new();
    for (status, body) in [
        rig.post("/api/nothing", "", "{}").await,
        rig.post("/api/version", "", "{}").await,
        rig.get("/api/sign-in", "").await,
    ] {
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains(r#""ok":false"#), "{body}");
    }
    let (status, body) = rig.get("/api/pages", "").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(r#""id":"overview""#), "{body}");
}

#[test]
fn every_setting_stands_on_a_page_that_exists() {
    let rig = Rig::new();
    let settings = rig.app.inventory.read().expect("a snapshot").settings;
    for one in settings.fields {
        let address = format!("settings/{}", one.field.page);
        assert!(anyrig_pages::find(&address).is_some(), "{address}");
    }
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
