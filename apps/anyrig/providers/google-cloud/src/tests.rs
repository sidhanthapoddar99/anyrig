//! The rules about money that show only over several requests, against answers in the shape of Google's.

mod ends;
pub(crate) mod google;
mod kept;
mod prices;

use anyrig_base::{budget, pace::Pace};
use anyrig_provider_contract::{FailureKind, Keys, Order, Wishes};
use anyrig_types::server::Capacity;
use google::{Google, Say, usual};
use serde_json::json;

fn order() -> Order {
    Order {
        tag: google::TAG.parse().expect("an ID"),
        name: "My Job".to_owned(),
        project: None,
        server_type: "e2-small".to_owned(),
        region: "us-central1".to_owned(),
        capacity: Capacity::OnDemand,
        end: google::now() + jiff::SignedDuration::from_hours(2),
        keys: Keys {
            login: "ssh-ed25519 AAAA".to_owned(),
            host: "the first key".to_owned(),
        },
        boot: "#cloud-config\n".to_owned(),
        wishes: Wishes::default(),
    }
}

/// How many requests began like this.
fn count(google: &Google, start: &str) -> usize {
    google
        .asked()
        .iter()
        .filter(|line| line.starts_with(start))
        .count()
}

const INSERT: &str = "POST /compute/v1/projects/p-1/zones/us-central1-";

#[tokio::test]
async fn a_start_whose_answer_is_lost_may_have_happened_and_is_never_made_twice() {
    let google = Google::says(|line| {
        if line.starts_with(INSERT) && line.contains("/instances?") {
            return Say::Cut;
        }
        usual(line)
    });
    let no = google
        .open()
        .start(&order())
        .await
        .expect_err("nobody knows");
    assert!(no.may_have_happened(), "{no:?}");
    assert!(!format!("{no:?}").contains(google::TOKEN));
    let asked = google.asked();
    let mut inserts: Vec<_> = asked
        .iter()
        .filter(|line| line.contains("/instances?"))
        .collect();
    assert!(inserts.iter().all(|line| line.contains("requestId=")));
    inserts.dedup();
    assert_eq!(
        inserts.len(),
        1,
        "the same zone and the same request ID: {inserts:?}"
    );
}

#[tokio::test]
async fn a_full_zone_leads_to_the_next_one_and_the_server_comes_from_the_answer() {
    let google = Google::says(|line| {
        if line.starts_with(&format!("{INSERT}a/instances?")) {
            return Say::Json(
                200,
                json!({"name": "op", "status": "DONE", "httpErrorStatusCode": 503, "error": {"errors": [
                    {"code": "ZONE_RESOURCE_POOL_EXHAUSTED", "message": "no room"}]}}),
            );
        }
        usual(line)
    });
    let made = google.open().start(&order()).await.expect("a server");
    let name = google::name();
    assert_eq!(made.id, format!("p-1/us-central1-b/{name}/77"));
    assert_eq!(made.parts, [format!("p-1/us-central1-b/{name}/88")]);
    assert!(made.pending);
    assert_eq!(count(&google, INSERT), 2);
}

#[tokio::test]
async fn a_start_that_google_did_not_take_keeps_its_clear_answer() {
    let google = Google::says(|line| {
        if line.starts_with(INSERT) {
            return Say::Json(401, json!({"error": {"code": 401}}));
        }
        usual(line)
    });
    let no = google.open().start(&order()).await.expect_err("refused");
    assert_eq!(no.kind, FailureKind::LoginExpired);
    assert!(!google.asked().iter().any(|line| line.contains("/disks/")));
}

#[tokio::test]
async fn days_before_the_export_are_never_free() {
    let at = |text: &str| text.parse::<jiff::Timestamp>().expect("a time");
    let made = at("2026-12-20T20:00:00Z").as_millisecond().to_string();
    let (late, early) = ("2026-12-20T21:00:00Z", "2026-11-01T08:00:00Z");
    let (old, young) = ("2025-01-01T00:00:00Z", "2026-12-20T19:00:00Z");
    for (place, first, project, is_whole) in [
        ("US", late, old, false),
        ("US", early, old, true),
        // Google fills in nothing there, so an older row is only one that came late.
        ("europe-west3", early, old, false),
        ("europe-west3", late, young, true),
    ] {
        let (made, since) = (made.clone(), at(first).as_second().to_string());
        let google = Google::says(move |line| {
            let edge = |which: &str, at: &str| {
                let mut cells = vec![json!({"v": which})];
                cells.extend(vec![json!({"v": null}); 5]);
                cells.push(json!({"v": at}));
                json!({"f": cells})
            };
            let body = if line.contains("/tables?") {
                json!({"tables": [{"tableReference": {"tableId": "gcp_billing_export_v1_X"},
                    "creationTime": made}]})
            } else if line.contains("/datasets?") {
                json!({"datasets": [{"datasetReference": {"datasetId": "bill"}, "location": place}]})
            } else if line.contains("/queries") {
                json!({"totalBytesProcessed": "1", "jobComplete": true, "totalRows": "2",
                    "rows": [edge("since", &since), edge("until", "1798200000")]})
            } else if line.contains("/v3/projects/p-1") {
                json!({"createTime": project})
            } else {
                return usual(line);
            };
            Say::Json(200, body)
        });
        let provider = google.open();
        let billing = provider.billing().expect("a bill");
        let day = |text: &str| text.parse().expect("a day");
        let bill = billing.bill(day("2026-12-01"), day("2027-01-01")).await;
        assert_eq!(bill.is_ok(), is_whole, "{place} {first}: {bill:?}");
    }
}

