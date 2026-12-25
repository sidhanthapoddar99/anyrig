//! What a provider that watches how a machine is used gets to see of the samples. It is nothing: they come with what the
//! command prints, and a machine without a command is left alone.

use std::time::Duration;

use anyrig_base::stop::Asked;

use crate::{
    rig::Rig,
    samples::{goes_away, has_kept, home_there},
};

/// How often a command makes this side call the machine, and that nothing calls it once the command has ended.
async fn calls(has_samples: bool) -> usize {
    let rig = Rig::new().await;
    let home = home_there(&rig).await;
    // The command goes on until some samples are kept.
    let held = rig.doors.home().join("held");
    std::fs::write(&held, "").expect("written");
    let script = format!("while [ -e '{}' ]; do sleep 0.1; done", held.display());
    let words = ["sh", "-c", &script];
    let asked = Asked::default();
    let before = rig.doors.taken();
    let ran = if has_samples {
        let (ran, ()) = tokio::join!(rig.run_sampled(&words, &asked), async {
            has_kept(&rig).await;
            std::fs::remove_file(&held).expect("removed");
        });
        ran
    } else {
        let (ran, ()) = tokio::join!(rig.try_run(&words), async {
            tokio::time::sleep(Duration::from_secs(3)).await;
            std::fs::remove_file(&held).expect("removed");
        });
        ran
    };
    let kept = ran.expect("it ran").samples.map_or(0, |its| its.count);
    assert_eq!(kept >= 5, has_samples, "{kept}");
    let calls = rig.doors.taken();
    assert!(calls > before, "it was counted");
    goes_away(&home).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(rig.doors.taken(), calls, "it was idle");
    calls - before
}

#[tokio::test]
async fn samples_call_the_machine_no_more_often_than_the_command_does() {
    let mut both = (0, 1);
    for _ in 0..5 {
        both = tokio::join!(calls(true), calls(false));
        if both.0 == both.1 {
            break;
        }
        // The end of the input goes in a request of its own when this computer was busy for a moment. That can be so for
        // either of the two, and not each time.
    }
    assert_eq!(both.0, both.1);
}
