//! What Azure shows of images and snapshots, also of an image whose making stopped halfway.

use anyrig_provider_contract::{Kept, KeptKind};

use super::*;

const RECORD: &str = "rec_0123456789abcdefghjkmnpqrs";

/// What anyrig reads when Azure has these images, this version of each, this snapshot, and this sharing.
async fn kept(version: Option<&'static str>, snapshot: Option<Value>, sharing: &str) -> Vec<Kept> {
    let folder = tempfile::tempdir().expect("a folder");
    let sharing = sharing.to_owned();
    let (at, _) = azure_says(move |line| {
        let path = line.split(['?', ' ']).nth(1).unwrap_or_default();
        let last = path.rsplit('/').next().unwrap_or_default();
        let images = json!([{"name": RECORD, "tags": {"anyrig-server": RECORD}}]);
        match last {
            "images" if version.is_some() => (200, json!({"value": images})),
            "images" => (200, json!({"value": []})),
            "snapshots" => {
                let all: Vec<_> = snapshot.iter().collect();
                (200, json!({"value": all}))
            }
            "1.0.0" => {
                let properties = json!({
                    "provisioningState": version,
                    "publishingProfile": {"publishedDate": "2026-12-25T11:00:00Z"},
                    "storageProfile": {"osDiskImage": {"sizeInGB": 30}},
                });
                (200, json!({"name": "1.0.0", "properties": properties}))
            }
            "anyrig_eastus" => {
                let sharing = json!({"sharingProfile": {"permissions": sharing}});
                (200, json!({"properties": sharing}))
            }
            _ => (
                404,
                json!({"error": {"code": "ResourceNotFound", "message": "none"}}),
            ),
        }
    });
    let kept = caller(folder.path(), at).kept_here("eastus").await;
    kept.expect("a list")
}

fn snapshot(state: &str, made_at: &str, is_part: bool) -> Value {
    let mut one = json!({
        "name": RECORD, "tags": {"anyrig-name": "disk"},
        "properties": {"provisioningState": state, "timeCreated": made_at, "diskSizeBytes": 7},
    });
    if is_part {
        one["tags"]["anyrig-part-of"] = json!("image");
    }
    one
}

#[tokio::test]
async fn one_that_azure_gave_up_has_failed_and_stays_in_the_list() {
    let early = "2026-12-25T11:00:00Z";
    for (state, is_ready, has_failed) in [
        ("Succeeded", true, false),
        ("Creating", false, false),
        ("Failed", false, true),
        ("Canceled", false, true),
    ] {
        let all = kept(None, Some(snapshot(state, early, false)), "Private").await;
        assert_eq!((all.len(), all[0].kind), (1, KeptKind::Snapshot));
        assert_eq!(
            (all[0].is_ready, all[0].has_failed),
            (is_ready, has_failed),
            "{state}"
        );
        assert_eq!(
            (all[0].bytes, all[0].made_at),
            (Some(7), early.parse().ok())
        );
        let all = kept(Some(state), None, "Private").await;
        assert_eq!((all.len(), all[0].kind), (1, KeptKind::Image));
        assert_eq!(
            (all[0].is_ready, all[0].has_failed),
            (is_ready, has_failed),
            "{state}"
        );
    }
}

/// The copy that an image is made from comes first and bills. While somebody can still be at work on it, it has not
/// failed.
#[tokio::test]
async fn a_part_of_an_image_is_shown_as_that_image_and_fails_once_nobody_works_on_it() {
    for (made_at, has_failed) in [
        ("2026-12-25T11:50:00Z", false),
        ("2026-12-25T11:40:00Z", true),
    ] {
        let part = snapshot("Succeeded", made_at, true);
        let all = kept(None, Some(part), "Private").await;
        assert_eq!((all.len(), all[0].kind), (1, KeptKind::Image));
        assert_eq!((all[0].is_ready, all[0].has_failed), (false, has_failed));
        assert_eq!(all[0].parts, [format!("snapshot/eastus/{RECORD}")]);
    }
}

#[tokio::test]
async fn a_gallery_that_everybody_can_use_opens_its_images() {
    for (sharing, is_public) in [
        ("Private", Some(false)),
        ("Groups", Some(false)),
        ("Community", Some(true)),
        ("Something new", None),
    ] {
        let all = kept(Some("Succeeded"), None, sharing).await;
        assert_eq!(all[0].is_public, is_public, "{sharing}");
    }
}
