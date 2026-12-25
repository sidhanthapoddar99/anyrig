//! Starts, extensions and ends through the service, and everybody who must not get one.

use std::{collections::HashSet, thread};

use anyrig_fake::{Operation, TYPE, Trouble};
use anyrig_store::{Row, Store};
use anyrig_types::{id::RecordId, record::Record, server::ServerState};
use serde_json::json;

use super::*;

/// Every address that changes something or spends money, with what a page would send there.
fn all_actions(id: &str) -> Vec<(&'static str, Value)> {
    let form = json!({"server_type": TYPE, "time": "2h", "name": "demo"});
    let end = "2026-01-02T00:00:00Z";
    vec![
        ("/api/start/quote", form.clone()),
        ("/api/start/offers", json!({})),
        (
            "/api/start",
            json!({"key": "k", "form": form, "most": 720_000}),
        ),
        ("/api/extend/quote", json!({"id": id, "time": "1h"})),
        (
            "/api/extend",
            json!({"key": "k", "id": id, "end": end, "most": 9_000_000}),
        ),
        ("/api/end/quote", json!({"ids": [id]})),
        (
            "/api/end",
            json!({"key": "k", "ids": [id], "typed": "first"}),
        ),
        ("/api/jobs/stop", json!({"key": "k"})),
        ("/api/jobs/forget", json!({"key": "k"})),
        ("/api/settings", json!({"key": "caps.day", "value": 900})),
        // These change nothing, but they ask the provider with the person's login.
        ("/api/accounts/check", json!({})),
        ("/api/types", json!({})),
        ("/api/everything", json!({})),
        ("/api/bill", json!({"ask": "again", "agreed": 20_000})),
        ("/api/still-billing", json!({})),
        ("/api/credits/read", json!({"ask": "again"})),
        (
            "/api/credits/add",
            json!({"account": "work", "name": "Mine", "amount": "5", "unit": "", "expires": ""}),
        ),
        ("/api/credits/remove", json!({"id": id})),
        ("/api/report", json!({})),
        ("/api/report/file", json!({})),
        ("/api/background", json!({"asks": true, "all": true})),
        ("/api/background/show", json!({"id": id})),
        ("/api/background/output", json!({"id": id, "errors": false})),
        ("/api/background/stop", json!({"id": id, "typed": "0000"})),
    ]
}

impl Rig {
    pub(super) async fn act(&self, path: &str, token: &str, body: &Value) -> Result<Value, Value> {
        let (_, text) = self.post(path, token, &body.to_string()).await;
        let mut answer: Value = serde_json::from_str(&text).expect("JSON");
        if answer["ok"] == true {
            return Ok(answer["result"].take());
        }
        let field = answer["field"].take();
        let mut error = answer["error"].take();
        error["field"] = field;
        Err(error)
    }

