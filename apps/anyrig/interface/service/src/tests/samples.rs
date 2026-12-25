//! What a server did while a command ran on it, as the page of the run asks for it.

use anyrig_base::node::Node;
use anyrig_store::Store;
use anyrig_types::{
    record::{Body as Its, RECORD_VERSION, Record, Run},
    sample::{Sample, Sampled},
    server::Account,
};
use jiff::Timestamp;

use super::*;

/// A run on a server that has no record any more, with one sample a second.
fn sampled(rig: &Rig, seconds: u32) -> RecordId {
    let home = rig.app.inventory.home();
    let node = Node::load(home).expect("a node");
    let begin: Timestamp = "2026-12-25T10:00:00Z".parse().expect("a time");
    let record = |number: u8, is_sampled: bool| Record {
        version: RECORD_VERSION,
        id: RecordId::from_parts(1, [number; 10]),
        owner: node.id.clone(),
        requester: node.id.clone(),
        name: "bench".to_owned(),
        description: String::new(),
        project: None,
        account: Account {
            provider: NAME.to_owned(),
            profile: "p".to_owned(),
            account_id: "1".to_owned(),
        },
        labels: std::collections::BTreeMap::new(),
        created_at: begin,
        changed_at: begin,
        body: Its::Run(Run {
            server: RecordId::from_parts(1, [9; 10]),
            command: vec!["make".to_owned()],
            folder: None,
            ended_at: None,
            exit_code: None,
            sampled: is_sampled.then_some(Sampled {
                from: begin,
                step: 1,
                cores: Some(2),
                memory: 1000,
                gpus: None,
                gpu_memory: None,
            }),
        }),
    };
    let samples: Vec<_> = (1..=seconds)
        .map(|second| Sample {
            second,
            seen: 1,
            cpu: 500,
            ..Sample::default()
        })
        .collect();
    let store = Store::open(home).expect("a database");
    let written = store.write(|write| {
        write.put(&record(1, true))?;
        write.put(&record(2, false))?;
        write.add_samples(&record(1, true).id, &samples)
    });
    written.expect("written");
    record(1, true).id
}

#[tokio::test]
async fn a_run_s_samples_are_read_only_by_who_signed_in() {
    let rig = Rig::new();
    let path = format!("/api/runs/{}/samples", sampled(&rig, 3));
    let (status, body) = rig.get(&path, "").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(!body.contains("make"), "{body}");
    let (status, body) = rig.get(&path, &rig.token().await).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let all: Value = serde_json::from_str(&body).expect("JSON");
    assert_eq!(all["result"]["samples"][2]["cpu_percent"], 50.0);
    assert_eq!(all["result"]["command"][0], "make");
}

#[tokio::test]
async fn a_long_run_is_sent_in_longer_steps_and_not_whole() {
    let rig = Rig::new();
    let path = format!("/api/runs/{}/samples", sampled(&rig, 1500));
    let (status, body) = rig.get(&path, &rig.token().await).await;
    assert_eq!(status, StatusCode::OK);
    let all: Value = serde_json::from_str(&body).expect("JSON");
    assert_eq!(all["result"]["step_seconds"], 4);
    assert_eq!(all["result"]["samples"].as_array().map(Vec::len), Some(375));
}

#[tokio::test]
async fn a_run_without_samples_and_an_id_of_nothing_are_refusals() {
    let rig = Rig::new();
    sampled(&rig, 1);
    let token = rig.token().await;
    let (without, unknown) = ([2; 10], [3; 10]);
    for (id, expected) in [
        (
            RecordId::from_parts(1, without).to_string(),
            StatusCode::NOT_FOUND,
        ),
        (
            RecordId::from_parts(1, unknown).to_string(),
            StatusCode::NOT_FOUND,
        ),
        ("..%2Fsnapshot".to_owned(), StatusCode::BAD_REQUEST),
    ] {
        let (status, body) = rig.get(&format!("/api/runs/{id}/samples"), &token).await;
        assert_eq!(status, expected, "{body}");
        assert!(body.contains(r#""ok":false"#), "{body}");
    }
}
