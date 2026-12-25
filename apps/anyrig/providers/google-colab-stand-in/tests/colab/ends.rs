//! Ends: from outside, from inside, and what counts as a proof that a session is gone.

use anyrig_base::clock::Clock;
use anyrig_google_colab_stand_in::Fault;
use anyrig_provider_contract::Provider;
use jiff::SignedDuration;

use crate::rig::{Rig, run};

#[tokio::test]
async fn an_end_is_proved_by_the_session_and_the_list() {
    let rig = Rig::new();
    let since = rig.clock.now();
    let machine = rig.start("t4").await.expect("started");
    assert!(
        !rig.colab
            .is_gone(&machine.id, &[], since)
            .await
            .expect("an answer")
    );
    rig.stand_in.lists_ended_sessions(1);
    rig.colab.end(&machine.id, &[]).await.expect("ended");
    // Nobody asks Google to say yes to the end of a session that it does not know.
    assert_eq!(
        rig.stand_in.last("runtimes.delete").field("allowMissing"),
        None
    );
    assert!(rig.stand_in.sessions().is_empty());
    // It still stands in one list, so nobody calls it gone.
    assert!(
        !rig.colab
            .is_gone(&machine.id, &[], since)
            .await
            .expect("an answer")
    );
    assert!(
        rig.colab
            .is_gone(&machine.id, &[], since)
            .await
            .expect("an answer")
    );
    rig.colab
        .end(&machine.id, &[])
        .await
        .expect("twice is fine");
}

#[tokio::test]
async fn an_end_without_an_answer_is_asked_for_again() {
    let rig = Rig::new();
    let machine = rig.start("t4").await.expect("started");
    for fault in [Fault::Lost, Fault::Silent, Fault::Cut] {
        rig.stand_in.fail("runtimes.delete", fault);
    }
    rig.colab.end(&machine.id, &[]).await.expect("ended");
    assert_eq!(rig.stand_in.count("runtimes.delete"), 4);
    assert!(rig.stand_in.sessions().is_empty());
}

#[tokio::test]
async fn half_a_list_proves_nothing() {
    let rig = Rig::new();
    let since = rig.clock.now();
    let machine = rig.start("t4").await.expect("started");
    rig.colab.end(&machine.id, &[]).await.expect("ended");
    // Reads are asked again, so each of them has to go wrong.
    for _ in 0..4 {
        rig.stand_in.fail("runtimes.list", Fault::Cut);
    }
    rig.colab
        .is_gone(&machine.id, &[], since)
        .await
        .expect_err("nobody can tell");
    rig.stand_in.fail(
        "runtimes.get",
        Fault::Garbage("<html>Sign in to the hotel</html>"),
    );
    rig.colab
        .is_gone(&machine.id, &[], since)
        .await
        .expect_err("nobody can tell");
}

#[tokio::test]
async fn a_session_ends_itself() {
    let rig = Rig::new();
    let machine = rig.start("t4").await.expect("started");
    let inside = rig.colab.inside().expect("a way to end itself");
    let link = rig.link(&machine.id).await;
    let test = format!(
        "import subprocess\nprint(subprocess.call(['sh', '-c', {:?}]))",
        inside.test
    );
    let (outcome, said) = run(&*link, &test).await;
    outcome.expect("an answer");
    assert_eq!(said, "0\n");
    let end = format!(
        "import subprocess\nsubprocess.call(['sh', '-c', {:?}])",
        inside.end
    );
    run(&*link, &end).await.0.expect_err("the session is gone");
    assert!(rig.stand_in.sessions().is_empty());
}

#[tokio::test]
async fn a_session_that_cannot_end_itself_says_so() {
    let rig = Rig::new();
    rig.stand_in.lacks_unassign();
    let machine = rig.start("t4").await.expect("started");
    let inside = rig.colab.inside().expect("a way to end itself");
    let link = rig.link(&machine.id).await;
    let test = format!(
        "import subprocess\nprint(subprocess.call(['sh', '-c', {:?}], stderr=subprocess.DEVNULL))",
        inside.test
    );
    let (outcome, said) = run(&*link, &test).await;
    outcome.expect("an answer");
    assert_ne!(said, "0\n");
    // Where the end works only in a kernel, a program outside of one changes nothing.
    let rig = Rig::new();
    rig.stand_in.unassign_needs_kernel();
    let machine = rig.start("t4").await.expect("started");
    let link = rig.link(&machine.id).await;
    let end = format!(
        "import subprocess\nsubprocess.call(['sh', '-c', {:?}], stderr=subprocess.DEVNULL)",
        inside.end
    );
    run(&*link, &end).await.0.expect("an answer");
    assert_eq!(rig.stand_in.sessions(), [machine.id.as_str()]);
}

#[tokio::test]
async fn a_session_that_colab_takes_away_is_gone_after_a_while() {
    let rig = Rig::new();
    let since = rig.clock.now();
    let machine = rig.start("t4").await.expect("started");
    rig.colab
        .mark_proved(&machine.id)
        .await
        .expect("the right card");
    rig.stand_in.take_away(&machine.id);
    assert!(
        !rig.again()
            .is_gone(&machine.id, &[], since)
            .await
            .expect("an answer")
    );
    rig.clock.pass(SignedDuration::from_mins(10));
    assert!(
        rig.again()
            .is_gone(&machine.id, &[], since)
            .await
            .expect("an answer")
    );
}