    /// Waits until the job is finished.
    pub(super) async fn result(&self, key: &str) -> Value {
        for _ in 0..6000 {
            let jobs = serde_json::to_value(self.app.jobs.list()).expect("JSON");
            let mut jobs = jobs.as_array().expect("a list").iter();
            let job = jobs.find(|job| job["key"] == key).expect("a job");
            if job["state"] != "running" && job["state"] != "stopping" {
                return job.clone();
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("{key} is still at work");
    }

    pub(super) async fn started(&self, token: &str, name: &str) -> String {
        let form = json!({"server_type": TYPE, "time": "2h", "name": name});
        let start = json!({"key": name, "form": form, "most": 720_000});
        self.act("/api/start", token, &start).await.expect("begun");
        let job = self.result(name).await;
        assert_eq!(job["state"], "done", "{job}");
        job["servers"][0].as_str().expect("an ID").to_owned()
    }

    fn record(&self, id: &str) -> Record {
        let store = Store::open(self.app.inventory.home()).expect("a store");
        match store.get(&id.parse().expect("an ID")) {
            Ok(Some(Row::Sound(record))) => *record,
            other => panic!("no record: {other:?}"),
        }
    }

    /// Everything that a request could have changed.
    fn stands(&self) -> String {
        let home = self.app.inventory.home();
        let config = std::fs::read_to_string(home.config()).expect("read");
        let records = Store::open(home).expect("a store").list(false);
        let (starts, left) = (self.fake.starts(), self.fake.left());
        format!("{config}{:?}{starts}{left:?}", records.expect("read").sound)
    }

    /// Sends every action with this change to the request, and expects this refusal and nothing else.
    async fn all_refused(&self, status: StatusCode, change: impl Fn(&mut Request)) {
        let id = self.app.inventory.read().expect("read").servers[0]
            .id
            .clone();
        let before = self.stands();
        let token = self.app.sign_in.token().to_owned();
        for (path, body) in all_actions(id.as_str()) {
            let mut request = Request::post(path)
                .header(header::HOST, "127.0.0.1:8460")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .expect("a request");
            change(&mut request);
            let (got, text) = self.send(request).await;
            assert_eq!(got, status, "{path}: {text}");
            assert!(text.contains(r#""ok":false"#), "{path}: {text}");
        }
        assert_eq!(self.stands(), before);
        assert_eq!(self.app.jobs.list().len(), 1, "only the first start");
    }
}

fn set(request: &mut Request, name: &'static str, value: &str) {
    let value = HeaderValue::from_bytes(value.as_bytes()).expect("a header");
    request.headers_mut().insert(name, value);
}

/// Another user of this computer reaches the port, and does not have the token.
#[tokio::test]
async fn without_the_token_nothing_starts_and_nothing_ends() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    rig.started(&token, "first").await;
    for wrong in ["", "Bearer ", "Bearer 0000", &token] {
        rig.all_refused(StatusCode::UNAUTHORIZED, |request| {
            set(request, "authorization", wrong);
        })
        .await;
    }
    rig.all_refused(StatusCode::UNAUTHORIZED, |request| {
        request.headers_mut().remove(header::AUTHORIZATION);
    })
    .await;
}

/// Another page in the same browser. Even one that had learned the token gets nothing.
#[tokio::test]
async fn another_page_in_the_same_browser_brings_nothing_about() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    rig.started(&token, "first").await;
    for site in ["cross-site", "same-site", "", "\u{e9}"] {
        rig.all_refused(StatusCode::FORBIDDEN, |request| {
            set(request, "sec-fetch-site", site);
        })
        .await;
    }
    for origin in [
        "https://evil.example",
        "null",
        // Another program on this computer, and the same port under another scheme.
        "http://127.0.0.1:3000",
        "https://127.0.0.1:8460",
        "http://localhost:8460",
    ] {
        rig.all_refused(StatusCode::FORBIDDEN, |request| {
            set(request, "origin", origin);
        })
        .await;
    }
    // A form of another page can send this without asking first, and it is no JSON then.
    rig.all_refused(StatusCode::BAD_REQUEST, |request| {
        set(request, "content-type", "text/plain");
    })
    .await;
}

/// A page whose own name points at 127.0.0.1.
#[tokio::test]
async fn a_page_under_another_hosts_name_brings_nothing_about() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    rig.started(&token, "first").await;
    for host in [
        "evil.example",
        "evil.example:8460",
        "127.0.0.1.evil.example",
    ] {
        rig.all_refused(StatusCode::FORBIDDEN, |request| set(request, "host", host))
            .await;
        rig.all_refused(StatusCode::FORBIDDEN, |request| {
            set(request, "host", host);
            set(request, "sec-fetch-site", "same-origin");
        })
        .await;
    }
}

/// An open page outlives an update, and could mean something else by the same words.
#[tokio::test]
async fn a_page_of_another_version_brings_nothing_about() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    rig.started(&token, "first").await;
    for version in ["1.2.2", "", "1.2.3-dev"] {
        rig.all_refused(StatusCode::BAD_REQUEST, |request| {
            set(request, "anyrig-page", version);
        })
        .await;
    }
}

