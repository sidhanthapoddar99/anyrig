mod actions;
mod live;
mod samples;

use std::time::Duration;

use anyrig_base::{files, home::Home};
use anyrig_fake::{Doors, Fake, NAME};
use anyrig_inventory::{
    Program,
    view::{ProviderView, ServiceView},
};
use axum::body::{Body, to_bytes};
use jiff::tz::TimeZone;
use tower::ServiceExt;

use super::*;

const PROVIDERS: Providers = Providers {
    names: &[NAME],
    title: |_| "Fake",
    is_built: |_| true,
    is_tried: |_| true,
    open: |_, _, _, home| Ok(Box::new(Fake::at(home.root()))),
    policy: |_| None,
    clock: |home| Box::new(Fake::at(home)),
    answer: std::time::Duration::from_secs(5),
    wake: |_| {},
};

/// One account that can start servers, for up to ten dollars a day.
const CONFIG: &str = "defaults.account = \"work\"\ncaps.day = 10\n[accounts.work]\nprovider = \"fake\"\n\
                      profile = \"p\"\nregion = \"nowhere-1\"\n";

struct Rig {
    // Before the folder, because the doors live in it.
    doors: Option<Doors>,
    fake: Fake,
    app: Arc<App>,
    key: String,
    dir: tempfile::TempDir,
}

impl Rig {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let home = Home::at(&dir.path().join("home")).expect("a home");
        let (sign_in, key) = SignIn::open(None).expect("a token");
        let program = Program {
            version: "1.2.3".to_owned(),
            providers: vec![ProviderView {
                name: NAME.to_owned(),
                title: "Fake".to_owned(),
                built: true,
                tried: true,
            }],
            newer: |_| None,
            service: |_| ServiceView::default(),
            notices: |_, _, _, _, _| Ok(Vec::new()),
        };
        let fake = Fake::at(home.root());
        let folder = dir.path().join("work");
        std::fs::create_dir(&folder).expect("made");
        let place = Place::at(folder, Some(dir.path().to_owned()));
        let inventory = Inventory::new(home, program, Box::new(fake.clone()), TimeZone::UTC);
        let inventory = inventory.in_project(place.clone());
        let app = Arc::new(App::new(
            Version::of("1.2.3"),
            inventory,
            Arc::new(sign_in),
            PROVIDERS,
            Some(place),
        ));
        Self {
            doors: None,
            fake,
            app,
            key: key.expect("a link"),
            dir,
        }
    }

    /// The project file in the folder that the service was started in.
    fn project(&self, text: &str) {
        std::fs::write(self.dir.path().join("work/anyrig.toml"), text).expect("written");
    }

    /// With an account, and with a cloud whose servers answer ssh.
    fn with_a_cloud() -> Self {
        let mut rig = Self::new();
        let config = rig.app.inventory.home().config();
        files::write_private(&config, CONFIG.as_bytes()).expect("written");
        rig.doors = Some(rig.fake.answer_ssh(6));
        rig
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
async fn the_link_works_once() {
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
}

#[test]
fn the_link_ends_after_15_minutes_and_says_so() {
    let (sign_in, key) = SignIn::open(None).expect("a token");
    let key = key.expect("a link");
    let later = |minutes| Instant::now() + Duration::from_mins(minutes);
    let refusal = sign_in.enter(&key, later(15)).expect_err("too late");
    assert_eq!(refusal.cause, Cause::NotAllowed);
    assert!(refusal.message.contains("15 minutes"), "{refusal:?}");
    sign_in.enter(&key, later(14)).expect("in time");
}

#[test]
fn a_token_ends_with_its_service_unless_it_is_handed_over() {
    let dir = tempfile::tempdir().expect("a folder");
    let home = Home::at(&dir.path().join("home")).expect("a home");
    let before = std::fs::read_dir(home.root()).expect("read").count();
    let (sign_in, key) = SignIn::open(None).expect("a token");
    let key = key.expect("a link");
    let files = || std::fs::read_dir(home.root()).expect("read").count();
    assert_eq!(files(), before, "a running service keeps it only in memory");

    // Nobody used the link yet, so the next program prints one that works.
    sign_in.hand_over(&home, 8460).expect("left");
    let left = HandedOver::take(&home).expect("it is there");
    assert_eq!(left.port, 8460);
    let (next, new) = SignIn::open(Some(left)).expect("the same token");
    let new = new.expect("a link");
    assert_ne!(new, key);
    let token = next.enter(&new, Instant::now()).expect("signed in");
    sign_in
        .check(Some(&format!("Bearer {token}")))
        .expect("it is the same token");

    // Somebody is signed in, so no new link is of any use.
    next.hand_over(&home, 8460).expect("left");
    let (last, none) = SignIn::open(HandedOver::take(&home)).expect("the same token");
    assert_eq!(none, None);
    last.check(Some(&format!("Bearer {token}")))
        .expect("the page goes on");

    // It is there for one program only, and a plain start knows no older token.
    assert!(HandedOver::take(&home).is_none());
    assert_eq!(files(), before);
    let (other, _) = SignIn::open(HandedOver::take(&home)).expect("a new token");
    other
        .check(Some(&format!("Bearer {token}")))
        .expect_err("an old token");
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
        r#"{"schema":2,"ok":true,"result":{"name":"anyrig","version":"1.2.3","schema_min":2,"schema_max":2}}"#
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
