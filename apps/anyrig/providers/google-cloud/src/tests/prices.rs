//! How long the kept prices count, for whoever looks around and for a start.

use anyrig_base::files;
use jiff::SignedDuration;
use serde_json::json;

use super::google::{self, Google, Say};

const REGION: &str = "us-central1";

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
            let google = Google::says(|_| Say::Json(404, json!({})));
            let provider = google.open();
            let folder = google.kept_in();
            files::private_folder(&folder).expect("a folder");
            let none = json!({"demand": null, "spot": null});
            let kept = json!({
                "version": 1, "region": REGION, "at": google::now() - SignedDuration::from_mins(minutes),
                "cores": {}, "memory": {}, "gpus": {}, "address": none, "disk": null, "snapshot": null,
                "image": null, "gpu_disk": null, "types": {},
            });
            let file = folder.join(format!("google-cloud-{REGION}.json"));
            files::write_private(&file, kept.to_string().as_bytes()).expect("written");
            let said = match which {
                0 => provider.offers(REGION).await,
                1 => provider.offers_of(REGION, "e2-small", None).await,
                _ => provider.offers_anew(REGION).await,
            };
            // Google knows nothing here, so whoever asks it gets no list.
            assert_eq!(said.is_err(), asks, "{minutes} minutes, {which}: {said:?}");
            assert_eq!(
                !google.asked().is_empty(),
                asks,
                "{minutes} minutes, {which}"
            );
        }
    }
}