/// A browser sends a GET on its own, for a link or for a picture.
#[tokio::test]
async fn no_get_changes_anything() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    let id = rig.started(&token, "first").await;
    let before = rig.stands();
    for (path, _) in all_actions(&id) {
        for query in ["", "?key=k", "?id=x&typed=first"] {
            let (status, _) = rig.get(&format!("{path}{query}"), &token).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}{query}");
        }
    }
    assert_eq!(rig.stands(), before);
}

#[tokio::test]
async fn the_page_itself_quotes_starts_extends_and_ends() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    let form = json!({"server_type": TYPE, "time": "2h", "name": "demo", "labels": "run=7"});
    let quote = rig.act("/api/start/quote", &token, &form).await;
    let most = quote.expect("a quote")["most"].clone();
    assert_eq!(rig.fake.starts(), 0);
    let start = json!({"key": "k", "form": form, "most": most});
    // Two pages with one key, at the same moment.
    let (first, second) = tokio::join!(
        rig.act("/api/start", &token, &start),
        rig.act("/api/start", &token, &start)
    );
    assert_eq!(
        first.expect("begun")["began_at"],
        second.expect("begun")["began_at"]
    );
    let job = rig.result("k").await;
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(rig.fake.starts(), 1);
    let id = job["servers"][0].as_str().expect("an ID").to_owned();
    assert_eq!(rig.record(&id).labels["run"], "7");

    let ask = json!({"id": id, "time": "1h"});
    let quote = rig.act("/api/extend/quote", &token, &ask).await;
    let quote = quote.expect("a quote");
    let extend = json!({"key": "e", "id": id, "end": quote["end"], "most": quote["most"]});
    for _ in 0..2 {
        rig.act("/api/extend", &token, &extend)
            .await
            .expect("begun");
    }
    let job = rig.result("e").await;
    assert_eq!(job["state"], "done", "{job}");
    let record = rig.record(&id);
    let server = record.server().expect("a server");
    assert_eq!(
        server.proved_end.map(|end| json!(end)),
        Some(quote["end"].clone())
    );

    let end = |typed: &str| json!({"key": "x", "ids": [id], "typed": typed});
    let refused = rig.act("/api/end", &token, &end("demos")).await;
    assert_eq!(refused.expect_err("another name")["cause"], "usage");
    assert_eq!(rig.fake.left().len(), 1);
    rig.act("/api/end", &token, &end("demo"))
        .await
        .expect("begun");
    assert_eq!(rig.result("x").await["state"], "done");
    assert_eq!(rig.fake.left(), []);
    rig.act("/api/jobs/forget", &token, &json!({"key": "x"}))
        .await
        .expect("off the screen");
}

#[tokio::test]
async fn a_start_needs_the_project_file_that_the_page_saw_with_the_price() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    let form = json!({"server_type": TYPE, "time": "2h", "name": "demo"});
    let file =
        |day: &str| format!("name = \"loom\"\nproviders = [\"fake\"]\n[caps]\nday = {day}\n");
    rig.project(&file("5"));
    let quote = rig.act("/api/start/quote", &token, &form).await;
    let quote = quote.expect("a quote");
    assert_eq!(quote["project"]["name"], "loom");
    let start = |key: &str, project: &Value| json!({"key": key, "form": form, "most": quote["most"], "project": project});
    // A page that says nothing about it has not seen it. And the file can change after the price.
    let refused = rig
        .act("/api/start", &token, &start("a", &Value::Null))
        .await;
    assert_eq!(refused.expect_err("not seen")["cause"], "project");
    rig.project(&file("50"));
    let refused = rig
        .act("/api/start", &token, &start("b", &quote["project"]))
        .await;
    assert_eq!(refused.expect_err("changed")["cause"], "project");
    assert_eq!((rig.fake.starts(), rig.app.jobs.list().len()), (0, 0));

    rig.project(&file("5"));
    let begun = rig
        .act("/api/start", &token, &start("c", &quote["project"]))
        .await;
    begun.expect("begun");
    let job = rig.result("c").await;
    assert_eq!(job["state"], "done", "{job}");
    let id = job["servers"][0].as_str().expect("an ID");
    assert_eq!(rig.record(id).project.as_deref(), Some("loom"));
}

