use super::*;

/// The start dies there. The next look ends what it left.
fn dies_at(step: &str) {
    let served = Served::new();
    let script = served.script();
    let words = served.words(&[], &script);
    drop(served.computer.until(step, &words));
    assert!(served.computer.cloud().left().len() <= 1, "{step}");
    let end = ["models", "end", "chat", "--yes"];
    let (code, answer) = served.computer.json(&end);
    if code != 0 {
        // Nobody can tell yet whether the provider has begun one, and the model stays in sight until somebody can.
        assert_eq!(answer["error"]["cause"], "cannot-tell", "{step}: {answer}");
        assert_eq!(served.show()["state"], "ending", "{step}");
        let cloud = served.computer.cloud();
        cloud.pass_time(SignedDuration::from_hours(5));
        served.computer.result(&end);
    }
    served.is_over(step);
    assert!(served.computer.cloud().starts() <= 1, "{step}");
}

#[test]
fn a_start_that_is_killed_leaves_nothing_behind() {
    for step in ["model.recorded", "start.recorded", "start.asked"] {
        dies_at(step);
    }
}

#[test]
fn a_start_that_is_killed_once_its_server_is_there_leaves_nothing_behind() {
    for step in [
        "start.id-written",
        "start.proved",
        "model.rented",
        "model.begun",
    ] {
        dies_at(step);
    }
}

#[test]
fn the_service_ends_what_a_killed_start_left() {
    let served = Served::watched();
    let script = served.script();
    let words = served.words(&[], &script);
    drop(served.computer.until("model.rented", &words));
    let now = served.becomes("gone");
    let why = now["why"].as_str().expect("a reason");
    assert!(why.contains("stopped halfway"), "{why}");
    served.is_over("killed");
}

#[test]
fn a_model_goes_on_when_its_terminal_is_killed() {
    let served = Served::watched();
    let script = served.script();
    let words = served.words(&[], &script);
    drop(served.computer.until("model.answers", &words));
    let now = served.becomes("answering");
    assert_eq!(served.lines("began").len(), 1, "{now}");
    let address = address(&now).to_owned();
    served.comes_by_itself("an answer", |_| asks(&address, "/", "").is_some());
}

#[test]
fn it_ends_at_its_proved_end_also_when_nobody_looks() {
    let served = Served::new();
    served.start(&[]);
    served
        .computer
        .cloud()
        .pass_time(SignedDuration::from_hours(5));
    assert_eq!(served.computer.cloud().left(), []);
    served.computer.result(&["models", "end", "chat", "--yes"]);
    served.is_over("long after");
}
