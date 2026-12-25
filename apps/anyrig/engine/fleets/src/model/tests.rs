use anyrig_types::id::RecordId;
use jiff::{SignedDuration, Timestamp};

use crate::model::{Model, ModelState, Runs, metrics::Numbers, watch::count};

fn model() -> Model {
    let now = Timestamp::UNIX_EPOCH;
    Model {
        id: RecordId::from_parts(1, [1; 10]),
        name: "chat".to_owned(),
        on: None,
        rents: None,
        runs: Runs::Image {
            name: "vllm/vllm-openai:v1".to_owned(),
            digest: None,
            words: vec!["--model".to_owned(), "a/b".to_owned()],
        },
        port: 8000,
        here: None,
        is_here_chosen: false,
        health: "/health".to_owned(),
        metrics: Some("/metrics".to_owned()),
        secrets: vec!["HF_TOKEN".to_owned()],
        has_key: false,
        idle_seconds: Some(3600),
        ready_within_seconds: 1800,
        state: ModelState::Answering,
        why: None,
        not_ended: None,
        job: None,
        docker: None,
        begun_at: None,
        answered_at: None,
        misses: 0,
        restarts: 0,
        quiet_since: None,
        counter: None,
        tokens: None,
        created_at: now,
        changed_at: now,
    }
}

fn numbers(running: Option<f64>, tokens: Option<f64>) -> Numbers {
    Numbers {
        running,
        waiting: running.map(|_| 0.0),
        cache: None,
        prompt_tokens: tokens,
        generation_tokens: tokens.map(|_| 0.0),
    }
}

/// An end without requests ends a server that somebody may count on, so only a sure quiet counts.
#[test]
fn only_numbers_without_a_gap_count_as_quiet() {
    let mut model = model();
    let at = |minutes| Timestamp::UNIX_EPOCH + SignedDuration::from_mins(minutes);
    count(&mut model, &numbers(Some(0.0), Some(10.0)), at(1));
    assert_eq!(model.quiet_since, Some(at(1)));
    count(&mut model, &numbers(Some(0.0), Some(10.0)), at(2));
    assert_eq!(model.quiet_since, Some(at(1)));
    // A request came and went between two looks.
    count(&mut model, &numbers(Some(0.0), Some(15.0)), at(3));
    assert_eq!(model.quiet_since, Some(at(3)));
    count(&mut model, &numbers(Some(1.0), Some(15.0)), at(4));
    assert_eq!(model.quiet_since, None);
    count(&mut model, &numbers(Some(0.0), Some(15.0)), at(5));
    // Nobody can tell what happened in this minute.
    count(&mut model, &numbers(None, None), at(6));
    assert_eq!(model.quiet_since, None);
    assert_eq!(model.tokens, Some(15));
    // The program began again, and its count with it.
    count(&mut model, &numbers(Some(0.0), Some(4.0)), at(7));
    assert_eq!(model.tokens, Some(19));
}
