//! The looks at servers whose end has passed, on the fake provider.

use anyrig_base::clock::Clock;
use anyrig_types::server::ServerState;

use super::*;
use crate::{overdue::Overdue, run};

impl Rig {
    /// One round at this many minutes after the end, and how often the provider was asked whether it is gone.
    fn look(&self, overdue: &mut Overdue, minutes: i64, end: jiff::Timestamp) -> usize {
        let then = end + SignedDuration::from_mins(minutes) + SignedDuration::from_secs(1);
        self.fake.pass_time(then.duration_since(self.fake.now()));
        let before = self.fake.waiting(Operation::IsGone);
        run(overdue.look(PROVIDERS, &self.home)).expect("looked");
        before - self.fake.waiting(Operation::IsGone)
    }

    fn end_and_state(&self, id: &RecordId) -> (jiff::Timestamp, ServerState) {
        let record = self.record(id);
        let server = record.server().expect("a server");
        (server.reserved_end, server.state)
    }
}

#[test]
fn nothing_is_asked_before_the_end_and_a_provider_without_an_answer_ever_less_often() {
    let rig = Rig::new(DAY);
    let id = rig.started("demo");
    let (end, _) = rig.end_and_state(&id);
    let provider_id = rig.record(&id).server().and_then(|s| s.provider_id.clone());
    rig.fake.break_timer(&provider_id.expect("an ID"));
    for _ in 0..50 {
        rig.fake.make_trouble(Operation::IsGone, Trouble::Offline);
    }
    let mut overdue = Overdue::default();
    let mut asked = Vec::new();
    for minutes in -100..300 {
        if rig.look(&mut overdue, minutes, end) > 0 {
            asked.push(minutes);
        }
    }
    assert_eq!(asked, [1, 3, 7, 15, 31, 63, 123, 183, 243]);
    assert_ne!(rig.end_and_state(&id).1, ServerState::Gone);
}

#[test]
fn a_server_that_ends_by_itself_is_closed_and_one_that_does_not_is_ended() {
    for is_broken in [false, true] {
        let rig = Rig::new(DAY);
        let id = rig.started("demo");
        let (end, _) = rig.end_and_state(&id);
        if is_broken {
            let provider_id = rig.record(&id).server().and_then(|s| s.provider_id.clone());
            rig.fake.break_timer(&provider_id.expect("an ID"));
        }
        let mut overdue = Overdue::default();
        rig.look(&mut overdue, 0, end);
        assert_eq!(rig.end_and_state(&id).1, ServerState::Proved);
        for minutes in [1, 3, 7] {
            rig.look(&mut overdue, minutes, end);
            // Until then it may still be shutting down.
            assert_eq!(rig.end_and_state(&id).1 == ServerState::Gone, !is_broken);
        }
        rig.look(&mut overdue, 15, end);
        assert_eq!(rig.end_and_state(&id).1, ServerState::Gone);
        assert_eq!(rig.fake.left(), []);
    }
}
