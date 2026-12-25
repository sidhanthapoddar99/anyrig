use super::*;

#[test]
fn a_model_answers_until_its_server_ends_by_itself() {
    let served = Served::watched();
    let model = served.start(&[]);
    assert_eq!(model["state"], "answering", "{model}");
    let address = address(&model).to_owned();
    for _ in 0..6 {
        served
            .computer
            .cloud()
            .pass_time(SignedDuration::from_mins(10));
        served.comes_by_itself("an answer", |_| {
            asks(&address, "/v1/models", "").is_some_and(|it| it.ends_with("a model"))
        });
    }
    let now = served.show();
    assert_eq!(now["state"], "answering", "{now}");
    assert_eq!(now["address"], *address);
    served
        .computer
        .cloud()
        .pass_time(SignedDuration::from_hours(3));
    let now = served.becomes("gone");
    assert_eq!(now["why"], "Its server has ended", "{now}");
    served.is_over("at its end");
}

#[test]
fn one_that_never_answers_ends_with_what_it_printed_here() {
    let served = Served::watched();
    served.no_longer("well");
    let model = served.begins(&["--ready-within", "10m"]);
    assert_eq!(model["address"], Value::Null, "{model}");
    let now = served.becomes("gone");
    let why = now["why"].as_str().expect("a reason");
    assert!(
        why.starts_with("It did not answer /health within 10m"),
        "{why}"
    );
    served.is_over("too late");
    let job = now["job"].as_str().expect("a job");
    let said = served.computer.run(&["jobs", "output", job]);
    assert!(
        text(&said.stdout).contains("loading with nothing"),
        "{said:?}"
    );
}

#[test]
fn one_that_ends_before_it_answers_is_not_tried_again() {
    let served = Served::new();
    served.says("breaks", "yes");
    let script = served.script();
    let (code, answer) = served.computer.json_of(&served.words(&[], &script));
    assert_eq!(code, i32::from(Cause::NotHealthy.exit_code()), "{answer}");
    let said = answer["error"]["message"].as_str().expect("words");
    assert!(said.contains("no such model"), "{said}");
    served.is_over("it broke");
    assert_eq!(served.computer.cloud().starts(), 1);
}

#[test]
fn one_that_dies_is_started_again_three_times() {
    let served = Served::watched();
    let address = address(&served.start(&[])).to_owned();
    for times in 1..=4 {
        served.comes_by_itself("its death", |_| {
            let _ = asks(&address, "/die", "");
            let died = served.lines("asked");
            died.iter().filter(|path| *path == "/die").count() >= times
        });
        if times < 4 {
            let again = served.comes_by_itself("its next start", |now| {
                now["restarts"] == times && now["state"] == "answering"
            });
            assert_eq!(again["address"], *address, "it keeps its address");
        }
    }
    let now = served.becomes("gone");
    let why = now["why"].as_str().expect("a reason");
    assert!(
        why.starts_with("Its program was started again 3 times and ended again"),
        "{why}"
    );
    assert!(why.contains("out of memory"), "{why}");
    assert_eq!(served.lines("began").len(), 4);
    served.is_over("it died");
}

#[test]
fn one_that_nobody_asks_ends_sooner_and_a_request_gives_it_more_time() {
    let served = Served::watched();
    served.says("numbers", QUIET);
    served.start(&["--metrics", "/metrics", "--idle", "1h"]);
    // One minute, and the service has looked after it. Nothing here goes by how fast this computer is.
    let passes_a_minute = || {
        let before = served.show()["answered_at"].take();
        served.computer.cloud().pass_time(MINUTE);
        wait("a look", || {
            let now = served.show();
            (now["state"] == "gone" || now["answered_at"] != before).then_some(now)
        })
    };
    for _ in 0..40 {
        assert_eq!(passes_a_minute()["state"], "answering");
    }
    served.says("numbers", &QUIET.replace("4000", "4500"));
    for minute in 0..60 {
        let now = passes_a_minute();
        assert_eq!(now["state"], "answering", "after {minute} minutes: {now}");
    }
    let now = passes_a_minute();
    assert_ne!(now["state"], "answering", "{now}");
    let now = served.becomes("gone");
    assert_eq!(now["why"], "Nobody asked it anything in 1h 00m", "{now}");
    served.is_over("idle");
}

#[test]
fn without_its_numbers_it_stays_until_its_own_end_and_says_so() {
    let served = Served::watched();
    served.start(&["--metrics", "/metrics", "--idle", "10m"]);
    served
        .computer
        .cloud()
        .pass_time(SignedDuration::from_hours(2));
    let now = served.comes_by_itself("the reason", |now| {
        now["why"]
            .as_str()
            .is_some_and(|why| why.contains("does not say how busy it is"))
    });
    assert_eq!(now["state"], "answering", "{now}");
    served
        .computer
        .cloud()
        .pass_time(SignedDuration::from_hours(2));
    served.becomes("gone");
    served.is_over("its own end");
}

#[test]
fn a_person_ends_it_and_a_provider_that_refuses_is_asked_again() {
    use anyrig_fake::{Operation, Trouble};
    let served = Served::watched();
    served.start(&[]);
    for _ in 0..60 {
        let cloud = served.computer.cloud();
        cloud.make_trouble(Operation::End, Trouble::NotAllowed);
    }
    let (code, answer) = served.computer.json(&["models", "end", "chat", "--yes"]);
    assert_eq!(code, i32::from(Cause::CannotTell.exit_code()), "{answer}");
    assert_eq!(served.show()["state"], "ending");
    served.computer.cloud().forget_troubles();
    let now = served.becomes("gone");
    assert_eq!(now["address"], Value::Null, "{now}");
    served.is_over("the provider answers again");
}

#[test]
fn a_model_on_a_server_that_was_there_leaves_that_server() {
    let served = Served::new();
    let id = served.computer.up("mine", &[]);
    let script = served.script();
    let words = [
        "models",
        "start",
        "chat",
        "--on",
        &id,
        "--port",
        &served.port,
        "--yes",
        "--json",
        "--",
        "python3",
        &script,
    ];
    let model = served.computer.result_of(&words)["model"].take();
    assert_eq!(model["on_existing_server"], true, "{model}");
    assert_eq!(model["cost_so_far"], Value::Null);
    let server = served.server();
    served.computer.result(&["models", "end", "chat", "--yes"]);
    assert_eq!(served.server(), server);
    let began = served.lines("began");
    assert_eq!(began.len(), 1);
    assert!(!Path::new("/proc").join(&began[0]).exists(), "it runs on");
    served.has_no_way("ended");
    served.computer.result(&["down", &id, "--yes"]);
    served.is_over("ended by hand");
}