#[tokio::test]
async fn a_look_answers_what_the_accounts_say_and_changes_nothing() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    let id = rig.started(&token, "first").await;
    rig.fake.start_by_hand("theirs");
    let before = rig.stands();
    let look = |path: &'static str, body: Value| {
        let (rig, token) = (&rig, &token);
        async move { rig.act(path, token, &body).await.expect("an answer") }
    };

    let accounts = look("/api/accounts/check", json!({})).await;
    assert_eq!(accounts[0]["account"], "work");
    assert_eq!(accounts[0]["state"], "ready");
    let types = look("/api/types", json!({"need": "cpus=2"})).await;
    assert_eq!(types["types"][0]["server_type"], TYPE);
    let types = look("/api/types", json!({"need": "cpus=64"})).await;
    assert_eq!(types["types"], json!([]));
    let refused = rig
        .act("/api/types", &token, &json!({"need": "cpus=many"}))
        .await;
    assert_eq!(refused.expect_err("no need")["cause"], "usage");

    let all = look("/api/everything", json!({})).await;
    let things = all[0]["things"].as_array().expect("a list");
    let whose = |its: &Value| (its["whose"].clone(), its["server"].clone());
    let whose: Vec<_> = things.iter().map(whose).collect();
    assert!(whose.contains(&(json!("ours"), json!(id))), "{all}");
    assert!(
        whose.contains(&(json!("somebody-else"), Value::Null)),
        "{all}"
    );
    assert_eq!(rig.stands(), before);
}

/// A page that opens shows what is kept. It pays only with the price that a person saw.
#[tokio::test]
async fn a_bill_goes_out_only_with_the_price_that_the_page_showed() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    let ask = |ask: &str, agreed: u64| json!({"month": null, "ask": ask, "agreed": agreed});
    let kept = rig.act("/api/bill", &token, &ask("kept", 0)).await;
    let price = kept.expect("what is kept")["next_question"].clone();
    assert_eq!(price, 20_000);
    for (how, agreed) in [("again", 0), ("if-old", 0), ("again", 19_999)] {
        let why = rig.act("/api/bill", &token, &ask(how, agreed)).await;
        assert_eq!(why.expect_err("refused")["cause"], "usage");
    }
    let without = json!({"month": null, "ask": "again"});
    rig.act("/api/bill", &token, &without)
        .await
        .expect_err("no price, no question");
    assert_eq!(rig.fake.bill_questions(), 0);
    let bill = rig.act("/api/bill", &token, &ask("again", 20_000)).await;
    assert_eq!(bill.expect("a bill")["accounts"][0]["state"], "not-final");
    assert_eq!(rig.fake.bill_questions(), 1);
}

#[tokio::test]
async fn a_refusal_has_its_cause_and_its_field() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    let form = json!({"server_type": "t3.smal", "time": "2h"});
    let refused = rig.act("/api/start/quote", &token, &form).await;
    let refused = refused.expect_err("no such type");
    assert_eq!(refused["cause"], "wrong-region");
    assert_eq!(refused["field"], "server_type");
    let form = json!({"server_type": TYPE, "time": "2h"});
    rig.fake.raise_price();
    let start = json!({"key": "k", "form": form, "most": 720_000});
    rig.act("/api/start", &token, &start).await.expect("begun");
    let job = rig.result("k").await;
    assert_eq!(job["failure"]["refusal"]["cause"], "cap-reached", "{job}");
    assert_eq!(rig.fake.starts(), 0);
}

