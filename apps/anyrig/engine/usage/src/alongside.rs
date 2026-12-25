//! The looks at a server while anyrig runs a command on it, so that somebody saw something of it also while
//! nothing watches.

use std::{pin::pin, time::Duration};

use anyrig_actions::Engine;
use anyrig_types::{id::RecordId, used::RunUse};
use jiff::SignedDuration;
use tokio::time::{sleep, timeout};

use crate::{
    runs, thin,
    watch::{Which, idle_for, look, tidy},
};

/// The first look comes only now, so that a short command costs nothing.
const FIRST: Duration = Duration::from_secs(10);
const EVERY: Duration = Duration::from_secs(60);
/// A command that ended waits no longer than this for the last look.
const LAST: Duration = Duration::from_secs(3);
/// A command that took this long can wait for a last look. Shorter ones come many in a row, and each of them would
/// wait.
const LONG: SignedDuration = SignedDuration::from_mins(1);

/// Does this work on a server and looks at that server meanwhile, once a minute. It does not while the samples of
/// a run come from it, because those say more, and not when somebody else has just looked. The work never waits for
/// a look, and nothing that goes wrong with one is told, because the person asked for the work.
///
/// It looks at no other server, because one that gives no answer must not hold up work on this one.
pub async fn alongside<T>(engine: &Engine, server: &RecordId, work: impl Future<Output = T>) -> T {
    let mut work = pin!(work);
    if !engine.config.usage.watch {
        return work.await;
    }
    let mut wait = FIRST;
    loop {
        let look = async {
            sleep(wait).await;
            let _ = look(engine, Which::DueOf(server)).await;
        };
        tokio::select! {
            biased;
            done = &mut work => return done,
            () = look => wait = EVERY,
        }
    }
}

/// What the run used that just ended on this server, after a last look when it took long enough for one. Nothing
/// when the person switched the looks off, and nothing when it cannot be told. What is old goes either way.
pub async fn after(
    engine: &Engine,
    server: &RecordId,
    run: &RecordId,
    took: SignedDuration,
) -> Option<RunUse> {
    if !engine.config.usage.watch {
        let _ = thin::when_due(&engine.store, idle_for(engine), engine.now());
        return None;
    }
    if took >= LONG {
        let _ = timeout(LAST, look(engine, Which::EndOn(server))).await;
        let _ = tidy(engine);
    } else {
        let _ = thin::when_due(&engine.store, idle_for(engine), engine.now());
    }
    runs::keep(&engine.store, run).ok().flatten()
}
