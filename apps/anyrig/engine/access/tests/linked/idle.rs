//! What a provider that watches how a machine is used gets to see of the samples. It is nothing: they come with what the
//! command prints, and a machine without a command is left alone.

use std::time::Duration;

use anyrig_base::stop::Asked;
use anyrig_fake::Operation;

use crate::{
    rig::Rig,
    samples::{goes_away, home_there},
};

/// How often a command makes this side call the machine, and that nothing calls it once the command has ended.
async fn calls(has_samples: bool) -> usize {
    let rig = Rig::new().await;
    let home = home_there(&rig).await;
    rig.fake.count();
    let words = ["sleep", "3"];
    let ran = if has_samples {
        rig.run_sampled(&words, &Asked::default()).await
    } else {
        rig.try_run(&words).await
    };
    let kept = ran.expect("it ran").samples.map_or(0, |its| its.count);
    assert_eq!(kept >= 2, has_samples, "{kept}");
    let calls = rig.fake.calls(Operation::Link);
    assert!(calls > 0, "it was counted");
    goes_away(&home).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(rig.fake.calls(Operation::Link), calls, "it was idle");
    calls
}

#[tokio::test]
async fn samples_call_the_machine_no_more_often_than_the_command_does() {
    let (with, without) = tokio::join!(calls(true), calls(false));
    assert_eq!(with, without);
}
