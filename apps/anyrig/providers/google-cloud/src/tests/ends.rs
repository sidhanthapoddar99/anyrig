//! What proves an end, what a start can leave behind, and a delete that Google does not take at once.

use anyrig_provider_contract::FailureKind;
use serde_json::json;

use super::{
    google::{self, Google, Say, usual},
    order,
};

#[tokio::test]
async fn an_old_disk_or_the_other_kind_of_server_never_proves_its_end() {
    let id = format!("p-1/us-central1-a/{}/77", google::name());
    let end = order().end;
    for (made_at, model, is_right) in [
        ("2026-12-25T12:00:01Z", "STANDARD", true),
        ("2026-01-01T00:00:00Z", "STANDARD", false),
        ("2026-12-25T12:00:01Z", "SPOT", false),
    ] {
        let google = Google::says(move |line| match usual(line) {
            Say::Json(status, mut body) if line.contains("/disks/") => {
                body["creationTimestamp"] = json!(made_at);
                Say::Json(status, body)
            }
            Say::Json(status, mut body) if line.contains("/instances/77") => {
                body["scheduling"] = json!({
                    "provisioningModel": model, "instanceTerminationAction": "DELETE", "terminationTime": end});
                body["resourceStatus"] = json!({"scheduling": {"terminationTimestamp": end}});
                Say::Json(status, body)
            }
            other => other,
        });
        let proved = google.open().prove_end(&id).await;
        if is_right {
            assert_eq!(proved, Ok(Some(end)));
        } else {
            assert_eq!(
                proved.expect_err("another server").kind,
                FailureKind::Unsupported
            );
        }
    }
}

#[tokio::test]
async fn a_disk_without_its_server_is_named_and_is_no_empty_list() {
    let tag = google::TAG.parse().expect("an ID");
    for has_disk in [true, false] {
        let google = Google::says(move |line| {
            if line.contains("/aggregated/disks") && has_disk {
                let disks = json!({"disks": [google::disk()]});
                return Say::Json(200, json!({"items": {"zones/us-central1-a": disks}}));
            }
            if line.contains("/aggregated/") {
                return Say::Json(200, json!({}));
            }
            usual(line)
        });
        let found = google.open().find(&tag, "us-central1").await;
        if has_disk {
            let no = found.expect_err("a disk is left");
            assert_eq!(no.kind, FailureKind::NoAnswer);
            assert!(no.message.contains("/88"), "{no:?}");
        } else {
            assert_eq!(found, Ok(Vec::new()));
        }
    }
}

#[tokio::test]
async fn a_delete_that_comes_twice_is_asked_again_and_a_real_no_is_not() {
    let id = format!("p-1/us-central1-a/{}/77", google::name());
    for (status, kind) in [
        ("STOPPING", FailureKind::NoAnswer),
        ("RUNNING", FailureKind::Unsupported),
    ] {
        let google = Google::says(move |line| {
            if line.starts_with("DELETE") {
                return Say::Json(400, json!({"error": {"code": 400, "message": "not ready"}}));
            }
            match usual(line) {
                Say::Json(code, mut body) if line.contains("/instances/77") => {
                    body["status"] = json!(status);
                    Say::Json(code, body)
                }
                other => other,
            }
        });
        let no = google.open().end(&id, &[]).await.expect_err("refused");
        assert_eq!(no.kind, kind, "{status}");
    }
}

#[tokio::test]
async fn a_disk_that_google_deletes_already_is_only_waited_for() {
    let (id, part) = (
        format!("p-1/us-central1-a/{}/77", google::name()),
        format!("p-1/us-central1-a/{}/88", google::name()),
    );
    let looks = std::sync::atomic::AtomicUsize::new(0);
    let google = Google::says(move |line| {
        if line.contains("/instances/") {
            return Say::Json(404, json!({"error": {"code": 404, "message": "not found"}}));
        }
        if line.contains("/disks/88") {
            if looks.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 2 {
                return Say::Json(404, json!({"error": {"code": 404, "message": "not found"}}));
            }
            let mut disk = google::disk();
            disk["status"] = json!("DELETING");
            return Say::Json(200, disk);
        }
        usual(line)
    });
    assert_eq!(google.open().end(&id, &[part]).await, Ok(()));
    assert!(
        !google
            .asked()
            .iter()
            .any(|line| line.starts_with("DELETE") && line.contains("/disks/"))
    );
}
