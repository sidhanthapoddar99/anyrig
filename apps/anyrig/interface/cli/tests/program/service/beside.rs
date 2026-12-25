//! The way the old crash tests go with the service beside every program.

use crate::{computer::watched, copies, groups, jobs, life, served, stopped, work};

#[test]
fn ctrl_c_on_a_page() {
    watched(served::ctrl_c_on_the_service_ends_what_a_page_started_at_every_step);
}

#[test]
fn a_crash_in_a_start() {
    watched(served::a_crash_of_the_service_at_any_step_of_a_start_leaves_one_server_at_most);
}

#[test]
fn a_crash_in_an_extension_or_an_end() {
    watched(served::a_crash_of_the_service_in_an_extension_or_an_end_is_settled_by_asking_again);
}

#[test]
fn ctrl_c() {
    watched(stopped::ctrl_c_ends_what_was_started_at_every_step);
}

#[test]
fn an_end_and_an_extension_that_are_stopped() {
    watched(stopped::an_end_and_an_extension_that_are_stopped_say_what_is_not_known);
}

#[test]
fn a_whole_life() {
    watched(life::a_whole_life);
}

#[test]
fn the_same_key() {
    watched(life::the_same_key_gives_the_same_server_back);
}

#[test]
fn the_same_room() {
    watched(life::two_programs_never_share_the_same_room);
}

#[test]
fn a_run_whose_anyrig_was_killed() {
    watched(work::a_run_whose_anyrig_was_killed_is_closed_by_the_next_one);
}

#[test]
fn a_push_whose_anyrig_was_killed() {
    watched(copies::a_push_whose_anyrig_was_killed_is_whole_or_refused);
}

#[test]
fn a_pull_whose_anyrig_was_killed() {
    watched(copies::a_pull_whose_anyrig_was_killed_leaves_nothing_behind);
}

#[test]
fn a_whole_life_of_a_group() {
    watched(groups::a_whole_life_of_a_group);
}

#[test]
fn ctrl_c_for_a_group() {
    watched(groups::ctrl_c_ends_the_whole_group);
}

#[test]
fn a_whole_job() {
    watched(jobs::it_pushes_runs_pulls_and_ends_and_gives_the_commands_own_code);
}

#[test]
fn ctrl_c_in_a_job() {
    watched(jobs::ctrl_c_at_any_step_ends_the_server);
}

/// The job is over then, and its server stays all the same.
#[test]
fn a_job_whose_results_cannot_come_back() {
    watched(jobs::results_that_cannot_come_back_keep_the_server_up);
}
