//! What stays of a disk at Google: one that it gave up, one that everybody can use, and one that nobody can tell of.

use std::sync::atomic::{AtomicBool, Ordering};

use anyrig_provider_contract::{FailureKind, Images, KeptKind, Label, Provider};
use serde_json::{Value, json};

use super::google::{self, Google, Say, TAG, usual};

fn images(google: &dyn Provider) -> &dyn Images {
    google.images().expect("Google has images")
}

fn image(name: &str, status: &str) -> Value {
    json!({
        "id": "99", "name": name, "status": status, "creationTimestamp": "2026-12-25T12:00:01Z",
        "labels": {"anyrig-server": TAG}, "storageLocations": ["us-central1"], "archiveSizeBytes": "5",
    })
}

/// A project with one image of anyrig, which gives these rights to these people, or says no to that question.
fn with_an_image(status: &'static str, members: Option<&'static str>) -> Google {
    Google::says(move |line| {
        if line.contains("/getIamPolicy") {
            return match members {
                Some(one) => Say::Json(
                    200,
                    json!({"bindings": [
                        {"role": "roles/compute.viewer", "members": ["user:a@example.com"]},
                        {"role": "roles/compute.imageUser", "members": [one]},
                    ]}),
                ),
                None => Say::Json(403, json!({"error": {"code": 403, "message": "no"}})),
            };
        }
        if line.contains("/global/images?") {
            return Say::Json(200, json!({"items": [image(&google::name(), status)]}));
        }
        if line.contains("/global/snapshots?") {
            return Say::Json(200, json!({}));
        }
        usual(line)
    })
}

#[tokio::test]
async fn what_everybody_can_use_is_named_and_what_nobody_may_ask_is_not_known() {
    for (members, is_public) in [
        (Some("allUsers"), Some(true)),
        (Some("allAuthenticatedUsers"), Some(true)),
        (Some("group:team@example.com"), Some(false)),
        (None, None),
    ] {
        let google = with_an_image("READY", members);
        let all = images(&*google.open()).kept("us-central1").await;
        let all = all.expect("a list");
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].is_public, is_public, "{members:?}");
        assert_eq!((all[0].is_ready, all[0].has_failed), (true, false));
    }
}

#[tokio::test]
async fn an_image_that_google_gave_up_stays_in_the_list_as_failed() {
    let google = with_an_image("FAILED", Some("group:team@example.com"));
    let all = images(&*google.open()).kept("us-central1").await;
    let all = all.expect("a list");
    assert_eq!((all[0].is_ready, all[0].has_failed), (false, true));
    assert_eq!(all[0].bytes, Some(5), "it bills all the same");
}

/// The operation ended with an error. Only a look says whether something is left that bills.
#[tokio::test]
async fn a_making_that_fails_gives_back_what_is_left_of_it() {
    let label = Label {
        tag: TAG.parse().expect("an ID"),
        name: "disk".to_owned(),
        project: None,
        until: None,
    };
    for (left, outcome) in [
        (Some(200), Ok(true)),
        (Some(404), Err(FailureKind::QuotaFull)),
        (Some(403), Err(FailureKind::NoAnswer)),
    ] {
        let google = Google::says(move |line| {
            if line.starts_with("POST") && line.contains("/global/images") {
                let error = json!({"errors": [{"code": "QUOTA_EXCEEDED", "message": "full"}]});
                return Say::Json(
                    200,
                    json!({"name": "op", "status": "DONE", "error": error,
                           "httpErrorStatusCode": 403}),
                );
            }
            match left {
                Some(200) if line.contains("/global/images/") => {
                    Say::Json(200, image(&google::name(), "FAILED"))
                }
                Some(status) if line.contains("/global/images/") => {
                    let error = json!({"code": status, "message": "no"});
                    Say::Json(status, json!({"error": error}))
                }
                _ => usual(line),
            }
        });
        let id = format!("p-1/us-central1-a/{}/77", google::name());
        let provider = google.open();
        let kept = images(&*provider).keep(&id, KeptKind::Image, &label).await;
        let kept = kept.map(|kept| kept.has_failed).map_err(|no| no.kind);
        assert_eq!(kept, outcome, "{left:?}");
    }
}

/// Google shows an older rule of anyrig's for the whole bucket until somebody changes the bucket.
#[tokio::test]
async fn a_rule_by_age_is_written_once_and_read_back() {
    let is_changed = AtomicBool::new(false);
    let google = Google::says(move |line| {
        if line.starts_with("PATCH ") {
            assert!(line.contains("ifMetagenerationMatch=7"), "{line}");
            is_changed.store(true, Ordering::SeqCst);
        } else if !line.contains("/storage/v1/b/") {
            return usual(line);
        }
        let prefix = if is_changed.load(Ordering::SeqCst) {
            "anyrig/saves/"
        } else {
            ""
        };
        Say::Json(
            200,
            json!({"name": google::name(), "metageneration": "7", "lifecycle": {"rule": [{
                "action": {"type": "Delete"}, "condition": {"age": 31, "matchesPrefix": [prefix]}}]}}),
        )
    });
    let provider = google.open();
    let buckets = provider.buckets().expect("Google has buckets");
    for _ in 0..2 {
        let said = buckets
            .delete_after(&google::name(), "anyrig/saves/", 31)
            .await;
        let said = said.expect("a rule");
        assert!(said.is_shown && said.sooner.is_empty(), "{said:?}");
    }
    let asked = google.asked();
    let written = asked.iter().filter(|line| line.starts_with("PATCH "));
    assert_eq!(written.count(), 1, "{asked:?}");
}
