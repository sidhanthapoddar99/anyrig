//! Which servers nobody may work on.

use anyrig_types::{
    cause::Cause,
    id::NodeId,
    record::{Body, Record},
    server::{Server, ServerState},
};
use jiff::SignedDuration;

use crate::rig::Rig;

fn change(record: &mut Record, change: impl FnOnce(&mut Server)) {
    let Body::Server(server) = &mut record.body else {
        panic!("a server");
    };
    change(server);
}

#[tokio::test]
async fn only_a_server_whose_end_is_proved_and_still_to_come_is_used() {
    let mut rig = Rig::new().await;
    assert_eq!(
        rig.host().end().expect("it may be used"),
        rig.record
            .server()
            .expect("a server")
            .proved_end
            .expect("proved")
    );
    let sound = rig.record.clone();
    let mut assert_refused = async |record: Record, cause: Cause| {
        rig.record = record;
        let refusal = rig.try_run(&["true"]).await.expect_err("refused");
        assert_eq!(refusal.cause, cause, "{refusal:?}");
        assert_eq!(rig.runs(), []);
    };
    for (state, cause) in [
        (ServerState::Wanted, Cause::NotHealthy),
        (ServerState::Pending, Cause::NotHealthy),
        (ServerState::Ending, Cause::NotHealthy),
        (ServerState::Gone, Cause::NotFound),
    ] {
        let mut record = sound.clone();
        change(&mut record, |server| server.state = state);
        assert_refused(record, cause).await;
    }
    let mut record = sound.clone();
    change(&mut record, |server| server.proved_end = None);
    assert_refused(record, Cause::NotHealthy).await;

    let mut record = sound.clone();
    record.owner = NodeId::from_key_hash(&[7; 32]);
    assert_refused(record, Cause::NotOurs).await;

    rig.record = sound;
    rig.fake.pass_time(SignedDuration::from_hours(2));
    let refusal = rig.try_run(&["true"]).await.expect_err("refused");
    assert_eq!(refusal.cause, Cause::NotHealthy);
    assert!(refusal.message.contains("past its end"), "{refusal:?}");
}

#[tokio::test]
async fn a_word_that_looks_like_an_option_is_no_program() {
    let rig = Rig::new().await;
    for words in [&["-la"][..], &["--json", "x"], &[""], &[]] {
        let refusal = rig.try_run(words).await.expect_err("refused");
        assert_eq!(refusal.cause, Cause::Usage, "{words:?}");
    }
    assert_eq!(rig.runs(), []);
}

/// Somebody deleted the folder with its keys.
#[tokio::test]
async fn a_server_without_its_key_is_refused_with_the_way_out() {
    let rig = Rig::new().await;
    rig.access().forget().await.expect("deleted");
    let refusal = rig.try_run(&["true"]).await.expect_err("no key");
    assert_eq!(refusal.cause, Cause::NoConnection);
    assert!(refusal.message.contains("not here any more"));
    assert!(refusal.fix.contains("anyrig down"), "{refusal:?}");
}
