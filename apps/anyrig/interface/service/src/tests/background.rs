//! The background jobs through the service. What runs on a server is tested with the whole program.

use serde_json::json;

use super::*;

/// The ID of a job that nobody has.
const NONE: &str = "rec_01kdvdna00v5499x4t7d9v06pm";

#[tokio::test]
async fn a_home_without_a_job_says_so_and_an_unknown_one_is_not_found() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    for asks in [false, true] {
        let all = json!({"asks": asks, "all": true});
        let said = rig.act("/api/background", &token, &all).await;
        let said = said.expect("a list");
        assert_eq!((&said["jobs"], &said["damaged"]), (&json!([]), &json!([])));
    }
    for (path, body) in [
        ("/api/background/show", json!({"id": NONE})),
        (
            "/api/background/output",
            json!({"id": NONE, "errors": true}),
        ),
        ("/api/background/stop", json!({"id": NONE, "typed": "06PM"})),
    ] {
        let why = rig.act(path, &token, &body).await.expect_err("refused");
        assert_eq!(why["cause"], "not-found", "{path}: {why}");
    }
}

/// A click alone ends no work: the end of the ID has to be typed, and it is asked for before anything is looked up.
#[tokio::test]
async fn a_stop_needs_the_end_of_the_id() {
    let rig = Rig::with_a_cloud();
    let token = rig.token().await;
    for typed in ["", " ", "pm", "06px", NONE] {
        let stop = json!({"id": NONE, "typed": typed});
        let why = rig.act("/api/background/stop", &token, &stop).await;
        let why = why.expect_err("refused");
        assert_eq!(why["cause"], "usage", "{typed:?}: {why}");
        assert!(why["message"].as_str().expect("text").contains("06pm"));
    }
}
