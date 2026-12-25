//! Ending a command from another program over the link, and what a link does not carry.

use anyrig_access::{Ends, Ports, Remains, Stands, Wanted};
use anyrig_base::stop::Asked;
use anyrig_types::cause::Cause;

use crate::{
    copies::until,
    limits::{LONG, TWO},
    rig::{Heard, Rig, SOON, ServerClock},
    stops::left,
};

#[tokio::test]
async fn another_program_ends_a_command_and_the_one_that_follows_it_hears_that() {
    let rig = Rig::new().await;
    let out = Heard::default();
    let ends = Ends {
        out: out.end(),
        ..Ends::default()
    };
    let (asked, words) = (Asked::default(), ["sh", "-c", TWO]);
    let (ran, run) = tokio::join!(rig.run_with(&words, None, ends, &asked), async {
        out.hears("up\n").await;
        // It knows nothing of the first one but the record.
        let other = rig.host();
        let run = other.open_runs().expect("read").remove(0).id;
        assert!(left(&run) >= 3);
        let looked = other.look_at_run(&run).await.expect("asked");
        assert!(matches!(looked.remains, Remains::These(_)), "{looked:?}");
        let stopped = other.stop_run(&run).await.expect("asked");
        assert_eq!(stopped.remains, Remains::Nothing);
        assert_eq!(left(&run), 0);
        run
    });
    assert!(ran.expect("it has a code").exit_code > 128);
    let again = rig.host().stop_run(&run).await.expect_err("it has ended");
    assert_eq!(again.cause, Cause::NotFound);
}

/// Nobody follows it any more, and its limit still ends it.
#[tokio::test]
async fn a_limit_ends_a_command_whose_link_broke() {
    let mut rig = Rig::new().await;
    rig.limits.lost = SOON;
    let clock = ServerClock::new(&rig.doors.programs());
    let out = Heard::default();
    let ends = Ends {
        out: out.end(),
        ..Ends::default()
    };
    let (asked, command) = (Asked::default(), ["sh", "-c", TWO].map(Into::into));
    let wanted = Wanted {
        command: &command,
        folder: None,
        samples: false,
        container: None,
        limit: Some(LONG),
    };
    let host = rig.host();
    let (ran, ()) = tokio::join!(host.run(&wanted, ends, &asked), async {
        out.hears("up\n").await;
        rig.doors.cut();
    });
    assert_eq!(ran.expect_err("lost").cause, Cause::ConnectionLost);
    let run = rig.runs().remove(0).0.id;
    assert!(left(&run) >= 3, "it runs on");
    clock.put_forward(LONG);
    until("its end", || left(&run) == 0).await;
}

/// The refusal comes from what is known here, and wakes no idle machine.
#[tokio::test]
async fn what_a_link_does_not_carry_is_refused_without_a_call() {
    let rig = Rig::new().await;
    let host = rig.host();
    let ports = Ports {
        there: 8080,
        here: 0,
    };
    let forward = host.forward(ports, &Asked::default()).await;
    let Err(refusal) = forward else {
        panic!("a port was opened");
    };
    assert_eq!(refusal.cause, Cause::Unsupported);
    assert!(refusal.message.contains("carries no port"), "{refusal:?}");
    let shell = host.shell(&Stands::InTheHome, || {}).await;
    assert_eq!(shell.expect_err("no shell").cause, Cause::Unsupported);
    let folders = host.folders(&[]).await.expect_err("nothing to clean");
    assert_eq!(folders.cause, Cause::Unsupported);
    assert!(folders.message.contains("your own servers"), "{folders:?}");
    assert_eq!(rig.doors.taken(), 0);
}
