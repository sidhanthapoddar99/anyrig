//! The looks at a server while anyrig runs a command on it, so that somebody saw something of it also while
//! nothing watches.

use std::{pin::pin, time::Duration};

use anyrig_actions::Engine;
use anyrig_types::{id::RecordId, used::RunUse};
use jiff::SignedDuration;
use tokio::time::{sleep, timeout};

use crate::{
    runs,
    watch::{EVERY, Which, look, tidy},
};

/// A command that ended waits no longer than this for the last look.
const LAST: Duration = Duration::from_secs(3);
/// A command that took this long can wait for a last look. Shorter ones come many in a row, and each of them would
/// wait.
const LONG: SignedDuration = SignedDuration::from_mins(1);

/// Does this work on a server and looks at that server meanwhile, once a minute, unless somebody else does.
/// Without a look in between nobody could tell what a long command used. The work never waits for a look, and
/// nothing that goes wrong with one is told, because the person asked for the work.
///
/// It looks at no other server, because one that gives no answer must not hold up work on this one.
pub async fn alongside<T>(engine: &Engine, server: &RecordId, work: impl Future<Output = T>) -> T {
    let mut work = pin!(work);
    if !engine.config.usage.watch {
        return work.await;
    }
    loop {
        let look = async {
            let _ = look(engine, Which::DueOf(server)).await;
            sleep(EVERY).await;
        };
        tokio::select! {
            biased;
            done = &mut work => return done,
            () = look => {}
        }
    }
}

/// What the run used that just ended on this server, after a last look when it took long enough for one. Nothing
/// when the person switched the looks off, and nothing when it cannot be told.
pub async fn after(
    engine: &Engine,
    server: &RecordId,
    run: &RecordId,
    took: SignedDuration,
) -> Option<RunUse> {
    if !engine.config.usage.watch {
        return None;
    }
    if took >= LONG {
        let servers = [server.clone()];
        let _ = timeout(LAST, look(engine, Which::These(&servers))).await;
        let _ = tidy(engine);
    }
    runs::keep(&engine.store, run).ok().flatten()
}
