use super::*;

const LONG_AGO: &str = "2026-12-01T18:00:00Z";
const JUST_NOW: &str = "2026-12-01T18:55:00Z";

#[test]
fn a_step_that_just_began_is_no_problem() {
    for state in [
        ServerState::Wanted,
        ServerState::Pending,
        ServerState::Ending,
    ] {
        let rig = Rig::new("");
        rig.server_in(state, Some(JUST_NOW), JUST_NOW);
        assert!(rig.read().problems.is_empty(), "{state:?}");
    }
}

#[test]
fn a_server_that_nothing_ends_is_a_problem_and_says_where_to_look() {
    for (state, says) in [
        (ServerState::Wanted, "whether stuck was started"),
        (ServerState::Pending, "not proved"),
        (ServerState::Ending, "cannot confirm that stuck has stopped"),
    ] {
        let rig = Rig::new("");
        let id = rig.server_in(state, None, LONG_AGO);
        let problems = rig.read().problems;
        assert_eq!(problems.len(), 1, "{state:?}");
        let problem = &problems[0];
        assert!(problem.refusal.message.contains(says), "{problem:?}");
        assert!(problem.refusal.fix.contains("i-1"), "{problem:?}");
        assert_eq!(problem.server.as_ref(), Some(&id));
        assert_eq!(problem.refusal.cause, Cause::CannotTell);
    }
}

#[test]
fn a_server_past_its_end_is_a_problem_once_it_had_time_to_shut_down() {
    for (end, problems) in [("2026-12-01T18:52:00Z", 0), ("2026-12-01T18:45:00Z", 1)] {
        let rig = Rig::new("");
        rig.server("late", "2026-12-01T17:00:00Z", end, None);
        assert_eq!(rig.read().problems.len(), problems, "{end}");
    }
}

#[test]
fn a_server_is_late_by_the_end_it_proved_and_not_by_the_one_it_should_have_got() {
    let rig = Rig::new("");
    let id = rig.server("late", "2026-12-01T12:00:00Z", "2026-12-01T23:00:00Z", None);
    assert!(rig.read().problems.is_empty());
    // An extend that failed leaves the two apart.
    rig.damage(
        &id,
        "body = json_set(body, '$.body.proved_end', '2026-12-01T16:00:00Z')",
    );
    let problems = rig.read().problems;
    assert_eq!(problems.len(), 1);
    let message = &problems[0].refusal.message;
    assert!(message.contains("past its end"), "{message}");
}

#[test]
fn a_server_that_is_gone_is_no_problem() {
    let rig = Rig::new("");
    rig.server_in(ServerState::Gone, Some(LONG_AGO), LONG_AGO);
    assert!(rig.read().problems.is_empty());
}
