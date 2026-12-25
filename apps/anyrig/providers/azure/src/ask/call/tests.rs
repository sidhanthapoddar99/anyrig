mod kept;

use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener},
    path::Path,
    process::Command,
    sync::{Arc, Mutex},
};

use anyrig_base::{budget, files, home::Home, pace::Pace};
use anyrig_http::Place;
use anyrig_provider_contract::Provider;
use serde_json::json;

use super::*;

const ID: &str = "00000000-0000-0000-0000-00000000000a";

/// A clock that nobody waits for.
struct Quick(Mutex<Timestamp>);

impl Quick {
    fn new() -> Self {
        Self(Mutex::new("2026-12-25T12:00:00Z".parse().expect("a time")))
    }
}

#[async_trait::async_trait]
impl Clock for Quick {
    fn now(&self) -> Timestamp {
        *self.0.lock().expect("the time")
    }

    async fn sleep(&self, time: SignedDuration) {
        *self.0.lock().expect("the time") += time;
    }
}

/// Azure on this computer. It answers the first requests with these numbers, and the others with a yes.
fn azure(mut answers: Vec<u16>) -> (SocketAddr, Arc<Mutex<Vec<String>>>) {
    azure_says(move |_| {
        let status = if answers.is_empty() {
            200
        } else {
            answers.remove(0)
        };
        (status, json!({}))
    })
}

/// The same with an answer for each request, which it gets as its method and its path in small letters.
fn azure_says(
    mut answer: impl FnMut(&str) -> (u16, Value) + Send + 'static,
) -> (SocketAddr, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let at = listener.local_addr().expect("its address");
    let asked = Arc::new(Mutex::new(Vec::new()));
    let lines = Arc::clone(&asked);
    // It ends with the program of the tests.
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && stream.read_exact(&mut byte).is_ok() {
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).to_ascii_lowercase();
            let length = head.split("content-length: ").nth(1);
            let length = length.and_then(|rest| rest.lines().next()?.parse().ok());
            let _ = stream.read_exact(&mut vec![0; length.unwrap_or(0)]);
            let method = head.split(' ').next().unwrap_or_default().to_owned();
            lines.lock().expect("the lines").push(method);
            let (status, body) = answer(head.split(" http/1.1").next().unwrap_or_default());
            let body = body.to_string();
            let answer = format!(
                "HTTP/1.1 {status} It\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    (at, asked)
}

/// An `az` that gives a token. Another program writes the file that runs, because one that this program has open could
/// not be started.
fn az(folder: &Path) -> PathBuf {
    let program = folder.join("az");
    let said = json!({"accessToken": "a", "expires_on": 4_000_000_000_i64, "subscription": ID});
    let text = folder.join("text");
    std::fs::write(&text, format!("#!/bin/sh\necho '{said}'\n")).expect("written");
    let mut sh = Command::new("sh");
    sh.args(["-c", "cat \"$1\" >\"$2\" && chmod 700 \"$2\"", "sh"]);
    let made = sh.args([text.as_path(), &program]).status();
    assert!(made.expect("sh starts").success());
    program
}

fn caller(folder: &Path, at: SocketAddr) -> Caller {
    Caller {
        client: Client::new(Place::At(at)),
        login: Login::new(ID.to_owned(), Some(az(folder))),
        clock: Box::new(Quick::new()),
        manners: Manners::of(&home(folder), "azure", ID),
        patience: SignedDuration::from_secs(60),
        prices: folder.join("prices"),
        services_at: Mutex::new(None),
        leaving: Mutex::new(BTreeSet::new()),
        signing: Signing::default(),
    }
}

fn home(folder: &Path) -> Home {
    Home::at(&folder.join("home")).expect("a home")
}

/// Only a person asks for a second start, so a start goes out once, whatever the answer is.
#[tokio::test]
async fn a_start_goes_out_once() {
    for (status, kind) in [
        (429, FailureKind::RateLimited),
        (503, FailureKind::NoAnswer),
        (401, FailureKind::LoginExpired),
    ] {
        let folder = tempfile::tempdir().expect("a folder");
        let (at, asked) = azure(vec![status]);
        let caller = caller(folder.path(), at);
        let no = caller.start("/start", &json!({}), "start it").await;
        assert_eq!(no.expect_err("refused").failure.kind, kind, "{status}");
        assert_eq!(*asked.lock().expect("the lines"), ["put"], "{status}");
    }
}

/// Every request that really goes out is counted, also one that is sent again, and everybody hears of a refusal.
#[tokio::test]
async fn each_request_is_counted_where_azure_counts_it() {
    let folder = tempfile::tempdir().expect("a folder");
    let (at, asked) = azure(vec![200, 429, 429]);
    let caller = caller(folder.path(), at);
    let pace = Pace::of(&home(folder.path()), "azure", ID);
    caller.get("/one", "read it").await.expect("read");
    assert!(pace.rest().is_zero());
    let end = caller.change("DELETE", "/one", None, "end it").await;
    end.expect("ended");
    assert!(!pace.rest().is_zero());
    let asked = asked.lock().expect("the lines").clone();
    assert_eq!(asked, ["get", "delete", "delete", "delete"]);
    let used = budget::used(home(folder.path()).root(), &*caller.clock);
    let used: Vec<_> = used
        .iter()
        .map(|its| {
            (
                its.bucket.as_str(),
                its.last_minute,
                its.refused_at.is_some(),
            )
        })
        .collect();
    assert_eq!(used, [("deletes", 3, true), ("reads", 1, false)]);
}

/// Somebody who looks around gets the list of the day. A start only takes one of a moment ago, and whoever wants a
/// new one always asks.
#[tokio::test]
async fn a_start_never_goes_by_the_prices_of_yesterday() {
    for (minutes, asks) in [
        (0, [false, false, true]),
        (4, [false, false, true]),
        (6, [false, true, true]),
        (24 * 60, [true, true, true]),
    ] {
        for (which, asks) in asks.into_iter().enumerate() {
            let folder = tempfile::tempdir().expect("a folder");
            let (at, asked) = azure(Vec::new());
            let caller = caller(folder.path(), at);
            files::private_folder(&caller.prices).expect("a folder");
            let kept = json!({
                "version": 1, "subscription": ID, "region": "eastus", "address": null, "disks": {}, "sizes": [],
                "at": caller.clock.now() - SignedDuration::from_mins(minutes),
            });
            let file = caller.prices.join(format!("azure-{ID}-eastus.json"));
            files::write_private(&file, kept.to_string().as_bytes()).expect("written");
            let provider = crate::Azure { caller };
            let said = match which {
                0 => provider.offers("eastus").await,
                1 => provider.offers_of("eastus", "Standard_D2s_v5", None).await,
                _ => provider.offers_anew("eastus").await,
            };
            // Nothing that is said here is a price list, so whoever asks gets none.
            assert_eq!(said.is_err(), asks, "{minutes} minutes, {which}: {said:?}");
            let was_asked = !asked.lock().expect("the lines").is_empty();
            assert_eq!(was_asked, asks, "{minutes} minutes, {which}");
        }
    }
}

#[test]
fn a_no_after_a_lost_answer_is_not_a_no() {
    let refused = || Refused {
        status: 409,
        codes: Vec::new(),
        failure: anyrig_provider_contract::Failure::new(FailureKind::QuotaFull, "full"),
    };
    assert!(unclear(refused(), true).failure.may_have_happened());
    assert!(!unclear(refused(), false).failure.may_have_happened());
}