#[tokio::test]
async fn a_zone_without_an_answer_is_a_failure_and_no_empty_list() {
    let google = Google::says(|line| {
        if line.contains("/aggregated/instances") {
            let warning = json!({"warning": {"code": "UNREACHABLE"}});
            return Say::Json(200, json!({"items": {"zones/us-central1-a": warning}}));
        }
        usual(line)
    });
    let tag = google::TAG.parse().expect("an ID");
    let no = google
        .open()
        .find(&tag, "us-central1")
        .await
        .expect_err("not whole");
    assert_eq!(no.kind, FailureKind::NoAnswer);
}

#[tokio::test]
async fn a_server_that_nobody_knows_is_gone_only_when_the_project_answers_and_time_has_passed() {
    let id = format!("p-1/us-central1-a/{}/77", google::name());
    let long_ago = google::now() - jiff::SignedDuration::from_hours(3);
    let missing = |line: &str| {
        if line.contains("/instances/") || line.contains("/disks/") {
            return Say::Json(404, json!({"error": {"code": 404, "message": "not found"}}));
        }
        if line.contains("/operations?") {
            return Say::Json(200, json!({}));
        }
        usual(line)
    };
    let google = Google::says(missing);
    let provider = google.open();
    assert_eq!(provider.is_gone(&id, &[], long_ago).await, Ok(true));
    assert_eq!(provider.is_gone(&id, &[], google::now()).await, Ok(false));
    let google = Google::says(move |line| {
        if line == "GET /compute/v1/projects/p-1" {
            return Say::Json(403, json!({"error": {"code": 403, "message": "no right"}}));
        }
        missing(line)
    });
    let no = google.open().is_gone(&id, &[], long_ago).await;
    assert_eq!(
        no.expect_err("the project does not answer").kind,
        FailureKind::NotAllowed
    );
}

#[tokio::test]
async fn a_token_that_google_refuses_is_renewed_once() {
    let google = Google::says(|_| Say::Json(401, json!({"error": {"code": 401}})));
    let no = google.open().account_id().await.expect_err("refused");
    assert_eq!(no.kind, FailureKind::LoginExpired);
    assert_eq!(google.asked().len(), 2);
    assert_eq!(google.tokens(), 2);
}

/// Google says "too many" in two ways. Neither brings a second start, because only a person asks for that. Every
/// request that really goes out is counted, and everybody hears of the refusal.
#[tokio::test]
async fn too_many_requests_to_a_start_are_told_and_it_goes_out_once() {
    let words = json!({"error": {"code": 403, "errors": [{"reason": "rateLimitExceeded"}]}});
    for (status, body) in [(429, json!({"error": {"code": 429}})), (403, words)] {
        let google = Google::says(move |line| {
            if line.starts_with(INSERT) {
                return Say::Json(status, body.clone());
            }
            usual(line)
        });
        let no = google.open().start(&order()).await.expect_err("refused");
        assert_eq!(no.kind, FailureKind::RateLimited, "{status}");
        assert_eq!(count(&google, INSERT), 1, "{status}");
        let clock = google::Quick::new();
        let used = budget::used(google.home().root(), &clock);
        let of = |name: &str| {
            let its = used.iter().find(|its| its.bucket == name);
            its.map(|its| (its.last_minute as usize, its.refused_at.is_some()))
        };
        let reads = count(&google, "GET /compute/v1/");
        assert_eq!(
            (of("reads"), of("writes")),
            (Some((reads, false)), Some((1, true)))
        );
        let pace = Pace::of(&google.home(), "google-cloud", "work");
        assert!(!pace.rest().is_zero(), "{status}");
    }
}
