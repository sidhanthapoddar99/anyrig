//! While the service runs, what is past its date goes within the hour, also when nobody opens a page.

use std::{sync::Arc, time::Duration};

use tokio::time::interval;

use crate::App;

/// A kept thing is dated in days, so an hour more costs next to nothing.
const BETWEEN: Duration = Duration::from_secs(60 * 60);

/// Looks at once and then each hour. The service may end in the middle of it: the record says how far it came, and the
/// next look goes on from there.
pub(crate) async fn keep_the_dates(app: Arc<App>) {
    let mut hours = interval(BETWEEN);
    loop {
        hours.tick().await;
        let jobs = app.jobs.clone();
        // On a thread of its own, because it waits for the provider.
        let _ = tokio::task::spawn_blocking(move || jobs.settle_kept()).await;
        app.pulse.beat();
    }
}
