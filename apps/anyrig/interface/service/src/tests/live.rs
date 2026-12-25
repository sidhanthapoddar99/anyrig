//! What an open page hears without asking again.

use std::time::Instant;

use anyrig_config::Config;
use anyrig_types::money::Usd;
use axum::body::BodyDataStream;
use futures_core::Stream;
use std::{future::poll_fn, pin::Pin};

use super::*;

/// The answer of `/api/live`, line by line.
struct Lines {
    body: BodyDataStream,
    before: Vec<u8>,
}

impl Lines {
    /// The next line, or nothing when the answer has ended.
    async fn next(&mut self) -> Option<Value> {
        loop {
            if let Some(end) = self.before.iter().position(|byte| *byte == b'\n') {
                let line: Vec<_> = self.before.drain(..=end).collect();
                return Some(serde_json::from_slice(&line).expect("a line of JSON"));
            }
            let more = poll_fn(|cx| Pin::new(&mut self.body).poll_next(cx)).await?;
            self.before.extend(more.expect("bytes"));
        }
    }

    /// Fails when it takes as long as a page would wait for the line from time to time.
    async fn soon(&mut self) -> Value {
        let next = tokio::time::timeout(Duration::from_secs(1), self.next());
        next.await.expect("within a second").expect("a line")
    }
}

impl Rig {
    async fn listen(&self, token: &str) -> Lines {
        let request = Request::get("/api/live")
            .header(header::HOST, "127.0.0.1:8460")
            .header(header::AUTHORIZATION, format!("Bearer {token}"));
        let request = request.body(Body::empty()).expect("a request");
        let answer = router(self.app.clone()).oneshot(request).await;
        let answer = answer.expect("an answer");
        assert_eq!(answer.status(), StatusCode::OK);
        Lines {
            body: answer.into_body().into_data_stream(),
            before: Vec::new(),
        }
    }

    pub(super) async fn first_line(&self, token: &str) -> Value {
        self.listen(token).await.next().await.expect("a line")
    }

    /// What `run` does beside answering.
    fn watched(&self) -> tokio::task::JoinHandle<()> {
        tokio::spawn(crate::live::watch_the_home(self.app.clone()))
    }
}

#[tokio::test]
async fn the_first_line_has_everything_and_only_for_who_is_signed_in() {
    let rig = Rig::with_a_cloud();
    // An answer that was let through would go on for ever.
    let refused = tokio::time::timeout(Duration::from_secs(5), rig.get("/api/live", "0000"));
    let (status, _) = refused.await.expect("it ends");
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let token = rig.token().await;
    let line = rig.first_line(&token).await;
    assert_eq!((&line["schema"], &line["ok"]), (&1.into(), &true.into()));
    assert_eq!(line["result"]["version"], "1.2.3");
    assert_eq!(line["result"]["jobs"], serde_json::json!([]));
    assert_eq!(line["result"]["snapshot"]["computer"]["version"], "1.2.3");
}

#[tokio::test]
async fn a_change_by_another_anyrig_reaches_an_open_page_within_a_second() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    let _watching = rig.watched();
    let mut page = rig.listen(&token).await;
    page.next().await.expect("the first line");
    // Until the marks are known, a line may come that has nothing new in it.
    tokio::time::sleep(Duration::from_millis(600)).await;

    // Another program on this computer starts a server and says nothing to the service.
    let home = rig.app.inventory.home().clone();
    let other = Jobs::new(PROVIDERS, home.clone(), None, || {});
    let form = anyrig_actions::form::Form {
        server_type: anyrig_fake::TYPE.to_owned(),
        time: "2h".to_owned(),
        ..anyrig_actions::form::Form::default()
    };
    let most = Usd::from_micros(720_000);
    other.start("k", &form, most, None).expect("begun");
    let mut line = page.soon().await;
    while line["result"]["snapshot"]["servers"][0]["state"] != "proved" {
        line = page.soon().await;
    }
    // It is no work of this service.
    assert_eq!(line["result"]["jobs"], serde_json::json!([]));

    // Somebody edits the file by hand.
    let config = home.config();
    let more = CONFIG.replace("caps.day = 10", "caps.day = 11");
    files::write_private(&config, more.as_bytes()).expect("written");
    Config::read(&config, &[NAME]).expect("a config");
    let day = |line: &Value| line["result"]["snapshot"]["limits"][0]["cap"].clone();
    while day(&line) != 11_000_000 {
        line = page.soon().await;
    }
}

/// Reading makes and deletes files too, and that is no news.
#[tokio::test]
async fn while_nothing_changes_the_page_hears_little() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    rig.started(&token, "first").await;
    let _watching = rig.watched();
    let mut page = rig.listen(&token).await;
    let began = Instant::now();
    let mut lines = 0;
    while began.elapsed() < Duration::from_secs(3) {
        let next = tokio::time::timeout(Duration::from_secs(1), page.next());
        if next.await.is_ok() {
            lines += 1;
        }
    }
    assert!(lines <= 2, "{lines} lines");
}

/// An open page must not hold the service up, and has to hear that it is over.
#[tokio::test]
async fn the_answer_ends_when_the_service_stops() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    let mut page = rig.listen(&token).await;
    page.next().await.expect("the first line");
    rig.app.closing.send_replace(true);
    let end = tokio::time::timeout(Duration::from_secs(1), async {
        while page.next().await.is_some() {}
    });
    end.await.expect("it ends");
}