#[tokio::test]
async fn a_start_that_is_stopped_ends_what_it_started() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    rig.fake.make_trouble(Operation::Start, Trouble::Silent);
    let form = json!({"server_type": TYPE, "time": "2h"});
    let start = json!({"key": "k", "form": form, "most": 720_000});
    rig.act("/api/start", &token, &start).await.expect("begun");
    while rig.fake.starts() == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let told = rig
        .act("/api/jobs/stop", &token, &json!({"key": "k"}))
        .await;
    assert_eq!(told.expect("told")["state"], "stopping");
    assert_eq!(rig.result("k").await["state"], "stopped");
    assert_eq!(rig.fake.left(), []);
}

/// Many starts at once through the service. The provider's own bill shows whether the caps held.
#[tokio::test(flavor = "multi_thread")]
async fn a_storm_of_starts_never_passes_a_cap() {
    let rig = Rig::with_a_cloud();
    let config = rig.app.inventory.home().config();
    // Room for five servers of two hours.
    let five = CONFIG.replace("caps.day = 10", "caps.day = 3.6");
    files::write_private(&config, five.as_bytes()).expect("written");
    let token = rig.token().await;
    let form = json!({"server_type": TYPE, "time": "2h", "project": "storm"});
    let keys: Vec<_> = (0..12).map(|at| format!("key-{at}")).collect();
    let storm = keys.iter().flat_map(|key| [key, key]).map(|key| {
        let start = json!({"key": key, "form": form, "most": 720_000});
        let request = Request::post("/api/start")
            .header(header::HOST, "127.0.0.1:8460")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(start.to_string()))
            .expect("a request");
        tokio::spawn(router(rig.app.clone()).oneshot(request))
    });
    for sent in storm.collect::<Vec<_>>() {
        let answer = sent.await.expect("sent").expect("an answer");
        assert_eq!(answer.status(), StatusCode::OK);
    }
    let (mut done, mut refused) = (HashSet::new(), 0);
    for key in &keys {
        let job = rig.result(key).await;
        if job["state"] == "done" {
            done.insert(job["servers"][0].as_str().expect("an ID").to_owned());
        } else {
            assert_eq!(job["failure"]["refusal"]["cause"], "cap-reached", "{job}");
            refused += 1;
        }
    }
    assert_eq!((done.len(), refused), (5, 7));
    assert_eq!((rig.fake.starts(), rig.fake.left().len()), (5, 5));
    let proved = |id: &String| {
        let record = rig.record(id);
        record
            .server()
            .is_some_and(|it| it.state == ServerState::Proved)
    };
    assert!(done.iter().all(proved));
    // Every one of them runs to its end, and the bill stays under the cap.
    rig.fake.pass_time(jiff::SignedDuration::from_hours(3));
    assert!(rig.fake.bill().micros() <= 3_600_000, "{}", rig.fake.bill());
}

/// The person closed the page, and the work goes on.
#[tokio::test]
async fn a_start_goes_on_without_a_page_and_is_there_again_for_the_next_one() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    let form = json!({"server_type": TYPE, "time": "2h", "name": "demo"});
    let start = json!({"key": "k", "form": form, "most": 720_000});
    rig.act("/api/start", &token, &start).await.expect("begun");
    let jobs = rig.app.jobs();
    thread::spawn(move || {
        while jobs.is_at_work() {
            thread::yield_now();
        }
    })
    .join()
    .expect("it ends on its own");
    let line = rig.first_line(&token).await;
    assert_eq!(line["result"]["jobs"][0]["title"], "demo was started");
    let id: RecordId =
        serde_json::from_value(line["result"]["jobs"][0]["servers"][0].clone()).expect("an ID");
    assert_eq!(line["result"]["snapshot"]["servers"][0]["id"], id.as_str());
}
