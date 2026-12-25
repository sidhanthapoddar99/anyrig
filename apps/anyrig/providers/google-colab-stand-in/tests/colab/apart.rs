//! What one run does to another one, and output that comes faster than Jupyter passes on.

use std::{fs, time::Duration};

use anyrig_provider_contract::link::Outcome;
use tokio::time::timeout;

use crate::rig::{Rig, run, until};

#[tokio::test]
async fn stopping_a_run_that_nobody_waits_for_leaves_the_others_alone() {
    let rig = Rig::new();
    let (id, link) = rig.session().await;
    let files = rig.stand_in.files(&id);
    let good = "import os, time\nopen('good', 'w').close()\n\
                while not os.path.exists('on'): time.sleep(0.01)\nprint('done')";
    let stuck = "open('stuck', 'w').close()\nwhile True: pass";
    let other = async {
        until("the good one runs", || files.join("good").exists()).await;
        let waits = timeout(Duration::from_secs(5), run(&*link, stuck)).await;
        assert!(waits.is_err() && files.join("stuck").exists());
        assert_eq!(rig.stand_in.kernels(&id), 2);
        link.interrupt().await.expect("stopped");
        assert_eq!(rig.stand_in.kernels(&id), 1);
        fs::write(files.join("on"), "").expect("written");
    };
    let ((outcome, said), ()) = tokio::join!(run(&*link, good), other);
    assert_eq!(
        (outcome.expect("an answer"), said.as_str()),
        (Outcome::Done, "done\n")
    );
}

#[tokio::test]
async fn output_that_is_too_fast_for_jupyter_comes_whole() {
    let rig = Rig::new();
    let (_, link) = rig.session().await;
    // Jupyter passes on 3 MB in 3 seconds and drops the rest.
    let code = "import sys\nfor _ in range(70): sys.stdout.write('x' * 65536)";
    let (outcome, said) = run(&*link, code).await;
    assert_eq!(outcome.expect("an answer"), Outcome::Done);
    assert_eq!(said.len(), 70 * 65_536);
}
